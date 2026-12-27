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
    profiles::{PinHash, ProfileAvatarColor, ProfileId, ProfileLockTimeout, ProfileMeta},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
};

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

    pub fn normalize_history_metas(&mut self) {
        for entry in &mut self.history {
            if entry.meta.has_heavy_history_fields() {
                if stores_meta(&entry.meta) {
                    let slim = entry.meta.slim_for_history();
                    let full = std::mem::replace(&mut entry.meta, slim);
                    upsert_meta_into_map(&mut self.saved_metas, full);
                } else {
                    entry.meta.strip_heavy_history_fields();
                }
            }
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

#[derive(Clone)]
pub struct StoredProfile {
    pub meta: ProfileMeta,
    pub payload: Option<Arc<ProfilePayload>>,
}

#[derive(Serialize)]
struct StoredProfileRef<'a> {
    id: &'a ProfileId,
    name: &'a str,
    avatar_color: ProfileAvatarColor,
    is_admin: bool,
    pin_hash: &'a Option<PinHash>,
    lock_timeout: ProfileLockTimeout,
    #[serde(skip_serializing_if = "Option::is_none")]
    payload: Option<&'a ProfilePayload>,
}

#[derive(Deserialize)]
struct StoredProfileWire {
    id: ProfileId,
    name: String,
    #[serde(default)]
    avatar_color: ProfileAvatarColor,
    #[serde(default)]
    is_admin: bool,
    #[serde(default)]
    pin_hash: Option<PinHash>,
    #[serde(default)]
    lock_timeout: ProfileLockTimeout,
    #[serde(default)]
    payload: Option<ProfilePayload>,
}

impl Serialize for StoredProfile {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let ProfileMeta {
            id,
            name,
            avatar_color,
            is_admin,
            pin_hash,
            lock_timeout,
        } = &self.meta;
        StoredProfileRef {
            id,
            name,
            avatar_color: *avatar_color,
            is_admin: *is_admin,
            pin_hash,
            lock_timeout: *lock_timeout,
            payload: self.payload.as_deref(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for StoredProfile {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = StoredProfileWire::deserialize(deserializer)?;
        Ok(Self {
            meta: ProfileMeta {
                id: wire.id,
                name: wire.name,
                avatar_color: wire.avatar_color,
                is_admin: wire.is_admin,
                pin_hash: wire.pin_hash,
                lock_timeout: wire.lock_timeout,
            },
            payload: wire.payload.map(Arc::new),
        })
    }
}

#[derive(Clone)]
pub struct Data {
    pub active_profile_id: ProfileId,
    pub profiles: Vec<StoredProfile>,
    pub active: Arc<ProfilePayload>,
    pub external_player: bool,
    pub nav_style: NavStyle,
    pub spotlight_autoplay: bool,
    pub dismissed_server_warning: bool,
    pub theme_id: String,
    pub interface_language: crate::i18n::InterfaceLanguage,
    pub ui_scale: u16,
    pub window: WindowState,
    pub torrent_profile: TorrentProfile,
    pub cache_size_gb: Option<u32>,
    pub discord_rich_presence: bool,
    pub discord_client_id: String,
    pub downloads: Vec<crate::downloads::DownloadItem>,
    pub(crate) revision: u64,
}

impl Data {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

#[derive(Serialize)]
struct DataRef<'a> {
    active_profile_id: &'a ProfileId,
    profiles: &'a [StoredProfile],
    sync_account: &'a Option<crate::sync::SyncAccount>,
    addons: &'a [Addon],
    library: &'a [Meta],
    library_updated_at: &'a BTreeMap<String, i64>,
    library_removed: &'a BTreeMap<String, i64>,
    custom_lists: &'a [CustomList],
    list_items: &'a BTreeMap<String, ListMembership>,
    saved_metas: &'a BTreeMap<String, Meta>,
    local_files: &'a [Meta],
    ratings: &'a BTreeMap<String, TitleRating>,
    library_migrated_v2: bool,
    history: &'a [Entry],
    language: &'a str,
    autoplay: bool,
    show_spotlight: bool,
    blur_unwatched: bool,
    show_player_clock: bool,
    show_player_stats: bool,
    skip_segments_enabled: bool,
    seek_seconds: i64,
    search_history: &'a [String],
    episode_notifications: &'a BTreeSet<String>,
    notified_episodes: &'a BTreeSet<String>,
    release_notifications: &'a BTreeSet<String>,
    release_notification_states: &'a BTreeMap<String, ReleaseNotificationState>,
    notified_releases: &'a BTreeSet<String>,
    player_prefs: &'a PlayerPrefs,
    external_player: bool,
    nav_style: NavStyle,
    spotlight_autoplay: bool,
    dismissed_server_warning: bool,
    theme_id: &'a str,
    interface_language: crate::i18n::InterfaceLanguage,
    ui_scale: u16,
    window: &'a WindowState,
    torrent_profile: TorrentProfile,
    cache_size_gb: Option<u32>,
    discord_rich_presence: bool,
    discord_client_id: &'a str,
    downloads: &'a [crate::downloads::DownloadItem],
}

#[derive(Deserialize)]
struct DataWire {
    #[serde(default = "default_active_profile_id")]
    active_profile_id: ProfileId,
    #[serde(default = "default_profiles")]
    profiles: Vec<StoredProfile>,
    #[serde(default)]
    sync_account: Option<crate::sync::SyncAccount>,
    #[serde(default)]
    addons: Vec<Addon>,
    #[serde(default)]
    library: Vec<Meta>,
    #[serde(default)]
    library_updated_at: BTreeMap<String, i64>,
    #[serde(default)]
    library_removed: BTreeMap<String, i64>,
    #[serde(default)]
    custom_lists: Vec<CustomList>,
    #[serde(default)]
    list_items: BTreeMap<String, ListMembership>,
    #[serde(default)]
    saved_metas: BTreeMap<String, Meta>,
    #[serde(default)]
    local_files: Vec<Meta>,
    #[serde(default)]
    ratings: BTreeMap<String, TitleRating>,
    #[serde(default)]
    library_migrated_v2: bool,
    #[serde(default)]
    history: Vec<Entry>,
    #[serde(default)]
    language: String,
    #[serde(default)]
    autoplay: bool,
    #[serde(default = "default_true")]
    show_spotlight: bool,
    #[serde(default)]
    blur_unwatched: bool,
    #[serde(default)]
    show_player_clock: bool,
    #[serde(default)]
    show_player_stats: bool,
    #[serde(default = "default_true")]
    skip_segments_enabled: bool,
    #[serde(default = "default_seek")]
    seek_seconds: i64,
    #[serde(default)]
    search_history: Vec<String>,
    #[serde(default)]
    episode_notifications: BTreeSet<String>,
    #[serde(default)]
    notified_episodes: BTreeSet<String>,
    #[serde(default)]
    release_notifications: BTreeSet<String>,
    #[serde(default)]
    release_notification_states: BTreeMap<String, ReleaseNotificationState>,
    #[serde(default)]
    notified_releases: BTreeSet<String>,
    #[serde(default)]
    player_prefs: PlayerPrefs,
    #[serde(default)]
    external_player: bool,
    #[serde(default)]
    nav_style: NavStyle,
    #[serde(default = "default_true")]
    spotlight_autoplay: bool,
    #[serde(default)]
    dismissed_server_warning: bool,
    #[serde(default = "default_theme")]
    theme_id: String,
    #[serde(default)]
    interface_language: crate::i18n::InterfaceLanguage,
    #[serde(default = "default_ui_scale")]
    ui_scale: u16,
    #[serde(default)]
    window: WindowState,
    #[serde(default)]
    torrent_profile: TorrentProfile,
    #[serde(default = "default_cache_size_gb")]
    cache_size_gb: Option<u32>,
    #[serde(default)]
    discord_rich_presence: bool,
    #[serde(default)]
    discord_client_id: String,
    #[serde(default)]
    downloads: Vec<crate::downloads::DownloadItem>,
}

impl Serialize for Data {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let Self {
            active_profile_id,
            profiles,
            active,
            external_player,
            nav_style,
            spotlight_autoplay,
            dismissed_server_warning,
            theme_id,
            interface_language,
            ui_scale,
            window,
            torrent_profile,
            cache_size_gb,
            discord_rich_presence,
            discord_client_id,
            downloads,
            revision: _,
        } = self;
        let ProfilePayload {
            sync_account,
            addons,
            library,
            library_updated_at,
            library_removed,
            custom_lists,
            list_items,
            saved_metas,
            local_files,
            ratings,
            library_migrated_v2,
            history,
            language,
            autoplay,
            show_spotlight,
            blur_unwatched,
            show_player_clock,
            show_player_stats,
            skip_segments_enabled,
            seek_seconds,
            search_history,
            episode_notifications,
            notified_episodes,
            release_notifications,
            release_notification_states,
            notified_releases,
            player_prefs,
        } = active.as_ref();
        DataRef {
            active_profile_id,
            profiles,
            sync_account,
            addons,
            library,
            library_updated_at,
            library_removed,
            custom_lists,
            list_items,
            saved_metas,
            local_files,
            ratings,
            library_migrated_v2: *library_migrated_v2,
            history,
            language,
            autoplay: *autoplay,
            show_spotlight: *show_spotlight,
            blur_unwatched: *blur_unwatched,
            show_player_clock: *show_player_clock,
            show_player_stats: *show_player_stats,
            skip_segments_enabled: *skip_segments_enabled,
            seek_seconds: *seek_seconds,
            search_history,
            episode_notifications,
            notified_episodes,
            release_notifications,
            release_notification_states,
            notified_releases,
            player_prefs,
            external_player: *external_player,
            nav_style: *nav_style,
            spotlight_autoplay: *spotlight_autoplay,
            dismissed_server_warning: *dismissed_server_warning,
            theme_id,
            interface_language: *interface_language,
            ui_scale: *ui_scale,
            window,
            torrent_profile: *torrent_profile,
            cache_size_gb: *cache_size_gb,
            discord_rich_presence: *discord_rich_presence,
            discord_client_id,
            downloads,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Data {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = DataWire::deserialize(deserializer)?;
        Ok(Self {
            active_profile_id: wire.active_profile_id,
            profiles: wire.profiles,
            active: Arc::new(ProfilePayload {
                sync_account: wire.sync_account,
                addons: wire.addons,
                library: wire.library,
                library_updated_at: wire.library_updated_at,
                library_removed: wire.library_removed,
                custom_lists: wire.custom_lists,
                list_items: wire.list_items,
                saved_metas: wire.saved_metas,
                local_files: wire.local_files,
                ratings: wire.ratings,
                library_migrated_v2: wire.library_migrated_v2,
                history: wire.history,
                language: wire.language,
                autoplay: wire.autoplay,
                show_spotlight: wire.show_spotlight,
                blur_unwatched: wire.blur_unwatched,
                show_player_clock: wire.show_player_clock,
                show_player_stats: wire.show_player_stats,
                skip_segments_enabled: wire.skip_segments_enabled,
                seek_seconds: wire.seek_seconds,
                search_history: wire.search_history,
                episode_notifications: wire.episode_notifications,
                notified_episodes: wire.notified_episodes,
                release_notifications: wire.release_notifications,
                release_notification_states: wire.release_notification_states,
                notified_releases: wire.notified_releases,
                player_prefs: wire.player_prefs,
            }),
            external_player: wire.external_player,
            nav_style: wire.nav_style,
            spotlight_autoplay: wire.spotlight_autoplay,
            dismissed_server_warning: wire.dismissed_server_warning,
            theme_id: wire.theme_id,
            interface_language: wire.interface_language,
            ui_scale: wire.ui_scale,
            window: wire.window,
            torrent_profile: wire.torrent_profile,
            cache_size_gb: wire.cache_size_gb,
            discord_rich_presence: wire.discord_rich_presence,
            discord_client_id: wire.discord_client_id,
            downloads: wire.downloads,
            revision: 0,
        })
    }
}

impl std::ops::Deref for Data {
    type Target = ProfilePayload;

    fn deref(&self) -> &Self::Target {
        self.active.as_ref()
    }
}

impl std::ops::DerefMut for Data {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.revision = self.revision.wrapping_add(1);
        Arc::make_mut(&mut self.active)
    }
}

impl Default for Data {
    fn default() -> Self {
        let mut data = Self {
            active_profile_id: default_active_profile_id(),
            profiles: default_profiles(),
            active: Arc::new(ProfilePayload::default()),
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
            revision: 0,
        };
        data.normalize_profiles();
        data
    }
}

fn merge_opt_string(target: &mut Option<String>, incoming: Option<String>) -> bool {
    if let Some(val) = incoming
        && !val.trim().is_empty()
        && target.as_deref() != Some(val.as_str())
    {
        *target = Some(val);
        return true;
    }
    false
}

fn merge_non_empty_vec<T: PartialEq>(target: &mut Vec<T>, incoming: Vec<T>) -> bool {
    if !incoming.is_empty() && *target != incoming {
        *target = incoming;
        return true;
    }
    false
}

pub(crate) fn merge_certification_into_meta(meta: &mut Meta, cert: &str) -> bool {
    let cert = cert.trim();
    if cert.is_empty() || meta.certification.as_deref() == Some(cert) {
        return false;
    }
    meta.certification = Some(cert.to_owned());
    true
}

pub(crate) fn merge_season_posters_into_meta(
    existing: &mut Meta,
    incoming: &BTreeMap<u32, String>,
) -> bool {
    let mut changed = false;
    for (season, url) in incoming {
        if !url.trim().is_empty()
            && existing.season_posters.get(season).map(String::as_str) != Some(url.as_str())
        {
            existing.season_posters.insert(*season, url.clone());
            changed = true;
        }
    }
    changed
}

pub(crate) fn merge_meta_preserve_richer(existing: &mut Meta, incoming: Meta) -> bool {
    let mut changed = false;
    if !incoming.name.trim().is_empty() && existing.name != incoming.name {
        existing.name = incoming.name;
        changed = true;
    }
    if incoming.local.is_some() && existing.local != incoming.local {
        existing.local = incoming.local;
        changed = true;
    }
    changed |= merge_opt_string(&mut existing.poster, incoming.poster);
    changed |= merge_opt_string(&mut existing.background, incoming.background);
    changed |= merge_opt_string(&mut existing.logo, incoming.logo);
    changed |= merge_opt_string(&mut existing.poster_shape, incoming.poster_shape);
    changed |= merge_opt_string(&mut existing.description, incoming.description);
    changed |= merge_opt_string(&mut existing.year, incoming.year);
    changed |= merge_opt_string(&mut existing.rating, incoming.rating);
    changed |= merge_non_empty_vec(&mut existing.genres, incoming.genres);
    if !incoming.videos.is_empty()
        && incoming.videos.len() >= existing.videos.len()
        && existing.videos != incoming.videos
    {
        existing.videos = incoming.videos;
        changed = true;
    }
    changed |= merge_opt_string(&mut existing.default_video, incoming.default_video);
    changed |= merge_opt_string(&mut existing.runtime, incoming.runtime);
    changed |= merge_non_empty_vec(&mut existing.cast, incoming.cast);
    changed |= merge_non_empty_vec(&mut existing.directors, incoming.directors);
    changed |= merge_non_empty_vec(&mut existing.writers, incoming.writers);
    changed |= merge_opt_string(&mut existing.awards, incoming.awards);
    if incoming.trailer.is_some() && existing.trailer != incoming.trailer {
        existing.trailer = incoming.trailer;
        changed = true;
    }
    changed |= merge_opt_string(&mut existing.status, incoming.status);
    if let Some(cert) = incoming.certification.as_deref() {
        changed |= merge_certification_into_meta(existing, cert);
    }
    changed |= merge_opt_string(&mut existing.country, incoming.country);
    changed |= merge_opt_string(&mut existing.language, incoming.language);
    changed |= merge_opt_string(&mut existing.imdb_id, incoming.imdb_id);
    changed |= merge_non_empty_vec(&mut existing.cast_members, incoming.cast_members);
    changed |= merge_non_empty_vec(&mut existing.trailers, incoming.trailers);
    changed |= merge_season_posters_into_meta(existing, &incoming.season_posters);
    changed
}

pub(crate) fn stores_meta(meta: &Meta) -> bool {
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
