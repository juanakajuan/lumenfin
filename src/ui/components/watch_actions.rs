use crate::{
    Session,
    addon::{Meta, Video},
    store::{Data, EpisodeWatchState, WatchLaterTransition, released_episodes},
};
use std::collections::{HashMap, HashSet};

#[derive(Default, Clone, Copy)]
pub struct TitleHistoryAgg {
    pub last_hist: Option<usize>,
    pub progress: Option<f32>,
}

fn is_episodes_meta_watched(
    kind: &str,
    videos: &[Video],
    today: chrono::NaiveDate,
    is_video_watched: impl Fn(&str, &str) -> bool,
    is_video_in_progress: impl Fn(&str, &str) -> bool,
) -> bool {
    if videos.iter().any(|v| is_video_in_progress(kind, &v.id)) {
        return false;
    }
    let released = released_episodes(videos, today);
    !released.is_empty() && released.iter().all(|v| is_video_watched(kind, &v.id))
}

fn is_meta_watched_canonical<'s>(
    meta: &Meta,
    today: chrono::NaiveDate,
    is_video_watched: impl Fn(&str, &str) -> bool,
    is_video_in_progress: impl Fn(&str, &str) -> bool,
    saved_series_meta: impl Fn(&str, &str) -> Option<&'s Meta>,
) -> bool {
    if !meta.videos.is_empty() {
        return is_episodes_meta_watched(
            &meta.kind,
            &meta.videos,
            today,
            is_video_watched,
            is_video_in_progress,
        );
    }
    if meta.kind == "series" {
        if let Some(saved) =
            saved_series_meta(&meta.kind, &meta.id).filter(|m| !m.videos.is_empty())
        {
            return is_episodes_meta_watched(
                &saved.kind,
                &saved.videos,
                today,
                is_video_watched,
                is_video_in_progress,
            );
        }
        return false;
    }
    is_video_watched(&meta.kind, meta.video_id())
}

struct WatchedCandidate<'a> {
    best_meta: &'a Meta,
    fallback_name: Option<&'a str>,
    fallback_poster: Option<&'a str>,
    fallback_background: Option<&'a str>,
    has_watched: bool,
    last_watched_at: i64,
    first_watched_idx: usize,
}

fn non_blank(s: Option<&str>) -> Option<&str> {
    s.filter(|v| !v.trim().is_empty())
}

pub struct HistoryIndex<'a> {
    watched_videos: HashSet<(&'a str, &'a str)>,
    in_progress_videos: HashSet<(&'a str, &'a str)>,
    library_series: HashMap<(&'a str, &'a str), &'a Meta>,
    title_agg: HashMap<(&'a str, &'a str), TitleHistoryAgg>,
    today: chrono::NaiveDate,
}

impl<'a> HistoryIndex<'a> {
    pub fn build(data: &'a Data) -> Self {
        Self::build_on(data, chrono::Local::now().date_naive())
    }

    pub fn build_on(data: &'a Data, today: chrono::NaiveDate) -> Self {
        let mut watched_videos = HashSet::with_capacity(data.history.len());
        let mut in_progress_videos = HashSet::new();
        let mut title_agg: HashMap<(&'a str, &'a str), TitleHistoryAgg> = HashMap::new();
        for (idx, h) in data.history.iter().enumerate() {
            let vid_key = (h.meta.kind.as_str(), h.video_id.as_str());
            if h.watched {
                watched_videos.insert(vid_key);
            } else if h.position > 0.0 {
                in_progress_videos.insert(vid_key);
            }
            let agg = title_agg
                .entry((h.meta.kind.as_str(), h.meta.id.as_str()))
                .or_default();
            if agg.last_hist.is_none() {
                agg.last_hist = Some(idx);
            }
            if agg.progress.is_none() && !h.watched && h.duration > 0.0 {
                agg.progress = Some((h.position / h.duration) as f32);
            }
        }
        let mut library_series = HashMap::new();
        for m in data.saved_metas.values() {
            if !m.videos.is_empty() {
                library_series
                    .entry((m.kind.as_str(), m.id.as_str()))
                    .or_insert(m);
            }
        }
        Self {
            watched_videos,
            in_progress_videos,
            library_series,
            title_agg,
            today,
        }
    }

