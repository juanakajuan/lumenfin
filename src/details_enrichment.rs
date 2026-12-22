use crate::addon::{CastMember, Meta, redirect_allowed};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Read,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use url::Url;

const DEFAULT_IMDB_SUGGESTION_BASE: &str = "https://v3.sg.media-imdb.com/suggestion";
const DEFAULT_TVMAZE_BASE: &str = "https://api.tvmaze.com";
const MAX_CAST_PHOTO_LOOKUPS: usize = 16;
const MAX_CAST_PHOTO_WORKERS: usize = 4;
const MAX_CAST_PHOTO_CACHE_ENTRIES: usize = 1024;
const CAST_PHOTO_RESPONSE_LIMIT: u64 = 1024 * 1024;

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct DetailsEnrichment {
    pub season_posters: BTreeMap<u32, String>,
    pub cast: Vec<CastMember>,
    pub episode_ratings: HashMap<(u32, u32), String>,
    pub episode_runtimes: HashMap<(u32, u32), String>,
    pub status: Option<String>,
    pub country: Option<String>,
    pub language: Option<String>,
}

impl DetailsEnrichment {
    pub fn merge(&mut self, incoming: DetailsEnrichment) {
        for (season, poster) in incoming.season_posters {
            self.season_posters.entry(season).or_insert(poster);
        }
        for member in incoming.cast {
            if let Some(existing) = self
                .cast
                .iter_mut()
                .find(|m| m.name.eq_ignore_ascii_case(&member.name))
            {
                if existing.role.is_none() {
                    existing.role = member.role;
                }
                if existing.photo.is_none() {
                    existing.photo = member.photo;
                }
            } else {
                self.cast.push(member);
            }
        }
        for (key, rating) in incoming.episode_ratings {
            self.episode_ratings.entry(key).or_insert(rating);
        }
        for (key, runtime) in incoming.episode_runtimes {
            self.episode_runtimes.entry(key).or_insert(runtime);
        }
        if self.status.is_none() {
            self.status = incoming.status;
        }
        if self.country.is_none() {
            self.country = incoming.country;
        }
        if self.language.is_none() {
            self.language = incoming.language;
        }
    }
}

pub(crate) struct CastPhotoBases<'a> {
    pub(crate) imdb_suggestion: &'a str,
    pub(crate) tvmaze: &'a str,
}

fn normalize_imdb_candidate(raw: &str) -> Option<String> {
    let head = raw.trim().split(':').next()?.trim();
    let digits = head.strip_prefix("tt")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(head.to_owned())
}

pub fn resolve_imdb_id(meta: &Meta) -> Option<String> {
    meta.imdb_id
        .as_deref()
        .and_then(normalize_imdb_candidate)
        .or_else(|| normalize_imdb_candidate(&meta.id))
}

fn trimmed_text(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn http_url_string(v: &Value) -> Option<String> {
    let raw = trimmed_text(v)?;
    let parsed = Url::parse(&raw).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.into())
}

fn image_url(v: &Value) -> Option<String> {
    http_url_string(&v["medium"]).or_else(|| http_url_string(&v["original"]))
}

fn fold_latin_char(ch: char) -> Option<&'static str> {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => Some("a"),
        'æ' => Some("ae"),
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => Some("c"),
        'ď' | 'đ' | 'ð' => Some("d"),
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => Some("e"),
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => Some("g"),
        'ĥ' | 'ħ' => Some("h"),
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => Some("i"),
        'ĵ' => Some("j"),
        'ķ' => Some("k"),
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => Some("l"),
        'ñ' | 'ń' | 'ņ' | 'ň' => Some("n"),
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => Some("o"),
        'œ' => Some("oe"),
        'ŕ' | 'ŗ' | 'ř' => Some("r"),
        'ś' | 'ŝ' | 'ş' | 'š' => Some("s"),
        'ß' => Some("ss"),
        'ţ' | 'ť' | 'ŧ' | 'þ' => Some("t"),
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => Some("u"),
        'ŵ' => Some("w"),
        'ý' | 'ÿ' | 'ŷ' => Some("y"),
        'ź' | 'ż' | 'ž' => Some("z"),
        _ => None,
    }
}

