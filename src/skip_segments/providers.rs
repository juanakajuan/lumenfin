use super::{SkipLookupQuery, SkipSegment, SkipSegmentKind, SkipSegmentSource, merge};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Duration,
};

const DEFAULT_INTRODB_BASE: &str = "https://api.introdb.app";
const DEFAULT_THEINTRODB_BASE: &str = "https://api.theintrodb.org";
const DEFAULT_ANISKIP_BASE: &str = "https://api.aniskip.com";
const DEFAULT_ARM_BASE: &str = "https://arm.haglund.dev";
const SKIP_CACHE_LIMIT: usize = 512;
const SKIP_HTTP_TIMEOUT: Duration = Duration::from_secs(6);
const MAX_SKIP_RESPONSE_BYTES: usize = 512 * 1024;

pub fn parse_intro_db(data: &[u8]) -> Vec<SkipSegment> {
    #[derive(Deserialize)]
    struct IntroDbSpan {
        start_sec: Option<f64>,
        end_sec: Option<f64>,
        start_ms: Option<f64>,
        end_ms: Option<f64>,
    }

    impl IntroDbSpan {
        fn resolved_bounds(&self) -> Option<(f64, f64)> {
            let start = self
                .start_sec
                .or_else(|| self.start_ms.map(|v| v / 1000.0))?;
            let end = self.end_sec.or_else(|| self.end_ms.map(|v| v / 1000.0))?;
            if !start.is_finite() || !end.is_finite() || end <= start {
                return None;
            }
            Some((start.max(0.0), end))
        }
    }

    #[derive(Deserialize)]
    struct IntroDbResponse {
        intro: Option<IntroDbSpan>,
        recap: Option<IntroDbSpan>,
    }

    let Ok(decoded) = serde_json::from_slice::<IntroDbResponse>(data) else {
        return Vec::new();
    };

    let mut segments = Vec::new();
    if let Some((start_time, end_time)) = decoded.recap.and_then(|s| s.resolved_bounds()) {
        segments.push(SkipSegment {
            kind: SkipSegmentKind::Recap,
            start_time,
            end_time,
            source: SkipSegmentSource::IntroDb,
        });
    }
    if let Some((start_time, end_time)) = decoded.intro.and_then(|s| s.resolved_bounds()) {
        segments.push(SkipSegment {
            kind: SkipSegmentKind::Intro,
            start_time,
            end_time,
            source: SkipSegmentSource::IntroDb,
        });
    }
    segments
}

pub fn parse_the_intro_db(data: &[u8]) -> Vec<SkipSegment> {
    #[derive(Deserialize)]
    struct Span {
        start_ms: Option<f64>,
        end_ms: Option<f64>,
    }

    impl Span {
        fn resolved_bounds(&self) -> Option<(f64, f64)> {
            let end_ms = self.end_ms?;
            if !end_ms.is_finite() {
                return None;
            }
            let start = (self.start_ms.unwrap_or(0.0) / 1000.0).max(0.0);
            let end = end_ms / 1000.0;
            if !start.is_finite() || !end.is_finite() || end <= start {
                return None;
            }
            Some((start, end))
        }
    }

    #[derive(Deserialize)]
    struct Response {
        intro: Option<Vec<Span>>,
        recap: Option<Vec<Span>>,
    }

    let Ok(decoded) = serde_json::from_slice::<Response>(data) else {
        return Vec::new();
    };

    let mut segments = Vec::new();
    if let Some((start_time, end_time)) = decoded
        .recap
        .and_then(|list| list.into_iter().find_map(|s| s.resolved_bounds()))
    {
        segments.push(SkipSegment {
            kind: SkipSegmentKind::Recap,
            start_time,
            end_time,
            source: SkipSegmentSource::TheIntroDb,
        });
    }
    if let Some((start_time, end_time)) = decoded
        .intro
        .and_then(|list| list.into_iter().find_map(|s| s.resolved_bounds()))
    {
        segments.push(SkipSegment {
            kind: SkipSegmentKind::Intro,
            start_time,
            end_time,
            source: SkipSegmentSource::TheIntroDb,
        });
    }
    segments
}

