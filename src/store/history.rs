use super::model::{Data, library_key, stores_meta, upsert_meta_into_map};
use crate::addon::{Addon, Meta, Stream, StreamSource, Video};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SavedStream {
    pub source: StreamSource,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub binge_group: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub provider_url: Option<Url>,
}

fn legacy_url_to_stream_source(url: Url) -> StreamSource {
    if url.scheme() == "http" && crate::http::is_loopback_url(&url) {
        let segs: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
        let route = match segs.as_slice() {
            ["torrent", hash, idx]
                if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                Some((*hash, *idx))
            }
            [hash, idx] if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => {
                Some((*hash, *idx))
            }
            _ => None,
        };
        if let Some((hash, idx)) = route {
            let file_idx = if idx == "-1" {
                None
            } else {
                idx.parse::<usize>().ok()
            };
            let mut trackers = Vec::new();
            let mut file_filters = Vec::new();
            for (k, v) in url.query_pairs() {
                match k.as_ref() {
                    "tr" => trackers.push(v.into_owned()),
                    "f" => file_filters.push(v.into_owned()),
                    _ => {}
                }
            }
            return StreamSource::Torrent {
                info_hash: hash.to_ascii_lowercase(),
                file_idx,
                trackers,
                file_filters,
            };
        }
    }
    StreamSource::Direct(url)
}

impl<'de> Deserialize<'de> for SavedStream {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct SavedStreamWire {
            #[serde(default)]
            source: Option<StreamSource>,
            #[serde(default)]
            url: Option<Url>,
            #[serde(default)]
            name: String,
            #[serde(default)]
            description: String,
            #[serde(default)]
            label: String,
            #[serde(default)]
            binge_group: Option<String>,
            #[serde(default)]
            headers: BTreeMap<String, String>,
            #[serde(default)]
            provider_url: Option<Url>,
        }

        let wire = SavedStreamWire::deserialize(deserializer)?;
        let source = match (wire.source, wire.url) {
            (Some(source), _) => source,
            (None, Some(url)) => legacy_url_to_stream_source(url),
            (None, None) => return Err(serde::de::Error::missing_field("source")),
        };
        Ok(Self {
            source,
            name: wire.name,
            description: wire.description,
            label: wire.label,
            binge_group: wire.binge_group,
            headers: wire.headers,
            provider_url: wire.provider_url,
        })
    }
}

impl SavedStream {
    pub fn from_stream(stream: &Stream, provider_url: Option<Url>) -> Self {
        Self {
            source: stream.source.clone(),
            name: stream.name.clone(),
            description: stream.description.clone(),
            label: stream.label.clone(),
            binge_group: stream.binge_group.clone(),
            headers: stream.headers.clone(),
            provider_url,
        }
    }

    pub fn to_stream(&self) -> Stream {
        Stream {
            binge_group: self.binge_group.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            label: self.label.clone(),
            source: self.source.clone(),
            informational: false,
            headers: self.headers.clone(),
            subtitles: vec![],
        }
    }

    pub fn find_match_index(
        &self,
        streams: &[(usize, &Stream)],
        addons: &[Addon],
    ) -> Option<usize> {
        let target_key = self.source.canonical_key();
        let same_provider = |provider: usize| -> bool {
            self.provider_url
                .as_ref()
                .is_some_and(|pu| addons.get(provider).is_some_and(|a| &a.url == pu))
        };

        if let Some(i) = streams
            .iter()
            .position(|(_, s)| !s.is_external() && s.source.canonical_key() == target_key)
        {
            return Some(i);
        }
        if !self.label.is_empty() {
            if let Some(i) = streams
                .iter()
                .position(|(p, s)| !s.is_external() && same_provider(*p) && s.label == self.label)
            {
                return Some(i);
            }
            if let Some(i) = streams
                .iter()
                .position(|(_, s)| !s.is_external() && s.label == self.label)
            {
                return Some(i);
            }
        }
        if !self.name.is_empty() {
            if let Some(i) = streams.iter().position(|(p, s)| {
                !s.is_external()
                    && same_provider(*p)
                    && s.name == self.name
                    && s.description == self.description
            }) {
                return Some(i);
            }
            if let Some(i) = streams.iter().position(|(_, s)| {
                !s.is_external() && s.name == self.name && s.description == self.description
            }) {
                return Some(i);
            }
        }
        None
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub meta: Meta,
    pub video_id: String,
    pub position: f64,
    pub duration: f64,
    pub watched: bool,
    #[serde(default)]
    pub times_watched: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_periods: Option<crate::store::WatchPeriods>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_stream: Option<SavedStream>,
    #[serde(default)]
    pub updated_at: i64,
}

pub struct WatchCompletionPolicy;

impl WatchCompletionPolicy {
    pub const MINIMUM_DURATION_SECS: f64 = 60.0;
    pub const EPISODE_PROGRESS_THRESHOLD: f64 = 0.90;
    pub const EPISODE_MAX_REMAINING_SECS: f64 = 300.0;
    pub const MOVIE_PROGRESS_THRESHOLD: f64 = 0.93;
    pub const MOVIE_FALLBACK_PROGRESS_THRESHOLD: f64 = 0.90;
    pub const MOVIE_MAX_REMAINING_SECS: f64 = 480.0;
    pub const NEXT_EPISODE_ADVANCE_PROGRESS_THRESHOLD: f64 = 0.85;

