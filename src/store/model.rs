use super::{
    history::Entry,
    prefs::{
        NavStyle, PlayerPrefs, TorrentProfile, WindowState, default_cache_size_gb, default_seek,
        default_theme, default_true, default_ui_scale,
    },
    ratings::TitleRating,
};
use crate::{
    addon::{Addon, Meta},
    profiles::{ProfileId, ProfileMeta},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const LIST_WATCH_LATER: &str = "watch_later";
pub const LIST_FOLLOWING: &str = "following";
pub const LIST_FAVORITES: &str = "favorites";
pub const CUSTOM_LIST_NAME_MAX_CHARS: usize = 60;

const RESERVED_LIST_NAMES: [&str; 5] = [
    "watch later",
    "following",
    "favorites",
    "watched",
    "local files",
];

pub fn is_builtin_list_id(id: &str) -> bool {
    matches!(id, LIST_WATCH_LATER | LIST_FOLLOWING | LIST_FAVORITES)
}

pub fn list_item_key(list_id: &str, kind: &str, id: &str) -> String {
    format!("{list_id}|{kind}:{id}")
}

pub fn library_key(kind: &str, id: &str) -> String {
    format!("{kind}:{id}")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomList {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub position: i64,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMembership {
    pub list_id: String,
    pub kind: String,
    pub meta_id: String,
    #[serde(default)]
    pub added_at_ms: i64,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseNotificationState {
    pub kind: String,
    pub meta_id: String,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub removed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchLaterTransition {
    None,
    RemovedCompletedMovie,
    MovedSeriesToFollowing,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ProfilePayload {
    #[serde(default)]
    pub sync_account: Option<crate::sync::SyncAccount>,
    #[serde(default)]
    pub addons: Vec<Addon>,
    #[serde(default)]
    pub library: Vec<Meta>,
    #[serde(default)]
    pub library_updated_at: BTreeMap<String, i64>,
    #[serde(default)]
    pub library_removed: BTreeMap<String, i64>,
    #[serde(default)]
    pub custom_lists: Vec<CustomList>,
    #[serde(default)]
    pub list_items: BTreeMap<String, ListMembership>,
    #[serde(default)]
    pub saved_metas: BTreeMap<String, Meta>,
    #[serde(default)]
    pub local_files: Vec<Meta>,
    #[serde(default)]
    pub ratings: BTreeMap<String, TitleRating>,
    #[serde(default)]
    pub library_migrated_v2: bool,
    #[serde(default)]
    pub history: Vec<Entry>,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub autoplay: bool,
    #[serde(default = "default_true")]
    pub show_spotlight: bool,
    #[serde(default)]
    pub blur_unwatched: bool,
    #[serde(default)]
    pub show_player_clock: bool,
    #[serde(default)]
    pub show_player_stats: bool,
    #[serde(default = "default_true")]
    pub skip_segments_enabled: bool,
    #[serde(default = "default_seek")]
    pub seek_seconds: i64,
    #[serde(default)]
    pub search_history: Vec<String>,
    #[serde(default)]
    pub episode_notifications: BTreeSet<String>,
    #[serde(default)]
    pub notified_episodes: BTreeSet<String>,
    #[serde(default)]
    pub release_notifications: BTreeSet<String>,
    #[serde(default)]
    pub release_notification_states: BTreeMap<String, ReleaseNotificationState>,
    #[serde(default)]
    pub notified_releases: BTreeSet<String>,
    #[serde(default)]
    pub player_prefs: PlayerPrefs,
}

impl Default for ProfilePayload {
    fn default() -> Self {
        Self {
            sync_account: None,
            addons: vec![],
            library: vec![],
            library_updated_at: BTreeMap::new(),
            library_removed: BTreeMap::new(),
            custom_lists: vec![],
            list_items: BTreeMap::new(),
            saved_metas: BTreeMap::new(),
            local_files: vec![],
            ratings: BTreeMap::new(),
            library_migrated_v2: true,
            history: vec![],
            language: String::new(),
            autoplay: false,
            show_spotlight: true,
            blur_unwatched: false,
            show_player_clock: false,
            show_player_stats: false,
            skip_segments_enabled: true,
            seek_seconds: default_seek(),
            search_history: vec![],
            episode_notifications: BTreeSet::new(),
            notified_episodes: BTreeSet::new(),
            release_notifications: BTreeSet::new(),
            release_notification_states: BTreeMap::new(),
            notified_releases: BTreeSet::new(),
            player_prefs: PlayerPrefs::default(),
        }
    }
}

impl ProfilePayload {
    pub fn is_empty(&self) -> bool {
        self.sync_account.is_none()
            && self.addons.is_empty()
            && self.library.is_empty()
            && self.list_items.is_empty()
            && self.custom_lists.is_empty()
            && self.local_files.is_empty()
            && self.history.is_empty()
            && self.ratings.is_empty()
    }

    pub fn sanitize(&mut self) {
        self.player_prefs = self.player_prefs.sanitized();
        if self.seek_seconds <= 0 {
            self.seek_seconds = default_seek();
        }
    }

    pub fn total_saved_titles_count(&self) -> usize {
        count_saved_titles(&self.custom_lists, &self.list_items, &self.local_files)
    }

    pub fn all_saved_metas(&self) -> impl Iterator<Item = &Meta> {
        self.saved_metas.values().chain(self.local_files.iter())
    }

    pub(crate) fn mark_sync_progress_dirty(&mut self, kind: &str, video_id: &str) {
        if kind.is_empty() || kind == "local" || video_id.is_empty() {
            return;
        }
        if let Some(account) = &mut self.sync_account {
            account.dirty_initialized = true;
            account.dirty.mark_progress(kind, video_id);
        }
    }

    pub(crate) fn mark_sync_progress_override_dirty(&mut self, record: crate::sync::ProgressRecord) {
        if record.kind.is_empty() || record.kind == "local" || record.video_id.is_empty() {
            return;
        }
        if let Some(account) = &mut self.sync_account {
            account.dirty_initialized = true;
            account.dirty.mark_progress_override(record);
        }
    }

    pub(crate) fn mark_sync_list_dirty(&mut self, list_id: &str) {
        if list_id.is_empty() || is_builtin_list_id(list_id) {
            return;
        }
        if let Some(account) = &mut self.sync_account {
            account.dirty_initialized = true;
            account.dirty.mark_list(list_id);
        }
    }

    pub(crate) fn mark_sync_list_item_dirty(&mut self, key: &str) {
        if key.is_empty() {
            return;
        }
        if let Some(account) = &mut self.sync_account {
            account.dirty_initialized = true;
            account.dirty.mark_list_item(key);
        }
    }

    pub(crate) fn mark_sync_release_notification_dirty(&mut self, key: &str) {
        if key.is_empty() {
            return;
        }
        if let Some(account) = &mut self.sync_account {
            account.dirty_initialized = true;
            account.dirty.mark_release_notification(key);
        }
    }

    pub(crate) fn mark_sync_rating_dirty(&mut self, key: &str) {
        if key.is_empty() {
            return;
        }
        if let Some(account) = &mut self.sync_account {
            account.dirty_initialized = true;
            account.dirty.mark_rating(key);
        }
    }
}

fn default_active_profile_id() -> ProfileId {
    ProfileId::main()
}

fn default_profiles() -> Vec<StoredProfile> {
    vec![StoredProfile {
        meta: ProfileMeta::main_default(),
        payload: None,
    }]
}

#[derive(Clone, Serialize, Deserialize)]
pub struct StoredProfile {
    #[serde(flatten)]
    pub meta: ProfileMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<ProfilePayload>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Data {
    #[serde(default = "default_active_profile_id")]
    pub active_profile_id: ProfileId,
    #[serde(default = "default_profiles")]
    pub profiles: Vec<StoredProfile>,
    #[serde(flatten)]
    pub active: ProfilePayload,
    #[serde(default)]
    pub external_player: bool,
    #[serde(default)]
    pub nav_style: NavStyle,
    #[serde(default = "default_true")]
    pub spotlight_autoplay: bool,
    #[serde(default)]
    pub dismissed_server_warning: bool,
    #[serde(default = "default_theme")]
    pub theme_id: String,
    #[serde(default)]
    pub interface_language: crate::i18n::InterfaceLanguage,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: u16,
    #[serde(default)]
    pub window: WindowState,
    #[serde(default)]
    pub torrent_profile: TorrentProfile,
    #[serde(default = "default_cache_size_gb")]
    pub cache_size_gb: Option<u32>,
    #[serde(default)]
    pub discord_rich_presence: bool,
    #[serde(default)]
    pub discord_client_id: String,
    #[serde(default)]
    pub downloads: Vec<crate::downloads::DownloadItem>,
}

impl std::ops::Deref for Data {
    type Target = ProfilePayload;

    fn deref(&self) -> &Self::Target {
        &self.active
    }
}

impl std::ops::DerefMut for Data {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.active
    }
}

impl Default for Data {
    fn default() -> Self {
        let mut data = Self {
            active_profile_id: default_active_profile_id(),
            profiles: default_profiles(),
            active: ProfilePayload::default(),
            external_player: false,
            nav_style: NavStyle::Minimalistic,
            spotlight_autoplay: true,
            dismissed_server_warning: false,
            theme_id: default_theme(),
            interface_language: crate::i18n::InterfaceLanguage::default(),
            ui_scale: default_ui_scale(),
            window: WindowState::default(),
            torrent_profile: TorrentProfile::Default,
            cache_size_gb: default_cache_size_gb(),
            discord_rich_presence: false,
            discord_client_id: String::new(),
            downloads: vec![],
        };
        data.normalize_profiles();
        data
    }
}

fn merge_opt_string(target: &mut Option<String>, incoming: Option<String>) {
    if let Some(val) = incoming
        && !val.trim().is_empty()
    {
        *target = Some(val);
    }
}

pub(crate) fn merge_meta_preserve_richer(existing: &mut Meta, incoming: Meta) -> bool {
    let before = existing.clone();
    if !incoming.name.trim().is_empty() {
        existing.name = incoming.name;
    }
    if incoming.local.is_some() {
        existing.local = incoming.local;
    }
    merge_opt_string(&mut existing.poster, incoming.poster);
    merge_opt_string(&mut existing.background, incoming.background);
    merge_opt_string(&mut existing.logo, incoming.logo);
    merge_opt_string(&mut existing.poster_shape, incoming.poster_shape);
    merge_opt_string(&mut existing.description, incoming.description);
    merge_opt_string(&mut existing.year, incoming.year);
    merge_opt_string(&mut existing.rating, incoming.rating);
    if !incoming.genres.is_empty() {
        existing.genres = incoming.genres;
    }
    if !incoming.videos.is_empty() && incoming.videos.len() >= existing.videos.len() {
        existing.videos = incoming.videos;
    }
    merge_opt_string(&mut existing.default_video, incoming.default_video);
    merge_opt_string(&mut existing.runtime, incoming.runtime);
    if !incoming.cast.is_empty() {
        existing.cast = incoming.cast;
    }
    if !incoming.directors.is_empty() {
        existing.directors = incoming.directors;
    }
    if !incoming.writers.is_empty() {
        existing.writers = incoming.writers;
    }
    merge_opt_string(&mut existing.awards, incoming.awards);
    if incoming.trailer.is_some() {
        existing.trailer = incoming.trailer;
    }
    merge_opt_string(&mut existing.status, incoming.status);
    merge_opt_string(&mut existing.certification, incoming.certification);
    merge_opt_string(&mut existing.country, incoming.country);
    merge_opt_string(&mut existing.language, incoming.language);
    merge_opt_string(&mut existing.imdb_id, incoming.imdb_id);
    if !incoming.cast_members.is_empty() {
        existing.cast_members = incoming.cast_members;
    }
    if !incoming.trailers.is_empty() {
        existing.trailers = incoming.trailers;
    }
    for (season, url) in incoming.season_posters {
        if !url.trim().is_empty() {
            existing.season_posters.insert(season, url);
        }
    }
    *existing != before
}

pub(super) fn stores_meta(meta: &Meta) -> bool {
    !meta.kind.is_empty() && !meta.id.is_empty() && meta.kind != "local" && meta.local.is_none()
}

pub(super) fn upsert_meta_into_map(saved_metas: &mut BTreeMap<String, Meta>, meta: Meta) {
    if !stores_meta(&meta) {
        return;
    }
    let key = library_key(&meta.kind, &meta.id);
    match saved_metas.entry(key) {
        std::collections::btree_map::Entry::Vacant(slot) => {
            slot.insert(meta);
        }
        std::collections::btree_map::Entry::Occupied(mut slot) => {
            merge_meta_preserve_richer(slot.get_mut(), meta);
        }
    }
}

pub(super) fn is_active_list_id(custom_lists: &[CustomList], list_id: &str) -> bool {
    is_builtin_list_id(list_id)
        || custom_lists
            .iter()
            .any(|list| list.id == list_id && !list.removed)
}

fn count_saved_titles(
    custom_lists: &[CustomList],
    list_items: &BTreeMap<String, ListMembership>,
    local_files: &[Meta],
) -> usize {
    let mut distinct: HashSet<(&str, &str)> = HashSet::new();
    for item in list_items.values() {
        if !item.removed && is_active_list_id(custom_lists, &item.list_id) {
            distinct.insert((item.kind.as_str(), item.meta_id.as_str()));
        }
    }
    distinct.len() + local_files.len()
}

pub(super) fn validate_custom_list_name(
    raw: &str,
    custom_lists: &[CustomList],
    exclude_id: Option<&str>,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("List name cannot be empty.".to_owned());
    }
    if trimmed.chars().count() > CUSTOM_LIST_NAME_MAX_CHARS {
        return Err(format!(
            "List name must be at most {CUSTOM_LIST_NAME_MAX_CHARS} characters."
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("List name cannot contain control characters.".to_owned());
    }
    let lower = trimmed.to_lowercase();
    if RESERVED_LIST_NAMES.contains(&lower.as_str()) {
        return Err("That name is reserved for a built-in list.".to_owned());
    }
    if custom_lists.iter().any(|list| {
        !list.removed
            && exclude_id.is_none_or(|id| list.id != id)
            && list.name.to_lowercase() == lower
    }) {
        return Err("A list with that name already exists.".to_owned());
    }
    Ok(trimmed.to_owned())
}

pub(super) fn resolved_timestamp(now_ms: i64) -> i64 {
    if now_ms > 0 {
        now_ms
    } else {
        chrono::Utc::now().timestamp_millis()
    }
}
