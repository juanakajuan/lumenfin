use super::types::{
    LibraryRecord, ListItemRecord, ListRecord, MergeSummary, ProgressRecord, PushAck,
    PushBatchFailure, PushPayload, RatingRecord, ReleaseNotificationRecord, progress_sync_key,
};
use crate::{
    addon::Meta,
    store::{
        CustomList, Data, Entry, ListMembership, ReleaseNotificationState, TitleRating,
        classify_legacy_library_target, is_builtin_list_id, library_key, list_item_key,
    },
};
use std::collections::{HashMap, HashSet};
use url::Url;

fn secs_to_ms(secs: f64) -> u64 {
    if !secs.is_finite() || secs <= 0.0 {
        0
    } else {
        (secs * 1000.0).round().min(u64::MAX as f64) as u64
    }
}

fn sanitize_poster(poster: Option<String>) -> Option<String> {
    poster.filter(|s| {
        Url::parse(s).is_ok_and(|u| {
            u.scheme() == "https" || (u.scheme() == "http" && crate::http::is_loopback_url(&u))
        })
    })
}

pub fn entry_to_record(entry: &Entry) -> ProgressRecord {
    let meta_id = if entry.meta.id.is_empty() {
        entry.video_id.clone()
    } else {
        entry.meta.id.clone()
    };
    ProgressRecord {
        kind: entry.meta.kind.clone(),
        meta_id,
        video_id: entry.video_id.clone(),
        title: entry.meta.name.clone(),
        poster: entry.meta.poster.clone(),
        position_ms: secs_to_ms(entry.position),
        duration_ms: if entry.watched && entry.duration == 0.0 {
            entry.runtime_ms()
        } else {
            secs_to_ms(entry.duration)
        },
        watched: entry.watched,
        times_watched: entry.times_watched,
        watch_periods: entry.watch_periods,
        updated_at_ms: entry.updated_at,
        removed: false,
    }
}

fn resolve_title_and_poster(data: &Data, kind: &str, meta_id: &str) -> (String, Option<String>) {
    if let Some(meta) = data.saved_meta(kind, meta_id) {
        (meta.name.clone(), meta.poster.clone())
    } else if let Some(entry) = data
        .history
        .iter()
        .find(|e| e.meta.kind == kind && e.meta.id == meta_id)
    {
        (entry.meta.name.clone(), entry.meta.poster.clone())
    } else {
        (String::new(), None)
    }
}

pub fn build_lists_push_payload(data: &Data) -> (Vec<ListRecord>, Vec<ListItemRecord>) {
    let lists = data
        .custom_lists
        .iter()
        .filter(|list| !list.id.is_empty() && !is_builtin_list_id(&list.id))
        .map(|list| ListRecord {
            id: list.id.clone(),
            name: list.name.clone(),
            position: list.position,
            removed: list.removed,
            updated_at_ms: list.updated_at_ms,
        })
        .collect();

    let list_items = data
        .list_items
        .values()
        .filter(|item| {
            !item.list_id.is_empty()
                && !item.kind.is_empty()
                && item.kind != "local"
                && !item.meta_id.is_empty()
        })
        .map(|item| {
            let (title, poster) = if item.removed {
                (String::new(), None)
            } else {
                resolve_title_and_poster(data, &item.kind, &item.meta_id)
            };
            ListItemRecord {
                list_id: item.list_id.clone(),
                kind: item.kind.clone(),
                meta_id: item.meta_id.clone(),
                title,
                poster,
                removed: item.removed,
                updated_at_ms: item.updated_at_ms,
            }
        })
        .collect();

    (lists, list_items)
}