    pub fn should_mark_watched(
        position_secs: f64,
        duration_secs: f64,
        is_series_episode: bool,
        ended: bool,
    ) -> bool {
        if ended {
            return true;
        }
        if !duration_secs.is_finite()
            || !position_secs.is_finite()
            || duration_secs < Self::MINIMUM_DURATION_SECS
            || position_secs <= 0.0
        {
            return false;
        }
        let progress = position_secs / duration_secs;
        let remaining = (duration_secs - position_secs).max(0.0);
        if is_series_episode {
            progress >= Self::EPISODE_PROGRESS_THRESHOLD
                && remaining <= Self::EPISODE_MAX_REMAINING_SECS
        } else {
            progress >= Self::MOVIE_PROGRESS_THRESHOLD
                || (progress >= Self::MOVIE_FALLBACK_PROGRESS_THRESHOLD
                    && remaining <= Self::MOVIE_MAX_REMAINING_SECS)
        }
    }

    pub fn should_mark_watched_when_advancing_next(
        position_secs: f64,
        duration_secs: f64,
        ended: bool,
    ) -> bool {
        if ended {
            return true;
        }
        if !duration_secs.is_finite()
            || !position_secs.is_finite()
            || duration_secs < Self::MINIMUM_DURATION_SECS
            || position_secs <= 0.0
        {
            return false;
        }
        let progress = position_secs / duration_secs;
        progress >= Self::NEXT_EPISODE_ADVANCE_PROGRESS_THRESHOLD
            || Self::should_mark_watched(position_secs, duration_secs, true, false)
    }
}

impl Entry {
    pub fn is_series_episode(&self) -> bool {
        self.is_series_episode_with_meta(None)
    }

    pub(crate) fn is_series_episode_with_meta(&self, canonical: Option<&Meta>) -> bool {
        self.meta.kind == "series"
            || self
                .meta
                .videos
                .iter()
                .any(|v| v.season > 0 || v.episode > 0)
            || canonical.is_some_and(|m| m.videos.iter().any(|v| v.season > 0 || v.episode > 0))
            || (!self.meta.video_id().is_empty() && self.video_id != self.meta.video_id())
    }

    pub fn should_auto_mark_watched(&self, advancing_next: bool, ended: bool) -> bool {
        self.should_auto_mark_watched_with_meta(advancing_next, ended, None)
    }

