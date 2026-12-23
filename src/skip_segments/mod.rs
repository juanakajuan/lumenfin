mod chapters;
mod providers;
#[cfg(test)]
mod tests;

use crate::media_id::ImdbId;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::skip_segments::classify_chapter_title public export."
    )
)]
pub use chapters::classify_chapter_title;
pub use chapters::segments_from_chapters;
pub use providers::fetch_segments;
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::skip_segments provider parser and base exports."
    )
)]
pub use providers::{
    SkipApiBases, fetch_segments_with_bases, parse_ani_skip, parse_intro_db, parse_the_intro_db,
};

pub const MIN_SEGMENT_DURATION: f64 = 2.0;
pub const MAX_SEGMENT_DURATION: f64 = 420.0;
pub const DEFAULT_EDGE_MARGIN: f64 = 0.35;
pub const RECENTLY_SKIPPED_COOLDOWN: Duration = Duration::from_millis(1200);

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

enum ColonIdKind {
    Imdb(String),
    Tmdb(u64),
    Kitsu(u64),
    Mal(u64),
    Anilist(u64),
}

struct ParsedColonId {
    id: ColonIdKind,
    season: Option<u32>,
    episode: Option<u32>,
}

fn parse_positive_u32(raw: &str) -> Option<u32> {
    raw.parse::<u32>().ok().filter(|&n| n > 0)
}

fn parse_positive_u64(raw: &str) -> Option<u64> {
    raw.parse::<u64>().ok().filter(|&n| n > 0)
}

fn parse_season_episode_tail(tail: &[&str], allows_season: bool) -> (Option<u32>, Option<u32>) {
    if allows_season && tail.len() >= 2 {
        (parse_positive_u32(tail[0]), parse_positive_u32(tail[1]))
    } else if let Some(&ep) = tail.first() {
        (None, parse_positive_u32(ep))
    } else {
        (None, None)
    }
}

fn parse_colon_id(candidate: &str) -> Option<ParsedColonId> {
    let parts: Vec<&str> = candidate.split(':').filter(|s| !s.is_empty()).collect();
    let lower_first = parts.first()?.to_ascii_lowercase();

    if SkipLookupQuery::is_valid_imdb_id(&lower_first) {
        let (season, episode) = parse_season_episode_tail(&parts[1..], true);
        return Some(ParsedColonId {
            id: ColonIdKind::Imdb(lower_first),
            season,
            episode,
        });
    }

    let numeric_id = parts.get(1).and_then(|raw| parse_positive_u64(raw))?;
    let (id, allows_season) = match lower_first.as_str() {
        "tmdb" => (ColonIdKind::Tmdb(numeric_id), true),
        "kitsu" => (ColonIdKind::Kitsu(numeric_id), false),
        "mal" | "myanimelist" => (ColonIdKind::Mal(numeric_id), false),
        "anilist" => (ColonIdKind::Anilist(numeric_id), false),
        _ => return None,
    };
    let (season, episode) = parse_season_episode_tail(&parts[2..], allows_season);
    Some(ParsedColonId {
        id,
        season,
        episode,
    })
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

        for parsed in candidates.filter_map(parse_colon_id) {
            match parsed.id {
                ColonIdKind::Imdb(id) => {
                    resolved_imdb.get_or_insert(id);
                }
                ColonIdKind::Tmdb(id) => {
                    resolved_tmdb.get_or_insert(id);
                }
                ColonIdKind::Kitsu(id) => {
                    resolved_kitsu.get_or_insert(id);
                }
                ColonIdKind::Mal(id) => {
                    resolved_mal.get_or_insert(id);
                }
                ColonIdKind::Anilist(id) => {
                    resolved_anilist.get_or_insert(id);
                }
            }
            resolved_season = resolved_season.or(parsed.season);
            resolved_episode = resolved_episode.or(parsed.episode);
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
        ImdbId::parse(raw).is_some_and(|parsed| parsed.as_str() == raw)
    }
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
