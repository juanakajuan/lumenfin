use super::model::Data;
use crate::addon::{Addon, Meta, Stream, StreamSource, Video};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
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
    #[serde(default)]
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
        self.meta.kind == "series"
            || self
                .meta
                .videos
                .iter()
                .any(|v| v.season > 0 || v.episode > 0)
            || (!self.meta.video_id().is_empty() && self.video_id != self.meta.video_id())
    }

    pub fn should_auto_mark_watched(&self, advancing_next: bool, ended: bool) -> bool {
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
                self.is_series_episode(),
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

#[derive(Clone, Debug, Default)]
pub struct DetailsWatchSnapshot {
    pub watch_states: HashMap<String, EpisodeWatchState>,
    pub season_summaries: HashMap<u32, SeasonWatchSummary>,
    pub is_series_watched: bool,
    pub is_active_video_watched: bool,
    pub resumable_video: Option<String>,
    pub completions: HashMap<String, u32>,
}

#[derive(Clone, Copy, Default)]
struct ReleaseWatchAccum {
    any_dated: bool,
    dated_total: usize,
    dated_watched: usize,
    all_total: usize,
    all_watched: usize,
}

impl ReleaseWatchAccum {
    fn record(&mut self, released: Option<chrono::NaiveDate>, today: chrono::NaiveDate, watched: bool) {
        self.all_total += 1;
        if watched {
            self.all_watched += 1;
        }
        if let Some(date) = released {
            self.any_dated = true;
            if date <= today {
                self.dated_total += 1;
                if watched {
                    self.dated_watched += 1;
                }
            }
        }
    }

    fn summary(self) -> SeasonWatchSummary {
        if self.any_dated {
            SeasonWatchSummary {
                watched: self.dated_watched,
                total: self.dated_total,
            }
        } else {
            SeasonWatchSummary {
                watched: self.all_watched,
                total: self.all_total,
            }
        }
    }
}

pub fn released_episodes(videos: &[Video], today: chrono::NaiveDate) -> Vec<&Video> {
    let mut any_dated = false;
    let mut released = Vec::new();
    for video in videos {
        if let Some(date) = video.released.as_deref().and_then(crate::calendar::parse_ymd) {
            any_dated = true;
            if date <= today {
                released.push(video);
            }
        }
    }
    if any_dated {
        released
    } else {
        videos.iter().collect()
    }
}

fn released_episode_refs<'a>(videos: &[&'a Video], today: chrono::NaiveDate) -> Vec<&'a Video> {
    let mut any_dated = false;
    let mut released = Vec::new();
    for &video in videos {
        if let Some(date) = video.released.as_deref().and_then(crate::calendar::parse_ymd) {
            any_dated = true;
            if date <= today {
                released.push(video);
            }
        }
    }
    if any_dated {
        released
    } else {
        videos.to_vec()
    }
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