pub(crate) fn normalize_person_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut pending_space = false;
    for ch in raw.chars() {
        if matches!(ch, '\'' | '’' | '`') {
            continue;
        }
        if ch.is_alphanumeric() {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            for lower in ch.to_lowercase() {
                if let Some(folded) = fold_latin_char(lower) {
                    out.push_str(folded);
                } else {
                    out.push(lower);
                }
            }
        } else {
            pending_space = true;
        }
    }
    out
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

fn enrichment_client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .connect_timeout(Duration::from_secs(6))
                .timeout(Duration::from_secs(6))
                .redirect(reqwest::redirect::Policy::custom(
                    |attempt| match redirect_allowed(attempt.previous(), attempt.url()) {
                        Ok(()) => attempt.follow(),
                        Err(reason) => attempt.error(reason),
                    },
                ))
                .referer(false)
                .user_agent("Lumenfin/0.1")
                .build()
                .ok()
        })
        .as_ref()
}

fn cast_photo_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn fetch_json(client: &Client, url: &Url, max_bytes: u64) -> Option<Value> {
    let response = client.get(url.clone()).send().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut buf = Vec::new();
    response.take(max_bytes + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > max_bytes {
        return None;
    }
    serde_json::from_slice(&buf).ok()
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
        && let Some(json) = fetch_json(client, &url, CAST_PHOTO_RESPONSE_LIMIT)
        && let Some(photo) = parse_imdb_person_photo(&json, actor_name)
    {
        return Some(photo);
    }
    if let Some(url) = tvmaze_person_search_url(bases.tvmaze, actor_name)
        && let Some(json) = fetch_json(client, &url, CAST_PHOTO_RESPONSE_LIMIT)
        && let Some(photo) = parse_tvmaze_person_photo(&json, actor_name)
    {
        return Some(photo);
    }
    None
}

pub(crate) fn fetch_cast_photos_with_bases(
    client: &Client,
    bases: &CastPhotoBases<'_>,
    names: &[String],
) -> Vec<CastMember> {
    let targets: Vec<String> = names
        .iter()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .take(MAX_CAST_PHOTO_LOOKUPS)
        .collect();
    if targets.is_empty() {
        return Vec::new();
    }

    let slots = Mutex::new(vec![None; targets.len()]);
    let next_index = AtomicUsize::new(0);
    let worker_count = targets.len().min(MAX_CAST_PHOTO_WORKERS);

    thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| {
                loop {
                    let idx = next_index.fetch_add(1, Ordering::Relaxed);
                    if idx >= targets.len() {
                        break;
                    }
                    let photo = lookup_single_cast_photo(client, bases, &targets[idx]);
                    if let Ok(mut guard) = slots.lock() {
                        guard[idx] = photo;
                    }
                }
            });
        }
    });

    let resolved = slots.into_inner().unwrap_or_default();
    if !resolved.iter().any(Option::is_some) {
        return Vec::new();
    }

    targets
        .into_iter()
        .zip(resolved)
        .map(|(name, photo)| CastMember {
            name,
            role: None,
            photo,
        })
        .collect()
}

