use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

pub const MIN_SEGMENT_DURATION: f64 = 2.0;
pub const MAX_SEGMENT_DURATION: f64 = 420.0;
pub const DEFAULT_EDGE_MARGIN: f64 = 0.35;
pub const RECENTLY_SKIPPED_COOLDOWN: Duration = Duration::from_millis(1200);

const DEFAULT_INTRODB_BASE: &str = "https://api.introdb.app";
const DEFAULT_THEINTRODB_BASE: &str = "https://api.theintrodb.org";
const DEFAULT_ANISKIP_BASE: &str = "https://api.aniskip.com";
const DEFAULT_ARM_BASE: &str = "https://arm.haglund.dev";
const SKIP_CACHE_LIMIT: usize = 512;
const SKIP_HTTP_TIMEOUT: Duration = Duration::from_secs(6);
const MAX_SKIP_RESPONSE_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SkipSegmentKind {
    Recap,
    Intro,
}

impl SkipSegmentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recap => "recap",
            Self::Intro => "intro",
        }
    }

    pub fn button_title(self) -> &'static str {
        match self {
            Self::Recap => "Skip Recap",
            Self::Intro => "Skip Intro",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Recap => "Recap",
            Self::Intro => "Intro",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkipSegmentSource {
    Chapter = 0,
    IntroDb = 1,
    TheIntroDb = 2,
    AniSkip = 3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkipSegment {
    pub kind: SkipSegmentKind,
    pub start_time: f64,
    pub end_time: f64,
    pub source: SkipSegmentSource,
}

impl SkipSegment {
    pub fn id(&self) -> String {
        let start_tenths = (self.start_time * 10.0).round() as i64;
        let end_tenths = (self.end_time * 10.0).round() as i64;
        format!("{}-{start_tenths}-{end_tenths}", self.kind.as_str())
    }

    pub fn duration(&self) -> f64 {
        (self.end_time - self.start_time).max(0.0)
    }

    pub fn contains(&self, time: f64, edge_margin: f64) -> bool {
        if !time.is_finite()
            || !self.start_time.is_finite()
            || !self.end_time.is_finite()
            || self.end_time <= self.start_time
        {
            return false;
        }
        let upper_bound = (self.end_time - edge_margin).max(self.start_time);
        time >= self.start_time && time < upper_bound
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaChapter {
    pub start: f64,
    pub end: f64,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SkipLookupQuery {
    pub imdb_id: Option<String>,
    pub tmdb_id: Option<u64>,
    pub kitsu_id: Option<u64>,
    pub mal_id: Option<u64>,
    pub anilist_id: Option<u64>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub is_movie: bool,
}

impl SkipLookupQuery {
    pub fn parse(
        meta_id: &str,
        meta_kind: &str,
        video_id: Option<&str>,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> Self {
        let mut resolved_imdb: Option<String> = None;
        let mut resolved_tmdb: Option<u64> = None;
        let mut resolved_kitsu: Option<u64> = None;
        let mut resolved_mal: Option<u64> = None;
        let mut resolved_anilist: Option<u64> = None;
        let mut resolved_season = season.filter(|&s| s > 0);
        let mut resolved_episode = episode.filter(|&e| e > 0);

        let candidates = [video_id, Some(meta_id)]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        for candidate in candidates {
            let parts: Vec<&str> = candidate.split(':').filter(|s| !s.is_empty()).collect();
            let Some(&first) = parts.first() else {
                continue;
            };
            let lower_first = first.to_ascii_lowercase();

            if Self::is_valid_imdb_id(&lower_first) {
                if resolved_imdb.is_none() {
                    resolved_imdb = Some(lower_first);
                }
                if parts.len() >= 3 {
                    if resolved_season.is_none()
                        && let Ok(s) = parts[1].parse::<u32>()
                        && s > 0
                    {
                        resolved_season = Some(s);
                    }
                    if resolved_episode.is_none()
                        && let Ok(e) = parts[2].parse::<u32>()
                        && e > 0
                    {
                        resolved_episode = Some(e);
                    }
                } else if parts.len() == 2
                    && resolved_episode.is_none()
                    && let Ok(e) = parts[1].parse::<u32>()
                    && e > 0
                {
                    resolved_episode = Some(e);
                }
            } else if lower_first == "tmdb"
                && parts.len() >= 2
                && let Ok(id) = parts[1].parse::<u64>()
                && id > 0
            {
                if resolved_tmdb.is_none() {
                    resolved_tmdb = Some(id);
                }
                if parts.len() >= 4 {
                    if resolved_season.is_none()
                        && let Ok(s) = parts[2].parse::<u32>()
                        && s > 0
                    {
                        resolved_season = Some(s);
                    }
                    if resolved_episode.is_none()
                        && let Ok(e) = parts[3].parse::<u32>()
                        && e > 0
                    {
                        resolved_episode = Some(e);
                    }
                } else if parts.len() == 3
                    && resolved_episode.is_none()
                    && let Ok(e) = parts[2].parse::<u32>()
                    && e > 0
                {
                    resolved_episode = Some(e);
                }
            } else if lower_first == "kitsu"
                && parts.len() >= 2
                && let Ok(id) = parts[1].parse::<u64>()
                && id > 0
            {
                if resolved_kitsu.is_none() {
                    resolved_kitsu = Some(id);
                }
                if parts.len() >= 3
                    && resolved_episode.is_none()
                    && let Ok(e) = parts[2].parse::<u32>()
                    && e > 0
                {
                    resolved_episode = Some(e);
                }
            } else if matches!(lower_first.as_str(), "mal" | "myanimelist")
                && parts.len() >= 2
                && let Ok(id) = parts[1].parse::<u64>()
                && id > 0
            {
                if resolved_mal.is_none() {
                    resolved_mal = Some(id);
                }
                if parts.len() >= 3
                    && resolved_episode.is_none()
                    && let Ok(e) = parts[2].parse::<u32>()
                    && e > 0
                {
                    resolved_episode = Some(e);
                }
            } else if lower_first == "anilist"
                && parts.len() >= 2
                && let Ok(id) = parts[1].parse::<u64>()
                && id > 0
            {
                if resolved_anilist.is_none() {
                    resolved_anilist = Some(id);
                }
                if parts.len() >= 3
                    && resolved_episode.is_none()
                    && let Ok(e) = parts[2].parse::<u32>()
                    && e > 0
                {
                    resolved_episode = Some(e);
                }
            }
        }

        let is_movie = meta_kind.eq_ignore_ascii_case("movie")
            && resolved_season.is_none()
            && resolved_episode.is_none();

        Self {
            imdb_id: resolved_imdb,
            tmdb_id: resolved_tmdb,
            kitsu_id: resolved_kitsu,
            mal_id: resolved_mal,
            anilist_id: resolved_anilist,
            season: resolved_season,
            episode: resolved_episode,
            is_movie,
        }
    }

    pub fn has_remote_lookup_key(&self) -> bool {
        if self.is_movie {
            return false;
        }
        let Some(episode) = self.episode else {
            return false;
        };
        if episode == 0 {
            return false;
        }
        if self.imdb_id.is_some() && self.season.is_some_and(|s| s > 0) {
            return true;
        }
        if self.tmdb_id.is_some() && self.season.is_some_and(|s| s > 0) {
            return true;
        }
        self.mal_id.is_some() || self.kitsu_id.is_some() || self.anilist_id.is_some()
    }

    pub fn cache_key(&self) -> String {
        let mut parts = Vec::with_capacity(8);
        if let Some(imdb) = &self.imdb_id {
            parts.push(format!("imdb:{imdb}"));
        }
        if let Some(tmdb) = self.tmdb_id {
            parts.push(format!("tmdb:{tmdb}"));
        }
        if let Some(kitsu) = self.kitsu_id {
            parts.push(format!("kitsu:{kitsu}"));
        }
        if let Some(mal) = self.mal_id {
            parts.push(format!("mal:{mal}"));
        }
        if let Some(anilist) = self.anilist_id {
            parts.push(format!("anilist:{anilist}"));
        }
        if let Some(season) = self.season {
            parts.push(format!("s{season}"));
        }
        if let Some(episode) = self.episode {
            parts.push(format!("e{episode}"));
        }
        parts.push(if self.is_movie {
            "movie".to_owned()
        } else {
            "tv".to_owned()
        });
        parts.join("|")
    }

    pub fn is_valid_imdb_id(raw: &str) -> bool {
        let Some(digits) = raw.strip_prefix("tt") else {
            return false;
        };
        (5..=10).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
    }
}

pub fn segments_from_chapters(chapters: &[MediaChapter], duration: f64) -> Vec<SkipSegment> {
    if chapters.is_empty() {
        return Vec::new();
    }

    let mut sorted: Vec<&MediaChapter> = chapters
        .iter()
        .filter(|c| c.start.is_finite() && c.start >= 0.0)
        .collect();
    sorted.sort_by(|a, b| a.start.total_cmp(&b.start));

    let mut results: Vec<SkipSegment> = Vec::new();
    for (index, chapter) in sorted.iter().enumerate() {
        let inferred_end = if chapter.end.is_finite() && chapter.end > chapter.start {
            chapter.end
        } else if let Some(next) = sorted.get(index + 1) {
            next.start
        } else if duration.is_finite() && duration > chapter.start {
            duration
        } else {
            continue;
        };

        let Some(kind) = classify_chapter_title(&chapter.title, chapter.start) else {
            continue;
        };

        let candidate = SkipSegment {
            kind,
            start_time: chapter.start,
            end_time: inferred_end,
            source: SkipSegmentSource::Chapter,
        };
        let Some(validated) = sanitize(&candidate, duration, true) else {
            continue;
        };

        if !results
            .iter()
            .any(|existing| existing.kind == validated.kind)
        {
            results.push(validated);
        }
    }

    results.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    results
}

pub fn classify_chapter_title(raw_title: &str, start_time: f64) -> Option<SkipSegmentKind> {
    let normalized = normalize_chapter_title(raw_title);
    if normalized.is_empty() {
        return None;
    }

    const BLOCKED_SUBSTRINGS: &[&str] = &[
        "outro",
        "ending",
        "end credits",
        "closing",
        "post credits",
        "after credits",
        "next episode",
        "preview",
        "teaser",
        "trailer",
        "epilogue",
        "opening scene",
        "opening act",
        "intro scene",
        "no recap",
        "no intro",
    ];
    if BLOCKED_SUBSTRINGS
        .iter()
        .any(|blocked| normalized.contains(blocked))
    {
        return None;
    }

    const RECAP_EXACT: &[&str] = &[
        "recap",
        "episode recap",
        "season recap",
        "series recap",
        "previously",
        "previously on",
        "last time",
        "the story so far",
        "story so far",
    ];
    if RECAP_EXACT.contains(&normalized.as_str())
        || normalized.starts_with("previously on ")
        || normalized.starts_with("last time on ")
        || normalized.starts_with("recap ")
        || normalized.ends_with(" recap")
    {
        return Some(SkipSegmentKind::Recap);
    }
    if normalized == "summary" && start_time < 180.0 {
        return Some(SkipSegmentKind::Recap);
    }

    const INTRO_EXACT: &[&str] = &[
        "intro",
        "introduction",
        "opening",
        "opening theme",
        "opening credits",
        "opening sequence",
        "opening title",
        "opening titles",
        "op",
        "op1",
        "op2",
        "op 1",
        "op 2",
        "op theme",
        "title sequence",
        "main title",
        "main titles",
        "theme song",
        "theme",
        "title card",
    ];
    if INTRO_EXACT.contains(&normalized.as_str())
        || normalized.starts_with("intro ")
        || normalized.starts_with("opening theme")
        || normalized.starts_with("opening credits")
        || normalized.starts_with("opening sequence")
        || normalized.starts_with("opening title")
        || normalized.starts_with("op ")
        || normalized.ends_with(" intro")
        || normalized.ends_with(" opening")
    {
        return Some(SkipSegmentKind::Intro);
    }

    None
}

fn normalize_chapter_title(raw: &str) -> String {
    let replaced = raw.trim().to_lowercase().replace(['_', '-', ':', '/'], " ");

    let trimmed = replaced
        .trim_matches(['[', ']', '(', ')', '{', '}', '•', '·', '.'])
        .trim();

    let mut tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() >= 2 {
        let first = tokens[0].trim_matches('.');
        if matches!(first, "chapter" | "ch" | "part") {
            tokens.remove(0);
            if tokens.len() >= 2 {
                let next = tokens[0].trim_matches('.');
                if !next.is_empty() && next.chars().all(char::is_numeric) {
                    tokens.remove(0);
                }
            }
        } else if !first.is_empty() && first.chars().all(char::is_numeric) {
            tokens.remove(0);
        }
    }

    tokens.join(" ")
}

pub fn sanitize(
    segment: &SkipSegment,
    duration: f64,
    enforce_position_heuristics: bool,
) -> Option<SkipSegment> {
    if !segment.start_time.is_finite() || !segment.end_time.is_finite() {
        return None;
    }
    let start = segment.start_time.max(0.0);
    let mut end = segment.end_time;
    if duration.is_finite() && duration > 0.0 {
        end = end.min(duration);
    }

    let clamped = SkipSegment {
        kind: segment.kind,
        start_time: start,
        end_time: end,
        source: segment.source,
    };
    let length = clamped.duration();
    if !(MIN_SEGMENT_DURATION..=MAX_SEGMENT_DURATION).contains(&length) {
        return None;
    }

    if enforce_position_heuristics && duration.is_finite() && duration > 60.0 {
        if length > duration * 0.45 {
            return None;
        }
        if start > (duration * 0.65).max(900.0) {
            return None;
        }
    }

    Some(clamped)
}

pub fn merge(
    chapter_segments: &[SkipSegment],
    remote_segments: &[SkipSegment],
    duration: f64,
) -> Vec<SkipSegment> {
    let mut best_by_kind: HashMap<SkipSegmentKind, SkipSegment> = HashMap::new();

    for candidate in chapter_segments.iter().chain(remote_segments.iter()) {
        let Some(clean) = sanitize(
            candidate,
            duration,
            candidate.source == SkipSegmentSource::Chapter,
        ) else {
            continue;
        };

        match best_by_kind.get(&clean.kind) {
            Some(existing) if clean.source >= existing.source => {}
            _ => {
                best_by_kind.insert(clean.kind, clean);
            }
        }
    }

    let mut merged: Vec<SkipSegment> = best_by_kind.into_values().collect();
    merged.sort_by(|lhs, rhs| {
        lhs.start_time
            .total_cmp(&rhs.start_time)
            .then_with(|| lhs.kind.cmp(&rhs.kind))
    });
    merged
}

pub fn active_segment(
    segments: &[SkipSegment],
    time: f64,
    edge_margin: f64,
) -> Option<&SkipSegment> {
    segments.iter().find(|s| s.contains(time, edge_margin))
}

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
            reqwest::blocking::Client::builder()
                .timeout(SKIP_HTTP_TIMEOUT)
                .user_agent("Lumenfin-Desktop/1.0")
                .default_headers(headers)
                .build()
                .ok()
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

pub fn fetch_segments(query: &SkipLookupQuery, episode_length: f64) -> Vec<SkipSegment> {
    let Some(client) = shared_http_client() else {
        return Vec::new();
    };
    let bases = SkipApiBases::default();
    fetch_segments_with_bases(client, &bases, query, episode_length)
}

pub fn fetch_segments_with_bases(
    client: &reqwest::blocking::Client,
    bases: &SkipApiBases,
    query: &SkipLookupQuery,
    episode_length: f64,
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
        return cached;
    }

    let Some(episode) = query.episode.filter(|&e| e > 0) else {
        return Vec::new();
    };

    let mut acc = FetchAccumulator::default();
    let mut queried_intro_db = false;

    if let (Some(imdb_id), Some(season)) =
        (query.imdb_id.as_deref(), query.season.filter(|&s| s > 0))
    {
        queried_intro_db = true;
        let (idb_fetch, tidb_fetch) = std::thread::scope(|scope| {
            let idb =
                scope.spawn(|| fetch_intro_db(client, &bases.intro_db, imdb_id, season, episode));
            let tidb = scope.spawn(|| {
                fetch_the_intro_db(
                    client,
                    &bases.the_intro_db,
                    Some(imdb_id),
                    query.tmdb_id,
                    season,
                    episode,
                )
            });
            (
                idb.join()
                    .unwrap_or_else(|_| ProviderFetch::transient_failure()),
                tidb.join()
                    .unwrap_or_else(|_| ProviderFetch::transient_failure()),
            )
        });
        acc.record(idb_fetch);
        acc.record(tidb_fetch);
    } else if let (Some(tmdb_id), Some(season)) =
        (query.tmdb_id, query.season.filter(|&s| s > 0))
    {
        acc.record(fetch_the_intro_db(
            client,
            &bases.the_intro_db,
            None,
            Some(tmdb_id),
            season,
            episode,
        ));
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
                let (ani_fetch, idb_fetch) = std::thread::scope(|scope| {
                    let ani = scope.spawn(move || {
                        mal_id.map(|id| {
                            fetch_ani_skip(client, &bases.ani_skip, id, episode, episode_length)
                        })
                    });
                    let idb = scope.spawn(move || {
                        imdb_for_fallback.map(|id| {
                            fetch_intro_db(client, &bases.intro_db, id, resolved_season, episode)
                        })
                    });
                    (
                        ani.join()
                            .unwrap_or_else(|_| Some(ProviderFetch::transient_failure())),
                        idb.join()
                            .unwrap_or_else(|_| Some(ProviderFetch::transient_failure())),
                    )
                });
                if let Some(idb) = idb_fetch {
                    acc.record(idb);
                }
                if let Some(ani) = ani_fetch {
                    acc.record(ani);
                }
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
    use std::io::Read;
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
    let mut bytes = Vec::new();
    if response
        .take((MAX_SKIP_RESPONSE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return FetchJsonOutcome::TransientFailure;
    }
    if bytes.is_empty() {
        return FetchJsonOutcome::ConfirmedEmpty;
    }
    if bytes.len() > MAX_SKIP_RESPONSE_BYTES {
        return FetchJsonOutcome::TransientFailure;
    }
    FetchJsonOutcome::Payload(bytes)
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
    match fetch_json_outcome(client, &url, &params) {
        FetchJsonOutcome::Payload(data) => {
            if serde_json::from_slice::<serde_json::Value>(&data).is_ok() {
                ProviderFetch::confirmed(parse_intro_db(&data))
            } else {
                ProviderFetch::transient_failure()
            }
        }
        FetchJsonOutcome::ConfirmedEmpty => ProviderFetch::confirmed(Vec::new()),
        FetchJsonOutcome::TransientFailure => ProviderFetch::transient_failure(),
    }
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

    match fetch_json_outcome(client, &url, &params) {
        FetchJsonOutcome::Payload(data) => {
            if serde_json::from_slice::<serde_json::Value>(&data).is_ok() {
                ProviderFetch::confirmed(parse_the_intro_db(&data))
            } else {
                ProviderFetch::transient_failure()
            }
        }
        FetchJsonOutcome::ConfirmedEmpty => ProviderFetch::confirmed(Vec::new()),
        FetchJsonOutcome::TransientFailure => ProviderFetch::transient_failure(),
    }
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
    match fetch_json_outcome(client, &url, &params) {
        FetchJsonOutcome::Payload(data) => {
            if serde_json::from_slice::<serde_json::Value>(&data).is_ok() {
                ProviderFetch::confirmed(parse_ani_skip(&data))
            } else {
                ProviderFetch::transient_failure()
            }
        }
        FetchJsonOutcome::ConfirmedEmpty => ProviderFetch::confirmed(Vec::new()),
        FetchJsonOutcome::TransientFailure => ProviderFetch::transient_failure(),
    }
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

#[derive(Clone, Debug, Default)]
pub struct SkipSessionState {
    remote_segments: Vec<SkipSegment>,
    recently_skipped: Option<(String, Instant)>,
}

impl SkipSessionState {
    pub fn reset(&mut self) {
        self.remote_segments.clear();
        self.recently_skipped = None;
    }

    pub fn set_remote_segments(&mut self, segments: Vec<SkipSegment>) {
        self.remote_segments = segments;
    }

    pub fn mark_skipped(&mut self, segment_id: String, now: Instant) {
        self.recently_skipped = Some((segment_id, now));
    }

    pub fn effective_segments(
        &self,
        enabled: bool,
        chapters: &[MediaChapter],
        duration: f64,
    ) -> Vec<SkipSegment> {
        if !enabled {
            return Vec::new();
        }
        let chapter_segments = segments_from_chapters(chapters, duration);
        merge(&chapter_segments, &self.remote_segments, duration)
    }

    pub fn active_segment(
        &self,
        enabled: bool,
        chapters: &[MediaChapter],
        duration: f64,
        position: f64,
        now: Instant,
    ) -> Option<SkipSegment> {
        let segments = self.effective_segments(enabled, chapters, duration);
        let segment = active_segment(&segments, position, DEFAULT_EDGE_MARGIN)?.clone();
        if let Some((skipped_id, skipped_at)) = &self.recently_skipped
            && skipped_id == &segment.id()
            && now.saturating_duration_since(*skipped_at) < RECENTLY_SKIPPED_COOLDOWN
        {
            return None;
        }
        Some(segment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    #[test]
    fn parse_media_identifiers() {
        let imdb_ep = SkipLookupQuery::parse(
            "tt0903747",
            "series",
            Some("tt0903747:2:1"),
            Some(2),
            Some(1),
        );
        assert_eq!(imdb_ep.imdb_id.as_deref(), Some("tt0903747"));
        assert_eq!(imdb_ep.season, Some(2));
        assert_eq!(imdb_ep.episode, Some(1));
        assert!(imdb_ep.has_remote_lookup_key());
        assert!(!imdb_ep.is_movie);

        let tmdb_ep =
            SkipLookupQuery::parse("tmdb:1396", "series", Some("tmdb:1396:1:3"), None, None);
        assert_eq!(tmdb_ep.tmdb_id, Some(1396));
        assert_eq!(tmdb_ep.season, Some(1));
        assert_eq!(tmdb_ep.episode, Some(3));
        assert!(tmdb_ep.has_remote_lookup_key());

        let kitsu_ep =
            SkipLookupQuery::parse("kitsu:7442", "series", Some("kitsu:7442:5"), None, None);
        assert_eq!(kitsu_ep.kitsu_id, Some(7442));
        assert_eq!(kitsu_ep.episode, Some(5));
        assert!(kitsu_ep.has_remote_lookup_key());

        let mal_ep =
            SkipLookupQuery::parse("mal:16498", "series", Some("mal:16498:1"), None, Some(1));
        assert_eq!(mal_ep.mal_id, Some(16498));
        assert_eq!(mal_ep.episode, Some(1));
        assert!(mal_ep.has_remote_lookup_key());

        let movie = SkipLookupQuery::parse("tt0133093", "movie", Some("tt0133093"), None, None);
        assert!(movie.is_movie);
        assert!(!movie.has_remote_lookup_key());

        let invalid = SkipLookupQuery::parse(
            "verify::http://127.0.0.1/clip.mkv",
            "movie",
            None,
            None,
            None,
        );
        assert!(invalid.imdb_id.is_none());
        assert!(!invalid.has_remote_lookup_key());
    }

    #[test]
    fn parse_intro_db_response() {
        let json = br#"{
          "imdb_id": "tt0903747",
          "media_type": "tv",
          "season": 2,
          "episode": 1,
          "intro": { "start_sec": 77, "end_sec": 94, "start_ms": 77000, "end_ms": 94000, "confidence": 1 },
          "recap": { "start_sec": 95, "end_sec": 259, "start_ms": 95000, "end_ms": 259000, "confidence": 1 },
          "outro": { "start_sec": 2791, "end_sec": 2843 }
        }"#;

        let segments = parse_intro_db(json);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
        assert!((segments[0].start_time - 95.0).abs() < 0.01);
        assert!((segments[0].end_time - 259.0).abs() < 0.01);
        assert_eq!(segments[0].source, SkipSegmentSource::IntroDb);

        assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
        assert!((segments[1].start_time - 77.0).abs() < 0.01);
        assert!((segments[1].end_time - 94.0).abs() < 0.01);
        assert_eq!(segments[1].source, SkipSegmentSource::IntroDb);
    }

    #[test]
    fn parse_the_intro_db_response_handles_null_start() {
        let json = br#"{
          "tmdb_id": 1399,
          "type": "tv",
          "season": 2,
          "episode": 1,
          "intro": [{ "start_ms": null, "end_ms": 113463 }],
          "recap": [{ "start_ms": 2000, "end_ms": 48000 }],
          "credits": [{ "start_ms": 3081419, "end_ms": null }]
        }"#;

        let segments = parse_the_intro_db(json);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
        assert!((segments[0].start_time - 2.0).abs() < 0.01);
        assert!((segments[0].end_time - 48.0).abs() < 0.01);
        assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
        assert!((segments[1].start_time - 0.0).abs() < 0.01);
        assert!((segments[1].end_time - 113.463).abs() < 0.01);
    }

    #[test]
    fn parse_ani_skip_response_filters_ending() {
        let json = br#"{
          "found": true,
          "results": [
            { "interval": { "startTime": 0.0, "endTime": 42.5 }, "skipType": "recap" },
            { "interval": { "startTime": 47.365, "endTime": 137.365 }, "skipType": "op" },
            { "interval": { "startTime": 1340.0, "endTime": 1430.0 }, "skipType": "ed" }
          ]
        }"#;

        let segments = parse_ani_skip(json);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
        assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
        assert!((segments[1].start_time - 47.365).abs() < 0.001);
        assert!((segments[1].end_time - 137.365).abs() < 0.001);
    }

    #[test]
    fn chapter_classification_and_inference() {
        let chapters = vec![
            MediaChapter {
                start: 0.0,
                end: 0.0,
                title: "01. Previously on Breaking Bad".into(),
            },
            MediaChapter {
                start: 45.0,
                end: 0.0,
                title: "Chapter 2: Opening Credits".into(),
            },
            MediaChapter {
                start: 135.0,
                end: 0.0,
                title: "Episode".into(),
            },
            MediaChapter {
                start: 2700.0,
                end: 2800.0,
                title: "Ending Credits".into(),
            },
        ];

        let segments = segments_from_chapters(&chapters, 2800.0);
        assert_eq!(segments.len(), 2);

        assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
        assert!((segments[0].start_time - 0.0).abs() < 0.01);
        assert!((segments[0].end_time - 45.0).abs() < 0.01);
        assert_eq!(segments[0].source, SkipSegmentSource::Chapter);

        assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
        assert!((segments[1].start_time - 45.0).abs() < 0.01);
        assert!((segments[1].end_time - 135.0).abs() < 0.01);
        assert_eq!(segments[1].source, SkipSegmentSource::Chapter);

        assert_eq!(classify_chapter_title("Opening Scene", 0.0), None);
        assert_eq!(classify_chapter_title("Outro", 2500.0), None);
        assert_eq!(classify_chapter_title("Post-Credits", 2750.0), None);
        assert_eq!(
            classify_chapter_title("[OP]", 90.0),
            Some(SkipSegmentKind::Intro)
        );
        assert_eq!(
            classify_chapter_title("Recap", 0.0),
            Some(SkipSegmentKind::Recap)
        );
        assert_eq!(
            classify_chapter_title("Summary", 120.0),
            Some(SkipSegmentKind::Recap)
        );
        assert_eq!(classify_chapter_title("Summary", 200.0), None);
    }

    #[test]
    fn merge_prioritizes_chapters_over_remote_per_kind() {
        let chapter_intro = SkipSegment {
            kind: SkipSegmentKind::Intro,
            start_time: 82.0,
            end_time: 172.0,
            source: SkipSegmentSource::Chapter,
        };
        let remote_intro = SkipSegment {
            kind: SkipSegmentKind::Intro,
            start_time: 80.0,
            end_time: 170.0,
            source: SkipSegmentSource::IntroDb,
        };
        let remote_recap = SkipSegment {
            kind: SkipSegmentKind::Recap,
            start_time: 0.0,
            end_time: 40.0,
            source: SkipSegmentSource::IntroDb,
        };
        let fallback_recap = SkipSegment {
            kind: SkipSegmentKind::Recap,
            start_time: 2.0,
            end_time: 38.0,
            source: SkipSegmentSource::TheIntroDb,
        };

        let merged = merge(
            &[chapter_intro],
            &[remote_intro, remote_recap, fallback_recap],
            1440.0,
        );

        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].kind, SkipSegmentKind::Recap);
        assert_eq!(merged[0].source, SkipSegmentSource::IntroDb);
        assert!((merged[0].start_time - 0.0).abs() < 0.01);

        assert_eq!(merged[1].kind, SkipSegmentKind::Intro);
        assert_eq!(merged[1].source, SkipSegmentSource::Chapter);
        assert!((merged[1].start_time - 82.0).abs() < 0.01);
    }

    #[test]
    fn active_segment_lookup_boundaries() {
        let recap = SkipSegment {
            kind: SkipSegmentKind::Recap,
            start_time: 0.0,
            end_time: 30.0,
            source: SkipSegmentSource::IntroDb,
        };
        let intro = SkipSegment {
            kind: SkipSegmentKind::Intro,
            start_time: 60.0,
            end_time: 150.0,
            source: SkipSegmentSource::Chapter,
        };
        assert_eq!(intro.duration(), 90.0);
        assert_eq!(intro.id(), "intro-600-1500");

        let segments = [recap, intro];

        assert_eq!(
            active_segment(&segments, 0.0, DEFAULT_EDGE_MARGIN).map(|s| s.kind),
            Some(SkipSegmentKind::Recap)
        );
        assert_eq!(
            active_segment(&segments, 29.5, DEFAULT_EDGE_MARGIN).map(|s| s.kind),
            Some(SkipSegmentKind::Recap)
        );
        assert!(active_segment(&segments, 29.8, DEFAULT_EDGE_MARGIN).is_none());
        assert!(active_segment(&segments, 45.0, DEFAULT_EDGE_MARGIN).is_none());
        assert_eq!(
            active_segment(&segments, 60.0, DEFAULT_EDGE_MARGIN).map(|s| s.kind),
            Some(SkipSegmentKind::Intro)
        );
        assert_eq!(
            active_segment(&segments, 120.0, DEFAULT_EDGE_MARGIN).map(|s| s.kind),
            Some(SkipSegmentKind::Intro)
        );
        assert!(active_segment(&segments, 150.0, DEFAULT_EDGE_MARGIN).is_none());
    }

    #[test]
    fn session_state_cooldown_and_disabled_flag() {
        let mut session = SkipSessionState::default();
        let chapters = vec![
            MediaChapter {
                start: 10.0,
                end: 95.0,
                title: "Opening Credits".into(),
            },
            MediaChapter {
                start: 95.0,
                end: 1400.0,
                title: "Episode".into(),
            },
        ];
        let t0 = Instant::now();

        let seg = session
            .active_segment(true, &chapters, 1400.0, 20.0, t0)
            .expect("intro should be active");
        assert_eq!(seg.kind, SkipSegmentKind::Intro);

        assert!(
            session
                .active_segment(false, &chapters, 1400.0, 20.0, t0)
                .is_none()
        );
        assert!(
            session
                .effective_segments(false, &chapters, 1400.0)
                .is_empty()
        );

        session.mark_skipped(seg.id(), t0);
        assert!(
            session
                .active_segment(
                    true,
                    &chapters,
                    1400.0,
                    20.0,
                    t0 + Duration::from_millis(500)
                )
                .is_none()
        );
        assert!(
            session
                .active_segment(
                    true,
                    &chapters,
                    1400.0,
                    20.0,
                    t0 + Duration::from_millis(1250)
                )
                .is_some()
        );
    }

    fn spawn_mock_http_server(
        expected_requests: usize,
        handler: impl Fn(&str) -> (u16, String) + Send + Sync + 'static,
    ) -> (String, Arc<AtomicUsize>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);
        let handler = Arc::new(handler);

        let handle = thread::spawn(move || {
            for _ in 0..expected_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                hits_clone.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let target = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (status, body) = handler(target);
                let reason = if status == 200 { "OK" } else { "Not Found" };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });
        (format!("http://{addr}"), hits, handle)
    }

    #[test]
    fn fetch_segments_merges_introdb_and_theintrodb_and_caches() {
        let (base, hits, handle) = spawn_mock_http_server(2, |target| {
            if target.starts_with("/segments?") {
                (
                    200,
                    r#"{"intro":{"start_sec":80,"end_sec":170}}"#.to_owned(),
                )
            } else if target.starts_with("/v2/media?") {
                (
                    200,
                    r#"{"intro":[{"start_ms":85000,"end_ms":175000}],"recap":[{"start_ms":0,"end_ms":35000}]}"#
                        .to_owned(),
                )
            } else {
                (404, "{}".to_owned())
            }
        });

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let bases = SkipApiBases {
            intro_db: base.clone(),
            the_intro_db: base.clone(),
            ani_skip: base.clone(),
            arm: base,
        };
        let query = SkipLookupQuery::parse(
            "tt0903747",
            "series",
            Some("tt0903747:2:1"),
            Some(2),
            Some(1),
        );

        let first = fetch_segments_with_bases(&client, &bases, &query, 2800.0);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].kind, SkipSegmentKind::Recap);
        assert_eq!(first[0].source, SkipSegmentSource::TheIntroDb);
        assert_eq!(first[1].kind, SkipSegmentKind::Intro);
        assert_eq!(first[1].source, SkipSegmentSource::IntroDb);
        assert!((first[1].start_time - 80.0).abs() < 0.01);

        let second = fetch_segments_with_bases(&client, &bases, &query, 2800.0);
        assert_eq!(second, first);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        handle.join().unwrap();
    }

    #[test]
    fn fetch_segments_falls_back_to_arm_and_aniskip_and_caches_single_request_for_mal() {
        let (base, hits, handle) = spawn_mock_http_server(5, |target| {
            if target.starts_with("/segments?") || target.starts_with("/v2/media?") {
                (404, "{}".to_owned())
            } else if target.starts_with("/api/v2/imdb?id=tt2560140") {
                (
                    200,
                    r#"[{"media":"TV","myanimelist":16498,"thetvdb-season":1}]"#.to_owned(),
                )
            } else if target.starts_with("/v2/skip-times/16498/1?") {
                (
                    200,
                    r#"{"found":true,"results":[{"interval":{"startTime":50.0,"endTime":140.0},"skipType":"op"}]}"#
                        .to_owned(),
                )
            } else {
                (404, "{}".to_owned())
            }
        });

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let bases = SkipApiBases {
            intro_db: base.clone(),
            the_intro_db: base.clone(),
            ani_skip: base.clone(),
            arm: base,
        };

        let imdb_query = SkipLookupQuery::parse(
            "tt2560140",
            "series",
            Some("tt2560140:1:1"),
            Some(1),
            Some(1),
        );
        let fallback = fetch_segments_with_bases(&client, &bases, &imdb_query, 1440.0);
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].kind, SkipSegmentKind::Intro);
        assert_eq!(fallback[0].source, SkipSegmentSource::AniSkip);
        assert!((fallback[0].start_time - 50.0).abs() < 0.01);
        assert_eq!(hits.load(Ordering::SeqCst), 4);

        let mal_query =
            SkipLookupQuery::parse("mal:16498", "series", Some("mal:16498:1"), None, None);
        let first_mal = fetch_segments_with_bases(&client, &bases, &mal_query, 1440.0);
        let second_mal = fetch_segments_with_bases(&client, &bases, &mal_query, 1440.0);
        assert_eq!(first_mal.len(), 1);
        assert_eq!(second_mal, first_mal);
        assert_eq!(hits.load(Ordering::SeqCst), 5);
        handle.join().unwrap();
    }

    #[test]
    fn transient_failures_do_not_poison_cache_while_confirmed_empty_caches() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_server = Arc::clone(&attempts);
        let (base, hits, handle) = spawn_mock_http_server(3, move |target| {
            if target.starts_with("/v2/skip-times/99001/1?") {
                let n = attempts_server.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    (503, r#"{"error":"upstream unavailable"}"#.to_owned())
                } else {
                    (
                        200,
                        r#"{"found":true,"results":[{"interval":{"startTime":15.0,"endTime":105.0},"skipType":"op"}]}"#
                            .to_owned(),
                    )
                }
            } else {
                (404, "{}".to_owned())
            }
        });

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let bases = SkipApiBases {
            intro_db: base.clone(),
            the_intro_db: base.clone(),
            ani_skip: base.clone(),
            arm: base,
        };

        let transient_query =
            SkipLookupQuery::parse("mal:99001", "series", Some("mal:99001:1"), None, None);
        let first = fetch_segments_with_bases(&client, &bases, &transient_query, 1440.0);
        assert!(first.is_empty());
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        let retried = fetch_segments_with_bases(&client, &bases, &transient_query, 1440.0);
        assert_eq!(retried.len(), 1);
        assert_eq!(retried[0].kind, SkipSegmentKind::Intro);
        assert_eq!(hits.load(Ordering::SeqCst), 2);

        let cached = fetch_segments_with_bases(&client, &bases, &transient_query, 1440.0);
        assert_eq!(cached, retried);
        assert_eq!(hits.load(Ordering::SeqCst), 2);

        let confirmed_empty_query =
            SkipLookupQuery::parse("mal:99002", "series", Some("mal:99002:1"), None, None);
        let empty_first =
            fetch_segments_with_bases(&client, &bases, &confirmed_empty_query, 1440.0);
        let empty_second =
            fetch_segments_with_bases(&client, &bases, &confirmed_empty_query, 1440.0);
        assert!(empty_first.is_empty());
        assert!(empty_second.is_empty());
        assert_eq!(hits.load(Ordering::SeqCst), 3);

        handle.join().unwrap();
    }

    #[test]
    fn dual_imdb_and_mal_query_uses_known_mal_id_without_arm_lookup() {
        let arm_hits = Arc::new(AtomicUsize::new(0));
        let arm_hits_server = Arc::clone(&arm_hits);
        let (base, hits, handle) = spawn_mock_http_server(3, move |target| {
            if target.starts_with("/api/v2/") {
                arm_hits_server.fetch_add(1, Ordering::SeqCst);
                (500, "{}".to_owned())
            } else if target.starts_with("/segments?") || target.starts_with("/v2/media?") {
                (404, "{}".to_owned())
            } else if target.starts_with("/v2/skip-times/5114/2?") {
                (
                    200,
                    r#"{"found":true,"results":[{"interval":{"startTime":30.0,"endTime":120.0},"skipType":"op"}]}"#
                        .to_owned(),
                )
            } else {
                (404, "{}".to_owned())
            }
        });

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let bases = SkipApiBases {
            intro_db: base.clone(),
            the_intro_db: base.clone(),
            ani_skip: base.clone(),
            arm: base,
        };
        let query = SkipLookupQuery {
            imdb_id: Some("tt1355642".into()),
            mal_id: Some(5114),
            season: Some(1),
            episode: Some(2),
            ..Default::default()
        };

        let segments = fetch_segments_with_bases(&client, &bases, &query, 1440.0);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].kind, SkipSegmentKind::Intro);
        assert_eq!(segments[0].source, SkipSegmentSource::AniSkip);
        assert!((segments[0].start_time - 30.0).abs() < 0.01);
        assert_eq!(arm_hits.load(Ordering::SeqCst), 0);
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        handle.join().unwrap();
    }
}
