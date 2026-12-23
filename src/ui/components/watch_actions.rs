use crate::{
    Session,
    addon::{Meta, Video},
    store::{Data, WatchLaterTransition, released_episodes},
};
use std::collections::{HashMap, HashSet};

#[derive(Default, Clone, Copy)]
pub struct TitleHistoryAgg {
    pub last_hist: Option<usize>,
    pub times_watched: u32,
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

pub struct HistoryIndex<'a> {
    watched_videos: HashSet<(&'a str, &'a str)>,
    in_progress_videos: HashSet<(&'a str, &'a str)>,
    library_series: HashMap<(&'a str, &'a str), &'a Meta>,
    title_agg: HashMap<(&'a str, &'a str), TitleHistoryAgg>,
    today: chrono::NaiveDate,
}

impl<'a> HistoryIndex<'a> {
    pub fn build(data: &'a Data) -> Self {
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
            let add_times = if h.times_watched > 0 {
                h.times_watched
            } else if h.watched {
                1
            } else {
                0
            };
            agg.times_watched = agg.times_watched.saturating_add(add_times);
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
            today: chrono::Utc::now().date_naive(),
        }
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

    pub fn is_meta_watched(&self, meta: &Meta) -> bool {
        let today = chrono::Utc::now().date_naive();
        is_meta_watched_canonical(
            meta,
            today,
            |kind, vid| self.data.is_video_watched(kind, vid),
            |kind, vid| {
                self.data
                    .history_entry(kind, vid)
                    .is_some_and(|e| !e.watched && e.position > 0.0)
            },
            |kind, id| self.data.saved_meta(kind, id),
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
                    "Following · Added to Calendar.".to_owned()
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
        self.sync_now(true);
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
        if transition != WatchLaterTransition::None {
            self.sync_now(true);
        } else {
            self.push_records_to_sync(records);
        }
        let toast = match transition {
            WatchLaterTransition::RemovedCompletedMovie => {
                "Marked watched · Removed from Watch Later.".to_owned()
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
        let today = chrono::Utc::now().date_naive();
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
        let today = chrono::Utc::now().date_naive();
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
