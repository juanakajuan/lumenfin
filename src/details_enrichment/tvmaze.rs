use super::{
    DetailsEnrichment, cache_insert_bounded, enrichment_client, image_url, normalize_person_name,
    trimmed_text,
};
use crate::{
    addon::{CastMember, Meta},
    http::{get_json, parallel_map_bounded},
    media_id::ImdbId,
};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, OnceLock},
};
use url::Url;

const DEFAULT_IMDB_SUGGESTION_BASE: &str = "https://v3.sg.media-imdb.com/suggestion";
const DEFAULT_TVMAZE_BASE: &str = "https://api.tvmaze.com";
const MAX_CAST_PHOTO_LOOKUPS: usize = 16;
const MAX_CAST_PHOTO_WORKERS: usize = 4;
const MAX_CAST_PHOTO_CACHE_ENTRIES: usize = 1024;
const MAX_TVMAZE_ENRICHMENT_CACHE_ENTRIES: usize = 128;
const CAST_PHOTO_RESPONSE_LIMIT: u64 = 1024 * 1024;

pub(crate) struct CastPhotoBases<'a> {
    pub(crate) imdb_suggestion: &'a str,
    pub(crate) tvmaze: &'a str,
}

fn cast_photo_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn tvmaze_enrichment_cache() -> &'static Mutex<HashMap<String, DetailsEnrichment>> {
    static CACHE: OnceLock<Mutex<HashMap<String, DetailsEnrichment>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_tvmaze_enrichment(imdb_id: &ImdbId, enrichment: &DetailsEnrichment) {
    if let Ok(mut cache) = tvmaze_enrichment_cache().lock() {
        cache_insert_bounded(
            &mut cache,
            MAX_TVMAZE_ENRICHMENT_CACHE_ENTRIES,
            imdb_id.as_str().to_owned(),
            enrichment.clone(),
        );
    }
}

#[cfg(test)]
pub(crate) fn cache_tvmaze_enrichment_for_test(
    imdb_id: &str,
    enrichment: &DetailsEnrichment,
) -> bool {
    let Some(normalized) = ImdbId::parse(imdb_id) else {
        return false;
    };
    cache_tvmaze_enrichment(&normalized, enrichment);
    true
}

fn resized_imdb_photo_url(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host_is_amazon = parsed.host_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("m.media-amazon.com")
            || host.eq_ignore_ascii_case("images-na.ssl-images-amazon.com")
    });
    if host_is_amazon && raw.contains("._V1_.") {
        let resized = raw.replacen("._V1_.", "._V1_UX300_.", 1);
        if let Ok(valid) = Url::parse(&resized) {
            return Some(valid.into());
        }
    }
    Some(parsed.into())
}

pub fn parse_imdb_person_photo(payload: &Value, actor_name: &str) -> Option<String> {
    let target = normalize_person_name(actor_name);
    if target.is_empty() {
        return None;
    }
    let entries = payload["d"].as_array()?;
    for entry in entries {
        let Some(id) = trimmed_text(&entry["id"]) else {
            continue;
        };
        if !id.starts_with("nm") {
            continue;
        }
        let Some(label) = trimmed_text(&entry["l"]) else {
            continue;
        };
        if normalize_person_name(&label) != target {
            continue;
        }
        if let Some(raw_url) = trimmed_text(&entry["i"]["imageUrl"])
            && let Some(photo) = resized_imdb_photo_url(&raw_url)
        {
            return Some(photo);
        }
    }
    None
}

pub fn parse_tvmaze_person_photo(payload: &Value, actor_name: &str) -> Option<String> {
    let target = normalize_person_name(actor_name);
    if target.is_empty() {
        return None;
    }
    let entries = payload.as_array()?;
    for entry in entries {
        let Some(name) = trimmed_text(&entry["person"]["name"]) else {
            continue;
        };
        if normalize_person_name(&name) != target {
            continue;
        }
        if let Some(photo) = image_url(&entry["person"]["image"]) {
            return Some(photo);
        }
    }
    None
}

