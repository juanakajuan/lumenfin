mod justwatch;
#[cfg(test)]
mod tests;
mod tvmaze;

#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::details_enrichment::fetch_certification_with_url crate export."
    )
)]
pub(crate) use justwatch::fetch_certification_with_url;
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::details_enrichment JustWatch parser and test-endpoint exports."
    )
)]
pub use justwatch::parse_justwatch_certification;
pub use justwatch::{CertificationQuery, fetch_certification};
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::details_enrichment cast photo test-base crate exports."
    )
)]
pub(crate) use tvmaze::{CastPhotoBases, fetch_cast_photos_with_bases};
pub use tvmaze::{fetch_cast_photos, fetch_tvmaze_enrichment, missing_cast_photo_names};
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::details_enrichment TVMaze and IMDb parser exports."
    )
)]
pub use tvmaze::{parse_imdb_person_photo, parse_tvmaze_person_photo, parse_tvmaze_show};

use crate::{
    addon::{CastMember, Meta},
    media_id::ImdbId,
};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
    time::Duration,
};
use url::Url;

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct DetailsEnrichment {
    pub season_posters: BTreeMap<u32, String>,
    pub cast: Vec<CastMember>,
    pub episode_ratings: HashMap<(u32, u32), String>,
    pub episode_runtimes: HashMap<(u32, u32), String>,
    pub status: Option<String>,
    pub certification: Option<String>,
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
        if self.certification.is_none() {
            self.certification = incoming.certification;
        }
        if self.country.is_none() {
            self.country = incoming.country;
        }
        if self.language.is_none() {
            self.language = incoming.language;
        }
    }
}

pub fn resolve_imdb_id(meta: &Meta) -> Option<String> {
    meta.imdb_id().map(ImdbId::into_inner)
}

pub(super) fn trimmed_text(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(super) fn http_url_string(v: &Value) -> Option<String> {
    let raw = trimmed_text(v)?;
    let parsed = Url::parse(&raw).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.into())
}

pub(super) fn image_url(v: &Value) -> Option<String> {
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

pub(super) fn enrichment_client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| crate::http::external(Duration::from_secs(6)).ok())
        .as_ref()
}

pub(super) fn cache_insert_bounded<V>(
    cache: &mut HashMap<String, V>,
    max_entries: usize,
    key: String,
    value: V,
) {
    if cache.len() >= max_entries {
        cache.clear();
    }
    cache.insert(key, value);
}
