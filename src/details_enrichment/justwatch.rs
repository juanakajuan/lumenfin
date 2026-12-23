use super::{
    cache_insert_bounded, enrichment_client, normalize_person_name, resolve_imdb_id, trimmed_text,
};
use crate::{addon::Meta, http::post_json, media_id::ImdbId};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};
use url::Url;

const DEFAULT_JUSTWATCH_GRAPHQL_URL: &str = "https://apis.justwatch.com/graphql";
const CERTIFICATION_RESPONSE_LIMIT: u64 = 512 * 1024;
const MAX_CERTIFICATION_CACHE_ENTRIES: usize = 512;

const JUSTWATCH_CERTIFICATION_QUERY: &str = r#"query GetCertification($country: Country!, $language: Language!, $first: Int!, $filter: TitleFilter) {
  popularTitles(country: $country, first: $first, filter: $filter) {
    edges {
      node {
        objectType
        content(country: $country, language: $language) {
          title
          originalReleaseYear
          ageCertification
          externalIds {
            imdbId
          }
        }
      }
    }
  }
}"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertificationQuery {
    pub title: String,
    pub is_series: bool,
    pub imdb_id: Option<String>,
    pub release_year: Option<u32>,
}

impl CertificationQuery {
    pub fn from_meta(meta: &Meta) -> Option<Self> {
        let title = meta.name.trim();
        if title.is_empty() {
            return None;
        }
        Some(Self {
            title: title.to_owned(),
            is_series: meta.is_episodic() || !meta.videos.is_empty(),
            imdb_id: resolve_imdb_id(meta),
            release_year: parse_release_year(meta.year.as_deref()),
        })
    }
}

fn parse_release_year(raw: Option<&str>) -> Option<u32> {
    raw?.split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| part.len() == 4)
        .filter_map(|part| part.parse::<u32>().ok())
        .find(|year| (1880..=2100).contains(year))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CertificationMatch {
    Matched(Option<String>),
    NoMatch,
}

pub(super) fn match_justwatch_certification(
    payload: &Value,
    query: &CertificationQuery,
) -> CertificationMatch {
    let Some(edges) = payload["data"]["popularTitles"]["edges"].as_array() else {
        return CertificationMatch::NoMatch;
    };
    let expected_type = if query.is_series { "SHOW" } else { "MOVIE" };
    let target_imdb = query
        .imdb_id
        .as_deref()
        .and_then(ImdbId::parse)
        .map(ImdbId::into_inner);

    struct Candidate {
        age_cert: Option<String>,
        imdb_id: Option<String>,
        title: Option<String>,
        year: Option<u32>,
    }

    let candidates: Vec<Candidate> = edges
        .iter()
        .filter_map(|edge| {
            let node = &edge["node"];
            if trimmed_text(&node["objectType"]).as_deref() != Some(expected_type) {
                return None;
            }
            let content = &node["content"];
            Some(Candidate {
                age_cert: trimmed_text(&content["ageCertification"]),
                imdb_id: trimmed_text(&content["externalIds"]["imdbId"])
                    .as_deref()
                    .and_then(ImdbId::parse)
                    .map(ImdbId::into_inner),
                title: trimmed_text(&content["title"]),
                year: content["originalReleaseYear"]
                    .as_u64()
                    .and_then(|y| u32::try_from(y).ok()),
            })
        })
        .collect();

    if let Some(target_id) = target_imdb.as_deref()
        && let Some(exact) = candidates
            .iter()
            .find(|c| c.imdb_id.as_deref() == Some(target_id))
    {
        return CertificationMatch::Matched(exact.age_cert.clone());
    }

    let target_title = normalize_person_name(&query.title);
    if target_title.is_empty() {
        return CertificationMatch::NoMatch;
    }

    for candidate in candidates {
        if target_imdb.is_some() && candidate.imdb_id.is_some() {
            continue;
        }
        let Some(node_title) = candidate.title.as_deref() else {
            continue;
        };
        if normalize_person_name(node_title) != target_title {
            continue;
        }
        if let Some(expected_year) = query.release_year
            && !candidate
                .year
                .is_some_and(|ny| ny.abs_diff(expected_year) <= 1)
        {
            continue;
        }
        return CertificationMatch::Matched(candidate.age_cert);
    }

    CertificationMatch::NoMatch
}