    pub(crate) fn should_auto_mark_watched_with_meta(
        &self,
        advancing_next: bool,
        ended: bool,
        canonical: Option<&Meta>,
    ) -> bool {
        if advancing_next {
            WatchCompletionPolicy::should_mark_watched_when_advancing_next(
                self.position,
                self.duration,
                ended,
            )
        } else {
            WatchCompletionPolicy::should_mark_watched(
                self.position,
                self.duration,
                self.is_series_episode_with_meta(canonical),
                ended,
            )
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EpisodeWatchState {
    Unwatched,
    InProgress {
        progress: f32,
        position: f64,
        duration: f64,
    },
    Watched,
}

impl EpisodeWatchState {
    pub fn is_watched(self) -> bool {
        matches!(self, Self::Watched)
    }

    pub fn progress(self) -> Option<f32> {
        match self {
            Self::InProgress { progress, .. } => Some(progress),
            Self::Unwatched | Self::Watched => None,
        }
    }

    pub fn percent(self) -> Option<u8> {
        match self {
            Self::InProgress { progress, .. } => {
                Some((progress.clamp(0.0, 1.0) * 100.0).round().clamp(1.0, 99.0) as u8)
            }
            Self::Unwatched | Self::Watched => None,
        }
    }

    pub fn remaining_mins(self) -> Option<u64> {
        match self {
            Self::InProgress {
                position, duration, ..
            } if duration > position => Some(((duration - position) / 60.0).ceil().max(1.0) as u64),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeasonWatchSummary {
    pub watched: usize,
    pub total: usize,
}

impl SeasonWatchSummary {
    pub fn all_watched(self) -> bool {
        self.total > 0 && self.watched >= self.total
    }
}

pub fn released_episodes(videos: &[Video], today: chrono::NaiveDate) -> Vec<&Video> {
    let refs: Vec<&Video> = videos.iter().collect();
    released_episode_refs(&refs, today)
}

fn released_episode_refs<'a>(videos: &[&'a Video], today: chrono::NaiveDate) -> Vec<&'a Video> {
    let any_dated = videos.iter().any(|v| {
        v.released
            .as_deref()
            .and_then(crate::calendar::parse_ymd)
            .is_some()
    });
    if !any_dated {
        return videos.to_vec();
    }
    videos
        .iter()
        .copied()
        .filter(|v| {
            v.released
                .as_deref()
                .and_then(crate::calendar::parse_ymd)
                .is_some_and(|d| d <= today)
        })
        .collect()
}

pub(super) fn validate_history_entries(entries: &[Entry]) -> Result<(), String> {
    for entry in entries {
        if entry.video_id.is_empty()
            || [entry.position, entry.duration]
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
        {
            return Err("The profile contains invalid playback data.".into());
        }
    }
    Ok(())
}

pub(super) fn promote_completed_history_entries(
    entries: &mut [Entry],
    saved_metas: &BTreeMap<String, Meta>,
) {
    for entry in entries {
        let canonical = saved_metas.get(&library_key(&entry.meta.kind, &entry.meta.id));
        if !entry.watched && entry.should_auto_mark_watched_with_meta(false, false, canonical) {
            entry.watched = true;
            entry.times_watched = entry.times_watched.max(1);
        }
    }
}

impl Data {
    pub fn install(&mut self, addon: Addon) {
        if let Some(old) = self.addons.iter_mut().find(|a| a.url == addon.url) {
            *old = addon
        } else {
            self.addons.push(addon)
        }
    }

    pub fn history_entry(&self, kind: &str, video_id: &str) -> Option<&Entry> {
        self.history
            .iter()
            .find(|entry| entry.meta.kind == kind && entry.video_id == video_id)
    }

    pub fn resolve_entry_meta<'a>(&'a self, entry: &'a Entry) -> &'a Meta {
        if let Some(saved) = self.saved_meta(&entry.meta.kind, &entry.meta.id)
            && (saved.videos.len() > entry.meta.videos.len()
                || (saved.videos.len() == entry.meta.videos.len()
                    && (saved.has_heavy_history_fields()
                        || (entry.meta.background.is_none() && saved.background.is_some())
                        || (entry.meta.poster.is_none() && saved.poster.is_some())
                        || (entry.meta.name.trim().is_empty() && !saved.name.trim().is_empty()))))
        {
            return saved;
        }
        &entry.meta
    }

    pub fn is_video_watched(&self, kind: &str, video_id: &str) -> bool {
        self.history_entry(kind, video_id)
            .is_some_and(|entry| entry.watched)
    }

    fn entry_watch_state(entry: &Entry) -> EpisodeWatchState {
        if entry.watched {
            EpisodeWatchState::Watched
        } else if entry.duration > 0.0 && entry.position > 0.0 {
            EpisodeWatchState::InProgress {
                progress: (entry.position / entry.duration).clamp(0.0, 1.0) as f32,
                position: entry.position,
                duration: entry.duration,
            }
        } else {
            EpisodeWatchState::Unwatched
        }
    }

    pub fn episode_watch_state(&self, kind: &str, video_id: &str) -> EpisodeWatchState {
        let mut best = EpisodeWatchState::Unwatched;
        for entry in &self.history {
            if entry.meta.kind == kind && entry.video_id == video_id {
                let state = Self::entry_watch_state(entry);
                if state.is_watched() {
                    return EpisodeWatchState::Watched;
                }
                if matches!(best, EpisodeWatchState::Unwatched) {
                    best = state;
                }
            }
        }
        best
    }

    pub fn episode_watch_states(&self, kind: &str) -> HashMap<&str, EpisodeWatchState> {
        let mut states = HashMap::new();
        for entry in &self.history {
            if entry.meta.kind != kind {
                continue;
            }
            let next = Self::entry_watch_state(entry);
            match states.entry(entry.video_id.as_str()) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(next);
                }
                std::collections::hash_map::Entry::Occupied(mut slot) => {
                    if next.is_watched()
                        || (matches!(*slot.get(), EpisodeWatchState::Unwatched)
                            && !matches!(next, EpisodeWatchState::Unwatched))
                    {
                        slot.insert(next);
                    }
                }
            }
        }
        states
    }

    pub fn season_watch_summary(
        &self,
        meta: &Meta,
        season: u32,
        today: chrono::NaiveDate,
    ) -> SeasonWatchSummary {
        let season_videos: Vec<&Video> =
            meta.videos.iter().filter(|v| v.season == season).collect();
        let released = released_episode_refs(&season_videos, today);
        if released.is_empty() {
            return SeasonWatchSummary::default();
        }
        let states = self.episode_watch_states(&meta.kind);
        let watched = released
            .iter()
            .filter(|v| {
                states
                    .get(v.id.as_str())
                    .is_some_and(|state| state.is_watched())
            })
            .count();
        SeasonWatchSummary {
            watched,
            total: released.len(),
        }
    }

    pub fn set_videos_watched(
        &mut self,
        meta: &Meta,
        video_ids: &[String],
        watched: bool,
        now_ms: i64,
    ) -> Vec<crate::sync::ProgressRecord> {
        let now_ms = if now_ms > 0 {
            now_ms
        } else {
            chrono::Utc::now().timestamp_millis()
        };
        let mut records = Vec::new();
        if watched {
            for vid in video_ids {
                if !self.is_video_watched(&meta.kind, vid) {
                    self.record(Entry {
                        meta: meta.clone(),
                        video_id: vid.clone(),
                        position: 0.0,
                        duration: 0.0,
                        watched: true,
                        times_watched: 1,
                        watch_periods: None,
                        last_stream: None,
                        updated_at: now_ms,
                    });
                    if let Some(saved) = self.history.first() {
                        let canonical = self.saved_meta(&saved.meta.kind, &saved.meta.id);
                        records.push(crate::sync::entry_to_record_with_meta(saved, canonical));
                    }
                }
            }
        } else {
            let mut removed_any = false;
            for vid in video_ids {
                if let Some(idx) = self.history.iter().position(|e| {
                    e.meta.kind == meta.kind && e.video_id == *vid && e.last_stream.is_some()
                }) {
                    let canonical = self.saved_meta(&meta.kind, &meta.id).cloned();
                    let entry = &mut self.history[idx];
                    entry.watch_periods =
                        Some(entry.periods_at_with_meta(now_ms, canonical.as_ref()));
                    entry.watched = false;
                    entry.position = 0.0;
                    entry.updated_at = now_ms;
                    records.push(crate::sync::entry_to_record_with_meta(
                        entry,
                        canonical.as_ref(),
                    ));
                } else {
                    let before = self.history.len();
                    self.history
                        .retain(|e| e.meta.kind != meta.kind || e.video_id != *vid);
                    if self.history.len() < before {
                        removed_any = true;
                    }
                    let meta_id = if meta.id.is_empty() {
                        vid.clone()
                    } else {
                        meta.id.clone()
                    };
                    records.push(crate::sync::ProgressRecord {
                        kind: meta.kind.clone(),
                        meta_id,
                        video_id: vid.clone(),
                        title: meta.name.clone(),
                        poster: meta.poster.clone(),
                        position_ms: 0,
                        duration_ms: 0,
                        watched: false,
                        times_watched: 0,
                        watch_periods: None,
                        updated_at_ms: now_ms,
                        removed: false,
                    });
                }
            }
            if removed_any && !meta.id.is_empty() {
                self.prune_saved_meta_if_orphaned(&meta.kind, &meta.id);
            }
        }
        records
    }

    pub fn record(&mut self, mut entry: Entry) {
        if entry.updated_at <= 0 {
            entry.updated_at = chrono::Utc::now().timestamp_millis();
        }
        let canonical = self.saved_meta(&entry.meta.kind, &entry.meta.id);
        let previous = self.history_entry(&entry.meta.kind, &entry.video_id);
        let (prev_watched, prev_times) = if let Some(old) = previous {
            if entry.last_stream.is_none() {
                entry.last_stream = old.last_stream.clone();
            }
            if entry.duration == 0.0 {
                entry.duration = old.duration;
            }
            (old.watched, old.completions())
        } else {
            (false, 0)
        };
        entry.times_watched = if entry.watched {
            if !prev_watched || entry.times_watched > prev_times {
                prev_times.saturating_add(1).max(entry.times_watched).max(1)
            } else {
                prev_times.max(entry.times_watched).max(1)
            }
        } else {
            prev_times.max(entry.times_watched)
        };
        entry.update_watch_periods_with_meta(previous, canonical);
        if entry.meta.has_heavy_history_fields() {
            if stores_meta(&entry.meta) {
                let slim = entry.meta.slim_for_history();
                let full = std::mem::replace(&mut entry.meta, slim);
                upsert_meta_into_map(&mut self.saved_metas, full);
            } else {
                entry.meta.strip_heavy_history_fields();
            }
        }
        self.history
            .retain(|old| old.meta.kind != entry.meta.kind || old.video_id != entry.video_id);
        self.history.insert(0, entry);
    }
}