pub fn build_release_notifications_push_payload(data: &Data) -> Vec<ReleaseNotificationRecord> {
    let mut records = Vec::new();
    for state in data.release_notification_states.values() {
        if state.kind.is_empty() || state.kind == "local" || state.meta_id.is_empty() {
            continue;
        }
        let (title, poster) = if state.removed {
            (String::new(), None)
        } else {
            resolve_title_and_poster(data, &state.kind, &state.meta_id)
        };
        records.push(ReleaseNotificationRecord {
            kind: state.kind.clone(),
            meta_id: state.meta_id.clone(),
            title,
            poster,
            removed: state.removed,
            updated_at_ms: state.updated_at_ms,
        });
    }
    for key in &data.release_notifications {
        if data.release_notification_states.contains_key(key) {
            continue;
        }
        let Some((kind, meta_id)) = key.split_once(':') else {
            continue;
        };
        if kind.is_empty() || kind == "local" || meta_id.is_empty() {
            continue;
        }
        let (title, poster) = resolve_title_and_poster(data, kind, meta_id);
        records.push(ReleaseNotificationRecord {
            kind: kind.to_owned(),
            meta_id: meta_id.to_owned(),
            title,
            poster,
            removed: false,
            updated_at_ms: 0,
        });
    }
    records
}

pub fn build_ratings_push_payload(data: &Data) -> Vec<RatingRecord> {
    data.ratings
        .values()
        .filter(|rating| {
            !rating.kind.is_empty() && rating.kind != "local" && !rating.meta_id.is_empty()
        })
        .map(|rating| {
            let (title, poster) = if rating.stars.is_some() {
                resolve_title_and_poster(data, &rating.kind, &rating.meta_id)
            } else {
                (String::new(), None)
            };
            RatingRecord {
                kind: rating.kind.clone(),
                meta_id: rating.meta_id.clone(),
                title,
                poster,
                stars: rating.stars,
                updated_at_ms: rating.rated_at_ms,
            }
        })
        .collect()
}

pub fn build_pending_lists_push_payload(data: &Data) -> (Vec<ListRecord>, Vec<ListItemRecord>) {
    let mut lists = Vec::with_capacity(data.pending_sync.lists.len());
    for list_id in &data.pending_sync.lists {
        if list_id.is_empty() || is_builtin_list_id(list_id) {
            continue;
        }
        if let Some(list) = data.custom_lists.iter().find(|l| &l.id == list_id) {
            lists.push(ListRecord {
                id: list.id.clone(),
                name: list.name.clone(),
                position: list.position,
                removed: list.removed,
                updated_at_ms: list.updated_at_ms,
            });
        }
    }

    let mut list_items = Vec::with_capacity(data.pending_sync.list_items.len());
    for key in &data.pending_sync.list_items {
        let Some(item) = data.list_items.get(key) else {
            continue;
        };
        if item.list_id.is_empty()
            || item.kind.is_empty()
            || item.kind == "local"
            || item.meta_id.is_empty()
        {
            continue;
        }
        let (title, poster) = if item.removed {
            (String::new(), None)
        } else {
            resolve_title_and_poster(data, &item.kind, &item.meta_id)
        };
        list_items.push(ListItemRecord {
            list_id: item.list_id.clone(),
            kind: item.kind.clone(),
            meta_id: item.meta_id.clone(),
            title,
            poster,
            removed: item.removed,
            updated_at_ms: item.updated_at_ms,
        });
    }

    (lists, list_items)
}

pub fn build_pending_release_notifications_push_payload(
    data: &Data,
) -> Vec<ReleaseNotificationRecord> {
    let mut records = Vec::with_capacity(data.pending_sync.release_notifications.len());
    for key in &data.pending_sync.release_notifications {
        if let Some(state) = data.release_notification_states.get(key) {
            if state.kind.is_empty() || state.kind == "local" || state.meta_id.is_empty() {
                continue;
            }
            let (title, poster) = if state.removed {
                (String::new(), None)
            } else {
                resolve_title_and_poster(data, &state.kind, &state.meta_id)
            };
            records.push(ReleaseNotificationRecord {
                kind: state.kind.clone(),
                meta_id: state.meta_id.clone(),
                title,
                poster,
                removed: state.removed,
                updated_at_ms: state.updated_at_ms,
            });
        } else if data.release_notifications.contains(key) {
            let Some((kind, meta_id)) = key.split_once(':') else {
                continue;
            };
            if kind.is_empty() || kind == "local" || meta_id.is_empty() {
                continue;
            }
            let (title, poster) = resolve_title_and_poster(data, kind, meta_id);
            records.push(ReleaseNotificationRecord {
                kind: kind.to_owned(),
                meta_id: meta_id.to_owned(),
                title,
                poster,
                removed: false,
                updated_at_ms: 0,
            });
        }
    }
    records
}