pub fn fetch_cast_photos(names: &[String]) -> Vec<CastMember> {
    let targets: Vec<String> = names
        .iter()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .take(MAX_CAST_PHOTO_LOOKUPS)
        .collect();
    if targets.is_empty() {
        return Vec::new();
    }

    let mut photos: Vec<Option<String>> = vec![None; targets.len()];
    let mut uncached_indices = Vec::new();
    let mut uncached_names = Vec::new();

    if let Ok(cache) = cast_photo_cache().lock() {
        for (idx, name) in targets.iter().enumerate() {
            let key = normalize_person_name(name);
            if let Some(url) = cache.get(&key) {
                photos[idx] = Some(url.clone());
            } else {
                uncached_indices.push(idx);
                uncached_names.push(name.clone());
            }
        }
    } else {
        for (idx, name) in targets.iter().enumerate() {
            uncached_indices.push(idx);
            uncached_names.push(name.clone());
        }
    }

    if !uncached_names.is_empty()
        && let Some(client) = enrichment_client()
    {
        let bases = CastPhotoBases {
            imdb_suggestion: DEFAULT_IMDB_SUGGESTION_BASE,
            tvmaze: DEFAULT_TVMAZE_BASE,
        };
        let fetched = fetch_cast_photos_with_bases(client, &bases, &uncached_names);
        if !fetched.is_empty() {
            let mut cache_updates = Vec::new();
            for (slot_idx, member) in uncached_indices.into_iter().zip(fetched) {
                if let Some(url) = member.photo {
                    cache_updates.push((normalize_person_name(&member.name), url.clone()));
                    photos[slot_idx] = Some(url);
                }
            }
            if !cache_updates.is_empty()
                && let Ok(mut cache) = cast_photo_cache().lock()
            {
                if cache.len() + cache_updates.len() > MAX_CAST_PHOTO_CACHE_ENTRIES {
                    cache.clear();
                }
                for (key, url) in cache_updates {
                    if !key.is_empty() {
                        cache.insert(key, url);
                    }
                }
            }
        }
    }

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

pub fn fetch_tvmaze_enrichment(imdb_id: &str) -> Option<DetailsEnrichment> {
    let normalized = normalize_imdb_candidate(imdb_id)?;
    let client = enrichment_client()?;
    let lookup_url = Url::parse(&format!(
        "{DEFAULT_TVMAZE_BASE}/lookup/shows?imdb={normalized}"
    ))
    .ok()?;
    let lookup_json = fetch_json(client, &lookup_url, 2 * 1024 * 1024)?;
    let show_id = lookup_json["id"].as_u64()?;
    let show_url = Url::parse(&format!(
        "{DEFAULT_TVMAZE_BASE}/shows/{show_id}?embed[]=seasons&embed[]=cast&embed[]=episodes"
    ))
    .ok()?;
    let show_json = fetch_json(client, &show_url, 8 * 1024 * 1024)?;
    Some(parse_tvmaze_show(&show_json))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn resolve_imdb_id_prefers_explicit_field_and_strips_episode_suffix() {
        let with_explicit = Meta {
            id: "tmdb:550".into(),
            imdb_id: Some("tt0137523".into()),
            ..Default::default()
        };
        assert_eq!(
            resolve_imdb_id(&with_explicit).as_deref(),
            Some("tt0137523")
        );

        let from_series_id = Meta {
            id: "tt0903747:2:5".into(),
            ..Default::default()
        };
        assert_eq!(
            resolve_imdb_id(&from_series_id).as_deref(),
            Some("tt0903747")
        );

        let invalid = Meta {
            id: "kitsu:12345".into(),
            imdb_id: Some("not-an-imdb".into()),
            ..Default::default()
        };
        assert_eq!(resolve_imdb_id(&invalid), None);
    }

    #[test]
    fn parse_tvmaze_show_extracts_seasons_cast_episodes_and_metadata() {
        let payload = json!({
            "status": "Running",
            "language": "English",
            "network": {
                "country": {
                    "code": "US",
                    "name": "United States"
                }
            },
            "_embedded": {
                "seasons": [
                    {
                        "number": 1,
                        "image": {
                            "medium": "https://static.tvmaze.com/s1-med.jpg",
                            "original": "https://static.tvmaze.com/s1-orig.jpg"
                        }
                    },
                    {
                        "number": 2,
                        "image": {
                            "original": "https://static.tvmaze.com/s2-orig.jpg"
                        }
                    }
                ],
                "cast": [
                    {
                        "person": {
                            "name": "Michael C. Hall",
                            "image": {
                                "medium": "https://static.tvmaze.com/mch.jpg"
                            }
                        },
                        "character": {
                            "name": "Dexter Morgan"
                        }
                    },
                    {
                        "person": {
                            "name": "Michael C. Hall"
                        },
                        "character": {
                            "name": "Duplicate Entry"
                        }
                    },
                    {
                        "person": {
                            "name": "Uma Thurman",
                            "image": null
                        },
                        "character": {
                            "name": "Charley"
                        }
                    }
                ],
                "episodes": [
                    {
                        "season": 2,
                        "number": 7,
                        "runtime": 55,
                        "rating": {"average": 9.4}
                    },
                    {
                        "season": 2,
                        "number": 8,
                        "runtime": 53,
                        "rating": {"average": 9.34}
                    },
                    {
                        "season": 2,
                        "number": 9,
                        "runtime": 50,
                        "rating": {"average": null}
                    }
                ]
            }
        });

        let enriched = parse_tvmaze_show(&payload);
        assert_eq!(enriched.status.as_deref(), Some("Running"));
        assert_eq!(enriched.country.as_deref(), Some("US"));
        assert_eq!(enriched.language.as_deref(), Some("English"));
        assert_eq!(
            enriched.season_posters.get(&1).map(String::as_str),
            Some("https://static.tvmaze.com/s1-med.jpg")
        );
        assert_eq!(
            enriched.season_posters.get(&2).map(String::as_str),
            Some("https://static.tvmaze.com/s2-orig.jpg")
        );
        assert_eq!(enriched.cast.len(), 2);
        assert_eq!(enriched.cast[0].name, "Michael C. Hall");
        assert_eq!(enriched.cast[0].role.as_deref(), Some("Dexter Morgan"));
        assert_eq!(
            enriched.cast[0].photo.as_deref(),
            Some("https://static.tvmaze.com/mch.jpg")
        );
        assert_eq!(enriched.cast[1].name, "Uma Thurman");
        assert_eq!(enriched.cast[1].role.as_deref(), Some("Charley"));
        assert_eq!(enriched.cast[1].photo, None);
        assert_eq!(
            enriched.episode_runtimes.get(&(2, 7)).map(String::as_str),
            Some("55m")
        );
        assert_eq!(
            enriched.episode_ratings.get(&(2, 7)).map(String::as_str),
            Some("9.4")
        );
        assert_eq!(
            enriched.episode_ratings.get(&(2, 8)).map(String::as_str),
            Some("9.3")
        );
        assert_eq!(
            enriched.episode_runtimes.get(&(2, 9)).map(String::as_str),
            Some("50m")
        );
        assert!(!enriched.episode_ratings.contains_key(&(2, 9)));
    }

    #[test]
    fn parse_imdb_person_photo_matches_nm_entries_folds_diacritics_and_resizes() {
        let payload = json!({
            "d": [
                {
                    "id": "tt0372784",
                    "l": "Christian Bale",
                    "i": {"imageUrl": "https://m.media-amazon.com/images/M/wrong_title._V1_.jpg"}
                },
                {
                    "id": "nm0000288",
                    "l": "Christian Bale",
                    "i": {"imageUrl": "https://m.media-amazon.com/images/M/cbale._V1_.jpg"}
                }
            ]
        });
        assert_eq!(
            parse_imdb_person_photo(&payload, "Christian Bale").as_deref(),
            Some("https://m.media-amazon.com/images/M/cbale._V1_UX300_.jpg")
        );

        let diacritic_payload = json!({
            "d": [
                {
                    "id": "nm0001536",
                    "l": "Toshirō Mifune",
                    "i": {"imageUrl": "https://m.media-amazon.com/images/M/mifune._V1_.jpg"}
                },
                {
                    "id": "nm0799777",
                    "l": "J.K. Simmons",
                    "i": {"imageUrl": "https://m.media-amazon.com/images/M/jks._V1_.jpg"}
                }
            ]
        });
        assert_eq!(
            parse_imdb_person_photo(&diacritic_payload, "Toshiro Mifune").as_deref(),
            Some("https://m.media-amazon.com/images/M/mifune._V1_UX300_.jpg")
        );
        assert_eq!(
            parse_imdb_person_photo(&diacritic_payload, "J. K. Simmons").as_deref(),
            Some("https://m.media-amazon.com/images/M/jks._V1_UX300_.jpg")
        );
        assert_eq!(
            parse_imdb_person_photo(&diacritic_payload, "Unknown Actor"),
            None
        );
    }

    #[test]
    fn parse_tvmaze_person_photo_matches_normalized_name() {
        let payload = json!([
            {
                "person": {
                    "name": "Penélope Cruz",
                    "image": {
                        "medium": "https://static.tvmaze.com/penelope-med.jpg",
                        "original": "https://static.tvmaze.com/penelope-orig.jpg"
                    }
                }
            }
        ]);
        assert_eq!(
            parse_tvmaze_person_photo(&payload, "Penelope Cruz").as_deref(),
            Some("https://static.tvmaze.com/penelope-med.jpg")
        );
        assert_eq!(parse_tvmaze_person_photo(&payload, "Other Name"), None);
    }

    #[test]
    fn details_enrichment_merge_preserves_roles_and_backfills_photos() {
        let mut tvmaze = DetailsEnrichment {
            status: Some("Running".into()),
            cast: vec![
                CastMember {
                    name: "Michael C. Hall".into(),
                    role: Some("Dexter Morgan".into()),
                    photo: Some("https://static.tvmaze.com/mch.jpg".into()),
                },
                CastMember {
                    name: "Uma Thurman".into(),
                    role: Some("Charley".into()),
                    photo: None,
                },
            ],
            ..Default::default()
        };

        tvmaze.merge(DetailsEnrichment {
            cast: vec![
                CastMember {
                    name: "Uma Thurman".into(),
                    role: None,
                    photo: Some("https://m.media-amazon.com/images/M/uma._V1_UX300_.jpg".into()),
                },
                CastMember {
                    name: "Christian Bale".into(),
                    role: None,
                    photo: Some("https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg".into()),
                },
            ],
            ..Default::default()
        });

        assert_eq!(tvmaze.status.as_deref(), Some("Running"));
        assert_eq!(tvmaze.cast.len(), 3);
        assert_eq!(tvmaze.cast[1].name, "Uma Thurman");
        assert_eq!(tvmaze.cast[1].role.as_deref(), Some("Charley"));
        assert_eq!(
            tvmaze.cast[1].photo.as_deref(),
            Some("https://m.media-amazon.com/images/M/uma._V1_UX300_.jpg")
        );
        assert_eq!(tvmaze.cast[2].name, "Christian Bale");
    }

    #[test]
    fn missing_cast_photo_names_skips_photographed_and_requested_actors() {
        let meta = Meta {
            cast: vec![
                "Christian Bale".into(),
                "Michael Caine".into(),
                "Ken Watanabe".into(),
            ],
            cast_members: vec![CastMember {
                name: "Michael Caine".into(),
                role: Some("Alfred".into()),
                photo: Some("https://img.example/caine.jpg".into()),
            }],
            ..Default::default()
        };
        let requested = HashSet::from(["ken watanabe".to_owned()]);
        assert_eq!(
            missing_cast_photo_names(&meta, None, &requested),
            vec!["Christian Bale"]
        );
    }

    #[test]
    fn fetch_cast_photos_with_bases_uses_imdb_then_tvmaze_fallback_preserving_order() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    continue;
                }
                let path = request_line.split_whitespace().nth(1).unwrap_or("");
                let (status, body) = match path {
                    "/suggestion/c/christian%20bale.json" => (
                        "200 OK",
                        json!({
                            "d": [{
                                "id": "nm0000288",
                                "l": "Christian Bale",
                                "i": {"imageUrl": "https://m.media-amazon.com/images/M/cb._V1_.jpg"}
                            }]
                        })
                        .to_string(),
                    ),
                    "/suggestion/m/michael%20caine.json" => ("404 Not Found", "{}".to_owned()),
                    "/search/people?q=Michael+Caine" => (
                        "200 OK",
                        json!([{
                            "person": {
                                "name": "Michael Caine",
                                "image": {"medium": "https://static.tvmaze.com/mc.jpg"}
                            }
                        }])
                        .to_string(),
                    ),
                    "/suggestion/k/ken%20watanabe.json" => (
                        "200 OK",
                        json!({
                            "d": [{
                                "id": "nm0913822",
                                "l": "Ken Watanabe",
                                "i": {"imageUrl": "https://m.media-amazon.com/images/M/kw._V1_.jpg"}
                            }]
                        })
                        .to_string(),
                    ),
                    _ => ("404 Not Found", "[]".to_owned()),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });

        let client = Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let bases = CastPhotoBases {
            imdb_suggestion: &format!("http://{addr}/suggestion"),
            tvmaze: &format!("http://{addr}"),
        };
        let names = vec![
            "Christian Bale".to_owned(),
            "Michael Caine".to_owned(),
            "Ken Watanabe".to_owned(),
        ];

        let members = fetch_cast_photos_with_bases(&client, &bases, &names);
        server.join().unwrap();

        assert_eq!(members.len(), 3);
        assert_eq!(members[0].name, "Christian Bale");
        assert_eq!(
            members[0].photo.as_deref(),
            Some("https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg")
        );
        assert_eq!(members[1].name, "Michael Caine");
        assert_eq!(
            members[1].photo.as_deref(),
            Some("https://static.tvmaze.com/mc.jpg")
        );
        assert_eq!(members[2].name, "Ken Watanabe");
        assert_eq!(
            members[2].photo.as_deref(),
            Some("https://m.media-amazon.com/images/M/kw._V1_UX300_.jpg")
        );
    }
}
