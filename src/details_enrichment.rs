use crate::addon::{CastMember, Meta, redirect_allowed};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    io::Read,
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
    pub country: Option<String>,
    pub language: Option<String>,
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

fn tvmaze_client() -> Option<&'static Client> {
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

pub fn fetch_tvmaze_enrichment(imdb_id: &str) -> Option<DetailsEnrichment> {
    let normalized = normalize_imdb_candidate(imdb_id)?;
    let client = tvmaze_client()?;
    let lookup_url = Url::parse(&format!(
        "https://api.tvmaze.com/lookup/shows?imdb={normalized}"
    ))
    .ok()?;
    let lookup_json = fetch_json(client, &lookup_url, 2 * 1024 * 1024)?;
    let show_id = lookup_json["id"].as_u64()?;
    let show_url = Url::parse(&format!(
        "https://api.tvmaze.com/shows/{show_id}?embed[]=seasons&embed[]=cast&embed[]=episodes"
    ))
    .ok()?;
    let show_json = fetch_json(client, &show_url, 8 * 1024 * 1024)?;
    Some(parse_tvmaze_show(&show_json))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