pub fn parse_justwatch_certification(
    payload: &Value,
    query: &CertificationQuery,
) -> Option<String> {
    match match_justwatch_certification(payload, query) {
        CertificationMatch::Matched(cert) => cert,
        CertificationMatch::NoMatch => None,
    }
}

fn certification_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn justwatch_certification_body(query: &CertificationQuery, include_year: bool) -> Value {
    let object_type = if query.is_series { "SHOW" } else { "MOVIE" };
    let mut filter = serde_json::Map::new();
    filter.insert("searchQuery".into(), Value::String(query.title.clone()));
    filter.insert("objectTypes".into(), json!([object_type]));
    if include_year && let Some(y) = query.release_year {
        filter.insert(
            "releaseYear".into(),
            json!({
                "min": y.saturating_sub(1),
                "max": y.saturating_add(1),
            }),
        );
    }
    json!({
        "operationName": "GetCertification",
        "query": JUSTWATCH_CERTIFICATION_QUERY,
        "variables": {
            "country": "US",
            "language": "en",
            "first": 10,
            "filter": filter,
        }
    })
}

fn is_graphql_error_without_edges(payload: &Value) -> bool {
    payload["data"]["popularTitles"]["edges"].is_null()
        && payload["errors"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty())
}

pub(crate) fn fetch_certification_with_url(
    client: &Client,
    endpoint: &str,
    query: &CertificationQuery,
) -> Option<Option<String>> {
    let url = Url::parse(endpoint).ok()?;
    let include_year = query.release_year.is_some();
    let first_body = justwatch_certification_body(query, include_year);
    let first_payload = post_json(client, &url, &first_body, CERTIFICATION_RESPONSE_LIMIT)?;
    if is_graphql_error_without_edges(&first_payload) {
        return None;
    }
    match match_justwatch_certification(&first_payload, query) {
        CertificationMatch::Matched(cert) => Some(cert),
        CertificationMatch::NoMatch if include_year => {
            let retry_body = justwatch_certification_body(query, false);
            let retry_payload = post_json(client, &url, &retry_body, CERTIFICATION_RESPONSE_LIMIT)?;
            if is_graphql_error_without_edges(&retry_payload) {
                return None;
            }
            Some(parse_justwatch_certification(&retry_payload, query))
        }
        CertificationMatch::NoMatch => Some(None),
    }
}

fn certification_cache_key(query: &CertificationQuery) -> String {
    if let Some(imdb_id) = query.imdb_id.as_deref().and_then(ImdbId::parse) {
        return format!("imdb:{imdb_id}");
    }
    let kind = if query.is_series { "series" } else { "movie" };
    let title = normalize_person_name(&query.title);
    let year = query
        .release_year
        .map_or_else(|| "any".to_owned(), |y| y.to_string());
    format!("title:{kind}:{title}:{year}")
}

pub fn fetch_certification(query: &CertificationQuery) -> Option<String> {
    let key = certification_cache_key(query);
    if let Ok(cache) = certification_cache().lock()
        && let Some(cached) = cache.get(&key)
    {
        return cached.clone();
    }
    let client = enrichment_client()?;
    let fetched = fetch_certification_with_url(client, DEFAULT_JUSTWATCH_GRAPHQL_URL, query)?;
    if let Ok(mut cache) = certification_cache().lock() {
        cache_insert_bounded(
            &mut cache,
            MAX_CERTIFICATION_CACHE_ENTRIES,
            key,
            fetched.clone(),
        );
    }
    fetched
}
