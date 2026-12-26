use super::{Data, Entry, released_episodes};
use crate::addon::Meta;
use chrono::{DateTime, Datelike, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchPeriods {
    pub month_ms: u64,
    pub year_ms: u64,
}

fn local_date(ms: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(ms).map(|date| date.with_timezone(&Local).date_naive())
}

fn milliseconds(seconds: f64) -> u64 {
    std::time::Duration::try_from_secs_f64(seconds)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or_default()
}

fn runtime_ms(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    let (hours, rest) = match raw.split_once('h') {
        Some((h, rest)) => (h.trim().parse::<u64>().ok()?, rest.trim()),
        None => (0, raw),
    };
    let minutes = if rest.is_empty() {
        0
    } else {
        rest.strip_suffix("min")
            .or_else(|| rest.strip_suffix('m'))
            .unwrap_or(rest)
            .trim()
            .parse::<u64>()
            .ok()?
    };
    hours
        .checked_mul(60)?
        .checked_add(minutes)?
        .checked_mul(60_000)
}

const MAX_SAFE_JSON_INTEGER: u64 = (1 << 53) - 1;

impl Entry {
    pub fn completions(&self) -> u32 {
        self.times_watched.max(u32::from(self.watched))
    }

    pub(crate) fn runtime_ms_with_meta(&self, canonical: Option<&Meta>) -> u64 {
        if self.duration > 0.0 {
            return milliseconds(self.duration);
        }
        let runtime = if self.is_series_episode_with_meta(canonical) {
            canonical
                .and_then(|m| m.videos.iter().find(|ep| ep.id == self.video_id))
                .or_else(|| self.meta.videos.iter().find(|ep| ep.id == self.video_id))
                .and_then(|ep| ep.runtime.as_deref())
        } else {
            canonical
                .and_then(|m| m.runtime.as_deref())
                .or(self.meta.runtime.as_deref())
        };
        runtime.and_then(runtime_ms).unwrap_or_else(|| {
            if self.watched {
                milliseconds(self.position)
            } else {
                0
            }
        })
    }

    fn partial_ms(&self) -> u64 {
        if self.watched {
            0
        } else if self.duration > 0.0 {
            milliseconds(self.position.min(self.duration))
        } else {
            milliseconds(self.position)
        }
    }

    fn total_ms_with_meta(&self, canonical: Option<&Meta>) -> u64 {
        self.runtime_ms_with_meta(canonical)
            .saturating_mul(u64::from(self.completions()))
            .saturating_add(self.partial_ms())
    }

    #[cfg(test)]
    fn total_ms(&self) -> u64 {
        self.total_ms_with_meta(None)
    }

    #[cfg(test)]
    pub(super) fn periods_at(&self, now_ms: i64) -> WatchPeriods {
        self.periods_at_with_meta(now_ms, None)
    }

    pub(super) fn periods_at_with_meta(
        &self,
        now_ms: i64,
        canonical: Option<&Meta>,
    ) -> WatchPeriods {
        let (Some(date), Some(now)) = (local_date(self.updated_at), local_date(now_ms)) else {
            return WatchPeriods::default();
        };
        if self.updated_at <= 0 || self.updated_at > now_ms || date.year() != now.year() {
            return WatchPeriods::default();
        }
        let latest = if self.watched {
            self.runtime_ms_with_meta(canonical)
        } else {
            self.partial_ms()
        };
        let year_ms = self
            .watch_periods
            .map_or(latest, |p| p.year_ms)
            .min(self.total_ms_with_meta(canonical));
        let month_ms = if date.month() == now.month() {
            self.watch_periods
                .map_or(latest, |p| p.month_ms)
                .min(year_ms)
        } else {
            0
        };
        WatchPeriods { month_ms, year_ms }
    }

    pub(super) fn update_watch_periods_with_meta(
        &mut self,
        previous: Option<&Self>,
        canonical: Option<&Meta>,
    ) {
        let Some(old) = previous else {
            self.watch_periods = None;
            return;
        };
        let prior = old.periods_at_with_meta(self.updated_at, canonical);
        let completed = self.completions().saturating_sub(old.completions());
        let progress = self
            .runtime_ms_with_meta(canonical)
            .saturating_mul(u64::from(completed))
            .saturating_add(self.partial_ms());
        let previous_position = old.partial_ms();
        let ceiling = self
            .total_ms_with_meta(canonical)
            .min(MAX_SAFE_JSON_INTEGER);
        let advance = |value: u64| {
            value
                .saturating_add(progress)
                .saturating_sub(previous_position)
                .min(ceiling)
        };
        self.watch_periods = Some(WatchPeriods {
            month_ms: advance(prior.month_ms),
            year_ms: advance(prior.year_ms),
        });
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WatchSort {
    #[default]
    MostRewatched,
    MostTimeWatched,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct TitleStats {
    pub time_ms: u64,
    pub completions: u64,
    pub rewatches: u64,
    pub series_runs: Option<u32>,
    pub episodic: bool,
}

impl TitleStats {
    fn from_entries(meta: &Meta, entries: &[&Entry], today: NaiveDate) -> Self {
        let episodic = matches!(meta.kind.as_str(), "series" | "anime") || !meta.videos.is_empty();
        let mut stats = Self {
            episodic,
            ..Self::default()
        };
        for entry in entries {
            let count = u64::from(entry.completions());
            stats.completions += count;
            stats.rewatches += count.saturating_sub(1);
            stats.time_ms = stats
                .time_ms
                .saturating_add(entry.total_ms_with_meta(Some(meta)));
        }
        if episodic && !meta.videos.is_empty() {
            let counts: HashMap<_, _> = entries
                .iter()
                .map(|e| (e.video_id.as_str(), e.completions()))
                .collect();
            stats.series_runs = released_episodes(&meta.videos, today)
                .iter()
                .map(|ep| counts.get(ep.id.as_str()).copied().unwrap_or(0))
                .min();
        }
        stats
    }

    pub fn for_meta(data: &Data, meta: &Meta, today: NaiveDate) -> Option<Self> {
        let entries = latest_entries(
            data.history
                .iter()
                .filter(|e| e.meta.kind == meta.kind && title_id(e) == meta.id),
        );
        let entries: Vec<_> = entries.into_values().collect();
        (!entries.is_empty()).then(|| Self::from_entries(meta, &entries, today))
    }
}

fn title_id(entry: &Entry) -> &str {
    if entry.meta.id.is_empty() {
        &entry.video_id
    } else {
        &entry.meta.id
    }
}

fn latest_entries<'a>(
    entries: impl Iterator<Item = &'a Entry>,
) -> HashMap<(&'a str, &'a str), &'a Entry> {
    let mut latest: HashMap<_, &Entry> = HashMap::new();
    for entry in entries {
        let slot = latest
            .entry((entry.meta.kind.as_str(), entry.video_id.as_str()))
            .or_insert(entry);
        if entry.updated_at > slot.updated_at {
            *slot = entry;
        }
    }
    latest.retain(|_, e| e.completions() > 0 || e.position > 0.0);
    latest
}

#[derive(Clone, Default)]
pub struct OwnedWatchStats {
    pub total_ms: u64,
    pub periods: WatchPeriods,
    pub movies: u64,
    pub episodes: u64,
    pub titles: Vec<(Meta, TitleStats)>,
    pub kinds: Vec<(&'static str, u64)>,
    pub genres: Vec<(String, u64)>,
}

impl OwnedWatchStats {
    pub fn build(data: &Data, now: DateTime<Local>, sort: WatchSort) -> Self {
        let stats = WatchStats::build(data, now, sort);
        Self {
            total_ms: stats.total_ms,
            periods: stats.periods,
            movies: stats.movies,
            episodes: stats.episodes,
            titles: stats
                .titles
                .into_iter()
                .map(|(meta, title)| (meta.clone(), title))
                .collect(),
            kinds: stats.kinds,
            genres: stats
                .genres
                .into_iter()
                .map(|(genre, ms)| (genre.to_owned(), ms))
                .collect(),
        }
    }
}

#[derive(Default)]
pub struct WatchStats<'a> {
    pub total_ms: u64,
    pub periods: WatchPeriods,
    pub movies: u64,
    pub episodes: u64,
    pub titles: Vec<(&'a Meta, TitleStats)>,
    pub kinds: Vec<(&'static str, u64)>,
    pub genres: Vec<(&'a str, u64)>,
}

impl<'a> WatchStats<'a> {
    pub fn build(data: &'a Data, now: DateTime<Local>, sort: WatchSort) -> Self {
        let mut stats = Self::default();
        let mut groups: HashMap<_, Vec<&Entry>> = HashMap::new();
        for entry in latest_entries(data.history.iter()).into_values() {
            let saved = data.saved_meta(entry.meta.kind.as_str(), title_id(entry));
            let periods = entry.periods_at_with_meta(now.timestamp_millis(), saved);
            stats.periods.month_ms = stats.periods.month_ms.saturating_add(periods.month_ms);
            stats.periods.year_ms = stats.periods.year_ms.saturating_add(periods.year_ms);
            groups
                .entry((entry.meta.kind.as_str(), title_id(entry)))
                .or_default()
                .push(entry);
        }
        let mut kinds = [("Movies", 0u64), ("Series", 0), ("Anime", 0), ("Other", 0)];
        let mut genres = HashMap::new();
        for ((kind, id), entries) in groups {
            let candidates = entries
                .iter()
                .map(|e| (&e.meta, e.updated_at, e.video_id.as_str()))
                .chain(data.saved_meta(kind, id).map(|m| (m, 0, "")));
            let (meta, _, _) = candidates
                .clone()
                .max_by_key(|(m, updated_at, video)| {
                    (
                        m.videos.len(),
                        !m.name.is_empty(),
                        m.poster.is_some(),
                        *updated_at,
                        *video,
                    )
                })
                .expect("a title group has at least one entry");
            let genre_source = candidates
                .filter(|(m, _, _)| !m.genres.is_empty())
                .max_by_key(|(_, updated_at, video)| (*updated_at, *video))
                .map_or(meta, |(m, _, _)| m);
            let title = TitleStats::from_entries(meta, &entries, now.date_naive());
            if title.episodic {
                stats.episodes += title.completions;
            } else if kind == "movie" {
                stats.movies += title.completions;
            }
            let index = match kind {
                "movie" => 0,
                "series" => 1,
                "anime" => 2,
                _ => 3,
            };
            kinds[index].1 = kinds[index].1.saturating_add(title.time_ms);
            stats.total_ms = stats.total_ms.saturating_add(title.time_ms);
            let mut seen = HashSet::new();
            for genre in genre_source
                .genres
                .iter()
                .map(|g| g.trim())
                .filter(|g| !g.is_empty())
            {
                let key = genre.to_lowercase();
                if seen.insert(key.clone()) {
                    let (label, time) = genres.entry(key).or_insert((genre, 0u64));
                    *label = (*label).min(genre);
                    *time = time.saturating_add(title.time_ms);
                }
            }
            stats.titles.push((meta, title));
        }
        stats.kinds = kinds
            .into_iter()
            .filter(|(kind, ms)| *kind != "Other" || *ms > 0)
            .collect();
        stats.genres = genres.into_values().filter(|(_, ms)| *ms > 0).collect();
        stats
            .genres
            .sort_by_key(|(genre, ms)| (std::cmp::Reverse(*ms), *genre));
        stats.genres.truncate(5);
        stats.titles.sort_by(|(a, left), (b, right)| {
            let rank = |t: &TitleStats| match sort {
                WatchSort::MostRewatched => (t.rewatches, t.time_ms),
                WatchSort::MostTimeWatched => (t.time_ms, t.rewatches),
            };
            rank(right)
                .cmp(&rank(left))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| a.id.cmp(&b.id))
        });
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{addon::Video, profiles::ProfileAvatarColor, sync};
    use chrono::TimeZone;

    fn date(year: i32, month: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, 5, 12, 0, 0)
            .single()
            .unwrap()
    }

    fn movie(plays: u32, position: f64) -> Entry {
        Entry {
            meta: Meta {
                kind: "movie".into(),
                id: "m".into(),
                name: "Movie".into(),
                genres: vec!["Drama".into(), " drama ".into()],
                ..Meta::default()
            },
            video_id: "m".into(),
            duration: 3600.,
            position,
            times_watched: plays,
            watched: position == 0. && plays > 0,
            last_stream: None,
            watch_periods: None,
            updated_at: date(2026, 3).timestamp_millis(),
        }
    }

    #[test]
    fn legacy_history_dates_only_latest_play_and_never_counts_credits_twice() {
        let mut entry = movie(3, 0.);
        entry.position = 3540.;
        assert_eq!(entry.total_ms(), 10_800_000);
        assert_eq!(entry.periods_at(entry.updated_at).month_ms, 3_600_000);
        entry.times_watched = 0;
        assert_eq!(entry.total_ms(), 3_600_000);
        entry.updated_at = 0;
        assert_eq!(
            entry.periods_at(date(2026, 3).timestamp_millis()),
            WatchPeriods::default()
        );
        let replay = movie(1, 900.);
        assert_eq!(replay.total_ms(), 4_500_000);
        assert_eq!(replay.periods_at(replay.updated_at).year_ms, 900_000);
        assert_eq!(movie(0, 6000.).total_ms(), 3_600_000);
    }

    #[test]
    fn repeated_saves_and_rewatches_span_months_and_years() {
        let mut data = Data::default();
        let mut record = |year, month, watched, position| {
            let mut e = movie(0, position);
            e.watched = watched;
            e.updated_at = date(year, month).timestamp_millis();
            data.record(e);
            data.history[0].periods_at(date(year, month).timestamp_millis())
        };
        record(2025, 12, false, 600.);
        record(2025, 12, false, 600.);
        let jan = record(2026, 1, true, 3500.);
        assert_eq!(
            jan,
            WatchPeriods {
                month_ms: 3_000_000,
                year_ms: 3_000_000
            }
        );
        assert_eq!(record(2026, 1, true, 3600.), jan);
        record(2026, 1, false, 120.);
        record(2026, 1, true, 3600.);
        let feb = record(2026, 2, false, 180.);
        assert_eq!(
            feb,
            WatchPeriods {
                month_ms: 180_000,
                year_ms: 6_780_000
            }
        );
        let stats = WatchStats::build(&data, date(2026, 3), WatchSort::MostRewatched);
        assert_eq!(stats.total_ms, 7_380_000);
        assert_eq!(
            stats.periods,
            WatchPeriods {
                month_ms: 0,
                year_ms: 6_780_000
            }
        );
        assert_eq!(stats.movies, 2);
        assert_eq!(stats.titles[0].1.rewatches, 1);
    }

    #[test]
    fn ranks_episode_replays_separately_from_full_runs_and_ignores_upcoming() {
        let show = Meta {
            kind: "series".into(),
            id: "m".into(),
            name: "Show".into(),
            genres: vec!["Drama".into(), "Crime".into()],
            videos: (1..=3)
                .map(|episode| Video {
                    id: format!("ep{episode}"),
                    season: 1,
                    episode,
                    released: Some(
                        if episode == 3 {
                            "2027-01-01"
                        } else {
                            "2025-01-01"
                        }
                        .into(),
                    ),
                    ..Video::default()
                })
                .collect(),
            ..Meta::default()
        };
        let mut data = Data::default();
        data.history.push(movie(2, 0.));
        for (id, times) in [("ep1", 3), ("ep2", 2)] {
            data.history.push(Entry {
                meta: show.clone(),
                video_id: id.into(),
                duration: 600.,
                ..movie(times, 0.)
            });
        }
        let now = date(2026, 3);
        let stats = WatchStats::build(&data, now, WatchSort::MostRewatched);
        assert_eq!(stats.titles.len(), 2);
        assert_eq!(stats.episodes, 5);
        assert_eq!(stats.titles[0].0.name, "Show");
        assert_eq!(stats.titles[0].1.rewatches, 3);
        assert_eq!(stats.titles[0].1.series_runs, Some(2));
        assert_eq!(stats.genres, [("Drama", 10_200_000), ("Crime", 3_000_000)]);
        assert_eq!(
            stats.kinds,
            [("Movies", 7_200_000), ("Series", 3_000_000), ("Anime", 0)]
        );
        let stats = WatchStats::build(&data, now, WatchSort::MostTimeWatched);
        assert_eq!(stats.titles[0].0.name, "Movie");
        let later = TitleStats::for_meta(&data, &show, date(2027, 3).date_naive()).unwrap();
        assert_eq!(later.series_runs, Some(0));
    }

    #[test]
    fn slim_synced_entries_use_saved_genres_and_latest_video_progress() {
        let mut data = Data::default();
        let mut entry = movie(1, 0.);
        entry.meta.kind = "anime".into();
        entry.meta.genres.clear();
        entry.meta.videos.push(Video {
            id: "m".into(),
            ..Video::default()
        });
        let mut saved = entry.meta.clone();
        saved.genres = vec!["Adventure".into()];
        saved.videos.clear();
        data.upsert_saved_meta(saved);
        let mut stale = entry.clone();
        stale.updated_at -= 1;
        stale.times_watched = 5;
        data.history = vec![stale, entry];
        let stats = WatchStats::build(&data, date(2026, 3), WatchSort::default());
        assert_eq!(stats.episodes, 1);
        assert_eq!(stats.movies, 0);
        assert_eq!(stats.kinds[2], ("Anime", 3_600_000));
        assert_eq!(stats.genres, [("Adventure", 3_600_000)]);
    }

    #[test]
    fn manual_completion_preserves_duration_and_uses_known_runtime() {
        let mut data = Data::default();
        let mut entry = movie(0, 120.);
        entry.meta.runtime = Some("1h 15m".into());
        let meta = entry.meta.clone();
        let ids = [entry.video_id.clone()];
        data.record(entry);
        data.set_videos_watched(&meta, &ids, true, date(2026, 3).timestamp_millis());
        assert_eq!(data.history[0].total_ms(), 3_600_000);
        data.history.clear();
        data.set_videos_watched(&meta, &ids, true, date(2026, 3).timestamp_millis());
        assert_eq!(data.history[0].total_ms(), 4_500_000);
        assert_eq!(runtime_ms("47 min"), Some(2_820_000));
        assert_eq!(runtime_ms("unknown"), None);
    }

    #[test]
    fn periods_round_trip_with_progress_and_obey_lww_tombstones_and_profile_switches() {
        let now = date(2026, 3);
        let mut source = Data::default();
        source.record(movie(1, 0.));
        source.record(movie(1, 600.));
        let json = serde_json::to_string(&sync::entry_to_record(&source.history[0])).unwrap();
        let mut record: sync::ProgressRecord = serde_json::from_str(&json).unwrap();
        let mut data = Data::default();
        let apply = |data: &mut Data, record| {
            sync::merge_remote(data, vec![record], vec![], vec![], vec![], vec![], vec![])
        };
        apply(&mut data, record.clone());
        let main = data.active_profile_id.clone();
        let guest = data
            .create_profile("Guest", ProfileAvatarColor::Ocean, false)
            .unwrap();
        data.switch_profile(&guest.id).unwrap();
        assert!(
            WatchStats::build(&data, now, WatchSort::default())
                .titles
                .is_empty()
        );
        data.switch_profile(&main).unwrap();
        let mut stale = record.clone();
        stale.updated_at_ms -= 1;
        stale.watch_periods = None;
        apply(&mut data, stale);
        let stats = WatchStats::build(&data, now, WatchSort::default());
        assert_eq!(stats.periods.month_ms, 4_200_000);
        record.updated_at_ms += 1;
        record.removed = true;
        apply(&mut data, record);
        assert_eq!(
            WatchStats::build(&data, now, WatchSort::default()).total_ms,
            0
        );
    }
}
