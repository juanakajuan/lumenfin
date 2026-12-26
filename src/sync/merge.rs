use super::types::{
    LibraryRecord, ListItemRecord, ListRecord, MergeSummary, ProgressRecord, PushAck, PushPayload,
    RatingRecord, ReleaseNotificationRecord, SyncAccount, SyncDirtyState, progress_dirty_key,
};
use crate::{
    addon::Meta,
    store::{
        CustomList, Data, Entry, LIST_FAVORITES, LIST_FOLLOWING, LIST_WATCH_LATER, ListMembership,
        ReleaseNotificationState, TitleRating, is_builtin_list_id, library_key, list_item_key,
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
    entry_to_record_with_meta(entry, None)
}

pub fn entry_to_record_with_meta(entry: &Entry, canonical: Option<&Meta>) -> ProgressRecord {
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
            entry.runtime_ms_with_meta(canonical)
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

fn list_to_record(list: &CustomList) -> ListRecord {
    ListRecord {
        id: list.id.clone(),
        name: list.name.clone(),
        position: list.position,
        removed: list.removed,
        updated_at_ms: list.updated_at_ms,
    }
}

fn list_item_to_record(data: &Data, item: &ListMembership) -> ListItemRecord {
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
}

fn release_notification_state_to_record(
    data: &Data,
    state: &ReleaseNotificationState,
) -> ReleaseNotificationRecord {
    let (title, poster) = if state.removed {
        (String::new(), None)
    } else {
        resolve_title_and_poster(data, &state.kind, &state.meta_id)
    };
    ReleaseNotificationRecord {
        kind: state.kind.clone(),
        meta_id: state.meta_id.clone(),
        title,
        poster,
        removed: state.removed,
        updated_at_ms: state.updated_at_ms,
    }
}

fn rating_to_record(data: &Data, rating: &TitleRating) -> RatingRecord {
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
}

fn is_syncable_entry(entry: &Entry) -> bool {
    entry.meta.local.is_none()
        && !entry.meta.kind.is_empty()
        && entry.meta.kind != "local"
        && !entry.video_id.is_empty()
}

fn is_syncable_list(list: &CustomList) -> bool {
    !list.id.is_empty() && !is_builtin_list_id(&list.id)
}

fn is_syncable_list_item(item: &ListMembership) -> bool {
    !item.list_id.is_empty()
        && !item.kind.is_empty()
        && item.kind != "local"
        && !item.meta_id.is_empty()
}

fn is_syncable_media_key(kind: &str, meta_id: &str) -> bool {
    !kind.is_empty() && kind != "local" && !meta_id.is_empty()
}

pub fn build_lists_push_payload(data: &Data) -> (Vec<ListRecord>, Vec<ListItemRecord>) {
    let lists = data
        .custom_lists
        .iter()
        .filter(|list| is_syncable_list(list))
        .map(list_to_record)
        .collect();

    let list_items = data
        .list_items
        .values()
        .filter(|item| is_syncable_list_item(item))
        .map(|item| list_item_to_record(data, item))
        .collect();

    (lists, list_items)
}

pub fn build_release_notifications_push_payload(data: &Data) -> Vec<ReleaseNotificationRecord> {
    let mut records = Vec::new();
    for state in data.release_notification_states.values() {
        if !is_syncable_media_key(&state.kind, &state.meta_id) {
            continue;
        }
        records.push(release_notification_state_to_record(data, state));
    }
    for key in &data.release_notifications {
        if data.release_notification_states.contains_key(key) {
            continue;
        }
        let Some((kind, meta_id)) = key.split_once(':') else {
            continue;
        };
        if !is_syncable_media_key(kind, meta_id) {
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
        .filter(|rating| is_syncable_media_key(&rating.kind, &rating.meta_id))
        .map(|rating| rating_to_record(data, rating))
        .collect()
}

pub fn build_push_payload(data: &Data) -> PushPayload {
    let progress = data
        .history
        .iter()
        .filter(|entry| is_syncable_entry(entry))
        .map(|entry| {
            let canonical = data.saved_meta(&entry.meta.kind, &entry.meta.id);
            entry_to_record_with_meta(entry, canonical)
        })
        .collect();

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

fn collect_dirty_lists(
    data: &Data,
    dirty: &SyncDirtyState,
    payload: &mut PushPayload,
    ack: &mut PushAck,
) {
    if !dirty.lists.is_empty() {
        for (list_id, &seq) in &dirty.lists {
            if let Some(list) = data
                .custom_lists
                .iter()
                .find(|l| l.id == *list_id && is_syncable_list(l))
            {
                payload.lists.push(list_to_record(list));
            }
            ack.lists.push((list_id.clone(), seq));
        }
    }
    if !dirty.list_items.is_empty() {
        for (key, &seq) in &dirty.list_items {
            if let Some(item) = data.list_items.get(key)
                && is_syncable_list_item(item)
            {
                payload.list_items.push(list_item_to_record(data, item));
            }
            ack.list_items.push((key.clone(), seq));
        }
    }
}

fn collect_dirty_release_notifications(
    data: &Data,
    dirty: &SyncDirtyState,
    payload: &mut PushPayload,
    ack: &mut PushAck,
) {
    for (key, &seq) in &dirty.release_notifications {
        if let Some(state) = data.release_notification_states.get(key) {
            if is_syncable_media_key(&state.kind, &state.meta_id) {
                payload
                    .release_notifications
                    .push(release_notification_state_to_record(data, state));
            }
        } else if data.release_notifications.contains(key)
            && let Some((kind, meta_id)) = key.split_once(':')
            && is_syncable_media_key(kind, meta_id)
        {
            let (title, poster) = resolve_title_and_poster(data, kind, meta_id);
            payload
                .release_notifications
                .push(ReleaseNotificationRecord {
                    kind: kind.to_owned(),
                    meta_id: meta_id.to_owned(),
                    title,
                    poster,
                    removed: false,
                    updated_at_ms: 0,
                });
        }
        ack.release_notifications.push((key.clone(), seq));
    }
}

fn collect_dirty_ratings(
    data: &Data,
    dirty: &SyncDirtyState,
    payload: &mut PushPayload,
    ack: &mut PushAck,
) {
    for (key, &seq) in &dirty.ratings {
        if let Some(rating) = data.ratings.get(key)
            && is_syncable_media_key(&rating.kind, &rating.meta_id)
        {
            payload.ratings.push(rating_to_record(data, rating));
        }
        ack.ratings.push((key.clone(), seq));
    }
}

fn collect_dirty_progress(
    data: &Data,
    dirty: &SyncDirtyState,
    payload: &mut PushPayload,
    ack: &mut PushAck,
) {
    if !dirty.progress.is_empty() {
        let mut remaining = dirty.progress.len();
        let mut seen = HashSet::with_capacity(remaining);
        for entry in &data.history {
            if !is_syncable_entry(entry) {
                continue;
            }
            let key = progress_dirty_key(&entry.meta.kind, &entry.video_id);
            if dirty.progress.contains_key(&key) && seen.insert(key) {
                let canonical = data.saved_meta(&entry.meta.kind, &entry.meta.id);
                payload
                    .progress
                    .push(entry_to_record_with_meta(entry, canonical));
                remaining -= 1;
                if remaining == 0 {
                    break;
                }
            }
        }
        for (key, &seq) in &dirty.progress {
            ack.progress.push((key.clone(), seq));
        }
    }
    for (key, pending) in &dirty.progress_overrides {
        if is_syncable_media_key(&pending.record.kind, &pending.record.video_id) {
            payload.progress.push(pending.record.clone());
        }
        ack.progress_overrides.push((key.clone(), pending.seq));
    }
}

pub fn build_dirty_lists_push_payload(
    data: &Data,
    dirty: &SyncDirtyState,
) -> (PushPayload, PushAck) {
    let mut payload = PushPayload::default();
    let mut ack = PushAck::default();
    collect_dirty_lists(data, dirty, &mut payload, &mut ack);
    (payload, ack)
}

pub fn build_dirty_release_notifications_push_payload(
    data: &Data,
    dirty: &SyncDirtyState,
    include_lists: bool,
) -> (PushPayload, PushAck) {
    let mut payload = PushPayload::default();
    let mut ack = PushAck::default();
    collect_dirty_release_notifications(data, dirty, &mut payload, &mut ack);
    if include_lists {
        collect_dirty_lists(data, dirty, &mut payload, &mut ack);
    }
    (payload, ack)
}

pub fn build_dirty_ratings_push_payload(
    data: &Data,
    dirty: &SyncDirtyState,
) -> (PushPayload, PushAck) {
    let mut payload = PushPayload::default();
    let mut ack = PushAck::default();
    collect_dirty_ratings(data, dirty, &mut payload, &mut ack);
    (payload, ack)
}

pub fn build_sync_push_payload(data: &Data, account: &SyncAccount) -> (PushPayload, PushAck) {
    let dirty = &account.dirty;
    if account.cursor == 0 || dirty.full_push {
        let mut payload = build_push_payload(data);
        if !dirty.progress_overrides.is_empty() {
            let existing: HashSet<String> = payload
                .progress
                .iter()
                .map(|r| progress_dirty_key(&r.kind, &r.video_id))
                .collect();
            for (key, pending) in &dirty.progress_overrides {
                if !existing.contains(key)
                    && is_syncable_media_key(&pending.record.kind, &pending.record.video_id)
                {
                    payload.progress.push(pending.record.clone());
                }
            }
        }
        let ack = PushAck {
            full_push_seq: Some(dirty.full_push_seq),
            mark_initialized: !account.dirty_initialized,
            progress: dirty.progress.iter().map(|(k, &s)| (k.clone(), s)).collect(),
            progress_overrides: dirty
                .progress_overrides
                .iter()
                .map(|(k, p)| (k.clone(), p.seq))
                .collect(),
            lists: dirty.lists.iter().map(|(k, &s)| (k.clone(), s)).collect(),
            list_items: dirty
                .list_items
                .iter()
                .map(|(k, &s)| (k.clone(), s))
                .collect(),
            release_notifications: dirty
                .release_notifications
                .iter()
                .map(|(k, &s)| (k.clone(), s))
                .collect(),
            ratings: dirty.ratings.iter().map(|(k, &s)| (k.clone(), s)).collect(),
        };
        return (payload, ack);
    }

    let mut payload = PushPayload::default();
    let mut ack = PushAck::default();
    collect_dirty_progress(data, dirty, &mut payload, &mut ack);
    collect_dirty_lists(data, dirty, &mut payload, &mut ack);
    collect_dirty_release_notifications(data, dirty, &mut payload, &mut ack);
    collect_dirty_ratings(data, dirty, &mut payload, &mut ack);

    if !account.dirty_initialized && account.last_synced_at_ms > 0 {
        let cutoff = account.last_synced_at_ms;
        let mut added_legacy = false;
        for entry in &data.history {
            if entry.updated_at > cutoff && is_syncable_entry(entry) {
                let key = progress_dirty_key(&entry.meta.kind, &entry.video_id);
                if !dirty.progress.contains_key(&key)
                    && !dirty.progress_overrides.contains_key(&key)
                {
                    let canonical = data.saved_meta(&entry.meta.kind, &entry.meta.id);
                    payload
                        .progress
                        .push(entry_to_record_with_meta(entry, canonical));
                    added_legacy = true;
                }
            }
        }
        for list in &data.custom_lists {
            if list.updated_at_ms > cutoff
                && is_syncable_list(list)
                && !dirty.lists.contains_key(&list.id)
            {
                payload.lists.push(list_to_record(list));
                added_legacy = true;
            }
        }
        for (key, item) in &data.list_items {
            if item.updated_at_ms > cutoff
                && is_syncable_list_item(item)
                && !dirty.list_items.contains_key(key)
            {
                payload.list_items.push(list_item_to_record(data, item));
                added_legacy = true;
            }
        }
        for (key, state) in &data.release_notification_states {
            if state.updated_at_ms > cutoff
                && is_syncable_media_key(&state.kind, &state.meta_id)
                && !dirty.release_notifications.contains_key(key)
            {
                payload
                    .release_notifications
                    .push(release_notification_state_to_record(data, state));
                added_legacy = true;
            }
        }
        for (key, rating) in &data.ratings {
            if rating.rated_at_ms > cutoff
                && is_syncable_media_key(&rating.kind, &rating.meta_id)
                && !dirty.ratings.contains_key(key)
            {
                payload.ratings.push(rating_to_record(data, rating));
                added_legacy = true;
            }
        }
        if added_legacy {
            ack.mark_initialized = true;
        }
    }

    (payload, ack)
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
    if progress.is_empty()
        && library.is_empty()
        && lists.is_empty()
        && list_items.is_empty()
        && release_notifications.is_empty()
        && ratings.is_empty()
    {
        return MergeSummary::default();
    }

    let mut summary = MergeSummary::default();
    let had_remote_lists_or_items = !lists.is_empty() || !list_items.is_empty();
    let mut prune_candidates: HashSet<(String, String)> = HashSet::new();

    if !lists.is_empty() {
        let mut list_index: HashMap<String, usize> =
            HashMap::with_capacity(data.custom_lists.len() + lists.len());
        for (idx, list) in data.custom_lists.iter().enumerate() {
            list_index.entry(list.id.clone()).or_insert(idx);
        }
        for rec in lists {
            if rec.id.is_empty() || is_builtin_list_id(&rec.id) {
                continue;
            }
            if let Some(&idx) = list_index.get(&rec.id) {
                let existing = &mut data.custom_lists[idx];
                if rec.updated_at_ms > existing.updated_at_ms {
                    let became_removed = rec.removed;
                    let removed_ts = rec.updated_at_ms;
                    let list_id = rec.id;
                    existing.name = rec.name;
                    existing.position = rec.position;
                    existing.removed = rec.removed;
                    existing.updated_at_ms = rec.updated_at_ms;
                    summary.lists_updated += 1;
                    if became_removed {
                        prune_candidates.extend(data.tombstone_list_items_for_deleted_list(
                            &list_id,
                            removed_ts,
                            Some(removed_ts),
                            false,
                        ));
                    }
                }
            } else {
                let active = !rec.removed;
                let new_idx = data.custom_lists.len();
                list_index.insert(rec.id.clone(), new_idx);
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
            prune_candidates.insert((rec.kind.clone(), rec.meta_id.clone()));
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
            prune_candidates.insert((rec.kind.clone(), rec.meta_id.clone()));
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
            prune_candidates.insert((rec.kind.clone(), rec.meta_id.clone()));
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

    if !progress.is_empty() {
        let mut history_index: HashMap<String, HashMap<String, usize>> = HashMap::new();
        for (idx, entry) in data.history.iter().enumerate() {
            history_index
                .entry(entry.meta.kind.clone())
                .or_default()
                .entry(entry.video_id.clone())
                .or_insert(idx);
        }
        let mut removed_indices = vec![false; data.history.len()];
        let mut any_removed = false;

        for rec in progress {
            if rec.kind.is_empty() || rec.kind == "local" || rec.video_id.is_empty() {
                continue;
            }
            let existing_idx = history_index
                .get(rec.kind.as_str())
                .and_then(|by_vid| by_vid.get(rec.video_id.as_str()))
                .copied();

            if rec.removed {
                if let Some(idx) = existing_idx
                    && rec.updated_at_ms > data.history[idx].updated_at
                {
                    removed_indices[idx] = true;
                    any_removed = true;
                    prune_candidates.insert((
                        data.history[idx].meta.kind.clone(),
                        data.history[idx].meta.id.clone(),
                    ));
                    if let Some(by_vid) = history_index.get_mut(rec.kind.as_str()) {
                        by_vid.remove(rec.video_id.as_str());
                    }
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
                    .map(Meta::slim_for_history)
                    .unwrap_or_else(|| Meta {
                        id: rec.meta_id,
                        kind: rec.kind.clone(),
                        name: rec.title,
                        poster: sanitize_poster(rec.poster),
                        ..Default::default()
                    });
                let new_idx = data.history.len();
                history_index
                    .entry(rec.kind)
                    .or_default()
                    .insert(rec.video_id.clone(), new_idx);
                removed_indices.push(false);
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

        if any_removed {
            let mut idx = 0;
            data.history.retain(|_| {
                let keep = !removed_indices[idx];
                idx += 1;
                keep
            });
        }
    }

    data.prune_saved_metas_if_orphaned(&prune_candidates);

    if !had_remote_lists_or_items && !library.is_empty() {
        let mut local_item_keys: HashSet<(String, String)> = data
            .list_items
            .values()
            .map(|item| (item.kind.clone(), item.meta_id.clone()))
            .collect();
        let mut history_series_keys: HashSet<(String, String)> = HashSet::new();
        let mut watched_keys: HashSet<(String, String)> = HashSet::new();
        for entry in &data.history {
            history_series_keys.insert((entry.meta.kind.clone(), entry.meta.id.clone()));
            if entry.watched {
                watched_keys.insert((entry.meta.kind.clone(), entry.meta.id.clone()));
                if entry.video_id != entry.meta.id {
                    watched_keys.insert((entry.meta.kind.clone(), entry.video_id.clone()));
                }
            }
        }
        for rec in library {
            if rec.removed || rec.kind.is_empty() || rec.kind == "local" || rec.meta_id.is_empty() {
                continue;
            }
            let pair = (rec.kind.clone(), rec.meta_id.clone());
            if local_item_keys.contains(&pair) {
                continue;
            }
            let is_series = rec.kind == "series" || rec.kind == "anime";
            let target_list = if is_series
                && (history_series_keys.contains(&pair)
                    || data
                        .episode_notifications
                        .contains(&library_key(&rec.kind, &rec.meta_id)))
            {
                LIST_FOLLOWING
            } else if !is_series && watched_keys.contains(&pair) {
                LIST_FAVORITES
            } else {
                LIST_WATCH_LATER
            };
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
            local_item_keys.insert(pair);
            summary.list_items_added += 1;
        }
    }

    if summary.progress_updated > 0 {
        data.history
            .sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    }
    summary
}