    fn watched_candidates(&self, data: &'a Data) -> impl Iterator<Item = WatchedCandidate<'a>> {
        let mut by_title: HashMap<(&'a str, &'a str), WatchedCandidate<'a>> = HashMap::new();
        for (idx, entry) in data.history.iter().enumerate() {
            let key = (entry.meta.kind.as_str(), entry.meta.id.as_str());
            let cand = by_title.entry(key).or_insert_with(|| {
                let saved = data.saved_meta(key.0, key.1);
                WatchedCandidate {
                    best_meta: saved.unwrap_or(&entry.meta),
                    fallback_name: saved.and_then(|m| non_blank(Some(&m.name))),
                    fallback_poster: saved.and_then(|m| non_blank(m.poster.as_deref())),
                    fallback_background: saved.and_then(|m| non_blank(m.background.as_deref())),
                    has_watched: false,
                    last_watched_at: i64::MIN,
                    first_watched_idx: usize::MAX,
                }
            });
            if entry.meta.videos.len() > cand.best_meta.videos.len() {
                cand.best_meta = &entry.meta;
            }
            if cand.fallback_name.is_none() {
                cand.fallback_name = non_blank(Some(entry.meta.name.as_str()));
            }
            if cand.fallback_poster.is_none() {
                cand.fallback_poster = non_blank(entry.meta.poster.as_deref());
            }
            if cand.fallback_background.is_none() {
                cand.fallback_background = non_blank(entry.meta.background.as_deref());
            }
            if entry.watched {
                cand.has_watched = true;
                if entry.updated_at > cand.last_watched_at {
                    cand.last_watched_at = entry.updated_at;
                }
                if idx < cand.first_watched_idx {
                    cand.first_watched_idx = idx;
                }
            }
        }

        by_title.into_iter().filter_map(|((kind, id), cand)| {
            (cand.has_watched
                && self.title_agg(kind, id).progress.is_none()
                && self.is_meta_watched(cand.best_meta))
            .then_some(cand)
        })
    }

    pub fn watched_count(&self, data: &'a Data) -> usize {
        self.watched_candidates(data).count()
    }

    pub fn watched_metas(&self, data: &'a Data) -> Vec<Meta> {
        let mut watched: Vec<_> = self
            .watched_candidates(data)
            .map(|cand| {
                let mut meta = cand.best_meta.clone();
                if meta.name.trim().is_empty()
                    && let Some(name) = cand.fallback_name
                {
                    meta.name = name.to_owned();
                }
                if non_blank(meta.poster.as_deref()).is_none()
                    && let Some(poster) = cand.fallback_poster
                {
                    meta.poster = Some(poster.to_owned());
                }
                if non_blank(meta.background.as_deref()).is_none()
                    && let Some(bg) = cand.fallback_background
                {
                    meta.background = Some(bg.to_owned());
                }
                (cand.last_watched_at, cand.first_watched_idx, meta)
            })
            .collect();

        watched.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.kind.cmp(&b.2.kind))
                .then_with(|| a.2.id.cmp(&b.2.id))
        });
        watched.into_iter().map(|(_, _, m)| m).collect()
    }

    pub fn title_agg(&self, kind: &str, id: &str) -> TitleHistoryAgg {
        self.title_agg.get(&(kind, id)).copied().unwrap_or_default()
    }

    pub fn is_meta_watched(&self, meta: &Meta) -> bool {
        is_meta_watched_canonical(
            meta,
            self.today,
            |kind, vid| self.watched_videos.contains(&(kind, vid)),
            |kind, vid| self.in_progress_videos.contains(&(kind, vid)),
            |kind, id| self.library_series.get(&(kind, id)).copied(),
        )
    }
}

pub(crate) struct BoardHistoryCache {
    pub(crate) data_rev: u64,
    pub(crate) today: chrono::NaiveDate,
    pub(crate) continue_watching_indices: Vec<usize>,
    watched_videos: HashSet<(String, String)>,
    in_progress_videos: HashSet<(String, String)>,
    watched_saved_series: HashSet<(String, String)>,
}