pub fn parse_ani_skip(data: &[u8]) -> Vec<SkipSegment> {
    #[derive(Deserialize)]
    struct Interval {
        #[serde(rename = "startTime")]
        start_time: f64,
        #[serde(rename = "endTime")]
        end_time: f64,
    }

    #[derive(Deserialize)]
    struct Item {
        interval: Interval,
        #[serde(rename = "skipType")]
        skip_type: String,
    }

    #[derive(Deserialize)]
    struct Response {
        found: Option<bool>,
        results: Option<Vec<Item>>,
    }

    let Ok(decoded) = serde_json::from_slice::<Response>(data) else {
        return Vec::new();
    };
    if decoded.found == Some(false) {
        return Vec::new();
    }
    let Some(results) = decoded.results else {
        return Vec::new();
    };

    let mut segments: Vec<SkipSegment> = Vec::new();
    for item in results {
        let start_time = item.interval.start_time.max(0.0);
        let end_time = item.interval.end_time;
        if !start_time.is_finite() || !end_time.is_finite() || end_time <= start_time {
            continue;
        }
        let kind = match item.skip_type.to_ascii_lowercase().as_str() {
            "recap" => SkipSegmentKind::Recap,
            "op" | "mixed-op" => SkipSegmentKind::Intro,
            _ => continue,
        };
        if !segments.iter().any(|existing| existing.kind == kind) {
            segments.push(SkipSegment {
                kind,
                start_time,
                end_time,
                source: SkipSegmentSource::AniSkip,
            });
        }
    }
    segments
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkipApiBases {
    pub intro_db: String,
    pub the_intro_db: String,
    pub ani_skip: String,
    pub arm: String,
}

fn env_url_override(var: &str) -> Option<String> {
    let raw = std::env::var(var).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    Some(trimmed.trim_end_matches('/').to_owned())
}

impl Default for SkipApiBases {
    fn default() -> Self {
        Self {
            intro_db: env_url_override("LUMENFIN_INTRODB_URL")
                .unwrap_or_else(|| DEFAULT_INTRODB_BASE.to_owned()),
            the_intro_db: env_url_override("LUMENFIN_THEINTRODB_URL")
                .unwrap_or_else(|| DEFAULT_THEINTRODB_BASE.to_owned()),
            ani_skip: env_url_override("LUMENFIN_ANISKIP_URL")
                .unwrap_or_else(|| DEFAULT_ANISKIP_BASE.to_owned()),
            arm: env_url_override("LUMENFIN_ARM_URL")
                .unwrap_or_else(|| DEFAULT_ARM_BASE.to_owned()),
        }
    }
}

fn shared_http_client() -> Option<&'static reqwest::blocking::Client> {
    static CLIENT: OnceLock<Option<reqwest::blocking::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_static("application/json"),
            );
            crate::http::external_with_headers(SKIP_HTTP_TIMEOUT, headers).ok()
        })
        .as_ref()
}

fn shared_cache() -> &'static Mutex<HashMap<String, Vec<SkipSegment>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<SkipSegment>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_lookup_key(bases: &SkipApiBases, query: &SkipLookupQuery) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        bases.intro_db,
        bases.the_intro_db,
        bases.ani_skip,
        bases.arm,
        query.cache_key()
    )
}

pub fn fetch_segments_incremental(
    query: &SkipLookupQuery,
    episode_length: f64,
    on_update: impl FnMut(Vec<SkipSegment>),
) -> Vec<SkipSegment> {
    let Some(client) = shared_http_client() else {
        return Vec::new();
    };
    let bases = SkipApiBases::default();
    fetch_segments_incremental_with_bases(client, &bases, query, episode_length, on_update)
}

#[cfg(test)]
pub fn fetch_segments_with_bases(
    client: &reqwest::blocking::Client,
    bases: &SkipApiBases,
    query: &SkipLookupQuery,
    episode_length: f64,
) -> Vec<SkipSegment> {
    fetch_segments_incremental_with_bases(client, bases, query, episode_length, |_| {})
}

