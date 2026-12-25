use super::{
    history::Entry,
    model::{
        CustomList, Data, LIST_FAVORITES, LIST_FOLLOWING, LIST_WATCH_LATER, ListMembership,
        ProfilePayload, ReleaseNotificationState, WatchLaterTransition, is_active_list_id,
        is_builtin_list_id, library_key, list_item_key, resolved_timestamp, stores_meta,
        upsert_meta_into_map, validate_custom_list_name,
    },
};
use crate::{addon::Meta, media_id::cmp_ignore_case, profiles::generate_random_hex_id};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap, HashSet},
};

pub fn classify_legacy_library_target(
    kind: &str,
    meta_id: &str,
    video_id: &str,
    is_series: bool,
    history: &[Entry],
    episode_notifications: &BTreeSet<String>,
) -> &'static str {
    let key = library_key(kind, meta_id);
    if is_series
        && (history
            .iter()
            .any(|entry| entry.meta.kind == kind && entry.meta.id == meta_id)
            || episode_notifications.contains(&key))
    {
        LIST_FOLLOWING
    } else if !is_series
        && history.iter().any(|entry| {
            entry.watched
                && entry.meta.kind == kind
                && (entry.video_id == video_id || entry.meta.id == meta_id)
        })
    {
        LIST_FAVORITES
    } else {
        LIST_WATCH_LATER
    }
}

impl ProfilePayload {
    pub fn migrate_legacy_library(&mut self, now_ms: i64) -> bool {
        if self.library_migrated_v2 && self.library.is_empty() {
            return false;
        }
        let fallback_ts = if now_ms > 0 {
            now_ms
        } else {
            chrono::Utc::now().timestamp_millis().max(1)
        };
        for meta in std::mem::take(&mut self.library) {
            if meta.kind == "local" || meta.local.is_some() {
                if !self
                    .local_files
                    .iter()
                    .any(|existing| existing.kind == meta.kind && existing.id == meta.id)
                {
                    self.local_files.push(meta);
                }
                continue;
            }
            if meta.kind.is_empty() || meta.id.is_empty() {
                continue;
            }
            let key = library_key(&meta.kind, &meta.id);
            let ts = self
                .library_updated_at
                .get(&key)
                .copied()
                .filter(|&t| t > 0)
                .unwrap_or(fallback_ts);
            let target_list = classify_legacy_library_target(
                &meta.kind,
                &meta.id,
                meta.video_id(),
                meta.is_episodic(),
                &self.history,
                &self.episode_notifications,
            );
            let kind = meta.kind.clone();
            let meta_id = meta.id.clone();
            upsert_meta_into_map(&mut self.saved_metas, meta);
            let item_key = list_item_key(target_list, &kind, &meta_id);
            match self.list_items.get(&item_key) {
                Some(existing) if existing.updated_at_ms >= ts => {}
                _ => {
                    self.list_items.insert(
                        item_key,
                        ListMembership {
                            list_id: target_list.to_owned(),
                            kind,
                            meta_id,
                            added_at_ms: ts,
                            updated_at_ms: ts,
                            removed: false,
                        },
                    );
                }
            }
        }
        self.library_updated_at.clear();
        self.library_removed.clear();
        self.library_migrated_v2 = true;
        true
    }
}