impl BoardHistoryCache {
    pub(crate) fn build(data: &Data, data_rev: u64, today: chrono::NaiveDate) -> Self {
        let index = HistoryIndex::build_on(data, today);
        let watched_videos = index
            .watched_videos
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let in_progress_videos = index
            .in_progress_videos
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let mut watched_saved_series = HashSet::new();
        for ((kind, id), meta) in &index.library_series {
            if index.is_meta_watched(meta) {
                watched_saved_series.insert(((*kind).to_owned(), (*id).to_owned()));
            }
        }
        let mut seen: HashSet<(&str, &str)> = HashSet::new();
        let continue_watching_indices = data
            .history
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.watched && seen.insert((e.meta.kind.as_str(), e.meta.id.as_str())))
            .map(|(idx, _)| idx)
            .take(16)
            .collect();
        Self {
            data_rev,
            today,
            continue_watching_indices,
            watched_videos,
            in_progress_videos,
            watched_saved_series,
        }
    }

    pub(crate) fn has_continue_watching(&self) -> bool {
        !self.continue_watching_indices.is_empty()
    }

    pub(crate) fn is_meta_watched(&self, meta: &Meta) -> bool {
        if !meta.videos.is_empty() {
            return is_episodes_meta_watched(
                &meta.kind,
                &meta.videos,
                self.today,
                |kind, vid| {
                    self.watched_videos
                        .contains(&(kind.to_owned(), vid.to_owned()))
                },
                |kind, vid| {
                    self.in_progress_videos
                        .contains(&(kind.to_owned(), vid.to_owned()))
                },
            );
        }
        if meta.kind == "series" {
            return self
                .watched_saved_series
                .contains(&(meta.kind.clone(), meta.id.clone()));
        }
        self.watched_videos
            .contains(&(meta.kind.clone(), meta.video_id().to_owned()))
    }
}

impl Session {
    pub fn is_in_list(&self, list_id: &str, m: &Meta) -> bool {
        self.data.is_in_list(list_id, &m.kind, &m.id)
    }

    pub fn is_in_watch_later(&self, m: &Meta) -> bool {
        self.data.is_in_watch_later(&m.kind, &m.id)
    }

    pub fn is_following(&self, m: &Meta) -> bool {
        self.data.is_following(&m.kind, &m.id)
    }

    pub fn is_in_favorites(&self, m: &Meta) -> bool {
        self.data.is_in_favorites(&m.kind, &m.id)
    }

    pub fn is_video_watched(&self, kind: &str, video_id: &str) -> bool {
        self.data.is_video_watched(kind, video_id)
    }

    pub fn is_meta_watched_with_states(
        &self,
        meta: &Meta,
        today: chrono::NaiveDate,
        watch_states: &HashMap<String, EpisodeWatchState>,
    ) -> bool {
        is_meta_watched_canonical(
            meta,
            today,
            |_, vid| {
                watch_states
                    .get(vid)
                    .copied()
                    .is_some_and(EpisodeWatchState::is_watched)
            },
            |_, vid| {
                watch_states
                    .get(vid)
                    .is_some_and(|s| matches!(s, EpisodeWatchState::InProgress { .. }))
            },
            |kind, id| self.data.saved_meta(kind, id),
        )
    }

    pub fn is_meta_watched(&self, meta: &Meta) -> bool {
        let today = chrono::Local::now().date_naive();
        if meta.videos.is_empty() && meta.kind != "series" {
            return self.data.is_video_watched(&meta.kind, meta.video_id());
        }
        let effective_videos: &[Video] = if !meta.videos.is_empty() {
            &meta.videos
        } else if let Some(saved) = self
            .data
            .saved_meta(&meta.kind, &meta.id)
            .filter(|m| !m.videos.is_empty())
        {
            &saved.videos
        } else {
            return false;
        };
        let target_ids: HashSet<&str> = effective_videos.iter().map(|v| v.id.as_str()).collect();
        let mut first_seen: HashMap<&str, (bool, bool)> = HashMap::with_capacity(target_ids.len());
        for entry in &self.data.history {
            if entry.meta.kind == meta.kind
                && let Some(&vid) = target_ids.get(entry.video_id.as_str())
            {
                first_seen
                    .entry(vid)
                    .or_insert((entry.watched, !entry.watched && entry.position > 0.0));
            }
        }
        is_episodes_meta_watched(
            &meta.kind,
            effective_videos,
            today,
            |_, vid| first_seen.get(vid).is_some_and(|&(watched, _)| watched),
            |_, vid| {
                first_seen
                    .get(vid)
                    .is_some_and(|&(_, in_progress)| in_progress)
            },
        )
    }