pub fn fetch_segments_incremental_with_bases(
    client: &reqwest::blocking::Client,
    bases: &SkipApiBases,
    query: &SkipLookupQuery,
    episode_length: f64,
    mut on_update: impl FnMut(Vec<SkipSegment>),
) -> Vec<SkipSegment> {
    if !query.has_remote_lookup_key() {
        return Vec::new();
    }

    let key = cache_lookup_key(bases, query);
    if let Some(cached) = shared_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        if !cached.is_empty() {
            on_update(cached.clone());
        }
        return cached;
    }

    let Some(episode) = query.episode.filter(|&e| e > 0) else {
        return Vec::new();
    };

    let mut acc = FetchAccumulator::default();
    let mut last_emitted: Vec<SkipSegment> = Vec::new();
    let mut emit_if_changed = |collected: &[SkipSegment]| {
        let snapshot = merge(&[], collected, episode_length);
        if !snapshot.is_empty() && snapshot != last_emitted {
            last_emitted = snapshot.clone();
            on_update(snapshot);
        }
    };
    let mut queried_intro_db = false;

    if let (Some(imdb_id), Some(season)) =
        (query.imdb_id.as_deref(), query.season.filter(|&s| s > 0))
    {
        queried_intro_db = true;
        std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            let tx_idb = tx.clone();
            scope.spawn(move || {
                let res = fetch_intro_db(client, &bases.intro_db, imdb_id, season, episode);
                let _ = tx_idb.send(res);
            });
            let tx_tidb = tx;
            scope.spawn(move || {
                let res = fetch_the_intro_db(
                    client,
                    &bases.the_intro_db,
                    Some(imdb_id),
                    query.tmdb_id,
                    season,
                    episode,
                );
                let _ = tx_tidb.send(res);
            });
            for fetch in rx {
                acc.record(fetch);
                emit_if_changed(&acc.collected);
            }
        });
    } else if let (Some(tmdb_id), Some(season)) = (query.tmdb_id, query.season.filter(|&s| s > 0)) {
        acc.record(fetch_the_intro_db(
            client,
            &bases.the_intro_db,
            None,
            Some(tmdb_id),
            season,
            episode,
        ));
        emit_if_changed(&acc.collected);
    }

    if !acc.has_intro() {
        if let Some(mal_id) = query.mal_id.filter(|&id| id > 0) {
            acc.record(fetch_ani_skip(
                client,
                &bases.ani_skip,
                mal_id,
                episode,
                episode_length,
            ));
            emit_if_changed(&acc.collected);
        } else if let Some((source, source_id)) = anime_source_pair(query) {
            let arm_lookup = resolve_arm_single(client, &bases.arm, source, source_id);
            acc.record_status(arm_lookup.confirmed);
            if let Some(mapping) = arm_lookup.value {
                let mal_id = mapping.myanimelist.filter(|&id| id > 0);
                let resolved_season = mapping
                    .thetvdb_season
                    .or(mapping.themoviedb_season)
                    .unwrap_or(1);
                let imdb_for_fallback = if queried_intro_db {
                    None
                } else {
                    mapping
                        .imdb
                        .as_deref()
                        .filter(|id| SkipLookupQuery::is_valid_imdb_id(id) && resolved_season > 0)
                };
                std::thread::scope(|scope| {
                    let (tx, rx) = std::sync::mpsc::channel();
                    if let Some(id) = mal_id {
                        let tx_ani = tx.clone();
                        scope.spawn(move || {
                            let res = fetch_ani_skip(
                                client,
                                &bases.ani_skip,
                                id,
                                episode,
                                episode_length,
                            );
                            let _ = tx_ani.send(res);
                        });
                    }
                    if let Some(id) = imdb_for_fallback {
                        let tx_idb = tx.clone();
                        scope.spawn(move || {
                            let res = fetch_intro_db(
                                client,
                                &bases.intro_db,
                                id,
                                resolved_season,
                                episode,
                            );
                            let _ = tx_idb.send(res);
                        });
                    }
                    drop(tx);
                    for fetch in rx {
                        acc.record(fetch);
                        emit_if_changed(&acc.collected);
                    }
                });
            }
        } else if let (Some(imdb_id), Some(season)) =
            (query.imdb_id.as_deref(), query.season.filter(|&s| s > 0))
        {
            let arm_lookup = resolve_mal_id_from_imdb(client, &bases.arm, imdb_id, season);
            acc.record_status(arm_lookup.confirmed);
            if let Some(mal_id) = arm_lookup.value {
                acc.record(fetch_ani_skip(
                    client,
                    &bases.ani_skip,
                    mal_id,
                    episode,
                    episode_length,
                ));
                emit_if_changed(&acc.collected);
            }
        }
    }

    let merged = merge(&[], &acc.collected, episode_length);
    if acc.should_cache(&merged) {
        let mut cache = shared_cache().lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= SKIP_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, merged.clone());
    }
    merged
}