pub fn build_pending_ratings_push_payload(data: &Data) -> Vec<RatingRecord> {
    let mut records = Vec::with_capacity(data.pending_sync.ratings.len());
    for key in &data.pending_sync.ratings {
        let Some(rating) = data.ratings.get(key) else {
            continue;
        };
        if rating.kind.is_empty() || rating.kind == "local" || rating.meta_id.is_empty() {
            continue;
        }
        let (title, poster) = if rating.stars.is_some() {
            resolve_title_and_poster(data, &rating.kind, &rating.meta_id)
        } else {
            (String::new(), None)
        };
        records.push(RatingRecord {
            kind: rating.kind.clone(),
            meta_id: rating.meta_id.clone(),
            title,
            poster,
            stars: rating.stars,
            updated_at_ms: rating.rated_at_ms,
        });
    }
    records
}

pub fn build_pending_push_payload(data: &Data) -> PushPayload {
    if !data.pending_sync.has_granular_changes() {
        return PushPayload::default();
    }
    let (lists, list_items) = build_pending_lists_push_payload(data);
    let release_notifications = build_pending_release_notifications_push_payload(data);
    let ratings = build_pending_ratings_push_payload(data);
    let progress = data
        .pending_sync
        .progress
        .values()
        .filter(|rec| !rec.kind.is_empty() && rec.kind != "local" && !rec.video_id.is_empty())
        .cloned()
        .collect();
    PushPayload {
        progress,
        library: Vec::new(),
        lists,
        list_items,
        release_notifications,
        ratings,
    }
}

pub fn apply_push_ack(data: &mut Data, ack: &PushAck) -> bool {
    let mut changed = false;
    if ack.was_full_push && ack.complete && data.pending_sync.full_push_needed {
        data.pending_sync.full_push_needed = false;
        changed = true;
    }

    for (list_id, pushed_ts) in &ack.lists {
        if !data.pending_sync.lists.contains(list_id) {
            continue;
        }
        let still_newer = data
            .custom_lists
            .iter()
            .find(|l| &l.id == list_id)
            .is_some_and(|l| l.updated_at_ms > *pushed_ts);
        if !still_newer && data.pending_sync.lists.remove(list_id) {
            changed = true;
        }
    }

    for (key, pushed_ts) in &ack.list_items {
        if !data.pending_sync.list_items.contains(key) {
            continue;
        }
        let still_newer = data
            .list_items
            .get(key)
            .is_some_and(|item| item.updated_at_ms > *pushed_ts);
        if !still_newer && data.pending_sync.list_items.remove(key) {
            changed = true;
        }
    }

    for (key, pushed_ts) in &ack.release_notifications {
        if !data.pending_sync.release_notifications.contains(key) {
            continue;
        }
        let still_newer = data
            .release_notification_states
            .get(key)
            .is_some_and(|state| state.updated_at_ms > *pushed_ts);
        if !still_newer && data.pending_sync.release_notifications.remove(key) {
            changed = true;
        }
    }

    for (key, pushed_ts) in &ack.ratings {
        if !data.pending_sync.ratings.contains(key) {
            continue;
        }
        let still_newer = data
            .ratings
            .get(key)
            .is_some_and(|rating| rating.rated_at_ms > *pushed_ts);
        if !still_newer && data.pending_sync.ratings.remove(key) {
            changed = true;
        }
    }

    for (key, pushed_ts) in &ack.progress {
        let should_remove = data
            .pending_sync
            .progress
            .get(key)
            .is_some_and(|rec| rec.updated_at_ms <= *pushed_ts);
        if should_remove {
            data.pending_sync.progress.remove(key);
            changed = true;
        }
    }

    changed
}