    pub fn toggle_list_item(&mut self, list_id: &str, meta: Meta) {
        let now = chrono::Utc::now().timestamp_millis();
        let added = self.data.toggle_list_item(list_id, meta, now);
        if list_id == crate::store::LIST_FOLLOWING {
            self.calendar_fetched = false;
        }
        let toast = match list_id {
            crate::store::LIST_WATCH_LATER => {
                if added {
                    "Added to Watch Later.".to_owned()
                } else {
                    "Removed from Watch Later.".to_owned()
                }
            }
            crate::store::LIST_FOLLOWING => {
                if added {
                    "Now following on Calendar.".to_owned()
                } else {
                    "Unfollowed.".to_owned()
                }
            }
            crate::store::LIST_FAVORITES => {
                if added {
                    "Added to Favorites.".to_owned()
                } else {
                    "Removed from Favorites.".to_owned()
                }
            }
            other => {
                let list_name = self
                    .data
                    .custom_list_by_id(other)
                    .map(|l| l.name.clone())
                    .unwrap_or_else(|| "List".to_owned());
                if added {
                    format!("Added to {list_name}.")
                } else {
                    format!("Removed from {list_name}.")
                }
            }
        };
        self.show_toast(toast);
        self.save();
        self.sync_lists_now();
    }

    pub fn toggle_watch_later(&mut self, meta: Meta) {
        self.toggle_list_item(crate::store::LIST_WATCH_LATER, meta);
    }

    pub fn toggle_following(&mut self, meta: Meta) {
        self.toggle_list_item(crate::store::LIST_FOLLOWING, meta);
    }

    pub fn toggle_favorites(&mut self, meta: Meta) {
        self.toggle_list_item(crate::store::LIST_FAVORITES, meta);
    }

    fn sync_playing_watched(&mut self, kind: &str, video_ids: &[String], watched: bool) {
        if let Some(playing) = self.playing.as_mut()
            && playing.meta.kind == kind
            && video_ids.iter().any(|vid| vid == &playing.video_id)
        {
            playing.watched = watched;
            self.playing_auto_watch = if watched {
                crate::AutoWatchState::Marked
            } else {
                crate::AutoWatchState::Suppressed
            };
        }
    }

    fn apply_watched_batch(
        &mut self,
        meta: &Meta,
        video_ids: &[String],
        watched: bool,
        default_toast: String,
    ) {
        let now = chrono::Utc::now().timestamp_millis();
        let records = self.data.set_videos_watched(meta, video_ids, watched, now);
        self.sync_playing_watched(&meta.kind, video_ids, watched);
        let transition = if watched {
            self.data
                .apply_watch_later_auto_transition(meta, true, true, now)
        } else {
            WatchLaterTransition::None
        };
        if transition == WatchLaterTransition::MovedSeriesToFollowing {
            self.calendar_fetched = false;
        }
        self.push_records_to_sync(records);
        if transition != WatchLaterTransition::None {
            self.sync_lists_now();
        }
        let toast = match transition {
            WatchLaterTransition::RemovedCompletedMovie => {
                "Marked as watched and removed from Watch Later.".to_owned()
            }
            WatchLaterTransition::MovedSeriesToFollowing => {
                "Moved from Watch Later to Following.".to_owned()
            }
            WatchLaterTransition::None => default_toast,
        };
        self.show_toast(toast);
        self.save();
    }

    pub fn toggle_watched(&mut self, meta: Meta, video_id: String) {
        let watched = !self.data.is_video_watched(&meta.kind, &video_id);
        let default_toast = if watched {
            "Marked as watched."
        } else {
            "Marked as unwatched."
        }
        .to_owned();
        self.apply_watched_batch(&meta, &[video_id], watched, default_toast);
    }

    pub fn toggle_season_watched(&mut self, meta: Meta, season: u32) {
        let season_videos: Vec<Video> = meta
            .videos
            .iter()
            .filter(|v| v.season == season)
            .cloned()
            .collect();
        let today = chrono::Local::now().date_naive();
        let released: Vec<String> = released_episodes(&season_videos, today)
            .into_iter()
            .map(|v| v.id.clone())
            .collect();
        if released.is_empty() {
            return;
        }
        let watched = !released
            .iter()
            .all(|vid| self.data.is_video_watched(&meta.kind, vid));
        let label = if season == 0 {
            "Specials".to_owned()
        } else {
            format!("Season {season}")
        };
        let default_toast = if watched {
            format!("Marked {label} as watched.")
        } else {
            format!("Marked {label} as unwatched.")
        };
        self.apply_watched_batch(&meta, &released, watched, default_toast);
    }