#[derive(Default)]
struct FetchAccumulator {
    collected: Vec<SkipSegment>,
    any_confirmed: bool,
    any_transient: bool,
}

impl FetchAccumulator {
    fn record(&mut self, fetch: ProviderFetch) {
        self.record_status(fetch.confirmed);
        self.collected.extend(fetch.segments);
    }

    fn record_status(&mut self, confirmed: bool) {
        if confirmed {
            self.any_confirmed = true;
        } else {
            self.any_transient = true;
        }
    }

    fn has_intro(&self) -> bool {
        self.collected
            .iter()
            .any(|s| s.kind == SkipSegmentKind::Intro)
    }

    fn should_cache(&self, merged: &[SkipSegment]) -> bool {
        !merged.is_empty() || (self.any_confirmed && !self.any_transient)
    }
}

fn anime_source_pair(query: &SkipLookupQuery) -> Option<(&'static str, u64)> {
    if let Some(kitsu_id) = query.kitsu_id {
        return Some(("kitsu", kitsu_id));
    }
    if let Some(anilist_id) = query.anilist_id {
        return Some(("anilist", anilist_id));
    }
    None
}

enum FetchJsonOutcome {
    Payload(Vec<u8>),
    ConfirmedEmpty,
    TransientFailure,
}

struct ProviderFetch {
    segments: Vec<SkipSegment>,
    confirmed: bool,
}

impl ProviderFetch {
    fn confirmed(segments: Vec<SkipSegment>) -> Self {
        Self {
            segments,
            confirmed: true,
        }
    }

    fn transient_failure() -> Self {
        Self {
            segments: Vec::new(),
            confirmed: false,
        }
    }
}

struct ArmLookup<T> {
    value: Option<T>,
    confirmed: bool,
}

fn fetch_json_outcome(
    client: &reqwest::blocking::Client,
    url: &str,
    query: &[(&str, String)],
) -> FetchJsonOutcome {
    let Ok(response) = client.get(url).query(query).send() else {
        return FetchJsonOutcome::TransientFailure;
    };
    let status = response.status();
    if status.is_server_error() || status.as_u16() == 408 || status.as_u16() == 429 {
        return FetchJsonOutcome::TransientFailure;
    }
    if !status.is_success() {
        return FetchJsonOutcome::ConfirmedEmpty;
    }
    let Ok(bytes) = crate::http::read_bounded_bytes(response, MAX_SKIP_RESPONSE_BYTES as u64)
    else {
        return FetchJsonOutcome::TransientFailure;
    };
    if bytes.is_empty() {
        return FetchJsonOutcome::ConfirmedEmpty;
    }
    FetchJsonOutcome::Payload(bytes)
}

fn fetch_provider_segments(
    client: &reqwest::blocking::Client,
    url: &str,
    params: &[(&str, String)],
    parse: fn(&[u8]) -> Vec<SkipSegment>,
) -> ProviderFetch {
    match fetch_json_outcome(client, url, params) {
        FetchJsonOutcome::Payload(data) => {
            if serde_json::from_slice::<serde_json::Value>(&data).is_ok() {
                ProviderFetch::confirmed(parse(&data))
            } else {
                ProviderFetch::transient_failure()
            }
        }
        FetchJsonOutcome::ConfirmedEmpty => ProviderFetch::confirmed(Vec::new()),
        FetchJsonOutcome::TransientFailure => ProviderFetch::transient_failure(),
    }
}

fn fetch_intro_db(
    client: &reqwest::blocking::Client,
    base: &str,
    imdb_id: &str,
    season: u32,
    episode: u32,
) -> ProviderFetch {
    let url = format!("{}/segments", base.trim_end_matches('/'));
    let params = [
        ("imdb_id", imdb_id.to_owned()),
        ("season", season.to_string()),
        ("episode", episode.to_string()),
    ];
    fetch_provider_segments(client, &url, &params, parse_intro_db)
}