pub fn apply_partial_push_failure(
    data: &mut Data,
    failure: &PushBatchFailure,
    was_full_push: bool,
) -> bool {
    if failure.succeeded_chunks == 0 {
        return false;
    }
    let mut changed = apply_push_ack(data, &failure.ack);
    if was_full_push {
        data.pending_sync.record_remaining(&failure.remaining);
        changed = true;
    }
    changed
}

pub fn build_push_payload(data: &Data) -> PushPayload {
    let mut progress: Vec<ProgressRecord> = data
        .history
        .iter()
        .filter(|entry| {
            entry.meta.local.is_none()
                && !entry.meta.kind.is_empty()
                && entry.meta.kind != "local"
                && !entry.video_id.is_empty()
        })
        .map(entry_to_record)
        .collect();

    if !data.pending_sync.progress.is_empty() {
        let mut by_key: HashMap<String, usize> = HashMap::with_capacity(progress.len());
        for (idx, rec) in progress.iter().enumerate() {
            by_key.insert(progress_sync_key(&rec.kind, &rec.video_id), idx);
        }
        for (key, pending_rec) in &data.pending_sync.progress {
            if let Some(&idx) = by_key.get(key) {
                if pending_rec.updated_at_ms > progress[idx].updated_at_ms {
                    progress[idx] = pending_rec.clone();
                }
            } else {
                progress.push(pending_rec.clone());
            }
        }
    }

    let library = Vec::new();

    let (lists, list_items) = build_lists_push_payload(data);
    let release_notifications = build_release_notifications_push_payload(data);

    PushPayload {
        progress,
        library,
        lists,
        list_items,
        release_notifications,
        ratings: build_ratings_push_payload(data),
    }
}

fn ensure_remote_saved_meta(
    data: &mut Data,
    kind: &str,
    meta_id: &str,
    title: String,
    poster: Option<String>,
) {
    let clean_poster = sanitize_poster(poster);
    if let Some(existing) = data.saved_meta_mut(kind, meta_id) {
        if existing.name.is_empty() && !title.is_empty() {
            existing.name = title;
        }
        if existing.poster.is_none() {
            existing.poster = clean_poster;
        }
    } else {
        data.upsert_saved_meta(Meta {
            id: meta_id.to_owned(),
            kind: kind.to_owned(),
            name: title,
            poster: clean_poster,
            ..Default::default()
        });
    }
}

