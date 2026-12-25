use super::{
    history::Entry,
    prefs::{
        NavStyle, PlayerPrefs, TorrentProfile, WindowState, default_cache_size_gb, default_seek,
        default_theme, default_true, default_ui_scale,
    },
    ratings::TitleRating,
};
use crate::{
    addon::{Addon, Meta, Video},
    profiles::{PinHash, ProfileAvatarColor, ProfileId, ProfileLockTimeout, ProfileMeta},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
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
    pub payload: Option<ProfilePayload>,
}

#[derive(Serialize)]
struct StoredProfileWireRef<'a> {
    id: &'a ProfileId,
    name: &'a str,
    avatar_color: ProfileAvatarColor,
    is_admin: bool,
    pin_hash: &'a Option<PinHash>,
    lock_timeout: ProfileLockTimeout,
    #[serde(skip_serializing_if = "Option::is_none")]
    payload: &'a Option<ProfilePayload>,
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
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        StoredProfileWireRef {
            id: &self.meta.id,
            name: &self.meta.name,
            avatar_color: self.meta.avatar_color,
            is_admin: self.meta.is_admin,
            pin_hash: &self.meta.pin_hash,
            lock_timeout: self.meta.lock_timeout,
            payload: &self.payload,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for StoredProfile {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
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
            payload: wire.payload,
        })
    }
}

#[derive(Clone)]
pub struct Data {
    pub active_profile_id: ProfileId,
    pub profiles: Vec<StoredProfile>,
    pub active: ProfilePayload,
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
}

