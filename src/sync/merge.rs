use super::types::{
    LibraryRecord, ListItemRecord, ListRecord, MergeSummary, ProgressRecord, PushPayload,
    RatingRecord, ReleaseNotificationRecord,
};
use crate::{
    addon::Meta,
    store::{
        CustomList, Data, Entry, ListMembership, ReleaseNotificationState, TitleRating,
        classify_legacy_library_target, is_builtin_list_id, library_key, list_item_key,
    },
};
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

pub fn build_push_payload(data: &Data) -> PushPayload {
    let progress = data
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

    let mut library = Vec::new();
    if !data.library_migrated_v2 {
        for meta in &data.library {
            if meta.local.is_some()
                || meta.kind.is_empty()
                || meta.kind == "local"
                || meta.id.is_empty()
            {
                continue;
            }
            let key = library_key(&meta.kind, &meta.id);
            let updated_at_ms = data.library_updated_at.get(&key).copied().unwrap_or(0);
            library.push(LibraryRecord {
                kind: meta.kind.clone(),
                meta_id: meta.id.clone(),
                title: meta.name.clone(),
                poster: meta.poster.clone(),
                removed: false,
                updated_at_ms,
            });
        }

        for (key, &removed_at_ms) in &data.library_removed {
            let Some((kind, meta_id)) = key.split_once(':') else {
                continue;
            };
            if kind.is_empty() || kind == "local" || meta_id.is_empty() {
                continue;
            }
            let has_newer_live = data
                .library
                .iter()
                .any(|m| m.kind == kind && m.id == meta_id)
                && data.library_updated_at.get(key).copied().unwrap_or(0) >= removed_at_ms;
            if has_newer_live {
                continue;
            }
            library.push(LibraryRecord {
                kind: kind.to_owned(),
                meta_id: meta_id.to_owned(),
                title: String::new(),
                poster: None,
                removed: true,
                updated_at_ms: removed_at_ms,
            });
        }
    }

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
                    data.tombstone_list_items_for_deleted_list(
                        &list_id,
                        removed_ts,
                        Some(removed_ts),
                    );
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
            data.list_items.insert(
                key,
                ListMembership {
                    list_id: rec.list_id,
                    kind: rec.kind.clone(),
                    meta_id: rec.meta_id.clone(),
                    added_at_ms,
                    updated_at_ms: rec.updated_at_ms,
                    removed: true,
                },
            );
            data.prune_saved_meta_if_orphaned(&rec.kind, &rec.meta_id);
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
            data.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: rec.kind.clone(),
                    meta_id: rec.meta_id.clone(),
                    updated_at_ms: rec.updated_at_ms,
                    removed: true,
                },
            );
            data.prune_saved_meta_if_orphaned(&rec.kind, &rec.meta_id);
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
        }
        data.ratings.insert(
            key,
            TitleRating {
                kind: rec.kind.clone(),
                meta_id: rec.meta_id.clone(),
                stars: rec.stars,
                rated_at_ms: rec.updated_at_ms,
            },
        );
        if rec.stars.is_none() {
            data.prune_saved_meta_if_orphaned(&rec.kind, &rec.meta_id);
        }
    }

    for rec in progress {
        if rec.kind.is_empty() || rec.kind == "local" || rec.video_id.is_empty() {
            continue;
        }
        let existing_idx = data
            .history
            .iter()
            .position(|e| e.meta.kind == rec.kind && e.video_id == rec.video_id);

        if rec.removed {
            if let Some(idx) = existing_idx
                && rec.updated_at_ms > data.history[idx].updated_at
            {
                data.history.remove(idx);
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
                    kind: rec.kind,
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
                .saved_meta(&rec.kind, &rec.meta_id)
                .cloned()
                .unwrap_or_else(|| Meta {
                    id: rec.meta_id,
                    kind: rec.kind,
                    name: rec.title,
                    poster: sanitize_poster(rec.poster),
                    ..Default::default()
                });
            data.history.push(Entry {
                meta,
                video_id: rec.video_id,
                position,
                duration,
                watched: rec.watched,
                times_watched: rec.times_watched,
                watch_periods: rec.watch_periods,
                last_stream: None,
                updated_at: rec.updated_at_ms,
            });
            summary.progress_updated += 1;
        }
    }

    if !had_remote_lists_or_items {
        for rec in library {
            if rec.removed || rec.kind.is_empty() || rec.kind == "local" || rec.meta_id.is_empty() {
                continue;
            }
            let has_local_item = data
                .list_items
                .values()
                .any(|item| item.kind == rec.kind && item.meta_id == rec.meta_id);
            if has_local_item {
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
            summary.list_items_added += 1;
        }
    }

    data.history
        .sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    summary
}