fn fetch_the_intro_db(
    client: &reqwest::blocking::Client,
    base: &str,
    imdb_id: Option<&str>,
    tmdb_id: Option<u64>,
    season: u32,
    episode: u32,
) -> ProviderFetch {
    let url = format!("{}/v2/media", base.trim_end_matches('/'));
    let mut params = Vec::with_capacity(3);
    if let Some(imdb) = imdb_id {
        params.push(("imdb_id", imdb.to_owned()));
    } else if let Some(tmdb) = tmdb_id {
        params.push(("tmdb_id", tmdb.to_string()));
    } else {
        return ProviderFetch::confirmed(Vec::new());
    }
    params.push(("season", season.to_string()));
    params.push(("episode", episode.to_string()));
    fetch_provider_segments(client, &url, &params, parse_the_intro_db)
}

fn fetch_ani_skip(
    client: &reqwest::blocking::Client,
    base: &str,
    mal_id: u64,
    episode: u32,
    episode_length: f64,
) -> ProviderFetch {
    let len = if episode_length.is_finite() && episode_length > 1.0 {
        episode_length.round() as u64
    } else {
        0
    };
    let url = format!(
        "{}/v2/skip-times/{mal_id}/{episode}",
        base.trim_end_matches('/')
    );
    let params = [
        ("types", "op".to_owned()),
        ("types", "mixed-op".to_owned()),
        ("types", "recap".to_owned()),
        ("episodeLength", len.to_string()),
    ];
    fetch_provider_segments(client, &url, &params, parse_ani_skip)
}

#[derive(Deserialize)]
struct ArmEntry {
    imdb: Option<String>,
    myanimelist: Option<u64>,
    media: Option<String>,
    #[serde(rename = "thetvdb-season")]
    thetvdb_season: Option<u32>,
    #[serde(rename = "themoviedb-season")]
    themoviedb_season: Option<u32>,
}

fn resolve_arm_single(
    client: &reqwest::blocking::Client,
    base: &str,
    source: &str,
    id: u64,
) -> ArmLookup<ArmEntry> {
    let url = format!("{}/api/v2/ids", base.trim_end_matches('/'));
    let params = [("source", source.to_owned()), ("id", id.to_string())];
    match fetch_json_outcome(client, &url, &params) {
        FetchJsonOutcome::Payload(data) => match serde_json::from_slice::<ArmEntry>(&data) {
            Ok(entry) => ArmLookup {
                value: Some(entry),
                confirmed: true,
            },
            Err(_) => ArmLookup {
                value: None,
                confirmed: false,
            },
        },
        FetchJsonOutcome::ConfirmedEmpty => ArmLookup {
            value: None,
            confirmed: true,
        },
        FetchJsonOutcome::TransientFailure => ArmLookup {
            value: None,
            confirmed: false,
        },
    }
}

fn resolve_mal_id_from_imdb(
    client: &reqwest::blocking::Client,
    base: &str,
    imdb_id: &str,
    season: u32,
) -> ArmLookup<u64> {
    let url = format!("{}/api/v2/imdb", base.trim_end_matches('/'));
    let params = [("id", imdb_id.to_owned())];
    let data = match fetch_json_outcome(client, &url, &params) {
        FetchJsonOutcome::Payload(data) => data,
        FetchJsonOutcome::ConfirmedEmpty => {
            return ArmLookup {
                value: None,
                confirmed: true,
            };
        }
        FetchJsonOutcome::TransientFailure => {
            return ArmLookup {
                value: None,
                confirmed: false,
            };
        }
    };
    let Ok(entries) = serde_json::from_slice::<Vec<ArmEntry>>(&data) else {
        return ArmLookup {
            value: None,
            confirmed: false,
        };
    };
    let tv_entries: Vec<&ArmEntry> = entries
        .iter()
        .filter(|e| {
            e.media
                .as_deref()
                .is_some_and(|m| m.eq_ignore_ascii_case("TV"))
                && e.myanimelist.is_some_and(|id| id > 0)
        })
        .collect();
    if let Some(exact) = tv_entries
        .iter()
        .find(|e| e.thetvdb_season == Some(season) || e.themoviedb_season == Some(season))
    {
        return ArmLookup {
            value: exact.myanimelist,
            confirmed: true,
        };
    }
    if season == 1 {
        return ArmLookup {
            value: tv_entries.first().and_then(|e| e.myanimelist),
            confirmed: true,
        };
    }
    ArmLookup {
        value: None,
        confirmed: true,
    }
}
