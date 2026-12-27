use super::model::{
    CustomList, Data, LIST_FAVORITES, LIST_FOLLOWING, LIST_WATCH_LATER, ListMembership,
    ProfilePayload, ReleaseNotificationState, WatchLaterTransition, is_active_list_id,
    is_builtin_list_id, library_key, list_item_key, merge_certification_into_meta,
    merge_season_posters_into_meta, resolved_timestamp, stores_meta, upsert_meta_into_map,
    validate_custom_list_name,
};
use crate::{addon::Meta, profiles::generate_random_hex_id};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
};

fn list_item_key_bounds(list_id: &str) -> (String, String) {
    (format!("{list_id}|"), format!("{list_id}}}"))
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
        let legacy = std::mem::take(&mut self.library);
        if !legacy.is_empty() {
            let mut history_titles: HashSet<(&str, &str)> =
                HashSet::with_capacity(self.history.len());
            let mut watched_by_video: HashSet<(&str, &str)> = HashSet::new();
            let mut watched_by_meta: HashSet<(&str, &str)> = HashSet::new();
            for entry in &self.history {
                history_titles.insert((entry.meta.kind.as_str(), entry.meta.id.as_str()));
                if entry.watched {
                    watched_by_video.insert((entry.meta.kind.as_str(), entry.video_id.as_str()));
                    watched_by_meta.insert((entry.meta.kind.as_str(), entry.meta.id.as_str()));
                }
            }
            let mut existing_locals: HashSet<(String, String)> = self
                .local_files
                .iter()
                .map(|existing| (existing.kind.clone(), existing.id.clone()))
                .collect();

            let mut dirty_keys = Vec::new();
            for meta in legacy {
                if meta.kind == "local" || meta.local.is_some() {
                    if existing_locals.insert((meta.kind.clone(), meta.id.clone())) {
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
                let is_series = meta.is_episodic();
                let target_list = if is_series
                    && (history_titles.contains(&(meta.kind.as_str(), meta.id.as_str()))
                        || self.episode_notifications.contains(&key))
                {
                    LIST_FOLLOWING
                } else if !is_series
                    && (watched_by_video.contains(&(meta.kind.as_str(), meta.video_id()))
                        || watched_by_meta.contains(&(meta.kind.as_str(), meta.id.as_str())))
                {
                    LIST_FAVORITES
                } else {
                    LIST_WATCH_LATER
                };
                let kind = meta.kind.clone();
                let meta_id = meta.id.clone();
                upsert_meta_into_map(&mut self.saved_metas, meta);
                let item_key = list_item_key(target_list, &kind, &meta_id);
                match self.list_items.get(&item_key) {
                    Some(existing) if existing.updated_at_ms >= ts => {}
                    _ => {
                        self.list_items.insert(
                            item_key.clone(),
                            ListMembership {
                                list_id: target_list.to_owned(),
                                kind,
                                meta_id,
                                added_at_ms: ts,
                                updated_at_ms: ts,
                                removed: false,
                            },
                        );
                        dirty_keys.push(item_key);
                    }
                }
            }
            for item_key in dirty_keys {
                self.mark_sync_list_item_dirty(&item_key);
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
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.id.cmp(&b.id))
        });
        lists
    }

    pub fn custom_list_by_id(&self, id: &str) -> Option<&CustomList> {
        self.custom_lists
            .iter()
            .find(|list| list.id == id && !list.removed)
    }

    fn active_list_memberships<'a>(
        &'a self,
        list_id: &'a str,
    ) -> impl Iterator<Item = &'a ListMembership> + 'a {
        let (start, end) = list_item_key_bounds(list_id);
        self.list_items
            .range(start..end)
            .map(|(_, item)| item)
            .filter(move |item| !item.removed && item.list_id == list_id)
    }

    pub fn list_metas(&self, list_id: &str) -> Vec<(Meta, i64)> {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return Vec::new();
        }
        let mut items: Vec<(Meta, i64)> = self
            .active_list_memberships(list_id)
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

    pub fn list_has_kind(&self, list_id: &str, kind: &str) -> bool {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return false;
        }
        self.active_list_memberships(list_id)
            .any(|item| item.kind == kind)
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
        self.active_list_memberships(list_id).count()
    }

    pub fn saved_meta(&self, kind: &str, id: &str) -> Option<&Meta> {
        self.saved_metas.get(&library_key(kind, id))
    }

    pub fn saved_meta_mut(&mut self, kind: &str, id: &str) -> Option<&mut Meta> {
        self.saved_metas.get_mut(&library_key(kind, id))
    }

    pub fn merge_saved_season_posters(
        &mut self,
        kind: &str,
        id: &str,
        season_posters: &BTreeMap<u32, String>,
    ) -> bool {
        let Some(meta) = self.saved_meta_mut(kind, id) else {
            return false;
        };
        merge_season_posters_into_meta(meta, season_posters)
    }

    pub fn merge_saved_certification(&mut self, kind: &str, id: &str, cert: &str) -> bool {
        let Some(meta) = self.saved_meta_mut(kind, id) else {
            return false;
        };
        merge_certification_into_meta(meta, cert)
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
            || self
                .history
                .iter()
                .any(|entry| entry.meta.kind == kind && entry.meta.id == id)
        {
            return;
        }
        self.saved_metas.remove(&key);
    }

    pub(crate) fn prune_saved_metas_if_orphaned(&mut self, candidates: &HashSet<(String, String)>) {
        if candidates.is_empty() || self.saved_metas.is_empty() {
            return;
        }
        let mut pending: HashSet<(&str, &str)> = candidates
            .iter()
            .map(|(kind, id)| (kind.as_str(), id.as_str()))
            .collect();
        for entry in &self.history {
            pending.remove(&(entry.meta.kind.as_str(), entry.meta.id.as_str()));
            if pending.is_empty() {
                return;
            }
        }
        let active_custom_ids: HashSet<&str> = self
            .custom_lists
            .iter()
            .filter(|list| !list.removed)
            .map(|list| list.id.as_str())
            .collect();
        for item in self.list_items.values() {
            if item.removed {
                continue;
            }
            let key = (item.kind.as_str(), item.meta_id.as_str());
            if pending.contains(&key)
                && (is_builtin_list_id(&item.list_id)
                    || active_custom_ids.contains(item.list_id.as_str()))
            {
                pending.remove(&key);
                if pending.is_empty() {
                    return;
                }
            }
        }
        let to_remove: Vec<String> = pending
            .into_iter()
            .filter_map(|(kind, id)| {
                let key = library_key(kind, id);
                let keep = self.release_notifications.contains(&key)
                    || self.episode_notifications.contains(&key)
                    || self.ratings.get(&key).and_then(|r| r.stars).is_some();
                (!keep).then_some(key)
            })
            .collect();
        for key in to_remove {
            self.saved_metas.remove(&key);
        }
    }

    pub(crate) fn prune_orphaned_saved_metas(&mut self) {
        let candidates: HashSet<(String, String)> = self
            .saved_metas
            .values()
            .map(|m| (m.kind.clone(), m.id.clone()))
            .collect();
        self.prune_saved_metas_if_orphaned(&candidates);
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
            key.clone(),
            ListMembership {
                list_id: list_id.to_owned(),
                kind,
                meta_id,
                added_at_ms: ts,
                updated_at_ms: updated_ts,
                removed: false,
            },
        );
        self.mark_sync_list_item_dirty(&key);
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
        self.mark_sync_list_item_dirty(&key);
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
        self.mark_sync_list_dirty(&list.id);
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
        self.mark_sync_list_dirty(id);
        Ok(())
    }

    pub(crate) fn tombstone_list_items_for_deleted_list(
        &mut self,
        list_id: &str,
        removed_at_ms: i64,
        max_item_ts: Option<i64>,
        mark_dirty: bool,
    ) -> HashSet<(String, String)> {
        let (start, end) = list_item_key_bounds(list_id);
        let mut affected = HashSet::new();
        let mut dirty_keys = Vec::new();
        for (key, item) in self.list_items.range_mut(start..end) {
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
                affected.insert((item.kind.clone(), item.meta_id.clone()));
                if mark_dirty {
                    dirty_keys.push(key.clone());
                }
            }
        }
        for key in dirty_keys {
            self.mark_sync_list_item_dirty(&key);
        }
        affected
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
        self.mark_sync_list_dirty(id);

        let affected = self.tombstone_list_items_for_deleted_list(id, ts, None, true);
        self.prune_saved_metas_if_orphaned(&affected);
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
        let is_series = meta.is_episodic()
            || self
                .saved_meta(&meta.kind, &meta.id)
                .is_some_and(Meta::is_episodic);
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

    pub fn calendar_series_refs(&self) -> Vec<Cow<'_, Meta>> {
        let mut order: Vec<(&str, &str)> = Vec::new();
        let mut best: HashMap<(&str, &str), (Cow<'_, Meta>, bool)> = HashMap::new();

        let mut following_items: Vec<&ListMembership> =
            self.active_list_memberships(LIST_FOLLOWING).collect();
        following_items.sort_by(|a, b| {
            b.added_at_ms
                .cmp(&a.added_at_ms)
                .then_with(|| a.meta_id.cmp(&b.meta_id))
                .then_with(|| a.kind.cmp(&b.kind))
        });

        let mut history_lookup: Option<HashMap<(&str, &str), &Meta>> = None;
        for item in following_items {
            let meta = if let Some(saved) = self.saved_meta(&item.kind, &item.meta_id) {
                Cow::Borrowed(saved)
            } else {
                let by_title = history_lookup.get_or_insert_with(|| {
                    let mut map = HashMap::new();
                    for entry in &self.history {
                        map.entry((entry.meta.kind.as_str(), entry.meta.id.as_str()))
                            .or_insert(&entry.meta);
                    }
                    map
                });
                if let Some(&hist_meta) = by_title.get(&(item.kind.as_str(), item.meta_id.as_str()))
                {
                    Cow::Borrowed(hist_meta)
                } else {
                    Cow::Owned(Meta {
                        id: item.meta_id.clone(),
                        kind: item.kind.clone(),
                        ..Default::default()
                    })
                }
            };
            if !meta.is_episodic() {
                continue;
            }
            let key = (item.kind.as_str(), item.meta_id.as_str());
            match best.get_mut(&key) {
                None => {
                    order.push(key);
                    best.insert(key, (meta, true));
                }
                Some((existing, existing_from_saved)) => {
                    let is_better = meta.videos.len() > existing.videos.len()
                        || (meta.videos.len() == existing.videos.len() && !*existing_from_saved);
                    if is_better {
                        *existing = meta;
                        *existing_from_saved = true;
                    }
                }
            }
        }

        for entry in &self.history {
            if entry.watched {
                continue;
            }
            let saved = self.saved_meta(&entry.meta.kind, &entry.meta.id);
            if !entry.meta.is_episodic() && !saved.is_some_and(Meta::is_episodic) {
                continue;
            }
            let key = (entry.meta.kind.as_str(), entry.meta.id.as_str());
            let candidates = [(Some(&entry.meta), false), (saved, true)];
            for (cand, from_saved) in candidates {
                let Some(meta) = cand else {
                    continue;
                };
                if !meta.is_episodic() {
                    continue;
                }
                match best.get_mut(&key) {
                    None => {
                        order.push(key);
                        best.insert(key, (Cow::Borrowed(meta), from_saved));
                    }
                    Some((existing, existing_from_saved)) => {
                        let is_better = meta.videos.len() > existing.videos.len()
                            || (meta.videos.len() == existing.videos.len()
                                && from_saved
                                && !*existing_from_saved);
                        if is_better {
                            *existing = Cow::Borrowed(meta);
                            *existing_from_saved = from_saved;
                        }
                    }
                }
            }
        }

        order
            .into_iter()
            .filter_map(|key| best.remove(&key).map(|(meta, _)| meta))
            .collect()
    }

    pub fn calendar_series(&self) -> Vec<Meta> {
        self.calendar_series_refs()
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
        let enabled = if self.release_notifications.contains(&key) {
            self.release_notifications.remove(&key);
            self.notified_releases.remove(&key);
            self.release_notification_states.insert(
                key.clone(),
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
                key.clone(),
                ReleaseNotificationState {
                    kind: kind.to_owned(),
                    meta_id: id.to_owned(),
                    updated_at_ms: updated_ts,
                    removed: false,
                },
            );
            true
        };
        if !kind.is_empty() && kind != "local" && !id.is_empty() {
            self.mark_sync_release_notification_dirty(&key);
        }
        enabled
    }

    pub fn toggle_release_notifications(&mut self, kind: &str, id: &str) -> bool {
        self.toggle_release_notifications_at(kind, id, chrono::Utc::now().timestamp_millis())
    }
}