#[derive(Serialize)]
struct DataWireRef<'a> {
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
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        DataWireRef {
            active_profile_id: &self.active_profile_id,
            profiles: &self.profiles,
            sync_account: &self.active.sync_account,
            addons: &self.active.addons,
            library: &self.active.library,
            library_updated_at: &self.active.library_updated_at,
            library_removed: &self.active.library_removed,
            custom_lists: &self.active.custom_lists,
            list_items: &self.active.list_items,
            saved_metas: &self.active.saved_metas,
            local_files: &self.active.local_files,
            ratings: &self.active.ratings,
            library_migrated_v2: self.active.library_migrated_v2,
            history: &self.active.history,
            language: &self.active.language,
            autoplay: self.active.autoplay,
            show_spotlight: self.active.show_spotlight,
            blur_unwatched: self.active.blur_unwatched,
            show_player_clock: self.active.show_player_clock,
            show_player_stats: self.active.show_player_stats,
            skip_segments_enabled: self.active.skip_segments_enabled,
            seek_seconds: self.active.seek_seconds,
            search_history: &self.active.search_history,
            episode_notifications: &self.active.episode_notifications,
            notified_episodes: &self.active.notified_episodes,
            release_notifications: &self.active.release_notifications,
            release_notification_states: &self.active.release_notification_states,
            notified_releases: &self.active.notified_releases,
            player_prefs: &self.active.player_prefs,
            external_player: self.external_player,
            nav_style: self.nav_style,
            spotlight_autoplay: self.spotlight_autoplay,
            dismissed_server_warning: self.dismissed_server_warning,
            theme_id: &self.theme_id,
            interface_language: self.interface_language,
            ui_scale: self.ui_scale,
            window: &self.window,
            torrent_profile: self.torrent_profile,
            cache_size_gb: self.cache_size_gb,
            discord_rich_presence: self.discord_rich_presence,
            discord_client_id: &self.discord_client_id,
            downloads: &self.downloads,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Data {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = DataWire::deserialize(deserializer)?;
        Ok(Self {
            active_profile_id: wire.active_profile_id,
            profiles: wire.profiles,
            active: ProfilePayload {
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
            },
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
        })
    }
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

fn opt_string_adds_or_differs(existing: &Option<String>, incoming: &Option<String>) -> bool {
    incoming
        .as_deref()
        .is_some_and(|val| !val.trim().is_empty() && existing.as_deref() != Some(val))
}

pub(crate) fn meta_has_richer_fields(existing: &Meta, incoming: &Meta) -> bool {
    if !incoming.name.trim().is_empty() && existing.name != incoming.name {
        return true;
    }
    if incoming.local.is_some() && existing.local != incoming.local {
        return true;
    }
    if opt_string_adds_or_differs(&existing.poster, &incoming.poster)
        || opt_string_adds_or_differs(&existing.background, &incoming.background)
        || opt_string_adds_or_differs(&existing.logo, &incoming.logo)
        || opt_string_adds_or_differs(&existing.poster_shape, &incoming.poster_shape)
        || opt_string_adds_or_differs(&existing.description, &incoming.description)
        || opt_string_adds_or_differs(&existing.year, &incoming.year)
        || opt_string_adds_or_differs(&existing.rating, &incoming.rating)
        || opt_string_adds_or_differs(&existing.default_video, &incoming.default_video)
        || opt_string_adds_or_differs(&existing.runtime, &incoming.runtime)
        || opt_string_adds_or_differs(&existing.awards, &incoming.awards)
        || opt_string_adds_or_differs(&existing.status, &incoming.status)
        || opt_string_adds_or_differs(&existing.certification, &incoming.certification)
        || opt_string_adds_or_differs(&existing.country, &incoming.country)
        || opt_string_adds_or_differs(&existing.language, &incoming.language)
        || opt_string_adds_or_differs(&existing.imdb_id, &incoming.imdb_id)
    {
        return true;
    }
    if (!incoming.genres.is_empty() && existing.genres != incoming.genres)
        || (!incoming.videos.is_empty()
            && incoming.videos.len() >= existing.videos.len()
            && existing.videos != incoming.videos)
        || (!incoming.cast.is_empty() && existing.cast != incoming.cast)
        || (!incoming.directors.is_empty() && existing.directors != incoming.directors)
        || (!incoming.writers.is_empty() && existing.writers != incoming.writers)
        || (incoming.trailer.is_some() && existing.trailer != incoming.trailer)
        || (!incoming.cast_members.is_empty() && existing.cast_members != incoming.cast_members)
        || (!incoming.trailers.is_empty() && existing.trailers != incoming.trailers)
    {
        return true;
    }
    incoming.season_posters.iter().any(|(season, url)| {
        !url.trim().is_empty() && existing.season_posters.get(season) != Some(url)
    })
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
    if !incoming.genres.is_empty() && existing.genres != incoming.genres {
        existing.genres = incoming.genres;
        changed = true;
    }
    if !incoming.videos.is_empty()
        && incoming.videos.len() >= existing.videos.len()
        && existing.videos != incoming.videos
    {
        existing.videos = incoming.videos;
        changed = true;
    }
    changed |= merge_opt_string(&mut existing.default_video, incoming.default_video);
    changed |= merge_opt_string(&mut existing.runtime, incoming.runtime);
    if !incoming.cast.is_empty() && existing.cast != incoming.cast {
        existing.cast = incoming.cast;
        changed = true;
    }
    if !incoming.directors.is_empty() && existing.directors != incoming.directors {
        existing.directors = incoming.directors;
        changed = true;
    }
    if !incoming.writers.is_empty() && existing.writers != incoming.writers {
        existing.writers = incoming.writers;
        changed = true;
    }
    changed |= merge_opt_string(&mut existing.awards, incoming.awards);
    if incoming.trailer.is_some() && existing.trailer != incoming.trailer {
        existing.trailer = incoming.trailer;
        changed = true;
    }
    changed |= merge_opt_string(&mut existing.status, incoming.status);
    changed |= merge_opt_string(&mut existing.certification, incoming.certification);
    changed |= merge_opt_string(&mut existing.country, incoming.country);
    changed |= merge_opt_string(&mut existing.language, incoming.language);
    changed |= merge_opt_string(&mut existing.imdb_id, incoming.imdb_id);
    if !incoming.cast_members.is_empty() && existing.cast_members != incoming.cast_members {
        existing.cast_members = incoming.cast_members;
        changed = true;
    }
    if !incoming.trailers.is_empty() && existing.trailers != incoming.trailers {
        existing.trailers = incoming.trailers;
        changed = true;
    }
    for (season, url) in incoming.season_posters {
        if !url.trim().is_empty() && existing.season_posters.get(&season) != Some(&url) {
            existing.season_posters.insert(season, url);
            changed = true;
        }
    }
    changed
}

pub(crate) fn slim_matching_video(video: &Video) -> Video {
    Video {
        id: video.id.clone(),
        title: video.title.clone(),
        season: video.season,
        episode: video.episode,
        released: None,
        description: None,
        thumbnail: video.thumbnail.clone(),
        rating: None,
        runtime: video.runtime.clone(),
        season_poster: None,
    }
}

pub(crate) fn slim_history_meta_ref(
    meta: &Meta,
    video_id: &str,
    keep_matching_video: bool,
) -> Meta {
    let videos = if keep_matching_video {
        meta.videos
            .iter()
            .find(|v| v.id == video_id)
            .map(|v| vec![slim_matching_video(v)])
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Meta {
        id: meta.id.clone(),
        kind: meta.kind.clone(),
        name: meta.name.clone(),
        local: meta.local.clone(),
        poster: meta.poster.clone(),
        background: meta.background.clone(),
        logo: None,
        poster_shape: None,
        description: None,
        year: None,
        rating: None,
        genres: Vec::new(),
        videos,
        default_video: meta.default_video.clone(),
        runtime: meta.runtime.clone(),
        cast: Vec::new(),
        directors: Vec::new(),
        writers: Vec::new(),
        awards: None,
        trailer: None,
        status: None,
        certification: None,
        country: None,
        language: None,
        imdb_id: meta.imdb_id.clone(),
        cast_members: Vec::new(),
        trailers: Vec::new(),
        season_posters: BTreeMap::new(),
    }
}

pub(crate) fn slim_history_meta_in_place(
    meta: &mut Meta,
    video_id: &str,
    keep_matching_video: bool,
) -> bool {
    let mut changed = false;
    if meta.logo.take().is_some() {
        changed = true;
    }
    if meta.poster_shape.take().is_some() {
        changed = true;
    }
    if meta.description.take().is_some() {
        changed = true;
    }
    if meta.year.take().is_some() {
        changed = true;
    }
    if meta.rating.take().is_some() {
        changed = true;
    }
    if !meta.genres.is_empty() {
        meta.genres.clear();
        meta.genres.shrink_to_fit();
        changed = true;
    }
    if !meta.cast.is_empty() {
        meta.cast.clear();
        meta.cast.shrink_to_fit();
        changed = true;
    }
    if !meta.directors.is_empty() {
        meta.directors.clear();
        meta.directors.shrink_to_fit();
        changed = true;
    }
    if !meta.writers.is_empty() {
        meta.writers.clear();
        meta.writers.shrink_to_fit();
        changed = true;
    }
    if meta.awards.take().is_some() {
        changed = true;
    }
    if meta.trailer.take().is_some() {
        changed = true;
    }
    if meta.status.take().is_some() {
        changed = true;
    }
    if meta.certification.take().is_some() {
        changed = true;
    }
    if meta.country.take().is_some() {
        changed = true;
    }
    if meta.language.take().is_some() {
        changed = true;
    }
    if !meta.cast_members.is_empty() {
        meta.cast_members.clear();
        meta.cast_members.shrink_to_fit();
        changed = true;
    }
    if !meta.trailers.is_empty() {
        meta.trailers.clear();
        meta.trailers.shrink_to_fit();
        changed = true;
    }
    if !meta.season_posters.is_empty() {
        meta.season_posters.clear();
        changed = true;
    }
    if keep_matching_video {
        if let Some(pos) = meta.videos.iter().position(|v| v.id == video_id) {
            let mut matched = meta.videos.swap_remove(pos);
            if !meta.videos.is_empty() {
                changed = true;
            }
            if matched.released.take().is_some() {
                changed = true;
            }
            if matched.description.take().is_some() {
                changed = true;
            }
            if matched.rating.take().is_some() {
                changed = true;
            }
            if matched.season_poster.take().is_some() {
                changed = true;
            }
            meta.videos = vec![matched];
        } else if !meta.videos.is_empty() {
            meta.videos = Vec::new();
            changed = true;
        }
    } else if !meta.videos.is_empty() {
        meta.videos = Vec::new();
        changed = true;
    }
    changed
}

impl ProfilePayload {
    pub fn normalize_history_metas(&mut self) {
        for entry in &mut self.history {
            if !stores_meta(&entry.meta) {
                continue;
            }
            let keep_video = entry.should_keep_matching_video(&entry.meta);
            let key = library_key(&entry.meta.kind, &entry.meta.id);
            let needs_upsert = match self.saved_metas.get(&key) {
                None => true,
                Some(existing) => meta_has_richer_fields(existing, &entry.meta),
            };
            if needs_upsert {
                let slim = slim_history_meta_ref(&entry.meta, &entry.video_id, keep_video);
                let full = std::mem::replace(&mut entry.meta, slim);
                upsert_meta_into_map(&mut self.saved_metas, full);
            } else {
                slim_history_meta_in_place(&mut entry.meta, &entry.video_id, keep_video);
            }
        }
    }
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