impl Data {
    pub fn is_in_list(&self, list_id: &str, kind: &str, id: &str) -> bool {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return false;
        }
        self.list_items
            .get(&list_item_key(list_id, kind, id))
            .is_some_and(|item| !item.removed)
    }

    pub fn is_in_watch_later(&self, kind: &str, id: &str) -> bool {
        self.is_in_list(LIST_WATCH_LATER, kind, id)
    }

    pub fn is_following(&self, kind: &str, id: &str) -> bool {
        self.is_in_list(LIST_FOLLOWING, kind, id)
    }

    pub fn is_in_favorites(&self, kind: &str, id: &str) -> bool {
        self.is_in_list(LIST_FAVORITES, kind, id)
    }

    pub fn lists_containing(&self, kind: &str, id: &str) -> Vec<String> {
        let mut lists = Vec::new();
        for builtin in [LIST_WATCH_LATER, LIST_FOLLOWING, LIST_FAVORITES] {
            if self.is_in_list(builtin, kind, id) {
                lists.push(builtin.to_owned());
            }
        }
        for custom in self.active_custom_lists() {
            if self.is_in_list(&custom.id, kind, id) {
                lists.push(custom.id.clone());
            }
        }
        lists
    }

    pub fn active_custom_lists(&self) -> Vec<&CustomList> {
        let mut lists: Vec<&CustomList> = self
            .custom_lists
            .iter()
            .filter(|list| !list.removed)
            .collect();
        lists.sort_by(|a, b| {
            a.position
                .cmp(&b.position)
                .then_with(|| cmp_ignore_case(&a.name, &b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        lists
    }

    pub fn custom_list_by_id(&self, id: &str) -> Option<&CustomList> {
        self.custom_lists
            .iter()
            .find(|list| list.id == id && !list.removed)
    }

    pub fn list_metas(&self, list_id: &str) -> Vec<(Meta, i64)> {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return Vec::new();
        }
        let mut items: Vec<(Meta, i64)> = self
            .list_items
            .values()
            .filter(|item| !item.removed && item.list_id == list_id)
            .map(|item| {
                (
                    self.stored_or_stub_meta(&item.kind, &item.meta_id),
                    item.added_at_ms,
                )
            })
            .collect();
        items.sort_by(|(meta_a, added_a), (meta_b, added_b)| {
            added_b
                .cmp(added_a)
                .then_with(|| meta_a.id.cmp(&meta_b.id))
                .then_with(|| meta_a.kind.cmp(&meta_b.kind))
        });
        items
    }

    pub(super) fn stored_or_stub_meta(&self, kind: &str, id: &str) -> Meta {
        self.saved_meta(kind, id)
            .cloned()
            .or_else(|| {
                self.history
                    .iter()
                    .find(|e| e.meta.kind == kind && e.meta.id == id)
                    .map(|e| e.meta.clone())
            })
            .unwrap_or_else(|| Meta {
                id: id.to_owned(),
                kind: kind.to_owned(),
                ..Default::default()
            })
    }

    pub fn list_item_count(&self, list_id: &str) -> usize {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return 0;
        }
        self.list_items
            .values()
            .filter(|item| !item.removed && item.list_id == list_id)
            .count()
    }

    pub fn list_item_counts(&self) -> HashMap<&str, usize> {
        let active_custom: Option<HashSet<&str>> = (self.custom_lists.len() > 8).then(|| {
            self.custom_lists
                .iter()
                .filter(|list| !list.removed)
                .map(|list| list.id.as_str())
                .collect()
        });
        let is_active = |list_id: &str| -> bool {
            if is_builtin_list_id(list_id) {
                return true;
            }
            match &active_custom {
                Some(set) => set.contains(list_id),
                None => self
                    .custom_lists
                    .iter()
                    .any(|list| !list.removed && list.id == list_id),
            }
        };

        let capacity = active_custom
            .as_ref()
            .map_or(self.custom_lists.len() + 3, |s| s.len() + 3);
        let mut counts: HashMap<&str, usize> = HashMap::with_capacity(capacity);
        let mut current_id: Option<&str> = None;
        let mut current_active = false;
        let mut current_count = 0usize;

        for item in self.list_items.values() {
            if item.removed {
                continue;
            }
            let list_id = item.list_id.as_str();
            if current_id == Some(list_id) {
                if current_active {
                    current_count += 1;
                }
                continue;
            }
            if let Some(prev_id) = current_id
                && current_active
                && current_count > 0
            {
                *counts.entry(prev_id).or_insert(0) += current_count;
            }
            current_id = Some(list_id);
            current_active = is_active(list_id);
            current_count = usize::from(current_active);
        }
        if let Some(prev_id) = current_id
            && current_active
            && current_count > 0
        {
            *counts.entry(prev_id).or_insert(0) += current_count;
        }
        counts
    }

    pub fn saved_meta(&self, kind: &str, id: &str) -> Option<&Meta> {
        self.saved_metas.get(&library_key(kind, id))
    }

    pub fn saved_meta_mut(&mut self, kind: &str, id: &str) -> Option<&mut Meta> {
        self.saved_metas.get_mut(&library_key(kind, id))
    }

    pub fn upsert_saved_meta(&mut self, meta: Meta) {
        upsert_meta_into_map(&mut self.saved_metas, meta);
    }

    pub(crate) fn prune_saved_meta_if_orphaned(&mut self, kind: &str, id: &str) {
        let still_in_list = self.list_items.values().any(|item| {
            !item.removed
                && item.kind == kind
                && item.meta_id == id
                && is_active_list_id(&self.custom_lists, &item.list_id)
        });
        if still_in_list {
            return;
        }
        let key = library_key(kind, id);
        if self.release_notifications.contains(&key)
            || self.episode_notifications.contains(&key)
            || self.rating(kind, id).is_some()
        {
            return;
        }
        self.saved_metas.remove(&key);
    }

    pub(crate) fn prune_saved_metas_if_orphaned(&mut self, candidates: &[(String, String)]) {
        if candidates.is_empty() {
            return;
        }
        let active_custom: HashSet<&str> = self
            .custom_lists
            .iter()
            .filter(|list| !list.removed)
            .map(|list| list.id.as_str())
            .collect();
        let mut orphaned: HashSet<(&str, &str)> = candidates
            .iter()
            .map(|(kind, id)| (kind.as_str(), id.as_str()))
            .collect();
        for item in self.list_items.values() {
            if !item.removed
                && (is_builtin_list_id(&item.list_id)
                    || active_custom.contains(item.list_id.as_str()))
            {
                orphaned.remove(&(item.kind.as_str(), item.meta_id.as_str()));
                if orphaned.is_empty() {
                    return;
                }
            }
        }
        let keys_to_remove: Vec<String> = orphaned
            .into_iter()
            .filter_map(|(kind, id)| {
                let key = library_key(kind, id);
                let protected = self.release_notifications.contains(&key)
                    || self.episode_notifications.contains(&key)
                    || self.rating(kind, id).is_some();
                (!protected).then_some(key)
            })
            .collect();
        for key in keys_to_remove {
            self.saved_metas.remove(&key);
        }
    }

    pub fn add_to_list(&mut self, list_id: &str, meta: Meta, now_ms: i64) -> bool {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return false;
        }
        if !stores_meta(&meta) {
            return false;
        }
        let ts = resolved_timestamp(now_ms);
        let kind = meta.kind.clone();
        let meta_id = meta.id.clone();
        self.upsert_saved_meta(meta);
        let key = list_item_key(list_id, &kind, &meta_id);
        let prev_updated = match self.list_items.get(&key) {
            Some(item) if !item.removed => return false,
            Some(item) => item.updated_at_ms,
            None => 0,
        };
        let updated_ts = ts.max(prev_updated.saturating_add(1));
        self.list_items.insert(
            key,
            ListMembership {
                list_id: list_id.to_owned(),
                kind,
                meta_id,
                added_at_ms: ts,
                updated_at_ms: updated_ts,
                removed: false,
            },
        );
        true
    }

    pub fn remove_from_list(&mut self, list_id: &str, kind: &str, id: &str, now_ms: i64) -> bool {
        let key = list_item_key(list_id, kind, id);
        let Some(existing) = self.list_items.get_mut(&key) else {
            return false;
        };
        if existing.removed {
            return false;
        }
        let ts = resolved_timestamp(now_ms);
        existing.removed = true;
        existing.updated_at_ms = ts.max(existing.updated_at_ms.saturating_add(1));
        self.prune_saved_meta_if_orphaned(kind, id);
        true
    }

    pub fn toggle_list_item(&mut self, list_id: &str, meta: Meta, now_ms: i64) -> bool {
        if self.is_in_list(list_id, &meta.kind, &meta.id) {
            self.remove_from_list(list_id, &meta.kind, &meta.id, now_ms);
            false
        } else {
            self.add_to_list(list_id, meta, now_ms)
        }
    }

    pub fn create_custom_list(&mut self, name: &str, now_ms: i64) -> Result<CustomList, String> {
        let clean_name = validate_custom_list_name(name, &self.custom_lists, None)?;
        let ts = resolved_timestamp(now_ms);
        let mut id = generate_random_hex_id("list");
        while is_builtin_list_id(&id) || self.custom_lists.iter().any(|list| list.id == id) {
            id = generate_random_hex_id("list");
        }
        let position = self
            .custom_lists
            .iter()
            .filter(|list| !list.removed)
            .map(|list| list.position)
            .max()
            .map_or(0, |pos| pos.saturating_add(1));
        let list = CustomList {
            id,
            name: clean_name,
            position,
            updated_at_ms: ts,
            removed: false,
        };
        self.custom_lists.push(list.clone());
        Ok(list)
    }

    pub fn rename_custom_list(
        &mut self,
        id: &str,
        new_name: &str,
        now_ms: i64,
    ) -> Result<(), String> {
        if is_builtin_list_id(id) {
            return Err("Built-in lists cannot be renamed.".to_owned());
        }
        let clean_name = validate_custom_list_name(new_name, &self.custom_lists, Some(id))?;
        let ts = resolved_timestamp(now_ms);
        let list = self
            .custom_lists
            .iter_mut()
            .find(|list| list.id == id && !list.removed)
            .ok_or_else(|| "List not found.".to_owned())?;
        list.name = clean_name;
        list.updated_at_ms = ts.max(list.updated_at_ms.saturating_add(1));
        Ok(())
    }

    pub(crate) fn tombstone_list_items_for_deleted_list(
        &mut self,
        list_id: &str,
        removed_at_ms: i64,
        max_item_ts: Option<i64>,
    ) {
        let mut affected = Vec::new();
        for item in self.list_items.values_mut() {
            if item.list_id == list_id
                && !item.removed
                && max_item_ts.is_none_or(|limit| item.updated_at_ms <= limit)
            {
                item.removed = true;
                item.updated_at_ms = if max_item_ts.is_some() {
                    removed_at_ms
                } else {
                    removed_at_ms.max(item.updated_at_ms.saturating_add(1))
                };
                affected.push((item.kind.clone(), item.meta_id.clone()));
            }
        }
        self.prune_saved_metas_if_orphaned(&affected);
    }

    pub fn delete_custom_list(&mut self, id: &str, now_ms: i64) -> bool {
        if is_builtin_list_id(id) {
            return false;
        }
        let Some(list) = self
            .custom_lists
            .iter_mut()
            .find(|list| list.id == id && !list.removed)
        else {
            return false;
        };
        let ts = resolved_timestamp(now_ms);
        list.removed = true;
        list.updated_at_ms = ts.max(list.updated_at_ms.saturating_add(1));

        self.tombstone_list_items_for_deleted_list(id, ts, None);
        true
    }

    pub fn add_local_file(&mut self, meta: Meta) {
        self.local_files
            .retain(|existing| !(existing.kind == meta.kind && existing.id == meta.id));
        self.local_files.insert(0, meta);
    }

    pub fn remove_local_file(&mut self, kind: &str, id: &str) -> bool {
        let before = self.local_files.len();
        self.local_files
            .retain(|existing| !(existing.kind == kind && existing.id == id));
        self.local_files.len() < before
    }

    pub fn apply_watch_later_auto_transition(
        &mut self,
        meta: &Meta,
        started_or_watched: bool,
        watched: bool,
        now_ms: i64,
    ) -> WatchLaterTransition {
        if !self.is_in_watch_later(&meta.kind, &meta.id) {
            return WatchLaterTransition::None;
        }
        let is_series = meta.is_episodic();
        if is_series && started_or_watched {
            self.add_to_list(LIST_FOLLOWING, meta.clone(), now_ms);
            self.remove_from_list(LIST_WATCH_LATER, &meta.kind, &meta.id, now_ms);
            WatchLaterTransition::MovedSeriesToFollowing
        } else if !is_series && watched {
            self.remove_from_list(LIST_WATCH_LATER, &meta.kind, &meta.id, now_ms);
            WatchLaterTransition::RemovedCompletedMovie
        } else {
            WatchLaterTransition::None
        }
    }

    pub fn calendar_series_borrowed<'a>(&'a self) -> Vec<Cow<'a, Meta>> {
        fn consider<'a>(
            order: &mut Vec<(&'a str, &'a str)>,
            best: &mut HashMap<(&'a str, &'a str), (Cow<'a, Meta>, bool)>,
            key: (&'a str, &'a str),
            meta: Cow<'a, Meta>,
            from_saved: bool,
        ) {
            if !meta.is_episodic() {
                return;
            }
            match best.get_mut(&key) {
                None => {
                    order.push(key);
                    best.insert(key, (meta, from_saved));
                }
                Some((existing, existing_from_saved)) => {
                    let is_better = meta.videos.len() > existing.videos.len()
                        || (meta.videos.len() == existing.videos.len()
                            && from_saved
                            && !*existing_from_saved);
                    if is_better {
                        *existing = meta;
                        *existing_from_saved = from_saved;
                    }
                }
            }
        }

        let mut order: Vec<(&'a str, &'a str)> = Vec::new();
        let mut best: HashMap<(&'a str, &'a str), (Cow<'a, Meta>, bool)> = HashMap::new();

        let mut following_items: Vec<&'a ListMembership> = self
            .list_items
            .values()
            .filter(|item| !item.removed && item.list_id == LIST_FOLLOWING)
            .collect();
        following_items.sort_by(|a, b| {
            b.added_at_ms
                .cmp(&a.added_at_ms)
                .then_with(|| a.meta_id.cmp(&b.meta_id))
                .then_with(|| a.kind.cmp(&b.kind))
        });

        for item in following_items {
            let key = (item.kind.as_str(), item.meta_id.as_str());
            let meta = self
                .saved_meta(&item.kind, &item.meta_id)
                .map(Cow::Borrowed)
                .or_else(|| {
                    self.history
                        .iter()
                        .find(|e| e.meta.kind == item.kind && e.meta.id == item.meta_id)
                        .map(|e| Cow::Borrowed(&e.meta))
                })
                .unwrap_or_else(|| {
                    Cow::Owned(Meta {
                        id: item.meta_id.clone(),
                        kind: item.kind.clone(),
                        ..Default::default()
                    })
                });
            consider(&mut order, &mut best, key, meta, true);
        }

        for entry in &self.history {
            if entry.watched || !entry.meta.is_episodic() {
                continue;
            }
            let key = (entry.meta.kind.as_str(), entry.meta.id.as_str());
            consider(&mut order, &mut best, key, Cow::Borrowed(&entry.meta), false);
            if !best.get(&key).is_some_and(|(_, from_saved)| *from_saved)
                && let Some(saved) = self.saved_meta(&entry.meta.kind, &entry.meta.id)
            {
                consider(&mut order, &mut best, key, Cow::Borrowed(saved), true);
            }
        }

        order
            .into_iter()
            .filter_map(|key| best.remove(&key).map(|(meta, _)| meta))
            .collect()
    }

    pub fn calendar_series(&self) -> Vec<Meta> {
        self.calendar_series_borrowed()
            .into_iter()
            .map(Cow::into_owned)
            .collect()
    }

    pub fn release_notification_metas(&self) -> Vec<Meta> {
        let mut metas = Vec::new();
        for key in &self.release_notifications {
            if let Some(meta) = self.saved_metas.get(key) {
                metas.push(meta.clone());
            } else if let Some(entry) = self
                .history
                .iter()
                .find(|entry| library_key(&entry.meta.kind, &entry.meta.id) == *key)
            {
                metas.push(entry.meta.clone());
            }
        }
        metas
    }

    pub fn episode_notifications_enabled(&self, kind: &str, id: &str) -> bool {
        self.episode_notifications.contains(&library_key(kind, id))
    }

    pub fn toggle_episode_notifications(&mut self, kind: &str, id: &str) -> bool {
        let key = library_key(kind, id);
        if self.episode_notifications.contains(&key) {
            self.episode_notifications.remove(&key);
            self.prune_saved_meta_if_orphaned(kind, id);
            false
        } else {
            self.episode_notifications.insert(key);
            true
        }
    }

    pub fn release_notifications_enabled(&self, kind: &str, id: &str) -> bool {
        self.release_notifications.contains(&library_key(kind, id))
    }

    pub fn release_notified(&self, kind: &str, id: &str) -> bool {
        self.notified_releases.contains(&library_key(kind, id))
    }

    pub fn toggle_release_notifications_at(&mut self, kind: &str, id: &str, now_ms: i64) -> bool {
        let key = library_key(kind, id);
        let ts = resolved_timestamp(now_ms);
        let prev_updated = self
            .release_notification_states
            .get(&key)
            .map_or(0, |s| s.updated_at_ms);
        let updated_ts = ts.max(prev_updated.saturating_add(1));
        if self.release_notifications.contains(&key) {
            self.release_notifications.remove(&key);
            self.notified_releases.remove(&key);
            self.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: kind.to_owned(),
                    meta_id: id.to_owned(),
                    updated_at_ms: updated_ts,
                    removed: true,
                },
            );
            self.prune_saved_meta_if_orphaned(kind, id);
            false
        } else {
            self.release_notifications.insert(key.clone());
            self.notified_releases.remove(&key);
            self.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: kind.to_owned(),
                    meta_id: id.to_owned(),
                    updated_at_ms: updated_ts,
                    removed: false,
                },
            );
            true
        }
    }

    pub fn toggle_release_notifications(&mut self, kind: &str, id: &str) -> bool {
        self.toggle_release_notifications_at(kind, id, chrono::Utc::now().timestamp_millis())
    }
}