    pub fn toggle_series_watched(&mut self, meta: Meta) {
        let videos: Vec<Video> = if !meta.videos.is_empty() {
            meta.videos.clone()
        } else if let Some(saved) = self
            .data
            .saved_meta(&meta.kind, &meta.id)
            .filter(|m| !m.videos.is_empty())
        {
            saved.videos.clone()
        } else {
            let vid = meta.video_id().to_owned();
            self.toggle_watched(meta, vid);
            return;
        };
        let today = chrono::Local::now().date_naive();
        let released: Vec<String> = released_episodes(&videos, today)
            .into_iter()
            .map(|v| v.id.clone())
            .collect();
        if released.is_empty() {
            return;
        }
        let watched = !released
            .iter()
            .all(|vid| self.data.is_video_watched(&meta.kind, vid));
        let default_toast = if watched {
            "Marked all episodes as watched."
        } else {
            "Marked series as unwatched."
        }
        .to_owned();
        self.apply_watched_batch(&meta, &released, watched, default_toast);
    }
}

#[cfg(test)]
mod tests {
    use super::HistoryIndex;
    use crate::{
        addon::{Meta, Video},
        store::{Data, Entry},
    };
    use chrono::NaiveDate;
    use std::path::PathBuf;

    fn watched_with_count_check<'a>(idx: &HistoryIndex<'a>, data: &'a Data) -> Vec<Meta> {
        let metas = idx.watched_metas(data);
        assert_eq!(idx.watched_count(data), metas.len());
        metas
    }

    fn make_entry(
        meta: Meta,
        video_id: &str,
        watched: bool,
        position: f64,
        duration: f64,
        updated_at: i64,
    ) -> Entry {
        Entry {
            meta,
            video_id: video_id.into(),
            position,
            duration,
            watched,
            times_watched: u32::from(watched),
            watch_periods: None,
            last_stream: None,
            updated_at,
        }
    }

    fn episode(id: &str, season: u32, ep: u32, released: &str) -> Video {
        Video {
            id: id.into(),
            title: format!("Ep {ep}"),
            season,
            episode: ep,
            released: Some(released.into()),
            ..Default::default()
        }
    }

    #[test]
    fn watched_metas_movies_filter_watched_only_without_saved_meta() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut data = Data::default();

        let done = Meta {
            id: "tt_done".into(),
            kind: "movie".into(),
            name: "Done Movie".into(),
            poster: Some("https://img.example/done.jpg".into()),
            ..Default::default()
        };
        let in_prog = Meta {
            id: "tt_prog".into(),
            kind: "movie".into(),
            name: "In Progress".into(),
            ..Default::default()
        };
        let unwatched = Meta {
            id: "tt_un".into(),
            kind: "movie".into(),
            name: "Unwatched".into(),
            ..Default::default()
        };
        data.history
            .push(make_entry(done, "tt_done", true, 0.0, 5400.0, 200));
        data.history
            .push(make_entry(in_prog, "tt_prog", false, 300.0, 5400.0, 300));
        data.history
            .push(make_entry(unwatched, "tt_un", false, 0.0, 5400.0, 400));

        let idx = HistoryIndex::build_on(&data, today);
        let ids: Vec<String> = watched_with_count_check(&idx, &data)
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, vec!["tt_done"]);

        data.history.clear();
        let idx = HistoryIndex::build_on(&data, today);
        assert!(watched_with_count_check(&idx, &data).is_empty());
    }

    #[test]
    fn watched_metas_series_respects_released_and_in_progress_episodes() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let future_today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let mut data = Data::default();

        let ep1 = episode("tt_s1:1:1", 1, 1, "2026-05-01");
        let ep2 = episode("tt_s1:1:2", 1, 2, "2026-05-15");
        let ep3_future = episode("tt_s1:1:3", 1, 3, "2026-06-10");
        let series_only_in_history = Meta {
            id: "tt_s1".into(),
            kind: "series".into(),
            name: "History Only Series".into(),
            videos: vec![ep1, ep2, ep3_future],
            ..Default::default()
        };
        data.history.push(make_entry(
            series_only_in_history,
            "tt_s1:1:2",
            true,
            0.0,
            1800.0,
            500,
        ));
        data.history.push(make_entry(
            Meta {
                id: "tt_s1".into(),
                kind: "series".into(),
                ..Default::default()
            },
            "tt_s1:1:1",
            true,
            0.0,
            1800.0,
            100,
        ));

        let idx = HistoryIndex::build_on(&data, today);
        let ids: Vec<String> = watched_with_count_check(&idx, &data)
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, vec!["tt_s1"]);

        let idx_later = HistoryIndex::build_on(&data, future_today);
        assert!(watched_with_count_check(&idx_later, &data).is_empty());

        let mut incomplete = Data::default();
        let s2 = Meta {
            id: "tt_s2".into(),
            kind: "series".into(),
            name: "Incomplete".into(),
            videos: vec![
                episode("tt_s2:1:1", 1, 1, "2026-05-01"),
                episode("tt_s2:1:2", 1, 2, "2026-05-10"),
            ],
            ..Default::default()
        };
        incomplete.upsert_saved_meta(s2.clone());
        incomplete
            .history
            .push(make_entry(s2, "tt_s2:1:1", true, 0.0, 1800.0, 100));
        let idx = HistoryIndex::build_on(&incomplete, today);
        assert!(watched_with_count_check(&idx, &incomplete).is_empty());

        let mut with_prog = incomplete;
        let s2_ep2 = with_prog.saved_meta("series", "tt_s2").unwrap().clone();
        with_prog
            .history
            .push(make_entry(s2_ep2, "tt_s2:1:2", false, 120.0, 1800.0, 200));
        let idx = HistoryIndex::build_on(&with_prog, today);
        assert!(watched_with_count_check(&idx, &with_prog).is_empty());

        let mut done_with_in_prog_future = Data::default();
        let s3 = Meta {
            id: "tt_s3".into(),
            kind: "series".into(),
            name: "Rewatching".into(),
            videos: vec![
                episode("tt_s3:1:1", 1, 1, "2026-05-01"),
                episode("tt_s3:1:2", 1, 2, "2026-06-20"),
            ],
            ..Default::default()
        };
        done_with_in_prog_future.history.push(make_entry(
            s3.clone(),
            "tt_s3:1:1",
            true,
            0.0,
            1800.0,
            100,
        ));
        done_with_in_prog_future.history.push(make_entry(
            s3,
            "tt_s3:1:2",
            false,
            60.0,
            1800.0,
            150,
        ));
        let idx = HistoryIndex::build_on(&done_with_in_prog_future, today);
        assert!(watched_with_count_check(&idx, &done_with_in_prog_future).is_empty());
    }

    #[test]
    fn watched_metas_orders_by_updated_at_and_falls_back_to_history_order() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut data = Data::default();

        let m = |id: &str| Meta {
            id: id.into(),
            kind: "movie".into(),
            name: id.into(),
            ..Default::default()
        };
        data.history.push(make_entry(
            m("tt_old_ts"),
            "tt_old_ts",
            true,
            0.0,
            100.0,
            100,
        ));
        data.history.push(make_entry(
            m("tt_new_ts"),
            "tt_new_ts",
            true,
            0.0,
            100.0,
            500,
        ));
        data.history.push(make_entry(
            m("tt_legacy_first"),
            "tt_legacy_first",
            true,
            0.0,
            100.0,
            0,
        ));
        data.history.push(make_entry(
            m("tt_legacy_second"),
            "tt_legacy_second",
            true,
            0.0,
            100.0,
            0,
        ));

        let idx = HistoryIndex::build_on(&data, today);
        let ids: Vec<String> = watched_with_count_check(&idx, &data)
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(
            ids,
            vec![
                "tt_new_ts",
                "tt_old_ts",
                "tt_legacy_first",
                "tt_legacy_second"
            ]
        );
    }

    #[test]
    fn watched_metas_fills_missing_metadata_and_includes_local_movies() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut data = Data::default();

        data.upsert_saved_meta(Meta {
            id: "tt_saved".into(),
            kind: "movie".into(),
            name: "From Saved".into(),
            poster: Some("https://img.example/saved.jpg".into()),
            ..Default::default()
        });
        data.history.push(make_entry(
            Meta {
                id: "tt_saved".into(),
                kind: "movie".into(),
                name: "".into(),
                poster: None,
                ..Default::default()
            },
            "tt_saved",
            true,
            0.0,
            100.0,
            300,
        ));

        data.history.push(make_entry(
            Meta {
                id: "tt_sibling".into(),
                kind: "movie".into(),
                name: "   ".into(),
                poster: None,
                ..Default::default()
            },
            "tt_sibling",
            true,
            0.0,
            100.0,
            200,
        ));
        data.history.push(make_entry(
            Meta {
                id: "tt_sibling".into(),
                kind: "movie".into(),
                name: "From Sibling".into(),
                poster: Some("https://img.example/sibling.jpg".into()),
                ..Default::default()
            },
            "tt_sibling",
            false,
            0.0,
            0.0,
            100,
        ));

        data.history.push(make_entry(
            Meta {
                id: "file:///tmp/watched.mkv".into(),
                kind: "local".into(),
                name: "watched.mkv".into(),
                local: Some(PathBuf::from("/tmp/watched.mkv")),
                ..Default::default()
            },
            "file:///tmp/watched.mkv",
            true,
            0.0,
            100.0,
            100,
        ));

        let idx = HistoryIndex::build_on(&data, today);
        let metas = watched_with_count_check(&idx, &data);
        assert_eq!(metas.len(), 3);
        assert_eq!(metas[0].id, "tt_saved");
        assert_eq!(metas[0].name, "From Saved");
        assert_eq!(
            metas[0].poster.as_deref(),
            Some("https://img.example/saved.jpg")
        );
        assert_eq!(metas[1].id, "tt_sibling");
        assert_eq!(metas[1].name, "From Sibling");
        assert_eq!(
            metas[1].poster.as_deref(),
            Some("https://img.example/sibling.jpg")
        );
        assert_eq!(metas[2].id, "file:///tmp/watched.mkv");
    }

    #[test]
    fn board_history_cache_matches_history_index_and_deduplicates_continue_watching() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let mut data = Data::default();
        let watched_movie = Meta {
            id: "tt1".into(),
            kind: "movie".into(),
            name: "Watched Movie".into(),
            ..Default::default()
        };
        let cw_movie = Meta {
            id: "tt2".into(),
            kind: "movie".into(),
            name: "In Progress Movie".into(),
            ..Default::default()
        };
        let series_with_eps = Meta {
            id: "tt3".into(),
            kind: "series".into(),
            name: "Watched Show".into(),
            videos: vec![Video {
                id: "tt3:1:1".into(),
                title: "Ep 1".into(),
                season: 1,
                episode: 1,
                released: Some("2026-06-01T00:00:00.000Z".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        data.saved_metas
            .insert("series:tt3".into(), series_with_eps.clone());
        data.history.push(make_entry(
            cw_movie.clone(),
            "tt2",
            false,
            120.0,
            600.0,
            300,
        ));
        data.history
            .push(make_entry(cw_movie.clone(), "tt2", false, 60.0, 600.0, 200));
        data.history.push(make_entry(
            watched_movie.clone(),
            "tt1",
            true,
            0.0,
            600.0,
            150,
        ));
        data.history.push(make_entry(
            Meta {
                id: "tt3".into(),
                kind: "series".into(),
                name: "Watched Show".into(),
                ..Default::default()
            },
            "tt3:1:1",
            true,
            0.0,
            1800.0,
            100,
        ));

        let idx = HistoryIndex::build_on(&data, today);
        let cache = super::BoardHistoryCache::build(&data, 7, today);
        assert_eq!(cache.data_rev, 7);
        assert!(cache.has_continue_watching());
        assert_eq!(cache.continue_watching_indices, vec![0]);

        let series_stub = Meta {
            id: "tt3".into(),
            kind: "series".into(),
            name: "Watched Show".into(),
            ..Default::default()
        };
        for meta in [&watched_movie, &cw_movie, &series_with_eps, &series_stub] {
            assert_eq!(cache.is_meta_watched(meta), idx.is_meta_watched(meta));
        }
        assert!(cache.is_meta_watched(&watched_movie));
        assert!(!cache.is_meta_watched(&cw_movie));
        assert!(cache.is_meta_watched(&series_stub));
    }
}