pub fn missing_cast_photo_names(
    meta: &Meta,
    enrichment: Option<&DetailsEnrichment>,
    already_requested: &HashSet<String>,
) -> Vec<String> {
    let mut ordered: Vec<(String, bool)> = Vec::new();
    let mut record = |name: &str, has_photo: bool| {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(existing) = ordered
            .iter_mut()
            .find(|(existing_name, _)| existing_name.eq_ignore_ascii_case(trimmed))
        {
            existing.1 |= has_photo;
        } else {
            ordered.push((trimmed.to_owned(), has_photo));
        }
    };

    for member in &meta.cast_members {
        record(&member.name, member.photo.is_some());
    }
    if let Some(enriched) = enrichment {
        for member in &enriched.cast {
            record(&member.name, member.photo.is_some());
        }
    }
    for name in &meta.cast {
        record(name, false);
    }

    ordered
        .into_iter()
        .take(MAX_CAST_PHOTO_LOOKUPS)
        .filter_map(|(name, has_photo)| {
            if has_photo || already_requested.contains(&name.to_ascii_lowercase()) {
                None
            } else {
                Some(name)
            }
        })
        .collect()
}

pub fn parse_tvmaze_show(show: &Value) -> DetailsEnrichment {
    let mut out = DetailsEnrichment {
        status: trimmed_text(&show["status"]),
        country: trimmed_text(&show["network"]["country"]["code"])
            .or_else(|| trimmed_text(&show["webChannel"]["country"]["code"]))
            .or_else(|| trimmed_text(&show["network"]["country"]["name"]))
            .or_else(|| trimmed_text(&show["webChannel"]["country"]["name"])),
        language: trimmed_text(&show["language"]),
        ..Default::default()
    };

    if let Some(seasons) = show["_embedded"]["seasons"].as_array() {
        for season in seasons {
            if let Some(num) = season["number"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                && let Some(poster) = image_url(&season["image"])
            {
                out.season_posters.entry(num).or_insert(poster);
            }
        }
    }

    if let Some(cast_items) = show["_embedded"]["cast"].as_array() {
        for entry in cast_items {
            let Some(name) = trimmed_text(&entry["person"]["name"]) else {
                continue;
            };
            if out
                .cast
                .iter()
                .any(|existing| existing.name.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            let role = trimmed_text(&entry["character"]["name"]);
            let photo = image_url(&entry["person"]["image"]);
            out.cast.push(CastMember { name, role, photo });
        }
    }

    if let Some(episodes) = show["_embedded"]["episodes"].as_array() {
        for ep in episodes {
            let Some(season) = ep["season"].as_u64().and_then(|n| u32::try_from(n).ok()) else {
                continue;
            };
            let Some(number) = ep["number"].as_u64().and_then(|n| u32::try_from(n).ok()) else {
                continue;
            };
            if let Some(mins) = ep["runtime"].as_u64()
                && mins > 0
            {
                out.episode_runtimes
                    .insert((season, number), format!("{mins}m"));
            }
            if let Some(avg) = ep["rating"]["average"].as_f64()
                && avg.is_finite()
                && avg > 0.0
            {
                out.episode_ratings
                    .insert((season, number), format!("{avg:.1}"));
            }
        }
    }

    out
}

fn imdb_suggestion_url(base: &str, actor_name: &str) -> Option<Url> {
    let normalized = normalize_person_name(actor_name);
    let ascii_query: String = normalized
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == ' ')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let first = ascii_query.chars().find(char::is_ascii_alphanumeric)?;
    let mut url = Url::parse(base.trim_end_matches('/')).ok()?;
    {
        let mut segments = url.path_segments_mut().ok()?;
        segments.push(&first.to_string());
        segments.push(&format!("{ascii_query}.json"));
    }
    Some(url)
}

fn tvmaze_person_search_url(base: &str, actor_name: &str) -> Option<Url> {
    let trimmed = actor_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut url = Url::parse(base.trim_end_matches('/')).ok()?;
    {
        let mut segments = url.path_segments_mut().ok()?;
        segments.extend(["search", "people"]);
    }
    url.query_pairs_mut().append_pair("q", trimmed);
    Some(url)
}

fn lookup_single_cast_photo(
    client: &Client,
    bases: &CastPhotoBases<'_>,
    actor_name: &str,
) -> Option<String> {
    if let Some(url) = imdb_suggestion_url(bases.imdb_suggestion, actor_name)
        && let Some(json) = get_json(client, &url, CAST_PHOTO_RESPONSE_LIMIT)
        && let Some(photo) = parse_imdb_person_photo(&json, actor_name)
    {
        return Some(photo);
    }
    if let Some(url) = tvmaze_person_search_url(bases.tvmaze, actor_name)
        && let Some(json) = get_json(client, &url, CAST_PHOTO_RESPONSE_LIMIT)
        && let Some(photo) = parse_tvmaze_person_photo(&json, actor_name)
    {
        return Some(photo);
    }
    None
}

pub(crate) fn lookup_cast_photos(
    client: &Client,
    bases: &CastPhotoBases<'_>,
    names: &[String],
) -> Vec<Option<String>> {
    parallel_map_bounded(names, MAX_CAST_PHOTO_WORKERS, |name| {
        lookup_single_cast_photo(client, bases, name)
    })
}

pub(crate) fn resolve_cast(
    names: &[String],
    lookup: impl FnOnce(&[String]) -> Vec<Option<String>>,
) -> Vec<CastMember> {
    let targets: Vec<String> = names
        .iter()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .take(MAX_CAST_PHOTO_LOOKUPS)
        .collect();
    let photos = lookup(&targets);
    if !photos.iter().any(Option::is_some) {
        return Vec::new();
    }
    targets
        .into_iter()
        .zip(photos)
        .map(|(name, photo)| CastMember {
            name,
            role: None,
            photo,
        })
        .collect()
}

pub fn fetch_cast_photos(names: &[String]) -> Vec<CastMember> {
    resolve_cast(names, cached_cast_photos)
}

pub(crate) fn known_cast_photos(names: &[String]) -> Vec<Option<String>> {
    match cast_photo_cache().lock() {
        Ok(cache) => names
            .iter()
            .map(|name| cache.get(&normalize_person_name(name)).cloned())
            .collect(),
        Err(_) => vec![None; names.len()],
    }
}

fn cached_cast_photos(names: &[String]) -> Vec<Option<String>> {
    let mut photos = known_cast_photos(names);
    let (missing, missing_names): (Vec<usize>, Vec<String>) = names
        .iter()
        .enumerate()
        .filter(|(idx, _)| photos[*idx].is_none())
        .map(|(idx, name)| (idx, name.clone()))
        .unzip();
    if missing.is_empty() {
        return photos;
    }
    let Some(client) = enrichment_client() else {
        return photos;
    };
    let bases = CastPhotoBases {
        imdb_suggestion: DEFAULT_IMDB_SUGGESTION_BASE,
        tvmaze: DEFAULT_TVMAZE_BASE,
    };
    let fetched = lookup_cast_photos(client, &bases, &missing_names);
    let found = fetched.iter().flatten().count();
    if found > 0
        && let Ok(mut cache) = cast_photo_cache().lock()
    {
        if cache.len() + found > MAX_CAST_PHOTO_CACHE_ENTRIES {
            cache.clear();
        }
        for (name, url) in missing_names.iter().zip(&fetched) {
            let key = normalize_person_name(name);
            if let Some(url) = url
                && !key.is_empty()
            {
                cache.insert(key, url.clone());
            }
        }
    }
    for (idx, photo) in missing.into_iter().zip(fetched) {
        photos[idx] = photo;
    }
    photos
}

pub fn cached_tvmaze_enrichment(imdb_id: &str) -> Option<DetailsEnrichment> {
    let normalized = ImdbId::parse(imdb_id)?;
    tvmaze_enrichment_cache()
        .lock()
        .ok()?
        .get(normalized.as_str())
        .cloned()
}

pub fn fetch_tvmaze_enrichment(imdb_id: &str) -> Option<DetailsEnrichment> {
    let normalized = ImdbId::parse(imdb_id)?;
    if let Some(cached) = cached_tvmaze_enrichment(imdb_id) {
        return Some(cached);
    }
    let client = enrichment_client()?;
    let lookup_url = Url::parse(&format!(
        "{DEFAULT_TVMAZE_BASE}/lookup/shows?imdb={normalized}"
    ))
    .ok()?;
    let lookup_json = get_json(client, &lookup_url, 2 * 1024 * 1024)?;
    let show_id = lookup_json["id"].as_u64()?;
    let show_url = Url::parse(&format!(
        "{DEFAULT_TVMAZE_BASE}/shows/{show_id}?embed[]=seasons&embed[]=cast&embed[]=episodes"
    ))
    .ok()?;
    let show_json = get_json(client, &show_url, 8 * 1024 * 1024)?;
    let enrichment = parse_tvmaze_show(&show_json);
    cache_tvmaze_enrichment(&normalized, &enrichment);
    Some(enrichment)
}