pub(super) fn promote_completed_history_entries(entries: &mut [Entry]) {
    for entry in entries {
        if !entry.watched && entry.should_auto_mark_watched(false, false) {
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
        let target_ids: HashSet<&str> = released.iter().map(|v| v.id.as_str()).collect();
        let mut watched_ids: HashSet<&str> = HashSet::new();
        for entry in &self.history {
            if entry.meta.kind == meta.kind
                && entry.watched
                && target_ids.contains(entry.video_id.as_str())
            {
                watched_ids.insert(entry.video_id.as_str());
                if watched_ids.len() == target_ids.len() {
                    break;
                }
            }
        }
        let watched = released
            .iter()
            .filter(|v| watched_ids.contains(v.id.as_str()))
            .count();
        SeasonWatchSummary {
            watched,
            total: released.len(),
        }
    }

    pub fn details_watch_snapshot(
        &self,
        meta: &Meta,
        active_vid: &str,
        today: chrono::NaiveDate,
    ) -> DetailsWatchSnapshot {
        let fallback_series = if meta.videos.is_empty() && meta.kind == "series" {
            self.saved_meta(&meta.kind, &meta.id)
                .filter(|m| !m.videos.is_empty())
        } else {
            None
        };
        let series_videos: &[Video] = if !meta.videos.is_empty() {
            &meta.videos
        } else if let Some(saved) = fallback_series {
            &saved.videos
        } else {
            &[]
        };

        let mut wanted_ids: HashSet<&str> = HashSet::with_capacity(series_videos.len() + 2);
        for v in series_videos {
            wanted_ids.insert(v.id.as_str());
        }
        let default_vid = meta.video_id();
        if !default_vid.is_empty() {
            wanted_ids.insert(default_vid);
        }
        if !active_vid.is_empty() {
            wanted_ids.insert(active_vid);
        }

        let mut watch_states: HashMap<String, EpisodeWatchState> = HashMap::new();
        let mut first_flags: HashMap<&str, (bool, bool)> = HashMap::new();
        let mut resumable_video: Option<String> = None;
        let mut completions: HashMap<String, u32> = HashMap::new();

        for entry in &self.history {
            if entry.meta.kind != meta.kind {
                continue;
            }
            if entry.meta.id == meta.id {
                if resumable_video.is_none()
                    && !entry.watched
                    && (entry.position > 0.0 || entry.last_stream.is_some())
                {
                    resumable_video = Some(entry.video_id.clone());
                }
                completions.insert(entry.video_id.clone(), entry.completions());
            }
            let vid = entry.video_id.as_str();
            if !wanted_ids.contains(vid) {
                continue;
            }
            first_flags
                .entry(vid)
                .or_insert((entry.watched, !entry.watched && entry.position > 0.0));
            let next = Self::entry_watch_state(entry);
            match watch_states.get_mut(vid) {
                None => {
                    watch_states.insert(entry.video_id.clone(), next);
                }
                Some(slot) => {
                    if next.is_watched()
                        || (matches!(*slot, EpisodeWatchState::Unwatched)
                            && !matches!(next, EpisodeWatchState::Unwatched))
                    {
                        *slot = next;
                    }
                }
            }
        }

        let mut season_accums: HashMap<u32, ReleaseWatchAccum> = HashMap::new();
        let mut series_accum = ReleaseWatchAccum::default();
        let mut series_any_in_progress = false;

        for video in series_videos {
            let parsed_date = video.released.as_deref().and_then(crate::calendar::parse_ymd);
            let (first_watched, first_in_progress) =
                first_flags.get(video.id.as_str()).copied().unwrap_or((false, false));
            if first_in_progress {
                series_any_in_progress = true;
            }
            series_accum.record(parsed_date, today, first_watched);
            if !meta.videos.is_empty() {
                let state_watched = watch_states
                    .get(video.id.as_str())
                    .copied()
                    .is_some_and(EpisodeWatchState::is_watched);
                season_accums
                    .entry(video.season)
                    .or_default()
                    .record(parsed_date, today, state_watched);
            }
        }

        let season_summaries = season_accums
            .into_iter()
            .map(|(season, acc)| (season, acc.summary()))
            .collect();
        let is_series_watched = if !series_videos.is_empty() {
            !series_any_in_progress && series_accum.summary().all_watched()
        } else if meta.kind == "series" {
            false
        } else {
            first_flags
                .get(default_vid)
                .is_some_and(|&(watched, _)| watched)
        };
        let is_active_video_watched = first_flags
            .get(active_vid)
            .is_some_and(|&(watched, _)| watched);

        DetailsWatchSnapshot {
            watch_states,
            season_summaries,
            is_series_watched,
            is_active_video_watched,
            resumable_video,
            completions,
        }
    }

    fn prepare_recorded_entry(mut entry: Entry, previous: Option<&Entry>) -> Entry {
        if entry.updated_at <= 0 {
            entry.updated_at = chrono::Utc::now().timestamp_millis();
        }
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
        entry.update_watch_periods(previous);
        entry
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
        if video_ids.is_empty() {
            return Vec::new();
        }
        let target_set: HashSet<&str> = video_ids.iter().map(String::as_str).collect();
        let mut records = Vec::with_capacity(video_ids.len());

        if watched {
            let mut first_idx_by_vid: HashMap<&str, usize> = HashMap::with_capacity(target_set.len());
            for (idx, entry) in self.history.iter().enumerate() {
                if entry.meta.kind == meta.kind
                    && let Some(&vid_key) = target_set.get(entry.video_id.as_str())
                {
                    first_idx_by_vid.entry(vid_key).or_insert(idx);
                }
            }
            let mut processed: HashSet<&str> = HashSet::with_capacity(target_set.len());
            let mut remove_vids: HashSet<&str> = HashSet::new();
            let mut new_entries: Vec<Entry> = Vec::new();

            for vid in video_ids {
                if !processed.insert(vid.as_str()) {
                    continue;
                }
                let previous = first_idx_by_vid
                    .get(vid.as_str())
                    .map(|&idx| &self.history[idx]);
                if previous.is_some_and(|e| e.watched) {
                    continue;
                }
                let prepared = Self::prepare_recorded_entry(
                    Entry {
                        meta: meta.clone(),
                        video_id: vid.clone(),
                        position: 0.0,
                        duration: 0.0,
                        watched: true,
                        times_watched: 1,
                        watch_periods: None,
                        last_stream: None,
                        updated_at: now_ms,
                    },
                    previous,
                );
                records.push(crate::sync::entry_to_record(&prepared));
                new_entries.push(prepared);
                remove_vids.insert(vid.as_str());
            }

            if !new_entries.is_empty() {
                self.history.retain(|old| {
                    old.meta.kind != meta.kind || !remove_vids.contains(old.video_id.as_str())
                });
                new_entries.reverse();
                new_entries.append(&mut self.history);
                self.history = new_entries;
            }
        } else {
            let mut stream_idx_by_vid: HashMap<&str, usize> = HashMap::new();
            for (idx, entry) in self.history.iter().enumerate() {
                if entry.meta.kind == meta.kind
                    && entry.last_stream.is_some()
                    && let Some(&vid_key) = target_set.get(entry.video_id.as_str())
                {
                    stream_idx_by_vid.entry(vid_key).or_insert(idx);
                }
            }
            let mut remove_vids: HashSet<&str> = HashSet::new();
            for vid in video_ids {
                if let Some(&idx) = stream_idx_by_vid.get(vid.as_str()) {
                    let entry = &mut self.history[idx];
                    entry.watch_periods = Some(entry.periods_at(now_ms));
                    entry.watched = false;
                    entry.position = 0.0;
                    entry.updated_at = now_ms;
                    records.push(crate::sync::entry_to_record(entry));
                } else {
                    remove_vids.insert(vid.as_str());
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
            if !remove_vids.is_empty() {
                self.history.retain(|e| {
                    e.meta.kind != meta.kind || !remove_vids.contains(e.video_id.as_str())
                });
            }
        }
        records
    }

    pub fn record(&mut self, entry: Entry) {
        let prepared = {
            let previous = self.history_entry(&entry.meta.kind, &entry.video_id);
            Self::prepare_recorded_entry(entry, previous)
        };
        self.history.retain(|old| {
            old.meta.kind != prepared.meta.kind || old.video_id != prepared.video_id
        });
        self.history.insert(0, prepared);
    }
}