pub fn merge_remote(
    data: &mut Data,
    progress: Vec<ProgressRecord>,
    library: Vec<LibraryRecord>,
    lists: Vec<ListRecord>,
    list_items: Vec<ListItemRecord>,
    release_notifications: Vec<ReleaseNotificationRecord>,
    ratings: Vec<RatingRecord>,
) -> MergeSummary {
    let mut summary = MergeSummary::default();
    let had_remote_lists_or_items = !lists.is_empty() || !list_items.is_empty();
    let mut orphan_candidates: Vec<(String, String)> = Vec::new();

    for rec in lists {
        if rec.id.is_empty() || is_builtin_list_id(&rec.id) {
            continue;
        }
        if let Some(existing) = data.custom_lists.iter_mut().find(|l| l.id == rec.id) {
            if rec.updated_at_ms > existing.updated_at_ms {
                let became_removed = rec.removed;
                let removed_ts = rec.updated_at_ms;
                let list_id = rec.id.clone();
                existing.name = rec.name;
                existing.position = rec.position;
                existing.removed = rec.removed;
                existing.updated_at_ms = rec.updated_at_ms;
                summary.lists_updated += 1;
                if became_removed {
                    orphan_candidates.extend(data.tombstone_list_items_for_deleted_list(
                        &list_id,
                        removed_ts,
                        Some(removed_ts),
                        false,
                    ));
                }
            }
        } else {
            let active = !rec.removed;
            data.custom_lists.push(CustomList {
                id: rec.id,
                name: rec.name,
                position: rec.position,
                updated_at_ms: rec.updated_at_ms,
                removed: rec.removed,
            });
            if active {
                summary.lists_updated += 1;
            }
        }
    }

    for rec in list_items {
        if rec.list_id.is_empty()
            || rec.kind.is_empty()
            || rec.kind == "local"
            || rec.meta_id.is_empty()
        {
            continue;
        }
        let key = list_item_key(&rec.list_id, &rec.kind, &rec.meta_id);
        let existing = data.list_items.get(&key).cloned();
        if let Some(local) = &existing
            && rec.updated_at_ms <= local.updated_at_ms
        {
            continue;
        }
        let was_active = existing.as_ref().is_some_and(|m| !m.removed);

        if rec.removed {
            let added_at_ms = existing
                .as_ref()
                .map_or(rec.updated_at_ms, |m| m.added_at_ms);
            orphan_candidates.push((rec.kind.clone(), rec.meta_id.clone()));
            data.list_items.insert(
                key,
                ListMembership {
                    list_id: rec.list_id,
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    added_at_ms,
                    updated_at_ms: rec.updated_at_ms,
                    removed: true,
                },
            );
            if was_active {
                summary.list_items_removed += 1;
            }
        } else {
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
            let added_at_ms = existing
                .as_ref()
                .filter(|m| !m.removed && m.added_at_ms > 0)
                .map_or(rec.updated_at_ms, |m| m.added_at_ms);
            data.list_items.insert(
                key,
                ListMembership {
                    list_id: rec.list_id,
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    added_at_ms,
                    updated_at_ms: rec.updated_at_ms,
                    removed: false,
                },
            );
            if !was_active {
                summary.list_items_added += 1;
            }
        }
    }

    for rec in release_notifications {
        if rec.kind.is_empty() || rec.kind == "local" || rec.meta_id.is_empty() {
            continue;
        }
        let key = library_key(&rec.kind, &rec.meta_id);
        if let Some(local) = data.release_notification_states.get(&key)
            && rec.updated_at_ms <= local.updated_at_ms
        {
            continue;
        }
        if !data.release_notification_states.contains_key(&key)
            && data.release_notifications.contains(&key)
            && rec.updated_at_ms == 0
            && !rec.removed
        {
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
            data.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    updated_at_ms: 0,
                    removed: false,
                },
            );
            continue;
        }

        if rec.removed {
            let was_active = data.release_notifications.remove(&key);
            data.notified_releases.remove(&key);
            orphan_candidates.push((rec.kind.clone(), rec.meta_id.clone()));
            data.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    updated_at_ms: rec.updated_at_ms,
                    removed: true,
                },
            );
            if was_active {
                summary.release_notifications_removed += 1;
            }
        } else {
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
            let was_active = !data.release_notifications.insert(key.clone());
            let was_notified = data.notified_releases.remove(&key);
            data.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    updated_at_ms: rec.updated_at_ms,
                    removed: false,
                },
            );
            if !was_active {
                summary.release_notifications_added += 1;
            } else if was_notified {
                summary.release_notifications_rearmed += 1;
            }
        }
    }

    for rec in ratings {
        if rec.kind.is_empty() || rec.kind == "local" || rec.meta_id.is_empty() {
            continue;
        }
        let key = library_key(&rec.kind, &rec.meta_id);
        let previous = data.ratings.get(&key);
        if previous.is_some_and(|local| rec.updated_at_ms <= local.rated_at_ms) {
            continue;
        }
        if previous.and_then(|local| local.stars) != rec.stars {
            summary.ratings_updated += 1;
        }
        if rec.stars.is_some() {
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
        } else {
            orphan_candidates.push((rec.kind.clone(), rec.meta_id.clone()));
        }
        data.ratings.insert(
            key,
            TitleRating {
                kind: rec.kind,
                meta_id: rec.meta_id,
                stars: rec.stars,
                rated_at_ms: rec.updated_at_ms,
            },
        );
    }

    data.prune_saved_metas_if_orphaned(&orphan_candidates);

    if !progress.is_empty() {
        let mut history_index: HashMap<(String, String), usize> =
            HashMap::with_capacity(data.history.len() + progress.len());
        for (idx, entry) in data.history.iter().enumerate() {
            history_index
                .entry((entry.meta.kind.clone(), entry.video_id.clone()))
                .or_insert(idx);
        }
        let mut removed_flags = vec![false; data.history.len()];
        let mut any_removed = false;

        for rec in progress {
            if rec.kind.is_empty() || rec.kind == "local" || rec.video_id.is_empty() {
                continue;
            }
            let key = (rec.kind, rec.video_id);
            let existing_idx = history_index.get(&key).copied();

            if rec.removed {
                if let Some(idx) = existing_idx
                    && rec.updated_at_ms > data.history[idx].updated_at
                {
                    removed_flags[idx] = true;
                    any_removed = true;
                    history_index.remove(&key);
                    summary.progress_removed += 1;
                }
                continue;
            }

            let position = rec.position_ms as f64 / 1000.0;
            let duration = rec.duration_ms as f64 / 1000.0;

            if let Some(idx) = existing_idx {
                let existing = &mut data.history[idx];
                if rec.updated_at_ms <= existing.updated_at {
                    continue;
                }
                if existing.meta.id == rec.meta_id {
                    if existing.meta.name.is_empty() && !rec.title.is_empty() {
                        existing.meta.name = rec.title;
                    }
                    if existing.meta.poster.is_none() {
                        existing.meta.poster = sanitize_poster(rec.poster);
                    }
                } else {
                    existing.meta = Meta {
                        id: rec.meta_id,
                        kind: key.0,
                        name: rec.title,
                        poster: sanitize_poster(rec.poster),
                        ..Default::default()
                    };
                }
                existing.position = position;
                existing.duration = duration;
                existing.watched = rec.watched;
                existing.times_watched = rec.times_watched;
                existing.watch_periods = rec.watch_periods;
                existing.updated_at = rec.updated_at_ms;
                summary.progress_updated += 1;
            } else {
                let meta = data
                    .saved_meta(&key.0, &rec.meta_id)
                    .cloned()
                    .unwrap_or_else(|| Meta {
                        id: rec.meta_id,
                        kind: key.0.clone(),
                        name: rec.title,
                        poster: sanitize_poster(rec.poster),
                        ..Default::default()
                    });
                let new_idx = data.history.len();
                let video_id = key.1.clone();
                data.history.push(Entry {
                    meta,
                    video_id,
                    position,
                    duration,
                    watched: rec.watched,
                    times_watched: rec.times_watched,
                    watch_periods: rec.watch_periods,
                    last_stream: None,
                    updated_at: rec.updated_at_ms,
                });
                removed_flags.push(false);
                history_index.insert(key, new_idx);
                summary.progress_updated += 1;
            }
        }

        if any_removed {
            let mut idx = 0usize;
            data.history.retain(|_| {
                let keep = !removed_flags[idx];
                idx += 1;
                keep
            });
        }
    }

    if !had_remote_lists_or_items && !library.is_empty() {
        let mut local_titles: HashSet<(String, String)> = data
            .list_items
            .values()
            .map(|item| (item.kind.clone(), item.meta_id.clone()))
            .collect();
        for rec in library {
            if rec.removed || rec.kind.is_empty() || rec.kind == "local" || rec.meta_id.is_empty() {
                continue;
            }
            let title_key = (rec.kind.clone(), rec.meta_id.clone());
            if local_titles.contains(&title_key) {
                continue;
            }
            let is_series = rec.kind == "series" || rec.kind == "anime";
            let target_list = classify_legacy_library_target(
                &rec.kind,
                &rec.meta_id,
                &rec.meta_id,
                is_series,
                &data.history,
                &data.episode_notifications,
            );
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
            let key = list_item_key(target_list, &rec.kind, &rec.meta_id);
            data.list_items.insert(
                key,
                ListMembership {
                    list_id: target_list.to_owned(),
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    added_at_ms: rec.updated_at_ms,
                    updated_at_ms: rec.updated_at_ms,
                    removed: false,
                },
            );
            local_titles.insert(title_key);
            summary.list_items_added += 1;
        }
    }

    data.history
        .sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    summary
}
