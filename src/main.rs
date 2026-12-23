mod addon;
mod calendar;
mod details_enrichment;
mod discord;
mod downloads;
mod engine;
mod i18n;
mod mpris;
mod player;
mod profiles;
mod release_notifications;
mod server;
mod skip_segments;
mod store;
mod sync;
mod ui;

use addon::{Addon, Catalog, Meta, Stream, Subtitle};
use async_channel::Sender;
use chrono::Datelike;
use gpui::{prelude::*, *};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io::Read,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use store::{Data, Entry};

pub const CINEMA: &str = "https://v3-cinemeta.strem.io/manifest.json";
pub const APP_ID: &str = "lumenfin";
pub const PLAYER_OVERLAY_IDLE_TIMEOUT: Duration = Duration::from_secs(3);
pub const TOAST_AUTO_DISMISS: Duration = Duration::from_millis(3500);
const ART_CACHE_LIMIT: usize = 450;
const ART_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
const ART_NOT_FOUND_RETRY_COOLDOWN: Duration = Duration::from_secs(10 * 60);
const METAHUB_STALE_404_MIN_AGE_SECS: u64 = 1800;
const METAHUB_CACHE_BUST_BUCKET_SECS: u64 = 6 * 3600;
const VOLUME_SAVE_DEBOUNCE: Duration = Duration::from_millis(350);
const MAX_NAV_HISTORY: usize = 64;
const UPDATE_POLL_INTERVAL: Duration = Duration::from_secs(2);

const ICON_SVG: &[u8] = include_bytes!("../assets/lumenfin.svg");
const ICON_PNG_256: &[u8] = include_bytes!("../assets/lumenfin-256.png");
const ICON_PNG_128: &[u8] = include_bytes!("../assets/lumenfin-128.png");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Board,
    Discover,
    Library,
    ContinueWatching,
    Calendar,
    Addons,
    Settings,
    Search,
    Details,
    Downloads,
    UserProfiles,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum WatchlistView {
    #[default]
    WatchLater,
    Following,
    Favorites,
    Watched,
    Custom(String),
    LocalFiles,
}

pub(crate) fn resolve_watchlist_view(data: &Data, view: &WatchlistView) -> WatchlistView {
    match view {
        WatchlistView::Custom(id) if data.custom_list_by_id(id).is_none() => {
            WatchlistView::WatchLater
        }
        WatchlistView::LocalFiles if data.local_files.is_empty() => WatchlistView::WatchLater,
        other => other.clone(),
    }
}

pub(crate) fn submit_create_list_action(
    data: &mut Data,
    name: &str,
    attach_meta: Option<Meta>,
    now_ms: i64,
) -> Result<(store::CustomList, bool), String> {
    let list = data.create_custom_list(name, now_ms)?;
    let attached = attach_meta.is_some_and(|meta| data.add_to_list(&list.id, meta, now_ms));
    Ok((list, attached))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LibrarySort {
    #[default]
    LastAdded,
    LastWatched,
    Name,
    NameReverse,
    NotWatched,
    Watched,
}

impl LibrarySort {
    pub const ALL: [Self; 6] = [
        Self::LastAdded,
        Self::LastWatched,
        Self::Name,
        Self::NameReverse,
        Self::NotWatched,
        Self::Watched,
    ];

    pub const WATCH_LATER: [Self; 3] = [Self::LastAdded, Self::Name, Self::NameReverse];

    pub const WATCHED: [Self; 3] = [Self::LastWatched, Self::Name, Self::NameReverse];

    pub fn available_for(view: &WatchlistView) -> &'static [Self] {
        match view {
            WatchlistView::WatchLater => &Self::WATCH_LATER,
            WatchlistView::Watched => &Self::WATCHED,
            WatchlistView::Following
            | WatchlistView::Favorites
            | WatchlistView::Custom(_)
            | WatchlistView::LocalFiles => &Self::ALL,
        }
    }

    pub fn requires_watch_history(self) -> bool {
        matches!(self, Self::LastWatched | Self::NotWatched | Self::Watched)
    }

    pub fn is_watch_filter(self) -> bool {
        matches!(self, Self::NotWatched | Self::Watched)
    }

    pub fn resolve_for(self, view: &WatchlistView) -> Self {
        match view {
            WatchlistView::WatchLater if self.requires_watch_history() => Self::LastAdded,
            WatchlistView::Watched if !Self::WATCHED.contains(&self) => Self::LastWatched,
            _ => self,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::LastWatched => "Last Watched",
            Self::Name => "Name",
            Self::NameReverse => "Name Z–A",
            Self::NotWatched => "Not Watched",
            Self::Watched => "Watched",
            Self::LastAdded => "Last Added",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AddonsCatalog {
    #[default]
    Installed,
    Official,
    Community,
}

impl AddonsCatalog {
    pub const ALL: [Self; 3] = [Self::Installed, Self::Official, Self::Community];

    pub fn label(self) -> &'static str {
        match self {
            Self::Installed => "Installed",
            Self::Official => "Official",
            Self::Community => "Community",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SettingsSection {
    Account,
    #[default]
    Interface,
    Player,
    Device,
    Streaming,
    ManageProfiles,
    Shortcuts,
    Help,
}

impl SettingsSection {
    pub fn label(self) -> &'static str {
        use crate::i18n::{TextKey, tr};
        match self {
            Self::Account => tr(TextKey::SettingsAccount),
            Self::Interface => tr(TextKey::SettingsInterface),
            Self::Player => tr(TextKey::SettingsPlayer),
            Self::Device => tr(TextKey::SettingsDevice),
            Self::Streaming => tr(TextKey::SettingsStreaming),
            Self::ManageProfiles => tr(TextKey::SettingsManageProfiles),
            Self::Shortcuts => tr(TextKey::SettingsShortcuts),
            Self::Help => tr(TextKey::SettingsHelp),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContinueWatchingTarget {
    pub kind: String,
    pub id: String,
    pub video_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContinueWatchingDismissScope {
    Title,
    Episode,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContinueWatchingContextMenu {
    pub target: ContinueWatchingTarget,
    pub position: Point<Pixels>,
    pub dismiss_scope: ContinueWatchingDismissScope,
}

pub(crate) enum ContinueWatchingResumePlan {
    StartSavedStream {
        meta: Meta,
        video_id: String,
        stream: Stream,
        provider_url: Option<url::Url>,
        autoplay_group: Option<(usize, String)>,
    },
    StartLocalFile {
        meta: Meta,
        video_id: String,
        stream: Stream,
    },
    MissingLocalFile,
    FallbackToDetails {
        meta: Meta,
        video_id: String,
    },
    MissingEntry,
}

impl std::fmt::Debug for ContinueWatchingResumePlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StartSavedStream {
                meta,
                video_id,
                stream,
                provider_url,
                autoplay_group,
            } => f
                .debug_struct("StartSavedStream")
                .field("meta_id", &meta.id)
                .field("video_id", video_id)
                .field("stream_url", &stream.url)
                .field("provider_url", provider_url)
                .field("autoplay_group", autoplay_group)
                .finish(),
            Self::StartLocalFile {
                meta,
                video_id,
                stream,
            } => f
                .debug_struct("StartLocalFile")
                .field("meta_id", &meta.id)
                .field("video_id", video_id)
                .field("stream_url", &stream.url)
                .finish(),
            Self::MissingLocalFile => f.write_str("MissingLocalFile"),
            Self::FallbackToDetails { meta, video_id } => f
                .debug_struct("FallbackToDetails")
                .field("meta_id", &meta.id)
                .field("video_id", video_id)
                .finish(),
            Self::MissingEntry => f.write_str("MissingEntry"),
        }
    }
}

pub(crate) fn resolve_continue_watching_resume(
    history: &[Entry],
    addons: &[Addon],
    target: &ContinueWatchingTarget,
) -> ContinueWatchingResumePlan {
    let entry = history
        .iter()
        .find(|e| {
            e.meta.kind == target.kind
                && e.meta.id == target.id
                && e.video_id == target.video_id
                && !e.watched
        })
        .or_else(|| {
            history.iter().find(|e| {
                e.meta.kind == target.kind
                    && e.meta.id == target.id
                    && e.video_id == target.video_id
            })
        });

    let Some(entry) = entry else {
        return ContinueWatchingResumePlan::MissingEntry;
    };

    if let Some(path) = &entry.meta.local {
        if !path.is_file() {
            return ContinueWatchingResumePlan::MissingLocalFile;
        }
        if let Some(saved) = &entry.last_stream {
            return ContinueWatchingResumePlan::StartSavedStream {
                meta: entry.meta.clone(),
                video_id: entry.video_id.clone(),
                stream: saved.to_stream(),
                provider_url: saved.provider_url.clone(),
                autoplay_group: None,
            };
        }
        if let Ok(url) = url::Url::from_file_path(path) {
            return ContinueWatchingResumePlan::StartLocalFile {
                meta: entry.meta.clone(),
                video_id: entry.video_id.clone(),
                stream: Stream {
                    binge_group: None,
                    name: "Local file".into(),
                    description: path.display().to_string(),
                    label: entry.meta.name.clone(),
                    url,
                    external: false,
                    informational: false,
                    headers: Default::default(),
                    subtitles: vec![],
                },
            };
        }
        return ContinueWatchingResumePlan::FallbackToDetails {
            meta: entry.meta.clone(),
            video_id: entry.video_id.clone(),
        };
    }

    if let Some(saved) = &entry.last_stream {
        let autoplay_group = saved.binge_group.clone().and_then(|group| {
            let provider = saved
                .provider_url
                .as_ref()
                .and_then(|pu| addons.iter().position(|a| &a.url == pu))?;
            Some((provider, group))
        });
        return ContinueWatchingResumePlan::StartSavedStream {
            meta: entry.meta.clone(),
            video_id: entry.video_id.clone(),
            stream: saved.to_stream(),
            provider_url: saved.provider_url.clone(),
            autoplay_group,
        };
    }

    ContinueWatchingResumePlan::FallbackToDetails {
        meta: entry.meta.clone(),
        video_id: entry.video_id.clone(),
    }
}

pub(crate) fn should_hydrate_playing_meta(meta: &Meta, video_id: &str) -> bool {
    meta.local.is_none()
        && meta.videos.is_empty()
        && (meta.kind == "series" || meta.kind == "anime" || video_id != meta.id)
}

pub(crate) fn enrich_stored_meta(data: &mut Data, fresh: &Meta) -> bool {
    let mut changed = false;
    if let Some(saved) = data.saved_meta_mut(&fresh.kind, &fresh.id)
        && store::merge_meta_preserve_richer(saved, fresh.clone())
    {
        changed = true;
    }
    for saved in &mut data.local_files {
        if saved.id == fresh.id
            && saved.kind == fresh.kind
            && store::merge_meta_preserve_richer(saved, fresh.clone())
        {
            changed = true;
        }
    }
    for entry in &mut data.history {
        if entry.meta.id == fresh.id
            && entry.meta.kind == fresh.kind
            && store::merge_meta_preserve_richer(&mut entry.meta, fresh.clone())
        {
            changed = true;
        }
    }
    changed
}

pub(crate) fn entry_needs_watched_meta_hydration(entry: &Entry, has_series_videos: bool) -> bool {
    if !entry.watched || entry.meta.local.is_some() {
        return false;
    }
    if entry.meta.name.trim().is_empty() || entry.meta.poster.is_none() {
        return true;
    }
    entry.meta.kind == "series" && !has_series_videos
}

pub(crate) fn entry_needs_continue_watching_meta_hydration(entry: &Entry) -> bool {
    if entry.watched || entry.meta.local.is_some() {
        return false;
    }
    if entry.meta.background.is_none() {
        return true;
    }
    let is_episodic = entry.meta.kind == "series"
        || entry.meta.kind == "anime"
        || entry.video_id != entry.meta.id;
    if !is_episodic {
        return false;
    }
    entry
        .meta
        .videos
        .iter()
        .find(|v| v.id == entry.video_id)
        .is_none_or(|v| v.thumbnail.is_none())
}

fn is_richer_meta_for_entry(candidate: &Meta, entry: &Entry) -> bool {
    if candidate.kind != entry.meta.kind || candidate.id != entry.meta.id {
        return false;
    }
    if candidate.videos.len() < entry.meta.videos.len() {
        return false;
    }
    if entry.meta.background.is_some() && candidate.background.is_none() {
        return false;
    }
    let adds_background = entry.meta.background.is_none() && candidate.background.is_some();
    let adds_videos = candidate.videos.len() > entry.meta.videos.len();
    let current_has_thumb = entry
        .meta
        .videos
        .iter()
        .find(|v| v.id == entry.video_id)
        .is_some_and(|v| v.thumbnail.is_some());
    let candidate_has_thumb = candidate
        .videos
        .iter()
        .find(|v| v.id == entry.video_id)
        .is_some_and(|v| v.thumbnail.is_some());
    adds_background || adds_videos || (!current_has_thumb && candidate_has_thumb)
}

fn fetch_meta_from_addons(addons: &[Addon], kind: &str, id: &str) -> Result<Meta, String> {
    let mut result = Err("No metadata provider for this title.".into());
    for a in addons.iter().filter(|a| a.supports("meta", kind, id)) {
        result = a.meta(kind, id);
        if result.is_ok() {
            break;
        }
    }
    result
}

fn auto_prefetch_details_video(meta: &Meta) -> Option<String> {
    (meta.local.is_none()
        && meta.kind.eq_ignore_ascii_case("movie")
        && meta.videos.is_empty()
        && !meta.video_id().is_empty())
    .then(|| meta.video_id().to_owned())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SeasonDisplayMode {
    #[default]
    Posters,
    Chips,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Dropdown {
    #[default]
    None,
    ProfileMenu,
    SearchDropdown,
    DiscoverType,
    DiscoverCatalog,
    DiscoverGenre,
    LibraryType,
    AddonsCatalog,
    AddonsType,
    DetailsAddon,
    DetailsActions,
    DetailsLists,
    DetailsTrailerCategory,
}

pub enum ArtEntry {
    Pending,
    Loaded(Arc<RenderImage>),
    Failed { at: Instant, retry_after: Duration },
}

pub enum ArtFetchResult {
    Loaded(Arc<RenderImage>),
    NotFound,
    Failed,
}

pub(crate) fn metahub_stale_404_retry_url(
    src: &str,
    status: reqwest::StatusCode,
    cf_cache_status: Option<&str>,
    age_secs: Option<u64>,
    now_unix_secs: u64,
) -> Option<String> {
    if status != reqwest::StatusCode::NOT_FOUND {
        return None;
    }
    if !cf_cache_status.is_some_and(|v| v.trim().eq_ignore_ascii_case("HIT")) {
        return None;
    }
    if !age_secs.is_some_and(|age| age >= METAHUB_STALE_404_MIN_AGE_SECS) {
        return None;
    }
    let parsed = url::Url::parse(src).ok()?;
    if parsed.scheme() != "https" || parsed.query().is_some() {
        return None;
    }
    if !matches!(
        parsed.host_str(),
        Some("episodes.metahub.space" | "images.metahub.space")
    ) {
        return None;
    }
    Some(format!(
        "{src}?r={}",
        now_unix_secs / METAHUB_CACHE_BUST_BUCKET_SECS
    ))
}

pub(crate) fn next_art_url_in_chain<'a>(
    art: &HashMap<String, ArtEntry>,
    candidates: &[Option<&'a String>],
) -> Option<&'a str> {
    let mut seen: Vec<&'a str> = Vec::with_capacity(candidates.len());
    for candidate in candidates.iter().flatten() {
        let url = candidate.as_str();
        if url.is_empty() || seen.contains(&url) {
            continue;
        }
        seen.push(url);
        match art.get(url) {
            Some(ArtEntry::Loaded(_) | ArtEntry::Pending) => return None,
            Some(ArtEntry::Failed { at, retry_after }) if at.elapsed() < *retry_after => continue,
            Some(ArtEntry::Failed { .. }) | None => return Some(url),
        }
    }
    None
}

pub(crate) fn loaded_art_url_in_chain<'a>(
    art: &HashMap<String, ArtEntry>,
    candidates: &[Option<&'a String>],
) -> Option<&'a str> {
    for candidate in candidates.iter().flatten() {
        let url = candidate.as_str();
        if url.is_empty() {
            continue;
        }
        if matches!(art.get(url), Some(ArtEntry::Loaded(_))) {
            return Some(url);
        }
    }
    None
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SearchAction {
    Empty,
    InstallAddon(String),
    PlayDirectUrl(String),
    SearchQuery,
}

pub(crate) fn classify_search_input(raw: &str) -> SearchAction {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return SearchAction::Empty;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("stremio://") {
        return SearchAction::InstallAddon(trimmed.to_owned());
    }
    if lower.starts_with("magnet:") {
        return SearchAction::PlayDirectUrl(trimmed.to_owned());
    }
    if (lower.starts_with("http://") || lower.starts_with("https://"))
        && let Ok(parsed) = url::Url::parse(trimmed)
    {
        if parsed.path().ends_with("/manifest.json") {
            return SearchAction::InstallAddon(trimmed.to_owned());
        }
        return SearchAction::PlayDirectUrl(trimmed.to_owned());
    }
    SearchAction::SearchQuery
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AddonDetailInfo {
    pub name: String,
    pub version: Option<String>,
    pub description: String,
    pub logo: Option<String>,
    pub types: Vec<String>,
    pub resources: Vec<String>,
    pub manifest_url: String,
    pub configure_url: Option<String>,
    pub installed: bool,
    pub required: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileFormState {
    pub name: String,
    pub avatar_color: profiles::ProfileAvatarColor,
    pub copy_addons: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinFormState {
    pub current_pin: String,
    pub new_pin: String,
    pub confirm_pin: String,
    pub error: Option<String>,
}

impl PinFormState {
    pub fn clear(&mut self) {
        self.current_pin.clear();
        self.new_pin.clear();
        self.confirm_pin.clear();
        self.error = None;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloneAddonsFormState {
    pub target_id: Option<profiles::ProfileId>,
    pub mode: profiles::CloneAddonsMode,
    pub error: Option<String>,
}

impl Default for CloneAddonsFormState {
    fn default() -> Self {
        Self {
            target_id: None,
            mode: profiles::CloneAddonsMode::Merge,
            error: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountSecurityFormState {
    pub current_password: String,
    pub new_password: String,
    pub confirm_password: String,
    pub revoke_other_sessions: bool,
    pub delete_password: String,
    pub sessions: Vec<sync::SessionInfo>,
    pub sessions_loading: bool,
    pub sessions_loaded: bool,
    pub busy: bool,
    pub error: Option<String>,
}

impl Default for AccountSecurityFormState {
    fn default() -> Self {
        Self {
            current_password: String::new(),
            new_password: String::new(),
            confirm_password: String::new(),
            revoke_other_sessions: true,
            delete_password: String::new(),
            sessions: vec![],
            sessions_loading: false,
            sessions_loaded: false,
            busy: false,
            error: None,
        }
    }
}

impl AccountSecurityFormState {
    pub fn clear_secrets(&mut self) {
        self.current_password.clear();
        self.new_password.clear();
        self.confirm_password.clear();
        self.delete_password.clear();
        self.error = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PinSetupMode {
    Set,
    Change,
    Remove,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Modal {
    #[default]
    None,
    AddAddon,
    AddonDetails(AddonDetailInfo),
    Share {
        title: String,
        url: String,
    },
    Shortcuts,
    CreateProfile,
    EditProfile {
        profile_id: profiles::ProfileId,
    },
    DeleteProfile {
        profile_id: profiles::ProfileId,
    },
    PinSetup {
        profile_id: profiles::ProfileId,
        mode: PinSetupMode,
    },
    PinChallenge {
        target_profile_id: profiles::ProfileId,
        stay_in_settings: bool,
    },
    CloneAddons,
    ChangePassword,
    ActiveSessions,
    ConfirmClearCloudHistory,
    DeleteAccount,
    CreateList {
        attach_meta: Option<Box<addon::Meta>>,
    },
    RenameList {
        list_id: String,
    },
    DeleteList {
        list_id: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ActiveInput {
    #[default]
    None,
    Search,
    AddAddonUrl,
    EpisodeSearch,
    AddonsSearch,
    SettingsSearch,
    DownloadsSearch,
    SyncServerUrl,
    SyncEmail,
    SyncPassword,
    SyncConfirmPassword,
    DiscordClientId,
    ProfileName,
    PinCurrent,
    PinNew,
    PinConfirm,
    PinChallenge,
    AccountCurrentPassword,
    AccountNewPassword,
    AccountConfirmPassword,
    AccountDeletePassword,
    ListName,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PlayerMenu {
    #[default]
    None,
    Subtitles,
    Audio,
    Speed,
    Cast,
    Options,
    SideDrawer,
}

#[derive(Clone, Debug, Default)]
pub struct PlayerOverlayIdle {
    hidden: bool,
    seq: u64,
    armed_seq: u64,
    last_mouse_pos: Option<(f32, f32)>,
}

impl PlayerOverlayIdle {
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn wake(&mut self) {
        self.hidden = false;
        self.seq = self.seq.wrapping_add(1);
    }

    pub fn seed_mouse_pos(&mut self, pos: (f32, f32)) {
        if self.last_mouse_pos.is_none() {
            self.last_mouse_pos = Some(pos);
        }
    }

    pub fn on_mouse_move(&mut self, pos: (f32, f32)) -> bool {
        if let Some((lx, ly)) = self.last_mouse_pos
            && (pos.0 - lx).hypot(pos.1 - ly) < 1.0
        {
            return false;
        }
        self.last_mouse_pos = Some(pos);
        self.wake();
        true
    }

    pub fn defer_hide(&mut self) {
        if !self.hidden {
            self.armed_seq = self.seq.wrapping_sub(1);
        }
    }

    pub fn take_timer_to_arm(&mut self, keep_visible: bool) -> Option<u64> {
        if self.hidden || keep_visible || self.armed_seq == self.seq {
            return None;
        }
        self.armed_seq = self.seq;
        Some(self.seq)
    }

    pub fn try_hide(
        &mut self,
        seq: u64,
        playing: bool,
        external_player: bool,
        keep_visible: bool,
    ) -> bool {
        if self.hidden || self.seq != seq || !playing || external_player {
            return false;
        }
        if keep_visible {
            self.armed_seq = self.seq.wrapping_sub(1);
            return false;
        }
        self.hidden = true;
        true
    }

    pub fn hide_immediately(
        &mut self,
        playing: bool,
        external_player: bool,
        keep_visible: bool,
    ) -> bool {
        if self.hidden || !playing || external_player {
            return false;
        }
        if keep_visible {
            self.armed_seq = self.seq.wrapping_sub(1);
            return false;
        }
        self.hidden = true;
        self.seq = self.seq.wrapping_add(1);
        self.armed_seq = self.seq;
        true
    }

    pub fn reset(&mut self) {
        self.hidden = false;
        self.seq = self.seq.wrapping_add(1);
        self.armed_seq = self.seq;
        self.last_mouse_pos = None;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct DropCounts {
    ui_pipe: u64,
    vo: u64,
    decoder: u64,
}

impl DropCounts {
    fn total(self) -> u64 {
        self.ui_pipe
            .saturating_add(self.vo)
            .saturating_add(self.decoder)
    }

    fn saturating_sub(self, previous: Self) -> Self {
        Self {
            ui_pipe: self.ui_pipe.saturating_sub(previous.ui_pipe),
            vo: self.vo.saturating_sub(previous.vo),
            decoder: self.decoder.saturating_sub(previous.decoder),
        }
    }
}

#[derive(Default)]
pub struct FrameMetrics {
    pub presented_frames: u64,
    pub presented_fps: f64,
    pub frame_ms_avg: f64,
    pub frame_ms_max: f64,
    pub late_frames: u64,
    pub recent_late_frames: u64,
    window_times: VecDeque<(Instant, DropCounts)>,
    pending: bool,
    superseded: u64,
    recent_drops: DropCounts,
    native_measured: bool,
}

impl FrameMetrics {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn clear_gap(&mut self) {
        self.window_times.clear();
        self.presented_fps = 0.;
        self.recent_drops = DropCounts::default();
        self.frame_ms_avg = 0.;
        self.frame_ms_max = 0.;
        self.recent_late_frames = 0;
        self.native_measured = false;
    }

    fn queue_frame(&mut self) {
        if self.pending {
            self.superseded += 1;
        }
        self.pending = true;
    }

    #[cfg(test)]
    fn draw_pending(&mut self, stats: &player::PlayerStats, paused: bool) {
        self.draw_pending_with_speed(stats, paused, 1.0);
    }

    fn draw_pending_with_speed(&mut self, stats: &player::PlayerStats, paused: bool, speed: f64) {
        if std::mem::take(&mut self.pending) {
            if paused {
                self.presented_frames += 1;
                self.clear_gap();
            } else {
                let target_fps = if stats.container_fps > 1.0 && speed.is_finite() && speed > 0.0 {
                    stats.container_fps * speed
                } else {
                    0.0
                };
                self.record_frame_at_with_target(
                    Instant::now(),
                    self.drop_counts(stats),
                    target_fps,
                );
            }
        }
    }

    fn drop_counts(&self, stats: &player::PlayerStats) -> DropCounts {
        DropCounts {
            ui_pipe: self.superseded.saturating_add(stats.pipe_drops),
            vo: stats.mpv_vo_drops,
            decoder: stats.mpv_decoder_drops,
        }
    }

    fn total_drops(&self, stats: &player::PlayerStats) -> u64 {
        self.drop_counts(stats).total()
    }

    fn measuring(&self) -> bool {
        if self.native_measured {
            return false;
        }
        match (self.window_times.front(), self.window_times.back()) {
            (Some((first, _)), Some((last, _))) => {
                last.duration_since(*first) < Duration::from_millis(500)
            }
            _ => true,
        }
    }

    pub fn sync_from_native(
        &mut self,
        native: wayland_video::NativeFrameTelemetry,
        stats: &player::PlayerStats,
        paused: bool,
    ) {
        if paused {
            self.presented_frames = native.presented_frames;
            self.clear_gap();
            return;
        }
        let now = Instant::now();
        let drops = self.drop_counts(stats);
        if self
            .window_times
            .back()
            .is_some_and(|(prev, _)| now.duration_since(*prev) > Duration::from_secs(2))
        {
            self.window_times.clear();
        }
        self.window_times.push_back((now, drops));
        while self
            .window_times
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.window_times.pop_front();
        }
        if let Some(&(_, previous)) = self.window_times.front() {
            self.recent_drops = drops.saturating_sub(previous);
        }
        self.presented_frames = native.presented_frames;
        self.presented_fps = native.presented_fps;
        self.frame_ms_avg = native.frame_ms_avg;
        self.frame_ms_max = native.frame_ms_max;
        self.recent_late_frames = native.late_frames_recent;
        self.late_frames = native.late_frames_total;
        self.native_measured = native.presented_frames >= 2 && native.presented_fps > 0.0;
    }

    #[cfg(test)]
    fn record_frame_at(&mut self, now: Instant, drops: DropCounts) {
        self.record_frame_at_with_target(now, drops, 0.0);
    }

    fn record_frame_at_with_target(&mut self, now: Instant, drops: DropCounts, target_fps: f64) {
        let prev_dt = self
            .window_times
            .back()
            .map(|(prev, _)| now.duration_since(*prev));
        if prev_dt.is_some_and(|dt| dt > Duration::from_millis(500)) {
            self.clear_gap();
        } else if let Some(dt) = prev_dt
            && target_fps > 1.0
            && dt.as_secs_f64() * 1000.0 > (1000.0 / target_fps) * 1.45
        {
            self.late_frames += 1;
        }
        self.native_measured = false;
        self.presented_frames += 1;
        self.window_times.push_back((now, drops));
        while self
            .window_times
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.window_times.pop_front();
        }
        if let Some(&(start, previous)) = self.window_times.front() {
            self.recent_drops = drops.saturating_sub(previous);
            let seconds = now.duration_since(start).as_secs_f64();
            if seconds > 0. {
                self.presented_fps = (self.window_times.len() - 1) as f64 / seconds;
                self.frame_ms_avg = 1000. / self.presented_fps;
                self.frame_ms_max = self
                    .window_times
                    .iter()
                    .zip(self.window_times.iter().skip(1))
                    .map(|((a, _), (b, _))| b.duration_since(*a).as_secs_f64() * 1000.)
                    .fold(0., f64::max);
                self.recent_late_frames = if target_fps > 1.0 {
                    let threshold_ms = (1000.0 / target_fps) * 1.45;
                    self.window_times
                        .iter()
                        .zip(self.window_times.iter().skip(1))
                        .filter(|((a, _), (b, _))| {
                            b.duration_since(*a).as_secs_f64() * 1000. > threshold_ms
                        })
                        .count() as u64
                } else {
                    0
                };
            }
        }
    }
}

#[derive(Clone)]
pub struct Shelf {
    pub addon: usize,
    pub catalog: Catalog,
    pub items: Vec<Meta>,
    pub error: Option<String>,
    pub loading: bool,
    pub more: bool,
}

#[derive(Clone)]
pub struct Screen {
    pub devices: Vec<server::Device>,
    pub listings: Vec<addon::Listing>,
    pub page: Page,
    pub page_scroll: ScrollHandle,
    pub shelves: Vec<Shelf>,
    pub query: String,
    pub genre: String,
    pub discover_type: String,
    pub discover_selected: usize,
    pub title: Option<Arc<Meta>>,
    pub season: u32,
    pub video: String,
    pub episode_search: String,
    pub description_expanded: bool,
    pub details_enrichment: Option<details_enrichment::DetailsEnrichment>,
    pub details_enrichment_requested: bool,
    pub details_enrichment_in_flight: bool,
    pub details_certification_requested: bool,
    pub details_cast_photos_requested: HashSet<String>,
    pub details_season_mode: SeasonDisplayMode,
    pub details_hovered_season: Option<u32>,
    pub details_trailer_category: Option<String>,
    pub details_episode_search_open: bool,
    pub details_episodes_scroll: ScrollHandle,
    pub details_seasons_scroll: ScrollHandle,
    pub details_seasons_auto_scrolled: bool,
    pub details_episodes_auto_scrolled_season: Option<u32>,
    pub details_cast_scroll: ScrollHandle,
    pub details_trailers_scroll: ScrollHandle,
    pub sources: Vec<(usize, Stream)>,
    pub details_addon_filter: Option<usize>,
    pub watchlist_view: WatchlistView,
    pub library_type: Option<String>,
    pub library_sort: LibrarySort,
    pub calendar_year: i32,
    pub calendar_month: u32,
    pub calendar_selected_day: u32,
    pub addons_catalog: AddonsCatalog,
    pub addons_type: Option<String>,
    pub addons_filter: String,
    pub settings_section: SettingsSection,
    pub settings_search: String,
    pub downloads_filter: downloads::DownloadsFilter,
    pub downloads_search: String,
    pub torbox_only: bool,
    pub limit: usize,
    pub autoplay_group: Option<(usize, String)>,
    pub waiting_subs: usize,
    pub selected: Option<(usize, Stream)>,
    pub subtitles: Vec<Subtitle>,
    pub pending: usize,
    pub streams_pending: usize,
    pub errors: Vec<String>,
}

impl Screen {
    pub fn new(page: Page) -> Self {
        let today = chrono::Local::now().date_naive();
        Self {
            devices: vec![],
            listings: vec![],
            page,
            page_scroll: ScrollHandle::new(),
            shelves: vec![],
            query: String::new(),
            genre: String::new(),
            discover_type: "movie".into(),
            discover_selected: 0,
            title: None,
            season: 1,
            video: String::new(),
            episode_search: String::new(),
            description_expanded: false,
            details_enrichment: None,
            details_enrichment_requested: false,
            details_enrichment_in_flight: false,
            details_certification_requested: false,
            details_cast_photos_requested: HashSet::new(),
            details_season_mode: SeasonDisplayMode::Posters,
            details_hovered_season: None,
            details_trailer_category: None,
            details_episode_search_open: false,
            details_episodes_scroll: ScrollHandle::new(),
            details_seasons_scroll: ScrollHandle::new(),
            details_seasons_auto_scrolled: false,
            details_episodes_auto_scrolled_season: None,
            details_cast_scroll: ScrollHandle::new(),
            details_trailers_scroll: ScrollHandle::new(),
            sources: vec![],
            details_addon_filter: None,
            watchlist_view: WatchlistView::WatchLater,
            library_type: None,
            library_sort: LibrarySort::default(),
            calendar_year: today.year(),
            calendar_month: today.month(),
            calendar_selected_day: today.day(),
            addons_catalog: AddonsCatalog::Installed,
            addons_type: None,
            addons_filter: String::new(),
            settings_section: SettingsSection::Interface,
            settings_search: String::new(),
            downloads_filter: downloads::DownloadsFilter::All,
            downloads_search: String::new(),
            torbox_only: false,
            limit: 40,
            autoplay_group: None,
            waiting_subs: 0,
            selected: None,
            subtitles: vec![],
            pending: 0,
            streams_pending: 0,
            errors: vec![],
        }
    }
}

#[derive(Default)]
pub struct NavigationHistory {
    back: Vec<Screen>,
    forward: Vec<Screen>,
}

impl NavigationHistory {
    pub fn record(&mut self, current: Screen) {
        self.back.push(current);
        if self.back.len() > MAX_NAV_HISTORY {
            let excess = self.back.len() - MAX_NAV_HISTORY;
            self.back.drain(..excess);
        }
        self.forward.clear();
    }

    pub fn go_back(&mut self, current: Screen) -> Option<Screen> {
        let prev = self.back.pop()?;
        self.forward.push(current);
        Some(prev)
    }

    pub fn go_forward(&mut self, current: Screen) -> Option<Screen> {
        let next = self.forward.pop()?;
        self.back.push(current);
        Some(next)
    }

    pub fn clear(&mut self) {
        self.back.clear();
        self.forward.clear();
    }

    pub fn back_screens(&self) -> &[Screen] {
        &self.back
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavButtonAction {
    Ignore,
    CancelPendingEpisode,
    StopPlayback,
    CloseModal,
    GoBack,
    GoForward,
}

fn resolve_nav_button_action(
    direction: NavigationDirection,
    profile_locked: bool,
    external_player: bool,
    has_pending_episode: bool,
    is_playing: bool,
    has_modal: bool,
) -> NavButtonAction {
    if profile_locked {
        return NavButtonAction::Ignore;
    }
    if has_pending_episode && !external_player {
        return match direction {
            NavigationDirection::Back => NavButtonAction::CancelPendingEpisode,
            NavigationDirection::Forward => NavButtonAction::Ignore,
        };
    }
    if is_playing && !external_player {
        return match direction {
            NavigationDirection::Back => NavButtonAction::StopPlayback,
            NavigationDirection::Forward => NavButtonAction::Ignore,
        };
    }
    if has_modal {
        return match direction {
            NavigationDirection::Back => NavButtonAction::CloseModal,
            NavigationDirection::Forward => NavButtonAction::Ignore,
        };
    }
    match direction {
        NavigationDirection::Back => NavButtonAction::GoBack,
        NavigationDirection::Forward => NavButtonAction::GoForward,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryIdentity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    len: u64,
    modified: Option<SystemTime>,
}

impl BinaryIdentity {
    fn from_path(path: &std::path::Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Some(Self {
                dev: meta.dev(),
                ino: meta.ino(),
                len: meta.len(),
                modified: meta.modified().ok(),
            })
        }
        #[cfg(not(unix))]
        {
            Some(Self {
                len: meta.len(),
                modified: meta.modified().ok(),
            })
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateWatchState {
    exe_path: Option<std::path::PathBuf>,
    initial: Option<BinaryIdentity>,
    detected: Option<BinaryIdentity>,
    dismissed: Option<BinaryIdentity>,
}

impl UpdateWatchState {
    fn capture_current_exe() -> Self {
        let exe_path = std::env::current_exe().ok();
        let initial = exe_path.as_deref().and_then(BinaryIdentity::from_path);
        Self {
            exe_path,
            initial,
            detected: None,
            dismissed: None,
        }
    }

    fn observe(&mut self, current: Option<BinaryIdentity>) -> bool {
        let (Some(initial), Some(current)) = (&self.initial, current) else {
            return false;
        };
        let next = (current != *initial).then_some(current);
        if next == self.detected {
            return false;
        }
        self.detected = next;
        true
    }

    pub fn banner_visible(&self) -> bool {
        self.detected.is_some() && self.detected != self.dismissed
    }

    pub fn dismiss(&mut self) -> bool {
        if !self.banner_visible() {
            return false;
        }
        self.dismissed = self.detected.clone();
        true
    }

    pub fn exe_path(&self) -> Option<&std::path::Path> {
        self.exe_path.as_deref()
    }
}

fn spawn_restarted_app(exe: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new(exe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

pub enum Message {
    CalendarLoaded(u64, calendar::CalendarFetchReport),
    ReleaseAvailabilityLoaded(u64, release_notifications::ReleaseCheckReport),
    SyncAuth(u64, Result<sync::SyncAccount, String>),
    SyncFull(
        u64,
        bool,
        Result<(sync::SyncPullResponse, usize, usize, bool), String>,
    ),
    SyncPull(u64, Result<sync::SyncPullResponse, String>),
    SyncProgressPushed(u64, Result<sync::ProgressPutResponse, String>),
    SyncListsPushed(u64, Result<sync::SyncPushResponse, String>),
    SyncLoggedOut(u64),
    SyncPasswordChanged(u64, Result<sync::ChangePasswordResponse, String>),
    SyncSessionsLoaded(u64, Result<Vec<sync::SessionInfo>, String>),
    SyncOtherSessionsRevoked(u64, Result<sync::RevokeSessionsResponse, String>),
    SyncSessionRevoked(u64, String, Result<sync::RevokeSessionResponse, String>),
    SyncHistoryCleared(u64, Result<sync::ClearHistoryResponse, String>),
    SyncAccountExported(u64, Result<(std::path::PathBuf, bool), String>),
    SyncAccountDeleted(u64, Result<(), String>),
    Devices(u64, Result<Vec<server::Device>, String>),
    EngineReady(Result<Arc<engine::StreamingEngine>, String>),
    EngineStats(engine::EngineStats),
    CacheCleared(Result<(), String>),
    DownloadEvent(downloads::DownloadEvent),
    SubtitleDownloadFetched(String, String, String, Option<String>, Vec<Subtitle>),
    Cast(u64, Result<(), String>),
    Directory(u64, Result<Vec<addon::Listing>, String>),
    Installed(Result<Addon, String>, bool),
    Suggestions(u64, Vec<Meta>),
    Shelf(u64, usize, Result<Vec<Meta>, String>),
    Details(u64, Result<Box<Meta>, String>),
    DetailsEnriched(u64, String, Option<details_enrichment::DetailsEnrichment>),
    CastPhotosEnriched(u64, String, Vec<addon::CastMember>),
    CertificationEnriched(u64, String, Option<String>),
    PlayingMeta(u64, Result<Box<Meta>, String>),
    HistoryMeta(Box<Meta>),
    Sources(u64, usize, Result<Vec<Stream>, String>),
    Subs(u64, Result<Vec<Subtitle>, String>),
    Playback(u64, player::Event),
    SkipSegments(u64, Vec<skip_segments::SkipSegment>),
    DiscordStatus(discord::Status),
    Mpris(mpris::MprisCommand),
    Art(String, ArtFetchResult),
    SpotlightBackdrop(String, u32, Option<Arc<ui::spotlight::PreparedBackdrop>>),
    SaveError(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaybackMsgNotifyKind {
    TelemetryOrHud,
    BackgroundQuiet,
    AlwaysNotify,
}

fn classify_message_for_notify(msg: &Message) -> PlaybackMsgNotifyKind {
    match msg {
        Message::Playback(_, player::Event::Progress(..) | player::Event::Stats(..))
        | Message::EngineStats(_) => PlaybackMsgNotifyKind::TelemetryOrHud,
        Message::Playback(
            _,
            player::Event::State(_)
            | player::Event::VideoReady
            | player::Event::Ended
            | player::Event::Stopped
            | player::Event::Error(_),
        )
        | Message::SkipSegments(..)
        | Message::Mpris(_)
        | Message::SaveError(_) => PlaybackMsgNotifyKind::AlwaysNotify,
        Message::SyncProgressPushed(..)
        | Message::SyncListsPushed(..)
        | Message::DiscordStatus(_)
        | Message::Art(..)
        | Message::HistoryMeta(..) => PlaybackMsgNotifyKind::BackgroundQuiet,
        _ => PlaybackMsgNotifyKind::AlwaysNotify,
    }
}

#[derive(Clone, Debug, PartialEq)]
enum MprisAction {
    None,
    Control(player::Control),
    Controls(Vec<player::Control>),
    Stop,
    NextEpisode,
    PreviousEpisode,
    SetSpeed(f64),
    Raise,
    Quit,
}

fn resolve_mpris_command(
    cmd: mpris::MprisCommand,
    playing: Option<&Entry>,
    pending_episode: bool,
    playback_state: &player::PlaybackState,
) -> MprisAction {
    use mpris::MprisCommand;

    match cmd {
        MprisCommand::Play => {
            if playing.is_some() {
                MprisAction::Control(player::Control::SetPause(false))
            } else {
                MprisAction::None
            }
        }
        MprisCommand::Pause => {
            if playing.is_some() {
                MprisAction::Control(player::Control::SetPause(true))
            } else {
                MprisAction::None
            }
        }
        MprisCommand::PlayPause => {
            if playing.is_some() {
                MprisAction::Control(player::Control::Pause)
            } else {
                MprisAction::None
            }
        }
        MprisCommand::Stop => {
            if playing.is_some() || pending_episode {
                MprisAction::Stop
            } else {
                MprisAction::None
            }
        }
        MprisCommand::Next => {
            if playing.is_some() {
                MprisAction::NextEpisode
            } else {
                MprisAction::None
            }
        }
        MprisCommand::Previous => {
            if playing.is_some() {
                MprisAction::PreviousEpisode
            } else {
                MprisAction::None
            }
        }
        MprisCommand::Seek { offset_secs } => {
            if playing.is_some() && offset_secs.is_finite() && offset_secs != 0.0 {
                MprisAction::Control(player::Control::SeekRelative(offset_secs))
            } else {
                MprisAction::None
            }
        }
        MprisCommand::SetPosition {
            track_id,
            position_secs,
        } => {
            let Some(entry) = playing else {
                return MprisAction::None;
            };
            if track_id != mpris::track_id_for_entry(entry) {
                return MprisAction::None;
            }
            if !position_secs.is_finite()
                || position_secs < 0.0
                || !entry.duration.is_finite()
                || entry.duration <= 0.0
                || position_secs > entry.duration
            {
                return MprisAction::None;
            }
            MprisAction::Control(player::Control::SeekAbsolute(position_secs))
        }
        MprisCommand::SetVolume(volume) => {
            if playing.is_none() || !volume.is_finite() {
                return MprisAction::None;
            }
            let mpv_vol = store::sanitize_volume(volume.max(0.0) * 100.0);
            if mpv_vol > 0.0 && playback_state.muted {
                MprisAction::Controls(vec![
                    player::Control::SetMute(false),
                    player::Control::SetVolume(mpv_vol),
                ])
            } else {
                MprisAction::Control(player::Control::SetVolume(mpv_vol))
            }
        }
        MprisCommand::SetRate(rate) => {
            if playing.is_none() || !rate.is_finite() {
                return MprisAction::None;
            }
            if rate <= 0.0 {
                MprisAction::Control(player::Control::SetPause(true))
            } else {
                MprisAction::SetSpeed(rate)
            }
        }
        MprisCommand::Raise => MprisAction::Raise,
        MprisCommand::Quit => MprisAction::Quit,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PipCorner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl PipCorner {
    pub fn next(self) -> Self {
        match self {
            Self::BottomRight => Self::BottomLeft,
            Self::BottomLeft => Self::TopLeft,
            Self::TopLeft => Self::TopRight,
            Self::TopRight => Self::BottomRight,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BottomRight => "Bottom Right",
            Self::BottomLeft => "Bottom Left",
            Self::TopRight => "Top Right",
            Self::TopLeft => "Top Left",
        }
    }
}

pub const PIP_VIDEO_WIDTH_PX: f32 = 384.0;
pub const PIP_VIDEO_HEIGHT_PX: f32 = 216.0;
pub const PIP_CONTROL_BAR_HEIGHT_PX: f32 = 44.0;
pub const PIP_MARGIN_PX: f32 = 20.0;
pub const PIP_TOP_MARGIN_PX: f32 = 76.0;

pub fn compute_pip_video_geometry_from_dims(
    viewport_w: f32,
    viewport_h: f32,
    window_scale: f32,
    client_inset: f32,
    ui_scale: f32,
    corner: PipCorner,
) -> wayland_video::SurfaceGeometry {
    let inset = client_inset.max(0.0);
    let inner_w = (viewport_w - 2.0 * inset).max(1.0);
    let inner_h = (viewport_h - 2.0 * inset).max(1.0);
    let margin = (PIP_MARGIN_PX * ui_scale).round();
    let top_margin = (PIP_TOP_MARGIN_PX * ui_scale).round();
    let bar_h = (PIP_CONTROL_BAR_HEIGHT_PX * ui_scale).round();
    let max_w = (inner_w - 2.0 * margin).max(120.0);
    let max_h = (inner_h - margin - top_margin - bar_h).max(68.0);
    let logical_w = (PIP_VIDEO_WIDTH_PX * ui_scale).min(max_w).round().max(1.0);
    let logical_h = (PIP_VIDEO_HEIGHT_PX * ui_scale).min(max_h).round().max(1.0);
    let card_h = logical_h + bar_h;
    let x = match corner {
        PipCorner::BottomRight | PipCorner::TopRight => inset + inner_w - margin - logical_w,
        PipCorner::BottomLeft | PipCorner::TopLeft => inset + margin,
    };
    let y = match corner {
        PipCorner::BottomRight | PipCorner::BottomLeft => inset + inner_h - margin - card_h,
        PipCorner::TopRight | PipCorner::TopLeft => inset + top_margin,
    };
    let physical_w = (logical_w * window_scale).round().max(1.0);
    let physical_h = (logical_h * window_scale).round().max(1.0);
    wayland_video::SurfaceGeometry {
        x: x.round() as i32,
        y: y.round() as i32,
        logical_width: logical_w as u32,
        logical_height: logical_h as u32,
        physical_width: physical_w as u32,
        physical_height: physical_h as u32,
        buffer_scale: window_scale.ceil().max(1.0) as i32,
        above: true,
    }
    .sanitized()
}

pub fn compute_video_geometry(window: &Window) -> wayland_video::SurfaceGeometry {
    let vp = window.viewport_size();
    let scale = window.scale_factor();
    let inset = if matches!(window.window_decorations(), Decorations::Client { .. })
        && !window.is_fullscreen()
    {
        window.client_inset().map_or(0.0, f32::from).max(0.0)
    } else {
        0.0
    };
    let logical_w = (f32::from(vp.width) - 2.0 * inset).round().max(1.0);
    let logical_h = (f32::from(vp.height) - 2.0 * inset).round().max(1.0);
    let physical_w = (logical_w * scale).round().max(1.0);
    let physical_h = (logical_h * scale).round().max(1.0);
    wayland_video::SurfaceGeometry {
        x: inset.round() as i32,
        y: inset.round() as i32,
        logical_width: logical_w as u32,
        logical_height: logical_h as u32,
        physical_width: physical_w as u32,
        physical_height: physical_h as u32,
        buffer_scale: scale.ceil().max(1.0) as i32,
        above: false,
    }
    .sanitized()
}

#[derive(Clone)]
pub struct PendingEpisodeTransition {
    pub meta: Arc<Meta>,
    pub video_id: String,
}

pub(crate) fn is_in_player_view(
    external_player: bool,
    has_playing: bool,
    has_pending_episode: bool,
) -> bool {
    !external_player && (has_playing || has_pending_episode)
}

fn pick_fallback_stream(
    sources: &[(usize, Stream)],
    preferred_provider: Option<usize>,
) -> Option<(usize, Stream)> {
    if let Some(target) = preferred_provider
        && let Some(found) = sources
            .iter()
            .find(|(p, s)| *p == target && !s.external)
            .cloned()
    {
        return Some(found);
    }
    sources.iter().find(|(_, s)| !s.external).cloned()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AutoWatchState {
    #[default]
    Armed,
    Marked,
    Suppressed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaybackStopReason {
    UserStop,
    AdvanceNextEpisode,
}

fn apply_playback_watch_completion(
    entry: &mut Entry,
    auto_watch: &mut AutoWatchState,
    advancing_next: bool,
    ended: bool,
) -> bool {
    if *auto_watch == AutoWatchState::Armed
        && !entry.watched
        && entry.should_auto_mark_watched(advancing_next, ended)
    {
        entry.watched = true;
        *auto_watch = AutoWatchState::Marked;
        return true;
    }
    false
}

fn is_advancing_to_next_episode(
    playing: &Entry,
    target_meta: &Meta,
    target_video_id: &str,
) -> bool {
    playing.meta.kind == target_meta.kind
        && playing.meta.id == target_meta.id
        && target_meta
            .videos
            .windows(2)
            .chain(playing.meta.videos.windows(2))
            .any(|w| w[0].id == playing.video_id && w[1].id == target_video_id)
}

pub struct Session {
    pub data: Data,
    pub sync_server_input: String,
    pub sync_email_input: String,
    pub sync_password_input: String,
    pub sync_confirm_password_input: String,
    pub sync_register_mode: bool,
    pub sync_busy: bool,
    sync_pending: bool,
    sync_pending_silent: bool,
    pub sync_status_text: Option<String>,
    pub discord_client_id_input: String,
    pub discord_status: discord::Status,
    discord: discord::DiscordPresence,
    mpris: mpris::MprisService,
    sync_generation: u64,
    last_sync_push_at: Option<Instant>,
    pub calendar_loading: bool,
    pub calendar_fetched: bool,
    calendar_generation: u64,
    calendar_fetched_series: Vec<(String, String)>,
    release_check_generation: u64,
    release_check_in_flight: bool,
    pub screen: Screen,
    pub nav_history: NavigationHistory,
    pub update_watch: UpdateWatchState,
    pub generation: u64,
    pub streams_generation: u64,
    pub playback_generation: u64,
    pub devices_generation: u64,
    pub cast_generation: u64,
    pub focus: FocusHandle,
    pub tx: Sender<Message>,
    pub art_tx: Sender<String>,
    pub art: HashMap<String, ArtEntry>,
    art_order: VecDeque<String>,
    hydrated_cw_meta: HashSet<(String, String)>,
    hydrated_watched_meta: HashSet<(String, String)>,
    pub status: String,
    pub toast: Option<String>,
    toast_seq: u64,
    toast_armed_seq: u64,
    toast_timer: Option<Task<()>>,
    pub installing: bool,
    pub playing: Option<Entry>,
    pub(crate) playing_auto_watch: AutoWatchState,
    pub pending_episode: Option<PendingEpisodeTransition>,
    pub playing_stream_url: Option<String>,
    pub playing_stream_label: Option<String>,
    pub playing_stream_headers: BTreeMap<String, String>,
    pub playing_subtitles: Vec<Subtitle>,
    download_cancels: HashMap<String, Arc<AtomicBool>>,
    download_seq: u64,
    pub frame: Option<Arc<RenderImage>>,
    stale_frames: Vec<Arc<RenderImage>>,
    video_rx: Option<async_channel::Receiver<image::RgbaImage>>,
    video_viewport: Option<(u32, u32)>,
    wayland_target: Option<wayland_video::WaylandTarget>,
    window_video_geometry: wayland_video::SurfaceGeometry,
    native_video_handle: Arc<Mutex<Option<wayland_video::WaylandVideoHandle>>>,
    pub native_video_ready: bool,
    pub controls: Option<std::sync::mpsc::Sender<player::Control>>,
    player_thread: Option<thread::JoinHandle<()>>,
    pub playback_state: player::PlaybackState,
    pub player_stats: player::PlayerStats,
    pub frame_metrics: FrameMetrics,
    pub player_menu: PlayerMenu,
    pub player_overlay: PlayerOverlayIdle,
    pub player_hud_hovered: bool,
    pub player_volume_scroll_accum: f32,
    player_overlay_timer: Option<Task<()>>,
    pub player_stats_open: bool,
    pub player_time_remaining: bool,
    pub player_pip: bool,
    pub player_pip_corner: PipCorner,
    pub next_episode_dismissed_for: Option<String>,
    pub skip_segments: skip_segments::SkipSessionState,
    pub platform: Rc<dyn Platform>,
    dev_launch: bool,
    pub input: String,
    search_state: ui::search::SearchState,
    spotlight: ui::spotlight::SpotlightState,
    pub addon_url_input: String,
    pub list_name_input: String,
    pub list_modal_error: Option<String>,
    pub active_input: ActiveInput,
    pub dropdown: Dropdown,
    pub cw_context_menu: Option<ContinueWatchingContextMenu>,
    pub modal: Modal,
    pub profile_lock: profiles::ProfileLockState,
    pub lock_pin_input: String,
    pub lock_pin_error: Option<String>,
    pub profile_form: ProfileFormState,
    pub pin_form: PinFormState,
    pub clone_addons_form: CloneAddonsFormState,
    pub account_security_form: AccountSecurityFormState,
    pub server_online: Option<bool>,
    pub engine: Option<Arc<engine::StreamingEngine>>,
    pub engine_starting: bool,
    pub engine_stats: engine::EngineStats,
    pub read_only: bool,
    opened_at: Instant,
    awaiting_initial_maximize: bool,
    window_visibility: WindowVisibility,
    window_save_dirty: bool,
    window_save_gen: u64,
    volume_save_dirty: bool,
    volume_save_gen: u64,
    volume_save_timer: Option<Task<()>>,
    profile_saver: store::ProfileSaver,
    applied_window_bg: WindowBackgroundAppearance,
}

fn fetch_art(
    client: &reqwest::blocking::Client,
    svg_renderer: &SvgRenderer,
    src: &str,
) -> ArtFetchResult {
    let Ok(mut response) = client.get(src).send() else {
        return ArtFetchResult::Failed;
    };
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        let cf_cache_status = response
            .headers()
            .get("cf-cache-status")
            .and_then(|v| v.to_str().ok());
        let age_secs = response
            .headers()
            .get(reqwest::header::AGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let now_unix_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Some(retry_url) = metahub_stale_404_retry_url(
            src,
            response.status(),
            cf_cache_status,
            age_secs,
            now_unix_secs,
        ) {
            let Ok(retry_response) = client.get(&retry_url).send() else {
                return ArtFetchResult::Failed;
            };
            response = retry_response;
        }
    }
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return ArtFetchResult::NotFound;
    }
    if !response.status().is_success() {
        return ArtFetchResult::Failed;
    }
    let mut bytes = vec![];
    if response.take(8_000_001).read_to_end(&mut bytes).is_err() || bytes.len() > 8_000_000 {
        return ArtFetchResult::Failed;
    }
    let format = match bytes.as_slice() {
        [255, 216, ..] => ImageFormat::Jpeg,
        [137, 80, 78, 71, ..] => ImageFormat::Png,
        [82, 73, 70, 70, ..] if bytes.get(8..12) == Some(b"WEBP") => ImageFormat::Webp,
        _ => return ArtFetchResult::Failed,
    };
    match Image::from_bytes(format, bytes).to_image_data(svg_renderer.clone()) {
        Ok(img) => ArtFetchResult::Loaded(img),
        Err(_) => ArtFetchResult::Failed,
    }
}

impl Session {
    fn new(
        platform: Rc<dyn Platform>,
        dev_launch: bool,
        loaded_data: Result<Data, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (tx, rx) = async_channel::unbounded();
        let (art_tx, requests) = async_channel::bounded::<String>(256);
        let shared_art_client: Arc<std::sync::OnceLock<Option<reqwest::blocking::Client>>> =
            Arc::new(std::sync::OnceLock::new());
        let art_svg_renderer = cx.svg_renderer();
        for _ in 0..8 {
            let requests = requests.clone();
            let sender = tx.clone();
            let shared_client = Arc::clone(&shared_art_client);
            let svg_renderer = art_svg_renderer.clone();
            thread::spawn(move || {
                while let Ok(url) = requests.recv_blocking() {
                    let Some(client) = shared_client.get_or_init(|| {
                        reqwest::blocking::Client::builder()
                            .timeout(Duration::from_secs(14))
                            .build()
                            .ok()
                    }) else {
                        break;
                    };
                    let image = fetch_art(client, &svg_renderer, &url);
                    if sender.send_blocking(Message::Art(url, image)).is_err() {
                        break;
                    }
                }
            });
        }
        cx.spawn(async move |this, cx| {
            while let Ok(first_msg) = rx.recv().await {
                let mut mpris_raise = false;
                let mut mpris_quit = false;
                if this
                    .update(cx, |s, cx| {
                        let vol_gen_before = s.volume_save_gen;
                        let toast_seq_before = s.toast_seq;
                        let playing_before = s.playing.is_some();
                        let native_ready_before = s.native_video_ready;
                        let active_skip_before = s.active_skip_segment_id();
                        let mut should_notify = false;
                        let mut process = |s: &mut Self, msg: Message| {
                            let msg_kind = classify_message_for_notify(&msg);
                            match msg {
                                Message::Mpris(mpris::MprisCommand::Raise) => mpris_raise = true,
                                Message::Mpris(mpris::MprisCommand::Quit) => mpris_quit = true,
                                other => s.receive(other),
                            }
                            if s.should_notify_after_receive(
                                msg_kind,
                                toast_seq_before,
                                playing_before,
                                native_ready_before,
                                active_skip_before.as_deref(),
                            ) {
                                should_notify = true;
                            }
                        };
                        process(s, first_msg);
                        for _ in 0..63 {
                            match rx.try_recv() {
                                Ok(next_msg) => process(s, next_msg),
                                Err(_) => break,
                            }
                        }
                        if s.volume_save_dirty
                            && (vol_gen_before != s.volume_save_gen
                                || s.volume_save_timer.is_none())
                        {
                            s.schedule_volume_save(cx);
                        }
                        if s.playing.is_none() {
                            s.clear_frame();
                        }
                        s.flush_stale_frames(cx);
                        if should_notify {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
                if mpris_quit {
                    let _ = this.update(cx, |s, _| {
                        s.shutdown_player();
                        s.shutdown_mpris();
                        s.shutdown_discord();
                        s.shutdown_engine();
                        let _ = s.profile_saver.flush();
                    });
                    cx.update(|cx| {
                        cx.quit();
                    });
                    break;
                }
                if mpris_raise {
                    cx.update(|cx| {
                        cx.activate(true);
                        for window in cx.windows() {
                            let _ = window.update(cx, |_, window, _| {
                                window.activate_window();
                            });
                        }
                    });
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let (mut data, status, read_only) = match loaded_data {
            Ok(data) => (data, String::new(), false),
            Err(e) => (Data::default(), e, true),
        };
        data.ui_scale = store::clamp_ui_scale(data.ui_scale);
        let active_theme = ui::theme::set_active_theme_id(&data.theme_id);
        data.theme_id = active_theme.id().to_owned();
        i18n::set_active_language(data.interface_language);
        data.window = data.window.sanitized();
        data.player_prefs = data.player_prefs.sanitized();
        data.discord_client_id = data.discord_client_id.trim().to_owned();
        for item in &mut data.downloads {
            if matches!(item.status, downloads::DownloadStatus::InProgress) {
                item.status =
                    downloads::DownloadStatus::Failed("Interrupted when Lumenfin closed.".into());
            }
        }
        if data.seek_seconds <= 0 {
            data.seek_seconds = 10;
        }
        let awaiting_initial_maximize = data.window.maximized;
        window.set_rem_size(px(ui::theme::BASE_REM_PX * f32::from(data.ui_scale) / 100.0));
        let show_stats_default = data.show_player_stats;
        let spotlight_autoplay = data.spotlight_autoplay;
        let initial_volume = data.player_prefs.volume;
        let initial_discord_client_id = data.discord_client_id.clone();
        let discord_tx = tx.clone();
        let discord = discord::DiscordPresence::new(move |status| {
            let _ = discord_tx.send_blocking(Message::DiscordStatus(status));
        });
        let mpris_tx = tx.clone();
        let mpris = mpris::MprisService::new(move |cmd| {
            let _ = mpris_tx.send_blocking(Message::Mpris(cmd));
        });
        let initial_sync_url = data
            .sync_account
            .as_ref()
            .map(|a| a.server_url.clone())
            .unwrap_or_else(|| sync::DEFAULT_SYNC_URL.to_owned());
        let has_sync_account = data.sync_account.is_some();
        let wayland_target = wayland_video::WaylandTarget::from_window(window);
        let window_video_geometry = compute_video_geometry(window);
        let save_tx = tx.clone();
        let profile_saver = store::ProfileSaver::new(move |err| {
            let _ = save_tx.send_blocking(Message::SaveError(err));
        });
        let initial_profile_lock =
            profiles::ProfileLockState::initial_for(data.active_profile(), Instant::now());
        let mut s = Self {
            data,
            sync_server_input: initial_sync_url,
            sync_email_input: String::new(),
            sync_password_input: String::new(),
            sync_confirm_password_input: String::new(),
            sync_register_mode: false,
            sync_busy: false,
            sync_pending: false,
            sync_pending_silent: true,
            sync_status_text: None,
            discord_client_id_input: initial_discord_client_id,
            discord_status: discord::Status::Disabled,
            discord,
            mpris,
            sync_generation: 0,
            last_sync_push_at: None,
            calendar_loading: false,
            calendar_fetched: false,
            calendar_generation: 0,
            calendar_fetched_series: vec![],
            release_check_generation: 0,
            release_check_in_flight: false,
            screen: Screen::new(Page::Board),
            nav_history: NavigationHistory::default(),
            update_watch: UpdateWatchState::capture_current_exe(),
            generation: 0,
            streams_generation: 0,
            playback_generation: 0,
            devices_generation: 0,
            cast_generation: 0,
            focus,
            tx,
            art_tx,
            art: HashMap::new(),
            art_order: VecDeque::new(),
            hydrated_cw_meta: HashSet::new(),
            hydrated_watched_meta: HashSet::new(),
            status,
            toast: None,
            toast_seq: 0,
            toast_armed_seq: 0,
            toast_timer: None,
            installing: false,
            playing: None,
            playing_auto_watch: AutoWatchState::Armed,
            pending_episode: None,
            playing_stream_url: None,
            playing_stream_label: None,
            playing_stream_headers: BTreeMap::new(),
            playing_subtitles: vec![],
            download_cancels: HashMap::new(),
            download_seq: 0,
            frame: None,
            stale_frames: vec![],
            video_rx: None,
            video_viewport: None,
            wayland_target,
            window_video_geometry,
            native_video_handle: Arc::new(Mutex::new(None)),
            native_video_ready: false,
            controls: None,
            player_thread: None,
            playback_state: player::PlaybackState {
                volume: initial_volume,
                ..Default::default()
            },
            player_stats: player::PlayerStats::default(),
            frame_metrics: FrameMetrics::default(),
            player_menu: PlayerMenu::None,
            player_overlay: PlayerOverlayIdle::default(),
            player_hud_hovered: false,
            player_volume_scroll_accum: 0.0,
            player_overlay_timer: None,
            player_stats_open: show_stats_default,
            player_time_remaining: false,
            player_pip: false,
            player_pip_corner: PipCorner::default(),
            next_episode_dismissed_for: None,
            skip_segments: skip_segments::SkipSessionState::default(),
            platform,
            dev_launch,
            input: String::new(),
            search_state: Default::default(),
            spotlight: ui::spotlight::SpotlightState::new(spotlight_autoplay),
            addon_url_input: String::new(),
            list_name_input: String::new(),
            list_modal_error: None,
            active_input: ActiveInput::None,
            dropdown: Dropdown::None,
            cw_context_menu: None,
            modal: Modal::None,
            profile_lock: initial_profile_lock,
            lock_pin_input: String::new(),
            lock_pin_error: None,
            profile_form: ProfileFormState::default(),
            pin_form: PinFormState::default(),
            clone_addons_form: CloneAddonsFormState::default(),
            account_security_form: AccountSecurityFormState::default(),
            server_online: None,
            engine: None,
            engine_starting: false,
            engine_stats: engine::EngineStats::default(),
            read_only,
            opened_at: Instant::now(),
            awaiting_initial_maximize,
            window_visibility: window.visibility(),
            window_save_dirty: false,
            window_save_gen: 0,
            volume_save_dirty: false,
            volume_save_gen: 0,
            volume_save_timer: None,
            profile_saver,
            applied_window_bg: WindowBackgroundAppearance::Blurred,
        };
        if has_sync_account {
            s.sync_now(true);
        }
        if let Some(exe_path) = s.update_watch.exe_path().map(std::path::Path::to_path_buf) {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(UPDATE_POLL_INTERVAL).await;
                    let exe = exe_path.clone();
                    let current = cx
                        .background_executor()
                        .spawn(async move { BinaryIdentity::from_path(&exe) })
                        .await;
                    if this
                        .update(cx, |s, cx| {
                            if s.update_watch.observe(current) {
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if this
                    .update(cx, |s, cx| {
                        if s.check_profile_inactivity() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
                if this
                    .update(cx, |s, _| {
                        if s.data.sync_account.is_some() && !s.sync_busy && s.playing.is_none() {
                            s.sync_pull_background();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(release_notifications::RELEASE_STARTUP_DELAY)
                .await;
            loop {
                if this
                    .update(cx, |s, _| {
                        s.check_release_notifications(None);
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(release_notifications::RELEASE_POLL_INTERVAL)
                    .await;
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1200))
                    .await;
                let engine_to_poll = this
                    .update(cx, |s, _| {
                        let wants_stats = (s.screen.page == Page::Settings
                            && matches!(
                                s.screen.settings_section,
                                SettingsSection::Streaming | SettingsSection::Help
                            ))
                            || (s.playing.is_some() && s.player_stats_open);
                        if wants_stats { s.engine.clone() } else { None }
                    })
                    .ok()
                    .flatten();
                if let Some(eng) = engine_to_poll {
                    let stats = cx
                        .background_executor()
                        .spawn(async move { eng.stats() })
                        .await;
                    if this
                        .update(cx, |s, cx| {
                            s.engine_stats = stats;
                            let shm_active_unpaused = s.playing.is_some()
                                && !s.data.external_player
                                && !s.playback_state.paused
                                && !s.native_video_ready
                                && s.frame.is_some();
                            if !shm_active_unpaused {
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        })
        .detach();
        cx.observe_window_bounds(window, |s, window, cx| {
            s.sync_video_geometry(window);
            if s.sync_window_state(window) {
                s.window_save_dirty = true;
                s.window_save_gen = s.window_save_gen.wrapping_add(1);
                let save_gen = s.window_save_gen;
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    let _ = this.update(cx, |s, _| {
                        if s.window_save_dirty && s.window_save_gen == save_gen {
                            s.window_save_dirty = false;
                            s.save_async();
                        }
                    });
                })
                .detach();
            }
        })
        .detach();
        cx.observe_window_visibility(window, |s, visibility, _, cx| {
            s.window_visibility = visibility;
            s.sync_spotlight_autoplay(cx);
            if should_pause_for_window_visibility(
                visibility,
                &s.data,
                s.playing.is_some(),
                &s.playback_state,
            ) {
                s.send_control(player::Control::SetPause(true));
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |s, window, cx| {
            if !window.is_window_active() {
                s.hide_player_overlay_on_focus_loss(cx);
            }
        })
        .detach();
        s.reconfigure_discord();
        s.start_engine();
        if !s.read_only && s.data.addons.is_empty() {
            s.install(CINEMA.into(), true)
        } else if !s.read_only {
            s.navigate_root(Page::Board)
        }
        s
    }

    pub fn start_engine(&mut self) {
        if self.engine_starting {
            return;
        }
        if let Some(eng) = self.engine.clone() {
            self.task(move || Message::EngineStats(eng.stats()));
            return;
        }
        let profile = self.data.torrent_profile;
        let cache_gb = self.data.cache_size_gb;
        let cache_dir = engine::default_cache_dir();
        self.engine_starting = true;
        self.server_online = None;
        self.task(move || {
            Message::EngineReady(engine::StreamingEngine::start(cache_dir, profile, cache_gb))
        });
    }

    pub fn set_torrent_profile(&mut self, profile: store::TorrentProfile) {
        if self.data.torrent_profile == profile {
            return;
        }
        self.data.torrent_profile = profile;
        self.save();
        if let Some(eng) = &self.engine {
            eng.set_profile(profile);
        }
        self.show_toast(format!("Torrent profile: {}", profile.label()));
    }

    pub fn set_cache_size_gb(&mut self, cache_size_gb: Option<u32>) {
        if self.data.cache_size_gb == cache_size_gb {
            return;
        }
        self.data.cache_size_gb = cache_size_gb;
        self.save();
        if let Some(eng) = &self.engine {
            eng.set_cache_size_gb(cache_size_gb);
        }
        let label = match cache_size_gb {
            Some(0) => "No Caching".to_owned(),
            Some(gb) => format!("{gb} GB"),
            None => "Unlimited".to_owned(),
        };
        self.show_toast(format!("Torrent cache limit: {label}"));
    }

    pub fn clear_torrent_cache(&mut self) {
        if self.playing.is_some() {
            self.show_toast("Stop current playback before clearing the torrent cache.");
            return;
        }
        let Some(eng) = self.engine.clone() else {
            self.show_toast("Built-in streaming engine is not running.");
            return;
        };
        self.task(move || Message::CacheCleared(eng.clear_cache()));
    }

    pub fn dismiss_update_banner(&mut self) -> bool {
        self.update_watch.dismiss()
    }

    pub fn restart_for_update(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(exe) = self
            .update_watch
            .exe_path()
            .map(std::path::Path::to_path_buf)
        else {
            self.show_toast("Could not determine Lumenfin executable path.");
            cx.notify();
            return;
        };
        if !exe.is_file() {
            self.show_toast("Updated Lumenfin executable not found.");
            cx.notify();
            return;
        }
        self.shutdown_player();
        self.shutdown_mpris();
        self.shutdown_discord();
        self.flush_window_state(window);
        self.shutdown_engine();
        let _ = self.profile_saver.flush();
        match spawn_restarted_app(&exe) {
            Ok(()) => cx.quit(),
            Err(err) => {
                self.start_engine();
                let mpris_tx = self.tx.clone();
                self.mpris = mpris::MprisService::new(move |cmd| {
                    let _ = mpris_tx.send_blocking(Message::Mpris(cmd));
                });
                self.sync_mpris();
                self.reconfigure_discord();
                self.show_toast(format!("Failed to restart Lumenfin: {err}"));
                cx.notify();
            }
        }
    }

    pub fn shutdown_engine(&mut self) {
        if let Some(eng) = self.engine.take() {
            eng.shutdown();
        }
    }

    pub fn reconfigure_discord(&mut self) {
        if !self.data.discord_rich_presence {
            self.discord_status = discord::Status::Disabled;
        } else {
            match discord::current_client_id_source(&self.data.discord_client_id) {
                discord::ClientIdSource::Missing => {
                    self.discord_status = discord::Status::NeedsClientId;
                }
                discord::ClientIdSource::InvalidConfigured
                | discord::ClientIdSource::InvalidEnvOverride => {
                    self.discord_status = discord::Status::InvalidClientId;
                }
                discord::ClientIdSource::Configured(_)
                | discord::ClientIdSource::EnvOverride(_) => {
                    if matches!(
                        self.discord_status,
                        discord::Status::Disabled
                            | discord::Status::NeedsClientId
                            | discord::Status::InvalidClientId
                    ) {
                        self.discord_status = discord::Status::WaitingForDiscord;
                    }
                }
            }
        }
        self.discord.configure(
            self.data.discord_rich_presence,
            self.data.discord_client_id.clone(),
        );
        self.sync_discord_presence();
    }

    pub fn sync_discord_presence(&self) {
        if !self.data.discord_rich_presence {
            return;
        }
        let snapshot = discord::PresenceSnapshot::from_session(
            self.playing.as_ref(),
            self.playback_state.paused,
        );
        self.discord.update(snapshot);
    }

    pub fn toggle_discord_rich_presence(&mut self) {
        let enabling = !self.data.discord_rich_presence;
        if enabling {
            let trimmed = self.discord_client_id_input.trim();
            if let Ok(parsed) = discord::ClientId::parse(trimmed)
                && parsed.as_str() != self.data.discord_client_id
            {
                self.data.discord_client_id = parsed.as_str().to_owned();
                self.discord_client_id_input = self.data.discord_client_id.clone();
            }
        }
        self.data.discord_rich_presence = enabling;
        self.save();
        self.reconfigure_discord();
        let toast = if !enabling {
            "Discord Rich Presence disabled."
        } else {
            match discord::current_client_id_source(&self.data.discord_client_id) {
                discord::ClientIdSource::Missing => {
                    "Discord Rich Presence enabled. Enter your Discord Application ID below."
                }
                discord::ClientIdSource::InvalidConfigured => {
                    "Discord Rich Presence enabled, but the saved Application ID is invalid."
                }
                discord::ClientIdSource::InvalidEnvOverride => {
                    "Discord Rich Presence enabled, but LUMENFIN_DISCORD_CLIENT_ID is invalid."
                }
                discord::ClientIdSource::Configured(_)
                | discord::ClientIdSource::EnvOverride(_) => "Discord Rich Presence enabled.",
            }
        };
        self.show_toast(toast);
    }

    pub fn save_discord_client_id(&mut self) {
        let trimmed = self.discord_client_id_input.trim().to_owned();
        match discord::ClientId::parse(&trimmed) {
            Err(discord::ClientIdError::Empty) => {
                self.data.discord_client_id.clear();
                self.discord_client_id_input.clear();
                if self.active_input == ActiveInput::DiscordClientId {
                    self.active_input = ActiveInput::None;
                }
                self.save();
                self.reconfigure_discord();
                self.show_toast("Discord Application ID cleared.");
            }
            Ok(id) => {
                self.data.discord_client_id = id.as_str().to_owned();
                self.discord_client_id_input = self.data.discord_client_id.clone();
                if self.active_input == ActiveInput::DiscordClientId {
                    self.active_input = ActiveInput::None;
                }
                self.save();
                self.reconfigure_discord();
                self.show_toast("Discord Application ID saved.");
            }
            Err(discord::ClientIdError::InvalidFormat) => {
                self.show_toast("Enter a valid numeric Discord Application ID (17-22 digits).");
            }
        }
    }

    pub fn clear_discord_client_id(&mut self) {
        self.discord_client_id_input.clear();
        if !self.data.discord_client_id.is_empty() {
            self.data.discord_client_id.clear();
            self.save();
            self.reconfigure_discord();
        }
        if self.active_input == ActiveInput::DiscordClientId {
            self.active_input = ActiveInput::None;
        }
        self.show_toast("Discord Application ID cleared.");
    }

    pub fn shutdown_discord(&mut self) {
        self.discord.shutdown();
    }

    pub fn sync_mpris(&self) {
        let snapshot = mpris::MprisSnapshot::from_session(
            self.playing.as_ref(),
            self.pending_episode.is_some(),
            &self.playback_state,
        );
        self.mpris.update(snapshot);
    }

    pub fn shutdown_mpris(&mut self) {
        self.mpris.shutdown();
    }

    fn handle_mpris_command(&mut self, cmd: mpris::MprisCommand) {
        match resolve_mpris_command(
            cmd,
            self.playing.as_ref(),
            self.pending_episode.is_some(),
            &self.playback_state,
        ) {
            MprisAction::None | MprisAction::Raise | MprisAction::Quit => {}
            MprisAction::Control(control) => self.send_control(control),
            MprisAction::Controls(controls) => {
                for control in controls {
                    self.send_control(control);
                }
            }
            MprisAction::Stop => {
                self.cancel_pending_episode();
                self.stop_playback();
            }
            MprisAction::NextEpisode => self.play_next_episode(),
            MprisAction::PreviousEpisode => self.play_previous_episode(),
            MprisAction::SetSpeed(speed) => self.set_playback_speed(speed),
        }
    }

    pub fn sync_window_state(&mut self, window: &Window) -> bool {
        if window.is_fullscreen() {
            return false;
        }
        let maximized = window.is_maximized();
        let next = if maximized {
            self.awaiting_initial_maximize = false;
            store::WindowState {
                width: self.data.window.width,
                height: self.data.window.height,
                maximized: true,
            }
            .sanitized()
        } else {
            if self.awaiting_initial_maximize {
                if self.opened_at.elapsed() < Duration::from_secs(2) {
                    return false;
                }
                self.awaiting_initial_maximize = false;
            }
            let vp = window.viewport_size();
            let width = f32::from(vp.width);
            let height = f32::from(vp.height);
            if !width.is_finite() || !height.is_finite() || width < 100.0 || height < 100.0 {
                return false;
            }
            store::WindowState {
                width,
                height,
                maximized: false,
            }
            .sanitized()
        };
        if next != self.data.window {
            self.data.window = next;
            true
        } else {
            false
        }
    }

    pub fn flush_window_state(&mut self, window: &Window) {
        let changed = self.sync_window_state(window);
        if changed || self.window_save_dirty {
            self.window_save_dirty = false;
            self.save();
        }
    }

    pub fn ui_scale_factor(&self) -> f32 {
        f32::from(store::clamp_ui_scale(self.data.ui_scale)) / 100.0
    }

    pub fn set_ui_scale(&mut self, scale: u16) {
        let clamped = store::clamp_ui_scale(scale);
        if self.data.ui_scale == clamped {
            return;
        }
        self.data.ui_scale = clamped;
        self.save();
        self.show_toast(format!("Zoom: {clamped}%"));
    }

    pub fn set_theme(&mut self, theme: ui::theme::ThemeId) {
        if self.data.theme_id == theme.id() && ui::theme::active_theme() == theme {
            return;
        }
        self.data.theme_id = theme.id().to_owned();
        ui::theme::set_active_theme(theme);
        self.save();
        self.show_toast(format!("Theme: {}", theme.label()));
    }

    pub fn set_interface_language(&mut self, language: i18n::InterfaceLanguage) {
        if self.data.interface_language == language && i18n::active_language() == language {
            return;
        }
        self.data.interface_language = language;
        i18n::set_active_language(language);
        self.save();
        self.show_toast(format!("Interface language: {}", language.label()));
    }

    fn next_download_id(&mut self) -> String {
        self.download_seq = self.download_seq.wrapping_add(1);
        format!(
            "dl-{}-{}",
            chrono::Utc::now().timestamp_millis(),
            self.download_seq
        )
    }

    fn spawn_download_worker(&mut self, item: &downloads::DownloadItem) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.download_cancels
            .insert(item.id.clone(), cancel.clone());
        let id = item.id.clone();
        let url = item.source_url.clone();
        let headers = item.headers.clone();
        let dest = item.file_path.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let progress_tx = tx.clone();
            let progress_id = id.clone();
            let outcome = downloads::download_http_to_file(
                &url,
                &headers,
                &dest,
                &cancel,
                move |bytes_downloaded, total_bytes| {
                    let _ = progress_tx.send_blocking(Message::DownloadEvent(
                        downloads::DownloadEvent::Progress {
                            id: progress_id.clone(),
                            bytes_downloaded,
                            total_bytes,
                        },
                    ));
                },
            );
            let final_event = match outcome {
                Ok((bytes_downloaded, file_path)) => downloads::DownloadEvent::Completed {
                    id,
                    bytes_downloaded,
                    file_path,
                },
                Err(downloads::DownloadError::Cancelled) => {
                    downloads::DownloadEvent::Cancelled { id }
                }
                Err(downloads::DownloadError::Message(error)) => {
                    downloads::DownloadEvent::Failed { id, error }
                }
            };
            let _ = tx.send_blocking(Message::DownloadEvent(final_event));
        });
    }

    pub fn download_current_video(&mut self) {
        let Some(entry) = self.playing.clone() else {
            self.show_toast("No active playback to download.");
            return;
        };
        let Some(url) = self.playing_stream_url.clone() else {
            self.show_toast("No downloadable stream URL available.");
            return;
        };
        if url.starts_with("file://") {
            self.show_toast("This video is already a local file on disk.");
            return;
        }
        let dir = match downloads::downloads_dir() {
            Ok(d) => d,
            Err(err) => {
                self.show_toast(err);
                return;
            }
        };
        let title = Self::format_player_title(&entry.meta, &entry.video_id);
        let ext = downloads::infer_extension(&url, None, downloads::DownloadKind::Video);
        let dest = downloads::unique_destination(&dir, &title, ext);
        let item = downloads::DownloadItem {
            id: self.next_download_id(),
            kind: downloads::DownloadKind::Video,
            title: title.clone(),
            meta_id: entry.meta.id.clone(),
            meta_kind: entry.meta.kind.clone(),
            video_id: entry.video_id.clone(),
            poster: entry.meta.poster.clone(),
            source_url: url,
            headers: self.playing_stream_headers.clone(),
            file_path: dest,
            bytes_downloaded: 0,
            total_bytes: None,
            status: downloads::DownloadStatus::InProgress,
            created_at_ms: chrono::Utc::now().timestamp_millis(),
        };
        self.spawn_download_worker(&item);
        self.data.downloads.insert(0, item);
        self.save();
        self.show_toast(format!("Downloading \"{title}\" to Downloads/Lumenfin…"));
    }

    fn pick_preferred_subtitle(&self, subs: &[Subtitle]) -> Option<Subtitle> {
        if subs.is_empty() {
            return None;
        }
        let selected_lang = self
            .playback_state
            .tracks
            .iter()
            .find(|t| t.kind == "sub" && t.selected && !t.lang.trim().is_empty())
            .map(|t| t.lang.trim().to_ascii_lowercase());
        if let Some(lang) = selected_lang
            && let Some(found) = subs.iter().find(|s| {
                let sl = s.lang.trim().to_ascii_lowercase();
                sl == lang || sl.starts_with(&lang) || lang.starts_with(&sl)
            })
        {
            return Some(found.clone());
        }
        let pref = self.data.language.trim().to_ascii_lowercase();
        if !pref.is_empty()
            && let Some(found) = subs.iter().find(|s| {
                let sl = s.lang.trim().to_ascii_lowercase();
                sl == pref || sl.starts_with(&pref) || pref.starts_with(&sl)
            })
        {
            return Some(found.clone());
        }
        subs.first().cloned()
    }

    fn enqueue_subtitle_download(
        &mut self,
        title: String,
        meta_id: String,
        meta_kind: String,
        poster: Option<String>,
        sub: Subtitle,
    ) {
        let dir = match downloads::downloads_dir() {
            Ok(d) => d,
            Err(err) => {
                self.show_toast(err);
                return;
            }
        };
        let lang_suffix = if sub.lang.trim().is_empty() {
            "sub".to_owned()
        } else {
            sub.lang.trim().to_ascii_lowercase()
        };
        let stem = format!("{title} ({lang_suffix})");
        let ext =
            downloads::infer_extension(sub.url.as_str(), None, downloads::DownloadKind::Subtitle);
        let dest = downloads::unique_destination(&dir, &stem, ext);
        let item = downloads::DownloadItem {
            id: self.next_download_id(),
            kind: downloads::DownloadKind::Subtitle,
            title: stem.clone(),
            meta_id,
            meta_kind,
            video_id: self
                .playing
                .as_ref()
                .map(|e| e.video_id.clone())
                .unwrap_or_default(),
            poster,
            source_url: sub.url.to_string(),
            headers: BTreeMap::new(),
            file_path: dest,
            bytes_downloaded: 0,
            total_bytes: None,
            status: downloads::DownloadStatus::InProgress,
            created_at_ms: chrono::Utc::now().timestamp_millis(),
        };
        self.spawn_download_worker(&item);
        self.data.downloads.insert(0, item);
        self.save();
        self.show_toast(format!("Downloading subtitle \"{stem}\"…"));
    }

    pub fn download_current_subtitles(&mut self) {
        let Some(entry) = self.playing.clone() else {
            self.show_toast("No active playback to download subtitles for.");
            return;
        };
        let title = Self::format_player_title(&entry.meta, &entry.video_id);
        let mut candidates = self.playing_subtitles.clone();
        for sub in &self.screen.subtitles {
            if !candidates.iter().any(|s| s.url == sub.url) {
                candidates.push(sub.clone());
            }
        }
        if let Some(sub) = self.pick_preferred_subtitle(&candidates) {
            self.enqueue_subtitle_download(
                title,
                entry.meta.id.clone(),
                entry.meta.kind.clone(),
                entry.meta.poster.clone(),
                sub,
            );
            return;
        }
        let addons: Vec<Addon> = self
            .data
            .addons
            .iter()
            .filter(|a| a.supports("subtitles", &entry.meta.kind, &entry.video_id))
            .cloned()
            .collect();
        if addons.is_empty() {
            self.show_toast("No external subtitles available for this stream.");
            return;
        }
        self.show_toast("Fetching subtitles from add-ons…");
        let kind = entry.meta.kind.clone();
        let vid = entry.video_id.clone();
        let meta_id = entry.meta.id.clone();
        let poster = entry.meta.poster.clone();
        self.task(move || {
            let mut found = Vec::new();
            for addon in addons {
                if let Ok(subs) = addon.subtitles(&kind, &vid) {
                    found.extend(subs);
                }
            }
            Message::SubtitleDownloadFetched(title, meta_id, kind, poster, found)
        });
    }

    pub fn cancel_download(&mut self, id: &str) {
        if let Some(flag) = self.download_cancels.get(id) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn retry_download(&mut self, id: &str) {
        let Some(idx) = self.data.downloads.iter().position(|d| d.id == id) else {
            return;
        };
        if matches!(
            self.data.downloads[idx].status,
            downloads::DownloadStatus::InProgress
        ) {
            return;
        }
        self.data.downloads[idx].bytes_downloaded = 0;
        self.data.downloads[idx].status = downloads::DownloadStatus::InProgress;
        let item = self.data.downloads[idx].clone();
        self.spawn_download_worker(&item);
        self.save();
        self.show_toast(format!("Retrying \"{}\"…", item.title));
    }

    pub fn remove_download(&mut self, id: &str, delete_file: bool) {
        self.cancel_download(id);
        self.download_cancels.remove(id);
        if let Some(pos) = self.data.downloads.iter().position(|d| d.id == id) {
            let removed = self.data.downloads.remove(pos);
            if delete_file && removed.file_path.exists() {
                let _ = std::fs::remove_file(&removed.file_path);
            }
            self.save();
            self.show_toast(if delete_file {
                "Deleted downloaded file."
            } else {
                "Removed from Downloads."
            });
        }
    }

    pub fn play_downloaded_item(&mut self, id: &str) {
        let Some(item) = self.data.downloads.iter().find(|d| d.id == id).cloned() else {
            return;
        };
        if !item.file_path.is_file() {
            self.show_toast("Downloaded file is no longer on disk.");
            return;
        }
        let Ok(url) = url::Url::from_file_path(&item.file_path) else {
            self.show_toast("Could not build local playback URL.");
            return;
        };
        let meta = Meta {
            id: url.to_string(),
            kind: "local".into(),
            name: item.title.clone(),
            poster: item.poster.clone(),
            local: Some(item.file_path.clone()),
            ..Default::default()
        };
        self.screen.title = Some(Arc::new(meta));
        self.screen.video = url.to_string();
        self.screen.subtitles.clear();
        self.play(Stream {
            binge_group: None,
            name: "Downloaded".into(),
            description: item.file_path.display().to_string(),
            label: item.title,
            url,
            external: false,
            informational: false,
            headers: BTreeMap::new(),
            subtitles: vec![],
        });
    }

    pub fn reveal_download(&mut self, id: &str) {
        let Some(item) = self.data.downloads.iter().find(|d| d.id == id) else {
            return;
        };
        if let Err(err) = downloads::reveal_in_file_manager(&item.file_path) {
            self.show_toast(err);
        }
    }

    pub fn toggle_episode_notifications(&mut self, meta: Meta) {
        let enabled = self.data.toggle_episode_notifications(&meta.kind, &meta.id);
        let mut added_to_following = false;
        if enabled {
            let now = chrono::Utc::now().timestamp_millis();
            if !self.data.is_following(&meta.kind, &meta.id) {
                added_to_following = self
                    .data
                    .add_to_list(store::LIST_FOLLOWING, meta.clone(), now);
                if added_to_following {
                    self.calendar_fetched = false;
                }
            } else {
                self.data.upsert_saved_meta(meta.clone());
            }
        }
        self.save();
        if added_to_following {
            self.sync_lists_now();
        }
        if enabled {
            self.show_toast(format!("Episode notifications enabled for {}.", meta.name));
            self.check_episode_notifications();
            if !self.calendar_loading {
                self.refresh_calendar();
            }
        } else {
            self.show_toast(format!("Episode notifications muted for {}.", meta.name));
        }
    }

    fn check_episode_notifications(&mut self) {
        if self.data.episode_notifications.is_empty() {
            return;
        }
        let today = chrono::Local::now().date_naive();
        let mut candidates: Vec<Meta> = self.data.calendar_series();
        for key in &self.data.episode_notifications {
            if let Some(meta) = self.data.saved_metas.get(key)
                && !candidates
                    .iter()
                    .any(|c| c.kind == meta.kind && c.id == meta.id)
            {
                candidates.push(meta.clone());
            }
        }
        let alerts = calendar::collect_new_episode_alerts(
            &candidates,
            &self.data.history,
            &self.data.episode_notifications,
            &self.data.notified_episodes,
            today,
            14,
        );
        if alerts.is_empty() {
            return;
        }
        for ep in &alerts {
            self.data.notified_episodes.insert(ep.video_id.clone());
        }
        self.save();
        let (summary, body) = if alerts.len() == 1 {
            let ep = &alerts[0];
            (
                format!("New episode: {}", ep.meta.name),
                format!("S{:02}E{:02} · {}", ep.season, ep.episode, ep.title),
            )
        } else {
            let first = &alerts[0];
            (
                format!("{} new episodes available", alerts.len()),
                format!(
                    "{} S{:02}E{:02} and {} more",
                    first.meta.name,
                    first.season,
                    first.episode,
                    alerts.len() - 1
                ),
            )
        };
        self.show_toast(format!("{summary} — {body}"));
        calendar::send_desktop_notification(&summary, &body);
    }

    pub fn toggle_release_notifications(&mut self, meta: Meta) {
        if meta.local.is_some()
            || meta.kind == "local"
            || meta.kind.is_empty()
            || meta.id.is_empty()
        {
            return;
        }
        let now = chrono::Utc::now().timestamp_millis();
        let enabled = self
            .data
            .toggle_release_notifications_at(&meta.kind, &meta.id, now);
        let mut added_to_watch_later = false;
        if enabled {
            if !self.data.is_in_watch_later(&meta.kind, &meta.id) {
                added_to_watch_later = self
                    .data
                    .add_to_list(store::LIST_WATCH_LATER, meta.clone(), now);
            } else {
                self.data.upsert_saved_meta(meta.clone());
            }
        }
        self.save();
        self.sync_release_notifications_now(added_to_watch_later);
        if enabled {
            self.show_toast(format!(
                "Digital release alerts enabled for {}.",
                meta.name
            ));
            self.check_release_notifications(Some(store::library_key(&meta.kind, &meta.id)));
        } else {
            self.show_toast(format!("Digital release alerts muted for {}.", meta.name));
        }
    }

    fn check_release_notifications(&mut self, only_key: Option<String>) {
        if only_key.is_none() && self.release_check_in_flight {
            return;
        }
        let release_metas = self.data.release_notification_metas();
        let targets = release_notifications::collect_pending_release_targets(
            &release_metas,
            &self.data.history,
            &self.data.release_notifications,
            &self.data.notified_releases,
            only_key.as_deref(),
        );
        if targets.is_empty() {
            return;
        }
        self.release_check_generation = self.release_check_generation.wrapping_add(1);
        let g = self.release_check_generation;
        self.release_check_in_flight = true;
        let addons = self.data.addons.clone();
        self.task(move || {
            Message::ReleaseAvailabilityLoaded(
                g,
                release_notifications::check_release_availability(targets, &addons),
            )
        });
    }

    pub fn zoom_in(&mut self) {
        let next = store::clamp_ui_scale(self.data.ui_scale.saturating_add(store::UI_SCALE_STEP));
        self.set_ui_scale(next);
    }

    pub fn zoom_out(&mut self) {
        let next = store::clamp_ui_scale(self.data.ui_scale.saturating_sub(store::UI_SCALE_STEP));
        self.set_ui_scale(next);
    }

    pub fn zoom_reset(&mut self) {
        self.set_ui_scale(store::UI_SCALE_DEFAULT);
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = Some(msg.into());
    }

    pub fn dismiss_toast(&mut self) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = None;
        self.toast_timer = None;
        self.status.clear();
    }

    pub fn arm_toast_timer(&mut self, cx: &Context<Self>) {
        if self.toast.is_none() {
            self.toast_timer = None;
            self.toast_armed_seq = self.toast_seq;
            return;
        }
        if self.toast_armed_seq == self.toast_seq {
            return;
        }
        let seq = self.toast_seq;
        self.toast_armed_seq = seq;
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_AUTO_DISMISS).await;
            let _ = this.update(cx, |s, cx| {
                if s.toast_seq == seq {
                    s.toast = None;
                    s.toast_timer = None;
                    cx.notify();
                }
            });
        }));
    }

    pub fn open_modal(&mut self, modal: Modal) {
        self.dropdown = Dropdown::None;
        self.cw_context_menu = None;
        self.profile_form.error = None;
        self.pin_form.error = None;
        self.clone_addons_form.error = None;
        self.account_security_form.error = None;
        self.list_modal_error = None;
        self.active_input = match &modal {
            Modal::AddAddon => ActiveInput::AddAddonUrl,
            Modal::CreateProfile | Modal::EditProfile { .. } => ActiveInput::ProfileName,
            Modal::CreateList { .. } | Modal::RenameList { .. } => ActiveInput::ListName,
            Modal::DeleteProfile { profile_id } => {
                if self
                    .data
                    .profile_meta(profile_id)
                    .is_some_and(profiles::ProfileMeta::has_pin)
                {
                    ActiveInput::PinCurrent
                } else {
                    ActiveInput::None
                }
            }
            Modal::PinSetup { mode, .. } => match mode {
                PinSetupMode::Set => ActiveInput::PinNew,
                PinSetupMode::Change | PinSetupMode::Remove => ActiveInput::PinCurrent,
            },
            Modal::PinChallenge { .. } => ActiveInput::PinChallenge,
            Modal::ChangePassword => ActiveInput::AccountCurrentPassword,
            Modal::DeleteAccount => ActiveInput::AccountDeletePassword,
            _ => ActiveInput::None,
        };
        self.modal = modal;
    }

    pub fn close_modal(&mut self) {
        self.modal = Modal::None;
        self.pin_form.clear();
        self.profile_form.error = None;
        self.clone_addons_form.error = None;
        self.account_security_form.clear_secrets();
        self.list_name_input.clear();
        self.list_modal_error = None;
        if matches!(
            self.active_input,
            ActiveInput::AddAddonUrl
                | ActiveInput::ProfileName
                | ActiveInput::PinCurrent
                | ActiveInput::PinNew
                | ActiveInput::PinConfirm
                | ActiveInput::PinChallenge
                | ActiveInput::AccountCurrentPassword
                | ActiveInput::AccountNewPassword
                | ActiveInput::AccountConfirmPassword
                | ActiveInput::AccountDeletePassword
                | ActiveInput::ListName
        ) {
            self.active_input = ActiveInput::None;
        }
    }

    pub fn active_watchlist_view(&self) -> WatchlistView {
        resolve_watchlist_view(&self.data, &self.screen.watchlist_view)
    }

    pub fn open_create_list_modal(&mut self, attach_meta: Option<Meta>) {
        self.list_name_input.clear();
        self.list_modal_error = None;
        self.open_modal(Modal::CreateList {
            attach_meta: attach_meta.map(Box::new),
        });
    }

    pub fn submit_create_list(&mut self) {
        let Modal::CreateList { attach_meta } = self.modal.clone() else {
            return;
        };
        let now = chrono::Utc::now().timestamp_millis();
        match submit_create_list_action(
            &mut self.data,
            &self.list_name_input,
            attach_meta.map(|meta| *meta),
            now,
        ) {
            Ok((list, attached)) => {
                if self.screen.page == Page::Library && !attached {
                    self.screen.watchlist_view = WatchlistView::Custom(list.id.clone());
                    self.screen.library_type = None;
                }
                self.save();
                self.sync_lists_now();
                self.close_modal();
                self.show_toast(if attached {
                    format!("Created \"{}\" and added title.", list.name)
                } else {
                    format!("Created list \"{}\".", list.name)
                });
            }
            Err(err) => {
                self.list_modal_error = Some(err);
            }
        }
    }

    pub fn open_rename_list_modal(&mut self, list_id: String) {
        let Some(list) = self.data.custom_list_by_id(&list_id) else {
            return;
        };
        self.list_name_input = list.name.clone();
        self.list_modal_error = None;
        self.open_modal(Modal::RenameList { list_id });
    }

    pub fn submit_rename_list(&mut self) {
        let Modal::RenameList { list_id } = self.modal.clone() else {
            return;
        };
        let now = chrono::Utc::now().timestamp_millis();
        match self
            .data
            .rename_custom_list(&list_id, &self.list_name_input, now)
        {
            Ok(()) => {
                let name = self
                    .data
                    .custom_list_by_id(&list_id)
                    .map(|list| list.name.clone())
                    .unwrap_or_default();
                self.save();
                self.sync_lists_now();
                self.close_modal();
                self.show_toast(format!("Renamed list to \"{name}\"."));
            }
            Err(err) => {
                self.list_modal_error = Some(err);
            }
        }
    }

    pub fn open_delete_list_modal(&mut self, list_id: String) {
        if self.data.custom_list_by_id(&list_id).is_none() {
            return;
        }
        self.list_modal_error = None;
        self.open_modal(Modal::DeleteList { list_id });
    }

    pub fn submit_delete_list(&mut self) {
        let Modal::DeleteList { list_id } = self.modal.clone() else {
            return;
        };
        let Some(name) = self
            .data
            .custom_list_by_id(&list_id)
            .map(|list| list.name.clone())
        else {
            self.close_modal();
            return;
        };
        let now = chrono::Utc::now().timestamp_millis();
        if self.data.delete_custom_list(&list_id, now) {
            if self.screen.watchlist_view == WatchlistView::Custom(list_id) {
                self.screen.watchlist_view = WatchlistView::WatchLater;
                self.screen.library_type = None;
            }
            self.save();
            self.sync_lists_now();
            self.close_modal();
            self.show_toast(format!("Deleted list \"{name}\"."));
        } else {
            self.close_modal();
        }
    }

    pub fn record_profile_activity(&mut self) {
        self.profile_lock.record_activity(Instant::now());
    }

    pub fn check_profile_inactivity(&mut self) -> bool {
        let actively_playing = self.playing.is_some() && !self.playback_state.paused;
        let locked_now = self.profile_lock.check_inactivity(
            self.data.active_profile(),
            actively_playing,
            Instant::now(),
        );
        if locked_now {
            self.stop_playback();
            self.close_modal();
            self.dropdown = Dropdown::None;
            self.active_input = ActiveInput::None;
            self.lock_pin_input.clear();
            self.lock_pin_error = None;
        }
        locked_now
    }

    fn sync_runtime_from_active_profile(&mut self) {
        self.stop_playback();
        self.sync_generation = self.sync_generation.wrapping_add(1);
        self.calendar_generation = self.calendar_generation.wrapping_add(1);
        self.release_check_generation = self.release_check_generation.wrapping_add(1);
        self.release_check_in_flight = false;
        self.generation = self.generation.wrapping_add(1);
        self.streams_generation = self.streams_generation.wrapping_add(1);
        self.sync_busy = false;
        self.sync_pending = false;
        self.sync_pending_silent = true;
        self.sync_status_text = None;
        self.calendar_loading = false;
        self.calendar_fetched = false;
        self.calendar_fetched_series.clear();
        self.hydrated_cw_meta.clear();
        self.hydrated_watched_meta.clear();
        self.nav_history.clear();
        self.account_security_form = AccountSecurityFormState::default();
        self.sync_server_input = self
            .data
            .sync_account
            .as_ref()
            .map(|a| a.server_url.clone())
            .unwrap_or_else(|| sync::DEFAULT_SYNC_URL.to_owned());
        self.sync_email_input.clear();
        self.sync_password_input.clear();
        self.sync_confirm_password_input.clear();
        self.sync_register_mode = false;
        self.playback_state.volume = self.data.player_prefs.volume;
        self.player_stats_open = self.data.show_player_stats;
    }

    pub fn request_switch_profile(
        &mut self,
        target_id: profiles::ProfileId,
        stay_in_settings: bool,
    ) {
        if target_id == self.data.active_profile_id {
            if !self.profile_lock.is_locked() && self.screen.page == Page::UserProfiles {
                self.navigate_root(Page::Board);
            }
            return;
        }
        if self
            .data
            .profile_meta(&target_id)
            .is_some_and(profiles::ProfileMeta::has_pin)
        {
            self.pin_form.clear();
            self.open_modal(Modal::PinChallenge {
                target_profile_id: target_id,
                stay_in_settings,
            });
        } else {
            self.apply_profile_switch(target_id, stay_in_settings);
        }
    }

    pub fn apply_profile_switch(&mut self, target_id: profiles::ProfileId, stay_in_settings: bool) {
        if self.data.profile_meta(&target_id).is_none() {
            self.show_toast("Profile not found.");
            return;
        }
        self.stop_playback();
        if let Err(err) = self.data.switch_profile(&target_id) {
            self.show_toast(err);
            return;
        }
        self.sync_runtime_from_active_profile();
        self.profile_lock.unlock(Instant::now());
        self.lock_pin_input.clear();
        self.lock_pin_error = None;
        self.close_modal();
        self.save();
        if stay_in_settings {
            self.navigate_root(Page::Settings);
            self.screen.settings_section = SettingsSection::ManageProfiles;
        } else {
            self.navigate_root(Page::Board);
        }
        if self.data.addons.is_empty() && !self.read_only {
            self.install(CINEMA.into(), true);
        }
        if self.data.sync_account.is_some() {
            self.sync_now(true);
        }
        let name = self.data.active_profile().name.clone();
        self.show_toast(format!("Switched to {name}."));
    }

    pub fn push_lock_pin_digit(&mut self, digit: char) {
        if !digit.is_ascii_digit() || self.lock_pin_input.len() >= 4 {
            return;
        }
        self.lock_pin_error = None;
        self.lock_pin_input.push(digit);
        if self.lock_pin_input.len() == 4 {
            self.submit_lock_pin();
        }
    }

    pub fn pop_lock_pin_digit(&mut self) {
        self.lock_pin_input.pop();
        self.lock_pin_error = None;
    }

    pub fn clear_lock_pin(&mut self) {
        self.lock_pin_input.clear();
        self.lock_pin_error = None;
    }

    pub fn submit_lock_pin(&mut self) {
        let profiles::ProfileLockState::Locked { profile_id, .. } = self.profile_lock.clone()
        else {
            return;
        };
        let pin = match profiles::PinCode::parse(&self.lock_pin_input) {
            Ok(pin) => pin,
            Err(err) => {
                self.lock_pin_error = Some(err);
                return;
            }
        };
        if self.data.verify_profile_pin(&profile_id, &pin) {
            if profile_id != self.data.active_profile_id {
                self.apply_profile_switch(profile_id, false);
            } else {
                self.profile_lock.unlock(Instant::now());
                self.lock_pin_input.clear();
                self.lock_pin_error = None;
                self.show_toast("Profile unlocked.");
            }
        } else {
            self.lock_pin_input.clear();
            self.lock_pin_error = Some("Incorrect PIN. Try again.".into());
        }
    }

    pub fn select_profile_from_lock_screen(&mut self, target_id: profiles::ProfileId) {
        if !self
            .data
            .profile_meta(&target_id)
            .is_some_and(profiles::ProfileMeta::has_pin)
        {
            self.apply_profile_switch(target_id, false);
            return;
        }
        let reason = match &self.profile_lock {
            profiles::ProfileLockState::Locked { profile_id, reason }
                if *profile_id == target_id =>
            {
                *reason
            }
            _ => profiles::LockReason::ManualLock,
        };
        self.profile_lock = profiles::ProfileLockState::Locked {
            profile_id: target_id,
            reason,
        };
        self.lock_pin_input.clear();
        self.lock_pin_error = None;
    }

    pub fn open_create_profile_modal(&mut self) {
        let color_idx = self.data.profiles.len() % profiles::ProfileAvatarColor::ALL.len();
        self.profile_form = ProfileFormState {
            name: String::new(),
            avatar_color: profiles::ProfileAvatarColor::ALL[color_idx],
            copy_addons: true,
            error: None,
        };
        self.open_modal(Modal::CreateProfile);
    }

    pub fn submit_create_profile(&mut self) {
        match self.data.create_profile(
            &self.profile_form.name,
            self.profile_form.avatar_color,
            self.profile_form.copy_addons,
        ) {
            Ok(meta) => {
                self.save();
                self.close_modal();
                self.show_toast(format!("Created profile \"{}\".", meta.name));
            }
            Err(err) => {
                self.profile_form.error = Some(err);
            }
        }
    }

    pub fn open_edit_profile_modal(&mut self, profile_id: profiles::ProfileId) {
        let Some(meta) = self.data.profile_meta(&profile_id).cloned() else {
            return;
        };
        self.profile_form = ProfileFormState {
            name: meta.name,
            avatar_color: meta.avatar_color,
            copy_addons: false,
            error: None,
        };
        self.open_modal(Modal::EditProfile { profile_id });
    }

    pub fn submit_edit_profile(&mut self) {
        let Modal::EditProfile { profile_id } = self.modal.clone() else {
            return;
        };
        match self.data.update_profile(
            &profile_id,
            &self.profile_form.name,
            self.profile_form.avatar_color,
        ) {
            Ok(()) => {
                let updated_name = self
                    .data
                    .profile_meta(&profile_id)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                self.save();
                self.close_modal();
                self.show_toast(format!("Updated profile \"{updated_name}\"."));
            }
            Err(err) => {
                self.profile_form.error = Some(err);
            }
        }
    }

    pub fn open_delete_profile_modal(&mut self, profile_id: profiles::ProfileId) {
        if self.data.profiles.len() <= 1 {
            self.show_toast("Cannot delete the last remaining profile.");
            return;
        }
        self.pin_form.clear();
        self.open_modal(Modal::DeleteProfile { profile_id });
    }

    pub fn submit_delete_profile(&mut self) {
        let Modal::DeleteProfile { profile_id } = self.modal.clone() else {
            return;
        };
        let Some(meta) = self.data.profile_meta(&profile_id).cloned() else {
            self.close_modal();
            return;
        };
        if meta.has_pin() {
            let pin = match profiles::PinCode::parse(&self.pin_form.current_pin) {
                Ok(pin) => pin,
                Err(err) => {
                    self.pin_form.error = Some(err);
                    return;
                }
            };
            if !self.data.verify_profile_pin(&profile_id, &pin) {
                self.pin_form.current_pin.clear();
                self.pin_form.error = Some("Incorrect PIN. Try again.".into());
                return;
            }
        }
        let deleted_name = meta.name;
        if profile_id == self.data.active_profile_id {
            self.stop_playback();
        }
        match self.data.delete_profile(&profile_id) {
            Ok(deleted_active) => {
                self.close_modal();
                if deleted_active {
                    self.sync_runtime_from_active_profile();
                    if self.data.active_profile().has_pin() {
                        self.profile_lock
                            .lock_manual(self.data.active_profile_id.clone());
                        self.lock_pin_input.clear();
                        self.lock_pin_error = None;
                    } else {
                        self.profile_lock.unlock(Instant::now());
                    }
                    self.save();
                    if self.data.addons.is_empty() && !self.read_only {
                        self.install(CINEMA.into(), true);
                    }
                    if self.data.sync_account.is_some() {
                        self.sync_now(true);
                    }
                    let fallback = self.data.active_profile().name.clone();
                    self.show_toast(format!(
                        "Deleted \"{deleted_name}\". Switched to {fallback}."
                    ));
                } else {
                    self.save();
                    self.show_toast(format!("Deleted profile \"{deleted_name}\"."));
                }
            }
            Err(err) => {
                self.pin_form.error = Some(err);
            }
        }
    }

    pub fn open_pin_setup_modal(&mut self, profile_id: profiles::ProfileId, mode: PinSetupMode) {
        self.pin_form.clear();
        self.open_modal(Modal::PinSetup { profile_id, mode });
    }

    pub fn submit_pin_setup(&mut self) {
        let Modal::PinSetup { profile_id, mode } = self.modal.clone() else {
            return;
        };
        match mode {
            PinSetupMode::Set => {
                let next_pin = match profiles::PinCode::parse(&self.pin_form.new_pin) {
                    Ok(pin) => pin,
                    Err(err) => {
                        self.pin_form.error = Some(err);
                        return;
                    }
                };
                if self.pin_form.new_pin != self.pin_form.confirm_pin {
                    self.pin_form.confirm_pin.clear();
                    self.pin_form.error = Some("PINs do not match.".into());
                    return;
                }
                match self.data.set_profile_pin(&profile_id, &next_pin) {
                    Ok(()) => {
                        self.save();
                        self.close_modal();
                        self.show_toast("Profile PIN enabled.");
                    }
                    Err(err) => {
                        self.pin_form.error = Some(err);
                    }
                }
            }
            PinSetupMode::Change => {
                let current_pin = match profiles::PinCode::parse(&self.pin_form.current_pin) {
                    Ok(pin) => pin,
                    Err(_) => {
                        self.pin_form.error = Some("Enter your current 4-digit PIN.".into());
                        return;
                    }
                };
                let next_pin = match profiles::PinCode::parse(&self.pin_form.new_pin) {
                    Ok(pin) => pin,
                    Err(_) => {
                        self.pin_form.error = Some("New PIN must be exactly 4 digits.".into());
                        return;
                    }
                };
                if self.pin_form.new_pin != self.pin_form.confirm_pin {
                    self.pin_form.confirm_pin.clear();
                    self.pin_form.error = Some("New PINs do not match.".into());
                    return;
                }
                match self
                    .data
                    .change_profile_pin(&profile_id, &current_pin, &next_pin)
                {
                    Ok(()) => {
                        self.save();
                        self.close_modal();
                        self.show_toast("Profile PIN updated.");
                    }
                    Err(err) => {
                        self.pin_form.current_pin.clear();
                        self.pin_form.error = Some(err);
                    }
                }
            }
            PinSetupMode::Remove => {
                let current_pin = match profiles::PinCode::parse(&self.pin_form.current_pin) {
                    Ok(pin) => pin,
                    Err(_) => {
                        self.pin_form.error = Some("Enter your current 4-digit PIN.".into());
                        return;
                    }
                };
                match self.data.remove_profile_pin(&profile_id, &current_pin) {
                    Ok(()) => {
                        self.save();
                        self.close_modal();
                        self.show_toast("Profile PIN removed.");
                    }
                    Err(err) => {
                        self.pin_form.current_pin.clear();
                        self.pin_form.error = Some(err);
                    }
                }
            }
        }
    }

    pub fn push_pin_challenge_digit(&mut self, digit: char) {
        if !digit.is_ascii_digit() || self.pin_form.current_pin.len() >= 4 {
            return;
        }
        self.pin_form.error = None;
        self.pin_form.current_pin.push(digit);
        if self.pin_form.current_pin.len() == 4 {
            self.submit_pin_challenge();
        }
    }

    pub fn submit_pin_challenge(&mut self) {
        let Modal::PinChallenge {
            target_profile_id,
            stay_in_settings,
        } = self.modal.clone()
        else {
            return;
        };
        let pin = match profiles::PinCode::parse(&self.pin_form.current_pin) {
            Ok(pin) => pin,
            Err(err) => {
                self.pin_form.error = Some(err);
                return;
            }
        };
        if self.data.verify_profile_pin(&target_profile_id, &pin) {
            self.apply_profile_switch(target_profile_id, stay_in_settings);
        } else {
            self.pin_form.current_pin.clear();
            self.pin_form.error = Some("Incorrect PIN. Try again.".into());
        }
    }

    pub fn lock_active_profile_now(&mut self) {
        if !self.data.active_profile().has_pin() {
            self.show_toast("Set a PIN before locking this profile.");
            return;
        }
        let active_id = self.data.active_profile_id.clone();
        self.stop_playback();
        self.close_modal();
        self.dropdown = Dropdown::None;
        self.active_input = ActiveInput::None;
        self.lock_pin_input.clear();
        self.lock_pin_error = None;
        self.profile_lock.lock_manual(active_id);
    }

    pub fn set_active_profile_lock_timeout(&mut self, timeout: profiles::ProfileLockTimeout) {
        let active_id = self.data.active_profile_id.clone();
        if self.data.active_profile().lock_timeout == timeout {
            return;
        }
        if let Err(err) = self.data.set_profile_lock_timeout(&active_id, timeout) {
            self.show_toast(err);
            return;
        }
        self.record_profile_activity();
        self.save();
        self.show_toast(format!("Profile lock timeout: {}", timeout.label()));
    }

    pub fn open_clone_addons_modal(&mut self) {
        let first_other = self
            .data
            .profiles
            .iter()
            .find(|p| p.meta.id != self.data.active_profile_id)
            .map(|p| p.meta.id.clone());
        let Some(target_id) = first_other else {
            self.show_toast("Create another profile before cloning add-ons.");
            return;
        };
        self.clone_addons_form = CloneAddonsFormState {
            target_id: Some(target_id),
            mode: profiles::CloneAddonsMode::Merge,
            error: None,
        };
        self.open_modal(Modal::CloneAddons);
    }

    pub fn submit_clone_addons(&mut self) {
        let Some(target_id) = self.clone_addons_form.target_id.clone() else {
            self.clone_addons_form.error = Some("Select a target profile.".into());
            return;
        };
        let active_id = self.data.active_profile_id.clone();
        let mode = self.clone_addons_form.mode;
        let target_name = self
            .data
            .profile_meta(&target_id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "profile".into());
        match self.data.clone_addons(&active_id, &target_id, mode) {
            Ok(result) => {
                self.save();
                self.close_modal();
                let msg = match mode {
                    profiles::CloneAddonsMode::Merge => format!(
                        "Cloned add-ons to {target_name}: {} added, {} updated ({} total).",
                        result.copied, result.updated, result.total
                    ),
                    profiles::CloneAddonsMode::Replace => format!(
                        "Replaced add-ons on {target_name} ({} copied, {} total).",
                        result.copied, result.total
                    ),
                };
                self.show_toast(msg);
            }
            Err(err) => {
                self.clone_addons_form.error = Some(err);
            }
        }
    }

    pub fn open_change_password_modal(&mut self) {
        if self.data.sync_account.is_none() {
            self.show_toast("Sign in to Lumenfin Sync first.");
            return;
        }
        self.account_security_form.clear_secrets();
        self.account_security_form.revoke_other_sessions = true;
        self.open_modal(Modal::ChangePassword);
    }

    pub fn submit_change_password(&mut self) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            self.account_security_form.error = Some("Sign in to Lumenfin Sync first.".into());
            return;
        };
        let current = self.account_security_form.current_password.clone();
        let next = self.account_security_form.new_password.clone();
        let confirm = self.account_security_form.confirm_password.clone();
        let revoke_others = self.account_security_form.revoke_other_sessions;
        if current.is_empty() {
            self.account_security_form.error = Some("Enter your current password.".into());
            return;
        }
        if next.len() < 8 {
            self.account_security_form.error =
                Some("New password must be at least 8 characters.".into());
            return;
        }
        if next != confirm {
            self.account_security_form.error = Some("New passwords do not match.".into());
            return;
        }
        if next == current {
            self.account_security_form.error =
                Some("New password must be different from your current password.".into());
            return;
        }
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncPasswordChanged(
                g,
                sync::change_password(&account, &current, &next, &confirm, revoke_others),
            )
        });
    }

    pub fn open_active_sessions_modal(&mut self) {
        if self.data.sync_account.is_none() {
            self.show_toast("Sign in to Lumenfin Sync first.");
            return;
        }
        self.account_security_form.error = None;
        self.open_modal(Modal::ActiveSessions);
        self.refresh_active_sessions();
    }

    pub fn refresh_active_sessions(&mut self) {
        if self.account_security_form.sessions_loading {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        self.account_security_form.sessions_loading = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || Message::SyncSessionsLoaded(g, sync::list_sessions(&account)));
    }

    pub fn revoke_other_sync_sessions(&mut self) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncOtherSessionsRevoked(g, sync::revoke_other_sessions(&account))
        });
    }

    pub fn revoke_single_sync_session(&mut self, session_id: String) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || {
            let res = sync::revoke_session(&account, &session_id);
            Message::SyncSessionRevoked(g, session_id, res)
        });
    }

    pub fn export_account_data(&mut self) {
        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
            self.show_toast("Could not locate your Downloads or Home directory.");
            return;
        };
        let snapshot = self.data.clone();
        let account = self.data.sync_account.clone();
        let g = self.sync_generation;
        self.show_toast("Exporting account data…");
        self.task(move || {
            let now_ms = chrono::Utc::now().timestamp_millis();
            let cloud = account
                .as_ref()
                .and_then(|acc| sync::export_cloud_account(acc).ok());
            let included_cloud = cloud.is_some();
            let export = profiles::build_account_export(&snapshot, cloud, now_ms);
            let res =
                profiles::write_account_export(&dir, &export).map(|path| (path, included_cloud));
            Message::SyncAccountExported(g, res)
        });
    }

    pub fn open_clear_cloud_history_modal(&mut self) {
        if self.data.sync_account.is_none() {
            self.show_toast("Sign in to Lumenfin Sync first.");
            return;
        }
        self.account_security_form.error = None;
        self.open_modal(Modal::ConfirmClearCloudHistory);
    }

    pub fn confirm_clear_cloud_history(&mut self) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        self.sync_generation = self.sync_generation.wrapping_add(1);
        self.sync_busy = true;
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || Message::SyncHistoryCleared(g, sync::clear_cloud_history(&account)));
    }

    pub fn open_delete_account_modal(&mut self) {
        if self.data.sync_account.is_none() {
            self.show_toast("Sign in to Lumenfin Sync first.");
            return;
        }
        self.account_security_form.delete_password.clear();
        self.account_security_form.error = None;
        self.open_modal(Modal::DeleteAccount);
    }

    pub fn submit_delete_account(&mut self) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let password = self.account_security_form.delete_password.clone();
        if password.is_empty() {
            self.account_security_form.error =
                Some("Enter your password to confirm account deletion.".into());
            return;
        }
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncAccountDeleted(g, sync::delete_account(&account, &password))
        });
    }

    fn clear_frame(&mut self) {
        self.video_rx = None;
        self.video_viewport = None;
        if let Some(old) = self.frame.take() {
            self.stale_frames.push(old);
        }
    }

    pub(crate) fn queue_stale_image(&mut self, image: Arc<RenderImage>) {
        self.stale_frames.push(image);
    }

    pub fn flush_stale_frames(&mut self, cx: &mut Context<Self>) {
        for old in self.stale_frames.drain(..) {
            cx.drop_image(old, None);
        }
    }

    fn schedule_volume_save(&mut self, cx: &Context<Self>) {
        self.volume_save_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(VOLUME_SAVE_DEBOUNCE).await;
            let _ = this.update(cx, |s, _| {
                if s.volume_save_dirty {
                    s.volume_save_dirty = false;
                    s.volume_save_timer = None;
                    s.save_async();
                }
            });
        }));
    }

    fn flush_volume_save(&mut self) {
        if self.volume_save_dirty {
            self.volume_save_dirty = false;
            self.volume_save_timer = None;
            self.save();
        }
    }

    pub fn loaded_art(&self, url: &str) -> Option<&Arc<RenderImage>> {
        match self.art.get(url) {
            Some(ArtEntry::Loaded(img)) => Some(img),
            _ => None,
        }
    }

    pub fn needs_art(&self, url: &str) -> bool {
        if url.is_empty() {
            return false;
        }
        match self.art.get(url) {
            Some(ArtEntry::Loaded(_) | ArtEntry::Pending) => false,
            Some(ArtEntry::Failed { at, retry_after }) => at.elapsed() >= *retry_after,
            None => true,
        }
    }

    pub fn next_art_to_request<'a>(&self, candidates: &[Option<&'a String>]) -> Option<&'a str> {
        next_art_url_in_chain(&self.art, candidates)
    }

    pub fn request_art_chain(&mut self, candidates: &[Option<&String>]) {
        if let Some(url) = self.next_art_to_request(candidates).map(str::to_owned) {
            self.request_art(&url);
        }
    }

    pub fn loaded_art_chain(&self, candidates: &[Option<&String>]) -> Option<&Arc<RenderImage>> {
        let url = loaded_art_url_in_chain(&self.art, candidates)?;
        self.loaded_art(url)
    }

    pub(crate) fn hydrate_watched_meta_if_needed(&mut self) {
        let mut richer_from_saved: Vec<Meta> = Vec::new();
        {
            let mut series_with_videos: HashSet<(&str, &str)> = HashSet::new();
            for m in self.data.saved_metas.values() {
                if !m.videos.is_empty() {
                    series_with_videos.insert((m.kind.as_str(), m.id.as_str()));
                }
            }
            for entry in &self.data.history {
                if !entry.meta.videos.is_empty() {
                    series_with_videos.insert((entry.meta.kind.as_str(), entry.meta.id.as_str()));
                }
            }
            for entry in &self.data.history {
                let has_series_videos =
                    series_with_videos.contains(&(entry.meta.kind.as_str(), entry.meta.id.as_str()));
                if !entry_needs_watched_meta_hydration(entry, has_series_videos) {
                    continue;
                }
                if let Some(saved) = self.data.saved_meta(&entry.meta.kind, &entry.meta.id) {
                    let adds_name =
                        entry.meta.name.trim().is_empty() && !saved.name.trim().is_empty();
                    let adds_poster = entry.meta.poster.is_none() && saved.poster.is_some();
                    let adds_videos = saved.videos.len() > entry.meta.videos.len();
                    if adds_name || adds_poster || adds_videos {
                        richer_from_saved.push(saved.clone());
                    }
                }
            }
        }
        let mut changed = false;
        for fresh in &richer_from_saved {
            changed |= enrich_stored_meta(&mut self.data, fresh);
        }
        if changed {
            self.save();
        }

        let to_fetch: Vec<(String, String)> = {
            let mut series_with_videos: HashSet<(&str, &str)> = HashSet::new();
            for m in self.data.saved_metas.values() {
                if !m.videos.is_empty() {
                    series_with_videos.insert((m.kind.as_str(), m.id.as_str()));
                }
            }
            for entry in &self.data.history {
                if !entry.meta.videos.is_empty() {
                    series_with_videos.insert((entry.meta.kind.as_str(), entry.meta.id.as_str()));
                }
            }
            let mut seen: HashSet<(&str, &str)> = HashSet::new();
            self.data
                .history
                .iter()
                .filter(|entry| {
                    let has_series_videos = series_with_videos
                        .contains(&(entry.meta.kind.as_str(), entry.meta.id.as_str()));
                    entry_needs_watched_meta_hydration(entry, has_series_videos)
                })
                .filter(|entry| seen.insert((entry.meta.kind.as_str(), entry.meta.id.as_str())))
                .map(|entry| (entry.meta.kind.clone(), entry.meta.id.clone()))
                .collect()
        };

        for (kind, id) in to_fetch {
            if !self
                .data
                .addons
                .iter()
                .any(|a| a.supports("meta", &kind, &id))
            {
                continue;
            }
            if !self
                .hydrated_watched_meta
                .insert((kind.clone(), id.clone()))
            {
                continue;
            }
            let addons = self.data.addons.clone();
            let tx = self.tx.clone();
            thread::spawn(move || {
                if let Ok(meta) = fetch_meta_from_addons(&addons, &kind, &id) {
                    let _ = tx.send_blocking(Message::HistoryMeta(Box::new(meta)));
                }
            });
        }
    }

    pub(crate) fn hydrate_continue_watching_meta_if_needed(&mut self) {
        let richer_from_saved: Vec<Meta> = self
            .data
            .history
            .iter()
            .filter(|entry| entry_needs_continue_watching_meta_hydration(entry))
            .filter_map(|entry| {
                self.data
                    .saved_meta(&entry.meta.kind, &entry.meta.id)
                    .filter(|m| is_richer_meta_for_entry(m, entry))
                    .cloned()
            })
            .collect();
        let mut changed = false;
        for fresh in &richer_from_saved {
            changed |= enrich_stored_meta(&mut self.data, fresh);
        }
        if changed {
            self.save();
        }

        let to_fetch: Vec<(String, String)> = self
            .data
            .history
            .iter()
            .filter(|entry| entry_needs_continue_watching_meta_hydration(entry))
            .map(|entry| (entry.meta.kind.clone(), entry.meta.id.clone()))
            .collect();

        for (kind, id) in to_fetch {
            if !self
                .data
                .addons
                .iter()
                .any(|a| a.supports("meta", &kind, &id))
            {
                continue;
            }
            if !self.hydrated_cw_meta.insert((kind.clone(), id.clone())) {
                continue;
            }
            let addons = self.data.addons.clone();
            let tx = self.tx.clone();
            thread::spawn(move || {
                if let Ok(meta) = fetch_meta_from_addons(&addons, &kind, &id) {
                    let _ = tx.send_blocking(Message::HistoryMeta(Box::new(meta)));
                }
            });
        }
    }

    fn evict_art_if_needed(&mut self) {
        while self.art.len() >= ART_CACHE_LIMIT {
            let Some(oldest) = self.art_order.pop_front() else {
                break;
            };
            if let Some(ArtEntry::Loaded(old)) = self.art.remove(&oldest) {
                self.stale_frames.push(old);
            }
        }
    }

    pub fn request_art(&mut self, url: &str) {
        if url.is_empty() {
            return;
        }
        match self.art.get(url) {
            Some(ArtEntry::Loaded(_) | ArtEntry::Pending) => return,
            Some(ArtEntry::Failed { at, retry_after }) if at.elapsed() < *retry_after => return,
            Some(ArtEntry::Failed { .. }) => {
                if self.art_tx.try_send(url.to_owned()).is_ok()
                    && let Some(entry) = self.art.get_mut(url)
                {
                    *entry = ArtEntry::Pending;
                }
                return;
            }
            None => {}
        }
        if self.art_tx.try_send(url.to_owned()).is_ok() {
            self.evict_art_if_needed();
            let owned = url.to_owned();
            self.art.insert(owned.clone(), ArtEntry::Pending);
            self.art_order.push_back(owned);
        }
    }

    pub fn submit_sync_auth(&mut self) {
        if self.sync_busy {
            return;
        }
        let server_url = self.sync_server_input.trim().to_owned();
        let email = self.sync_email_input.trim().to_owned();
        let password = self.sync_password_input.clone();
        let confirm = self.sync_confirm_password_input.clone();
        let register_mode = self.sync_register_mode;
        if email.is_empty() || password.is_empty() {
            self.show_toast("Enter your email and password.");
            return;
        }
        if register_mode && password != confirm {
            self.show_toast("Passwords do not match.");
            return;
        }
        self.sync_generation = self.sync_generation.wrapping_add(1);
        let g = self.sync_generation;
        self.sync_busy = true;
        self.sync_status_text = Some(if register_mode {
            "Creating account…".into()
        } else {
            "Signing in…".into()
        });
        self.task(move || {
            let res = if register_mode {
                sync::register(&server_url, &email, &password, &confirm)
            } else {
                sync::login(&server_url, &email, &password)
            };
            Message::SyncAuth(g, res)
        });
    }

    pub fn sync_now(&mut self, silent: bool) {
        if self.sync_busy {
            self.sync_pending = true;
            if !silent {
                self.sync_pending_silent = false;
            }
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let payload = sync::build_push_payload(&self.data);
        let cursor = account.cursor;
        self.sync_generation = self.sync_generation.wrapping_add(1);
        let g = self.sync_generation;
        self.sync_busy = true;
        self.sync_pending = false;
        self.sync_pending_silent = true;
        self.sync_status_text = Some("Syncing…".into());
        self.task(move || {
            let result = (|| -> Result<(sync::SyncPullResponse, usize, usize, bool), String> {
                if cursor == 0 {
                    let initial_pull = sync::pull_since(&account, 0)?;
                    if initial_pull.cursor == 0 && !payload.is_empty() {
                        let pushed = sync::push_batch(
                            &account,
                            &payload.progress,
                            &payload.library,
                            &payload.lists,
                            &payload.list_items,
                            &payload.release_notifications,
                        )?;
                        let pulled = sync::pull_since(&account, 0)?;
                        let pushed_lists = pushed.applied_library
                            + pushed.applied_lists
                            + pushed.applied_list_items
                            + pushed.applied_release_notifications;
                        return Ok((pulled, pushed.applied_progress, pushed_lists, false));
                    }
                    let needs_followup_push = !payload.is_empty()
                        || (initial_pull.lists.is_empty()
                            && initial_pull.list_items.is_empty()
                            && !initial_pull.library.is_empty());
                    return Ok((initial_pull, 0, 0, needs_followup_push));
                }
                let mut pushed_progress = 0usize;
                let mut pushed_lists = 0usize;
                if !payload.is_empty() {
                    let pushed = sync::push_batch(
                        &account,
                        &payload.progress,
                        &payload.library,
                        &payload.lists,
                        &payload.list_items,
                        &payload.release_notifications,
                    )?;
                    pushed_progress = pushed.applied_progress;
                    pushed_lists = pushed.applied_library
                        + pushed.applied_lists
                        + pushed.applied_list_items
                        + pushed.applied_release_notifications;
                }
                let pulled = sync::pull_since(&account, cursor)?;
                Ok((pulled, pushed_progress, pushed_lists, false))
            })();
            Message::SyncFull(g, silent, result)
        });
    }

    pub fn sync_lists_now(&mut self) {
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        if account.cursor == 0 {
            self.sync_now(true);
            return;
        }
        let (lists, list_items) = sync::build_lists_push_payload(&self.data);
        if lists.is_empty() && list_items.is_empty() {
            return;
        }
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncListsPushed(
                g,
                sync::push_batch(&account, &[], &[], &lists, &list_items, &[]),
            )
        });
    }

    pub fn sync_release_notifications_now(&mut self, include_lists: bool) {
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        if account.cursor == 0 {
            self.sync_now(true);
            return;
        }
        let release_notifications = sync::build_release_notifications_push_payload(&self.data);
        let (lists, list_items) = if include_lists {
            sync::build_lists_push_payload(&self.data)
        } else {
            (Vec::new(), Vec::new())
        };
        if lists.is_empty() && list_items.is_empty() && release_notifications.is_empty() {
            return;
        }
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncListsPushed(
                g,
                sync::push_batch(
                    &account,
                    &[],
                    &[],
                    &lists,
                    &list_items,
                    &release_notifications,
                ),
            )
        });
    }

    pub fn sync_pull_background(&mut self) {
        if self.sync_busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let cursor = account.cursor;
        let g = self.sync_generation;
        self.sync_busy = true;
        self.task(move || Message::SyncPull(g, sync::pull_since(&account, cursor)));
    }

    pub fn push_entry_to_sync(&mut self, entry: &Entry) {
        if self.data.sync_account.is_none() {
            return;
        }
        let record = sync::entry_to_record(entry);
        self.push_record_to_sync(record);
    }

    pub fn push_record_to_sync(&mut self, record: sync::ProgressRecord) {
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let g = self.sync_generation;
        self.last_sync_push_at = Some(Instant::now());
        self.task(move || Message::SyncProgressPushed(g, sync::push_progress(&account, &record)));
    }

    pub fn push_records_to_sync(&mut self, records: Vec<sync::ProgressRecord>) {
        if records.is_empty() {
            return;
        }
        if records.len() == 1 {
            if let Some(record) = records.into_iter().next() {
                self.push_record_to_sync(record);
            }
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let g = self.sync_generation;
        self.last_sync_push_at = Some(Instant::now());
        self.task(move || {
            let res = sync::push_batch(&account, &records, &[], &[], &[], &[]).map(|resp| {
                sync::ProgressPutResponse {
                    cursor: resp.cursor,
                    applied: resp.applied_progress > 0,
                    record: None,
                }
            });
            Message::SyncProgressPushed(g, res)
        });
    }

    pub fn sign_out_sync(&mut self) {
        let old = self.data.sync_account.take();
        self.sync_generation = self.sync_generation.wrapping_add(1);
        let g = self.sync_generation;
        self.sync_busy = false;
        self.sync_pending = false;
        self.sync_pending_silent = true;
        self.sync_status_text = None;
        self.sync_password_input.clear();
        self.sync_confirm_password_input.clear();
        self.account_security_form = AccountSecurityFormState::default();
        self.save();
        self.show_toast("Signed out of Lumenfin Sync.");
        if let Some(acc) = old {
            self.task(move || {
                let _ = sync::logout(&acc);
                Message::SyncLoggedOut(g)
            });
        }
    }

    pub fn discover_cast_devices(&mut self) {
        self.devices_generation = self.devices_generation.wrapping_add(1);
        let g = self.devices_generation;
        self.task(move || Message::Devices(g, server::devices()));
    }

    pub fn cast_to_device(&mut self, device: server::Device, url: url::Url) {
        self.cast_generation = self.cast_generation.wrapping_add(1);
        let g = self.cast_generation;
        self.task(move || Message::Cast(g, server::cast(&device, &url)));
    }

    pub fn clear_episode_streams(&mut self) {
        self.streams_generation = self.streams_generation.wrapping_add(1);
        self.screen.video.clear();
        self.screen.sources.clear();
        self.screen.subtitles.clear();
        self.screen.errors.clear();
        self.screen.streams_pending = 0;
        self.screen.waiting_subs = 0;
        self.screen.selected = None;
        self.screen.autoplay_group = None;
        self.screen.details_addon_filter = None;
        self.screen.torbox_only = false;
        self.screen.limit = 40;
        self.dropdown = Dropdown::None;
    }

    pub fn stop_playback(&mut self) {
        self.stop_playback_with_reason(PlaybackStopReason::UserStop);
    }

    fn stop_playback_with_reason(&mut self, reason: PlaybackStopReason) {
        let mut needs_save = self.volume_save_dirty;
        let mut stop_transition = store::WatchLaterTransition::None;
        if let Some(mut entry) = self.playing.take()
            && entry.duration > 0.0
        {
            apply_playback_watch_completion(
                &mut entry,
                &mut self.playing_auto_watch,
                reason == PlaybackStopReason::AdvanceNextEpisode,
                false,
            );
            let now = chrono::Utc::now().timestamp_millis();
            let started_or_watched = entry.watched || entry.position > 0.0;
            let transition = self.data.apply_watch_later_auto_transition(
                &entry.meta,
                started_or_watched,
                entry.watched,
                now,
            );
            stop_transition = transition;
            self.data.record(entry);
            if transition != store::WatchLaterTransition::None {
                if transition == store::WatchLaterTransition::MovedSeriesToFollowing {
                    self.calendar_fetched = false;
                }
                self.sync_now(true);
            } else if let Some(saved_entry) = self.data.history.first().cloned() {
                self.push_entry_to_sync(&saved_entry);
            }
            needs_save = true;
        }
        self.playing_auto_watch = AutoWatchState::Armed;
        self.volume_save_dirty = false;
        self.volume_save_timer = None;
        if needs_save {
            self.save();
        }
        self.send_control(player::Control::Stop);
        self.controls = None;
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.playing_stream_url = None;
        self.playing_stream_label = None;
        self.playing_stream_headers.clear();
        self.playing_subtitles.clear();
        self.pending_episode = None;
        self.player_pip = false;
        self.clear_frame();
        self.native_video_ready = false;
        self.shutdown_native_video();
        self.player_menu = PlayerMenu::None;
        self.player_hud_hovered = false;
        self.player_volume_scroll_accum = 0.0;
        self.player_overlay.reset();
        self.player_overlay_timer = None;
        self.next_episode_dismissed_for = None;
        self.skip_segments.reset();
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = None;
        self.toast_timer = None;
        match stop_transition {
            store::WatchLaterTransition::RemovedCompletedMovie => {
                self.show_toast("Marked watched · Removed from Watch Later.");
            }
            store::WatchLaterTransition::MovedSeriesToFollowing => {
                self.show_toast("Moved from Watch Later to Following.");
            }
            store::WatchLaterTransition::None => {}
        }
        self.cw_context_menu = None;
        self.sync_discord_presence();
        self.sync_mpris();
    }

    fn shutdown_native_video(&mut self) {
        let handle = self
            .native_video_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(handle) = handle {
            handle.shutdown();
        }
    }

    pub fn is_native_video_active(&self) -> bool {
        self.native_video_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn sync_video_geometry(&mut self, window: &Window) {
        let geom = if self.is_in_pip() && !self.profile_lock.is_locked() {
            let vp = window.viewport_size();
            let inset = if matches!(window.window_decorations(), Decorations::Client { .. })
                && !window.is_fullscreen()
            {
                window.client_inset().map_or(0.0, f32::from).max(0.0)
            } else {
                0.0
            };
            compute_pip_video_geometry_from_dims(
                f32::from(vp.width),
                f32::from(vp.height),
                window.scale_factor(),
                inset,
                self.ui_scale_factor(),
                self.player_pip_corner,
            )
        } else {
            compute_video_geometry(window)
        };
        if geom != self.window_video_geometry {
            self.window_video_geometry = geom;
            let handle = self
                .native_video_handle
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(handle) = handle {
                handle.set_geometry(geom);
            }
        }
    }

    pub fn is_in_pip(&self) -> bool {
        !self.data.external_player && self.player_pip && self.playing.is_some()
    }

    pub fn toggle_pip(&mut self) {
        if self.data.external_player || self.playing.is_none() {
            return;
        }
        self.player_pip = !self.player_pip;
        self.player_menu = PlayerMenu::None;
        if !self.player_pip {
            self.wake_player_overlay();
        }
    }

    pub fn cycle_pip_corner(&mut self) {
        self.player_pip_corner = self.player_pip_corner.next();
        self.show_toast(format!("PiP corner: {}", self.player_pip_corner.label()));
    }

    pub fn is_in_player(&self) -> bool {
        !self.is_in_pip()
            && is_in_player_view(
                self.data.external_player,
                self.playing.is_some(),
                self.pending_episode.is_some(),
            )
    }

    pub fn cancel_pending_episode(&mut self) {
        self.pending_episode = None;
        self.screen.autoplay_group = None;
        self.screen.selected = None;
        self.sync_mpris();
    }

    pub fn sync_window_background(&mut self, window: &Window) {
        let desired = if self.profile_lock.is_locked() || !self.is_in_player() {
            WindowBackgroundAppearance::Blurred
        } else if self.native_video_ready || self.is_native_video_active() {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        };
        if desired != self.applied_window_bg {
            self.applied_window_bg = desired;
            window.set_background_appearance(desired);
        }
    }

    pub fn shutdown_player(&mut self) {
        self.stop_playback();
        self.flush_volume_save();
        self.shutdown_native_video();
        if let Some(handle) = self.player_thread.take() {
            let deadline = Instant::now() + Duration::from_millis(500);
            while !handle.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }

    pub fn send_control(&self, control: player::Control) {
        if let Some(tx) = &self.controls {
            let _ = tx.send(control);
        }
    }

    pub fn keep_player_overlay_visible(&self) -> bool {
        self.player_menu != PlayerMenu::None
            || self.playback_state.paused
            || (self.frame.is_none() && !self.native_video_ready)
            || self.player_hud_hovered
    }

    pub fn on_player_mouse_move(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let was_hidden = self.player_overlay.is_hidden();
        if self
            .player_overlay
            .on_mouse_move((f32::from(pos.x), f32::from(pos.y)))
        {
            self.record_profile_activity();
            self.arm_player_overlay_timer(cx);
            if was_hidden {
                cx.notify();
            }
        }
    }

    pub fn hide_player_overlay_on_focus_loss(&mut self, cx: &mut Context<Self>) {
        self.player_hud_hovered = false;
        let keep_visible = self.keep_player_overlay_visible();
        if self.player_overlay.hide_immediately(
            self.playing.is_some(),
            self.data.external_player,
            keep_visible,
        ) {
            self.player_overlay_timer = None;
            cx.notify();
        } else if keep_visible {
            self.player_overlay_timer = None;
        }
    }

    pub fn wake_player_overlay(&mut self) {
        self.player_overlay.wake();
    }

    pub fn arm_player_overlay_timer(&mut self, cx: &Context<Self>) {
        let keep_visible = self.keep_player_overlay_visible();
        if keep_visible {
            self.player_overlay_timer = None;
            self.player_overlay.defer_hide();
            return;
        }
        let Some(seq) = self.player_overlay.take_timer_to_arm(false) else {
            return;
        };
        self.player_overlay_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(PLAYER_OVERLAY_IDLE_TIMEOUT)
                .await;
            let _ = this.update(cx, |s, cx| {
                let keep_visible = s.keep_player_overlay_visible();
                if s.player_overlay.try_hide(
                    seq,
                    s.playing.is_some(),
                    s.data.external_player,
                    keep_visible,
                ) {
                    s.player_overlay_timer = None;
                    s.platform.hide_cursor_until_mouse_moves();
                    cx.notify();
                }
            });
        }));
    }

    pub fn set_sub_size_pct(&mut self, pct: u16) {
        let clamped = pct.clamp(store::SUB_SIZE_MIN, store::SUB_SIZE_MAX);
        self.data.player_prefs.sub_size_pct = clamped;
        let scale = self.data.player_prefs.mpv_sub_scale();
        self.playback_state.sub_scale = scale;
        self.send_control(player::Control::SetSubScale(scale));
        self.save();
    }

    pub fn set_sub_offset_pct(&mut self, offset: u8) {
        let clamped = offset.clamp(store::SUB_OFFSET_MIN, store::SUB_OFFSET_MAX);
        self.data.player_prefs.sub_offset_pct = clamped;
        let pos = self.data.player_prefs.mpv_sub_pos();
        self.send_control(player::Control::SetSubPos(pos));
        self.save();
    }

    pub fn set_sub_color(&mut self, hex: &str) {
        self.data.player_prefs.sub_color = hex.to_owned();
        self.data.player_prefs = self.data.player_prefs.sanitized();
        let color = self.data.player_prefs.sub_color.clone();
        self.send_control(player::Control::SetSubColor(color));
        self.save();
    }

    pub fn set_sub_bg_color(&mut self, hex: &str) {
        self.data.player_prefs.sub_bg_color = hex.to_owned();
        self.data.player_prefs = self.data.player_prefs.sanitized();
        let color = self.data.player_prefs.sub_bg_color.clone();
        self.send_control(player::Control::SetSubBackColor(color));
        self.save();
    }

    pub fn set_sub_outline_color(&mut self, hex: &str) {
        self.data.player_prefs.sub_outline_color = hex.to_owned();
        self.data.player_prefs = self.data.player_prefs.sanitized();
        let color = self.data.player_prefs.sub_outline_color.clone();
        self.send_control(player::Control::SetSubBorderColor(color));
        self.save();
    }

    pub fn set_sub_bold(&mut self, bold: bool) {
        self.data.player_prefs.sub_bold = bold;
        self.send_control(player::Control::SetSubBold(bold));
        self.save();
    }

    pub fn set_ass_styling(&mut self, ass_styling: bool) {
        self.data.player_prefs.ass_styling = ass_styling;
        self.send_control(player::Control::SetSubAssOverride(ass_styling));
        self.save();
    }

    pub fn set_audio_leveler(&mut self, leveler: store::AudioLeveler) {
        self.data.player_prefs.audio_leveler = leveler;
        self.send_control(player::Control::SetAudioLeveler(leveler));
        self.save();
    }

    pub fn set_audio_channels(&mut self, channels: store::AudioChannels) {
        if self.data.player_prefs.audio_channels == channels {
            return;
        }
        self.data.player_prefs.audio_channels = channels;
        self.send_control(player::Control::SetAudioChannels(channels));
        self.save();
    }

    pub fn set_hwdec_mode(&mut self, mode: store::HwdecMode) {
        if self.data.player_prefs.hwdec_mode == mode {
            return;
        }
        self.data.player_prefs.hwdec_mode = mode;
        self.save();
    }

    pub fn set_pause_on_minimize(&mut self, enabled: bool) {
        if self.data.player_prefs.pause_on_minimize == enabled {
            return;
        }
        self.data.player_prefs.pause_on_minimize = enabled;
        self.save();
    }

    pub fn set_custom_mpv_config(&mut self, enabled: bool) {
        if self.data.player_prefs.custom_mpv_config == enabled {
            return;
        }
        self.data.player_prefs.custom_mpv_config = enabled;
        self.save();
    }

    pub fn open_custom_mpv_config(&mut self, cx: &mut Context<Self>) {
        let Some(path) = store::custom_mpv_config_path() else {
            self.show_toast("Cannot find your config directory.");
            return;
        };
        if let Err(msg) = store::ensure_custom_mpv_config_file(&path) {
            self.show_toast(msg);
            return;
        }
        cx.open_with_system(&path);
        self.show_toast(format!("Opened {}", store::display_path_with_tilde(&path)));
    }

    pub fn set_playback_speed(&mut self, speed: f64) {
        let clamped = if speed.is_finite() {
            speed.clamp(store::PLAYBACK_SPEED_MIN, store::PLAYBACK_SPEED_MAX)
        } else {
            store::PLAYBACK_SPEED_DEFAULT
        };
        self.data.player_prefs.playback_speed = clamped;
        self.frame_metrics.clear_gap();
        self.playback_state.speed = clamped;
        self.send_control(player::Control::SetSpeed(clamped));
        self.sync_mpris();
        self.save();
    }

    pub fn set_secondary_sub_language(&mut self, lang: &str) {
        self.data.player_prefs.secondary_sub_language = lang.trim().to_ascii_lowercase();
        self.save();
    }

    pub fn set_secondary_audio_language(&mut self, lang: &str) {
        self.data.player_prefs.secondary_audio_language = lang.trim().to_ascii_lowercase();
        self.save();
    }

    pub fn set_next_video_countdown_secs(&mut self, secs: u8) {
        self.data.player_prefs.next_video_countdown_secs =
            secs.min(store::NEXT_VIDEO_COUNTDOWN_MAX);
        self.save();
    }

    pub fn dismiss_next_episode_overlay(&mut self) {
        self.next_episode_dismissed_for = self.playing.as_ref().map(|e| e.video_id.clone());
    }

    pub fn will_autoplay_next(&self) -> bool {
        self.data.autoplay
    }

    pub fn next_episode_countdown<'a>(&self, entry: &'a Entry) -> Option<(&'a addon::Video, u64)> {
        let countdown_secs = self.data.player_prefs.next_video_countdown_secs;
        if !self.data.autoplay
            || self.playback_state.paused
            || countdown_secs == 0
            || self.next_episode_dismissed_for.as_deref() == Some(entry.video_id.as_str())
            || entry.duration <= 60.0
        {
            return None;
        }
        let remaining = entry.duration - entry.position;
        if !(0.0..=f64::from(countdown_secs)).contains(&remaining) {
            return None;
        }
        let next = entry
            .meta
            .videos
            .windows(2)
            .find(|w| w[0].id == entry.video_id)
            .map(|w| &w[1])?;
        Some((next, remaining.ceil().max(1.0) as u64))
    }

    pub fn check_server(&mut self) {
        self.start_engine();
    }

    pub fn save_async(&mut self) {
        if self.read_only {
            self.status = "Could not load your profile. Changes are temporary.".into();
        } else {
            self.profile_saver.enqueue(self.data.clone());
        }
    }

    pub fn save(&mut self) {
        self.save_async();
    }

    pub fn set_player_stats_open(&mut self, open: bool) {
        if self.player_stats_open != open {
            self.player_stats_open = open;
            if self.playing.is_some() {
                self.send_control(player::Control::SetStatsTelemetry(open));
            }
        }
    }

    pub fn request_skip_segments_for_entry(&self, entry: &Entry, playback_gen: u64) {
        if !self.data.skip_segments_enabled {
            return;
        }
        let episode_meta = entry.meta.videos.iter().find(|v| v.id == entry.video_id);
        let query = skip_segments::SkipLookupQuery::parse(
            &entry.meta.id,
            &entry.meta.kind,
            Some(entry.video_id.as_str()),
            episode_meta.map(|v| v.season),
            episode_meta.map(|v| v.episode),
        );
        if !query.has_remote_lookup_key() {
            return;
        }
        self.task(move || {
            let segments = skip_segments::fetch_segments(&query, 0.0);
            Message::SkipSegments(playback_gen, segments)
        });
    }

    pub fn set_skip_segments_enabled(&mut self, enabled: bool) {
        if self.data.skip_segments_enabled == enabled {
            return;
        }
        self.data.skip_segments_enabled = enabled;
        if !enabled {
            self.skip_segments.reset();
        } else if let Some(entry) = self.playing.as_ref() {
            self.request_skip_segments_for_entry(entry, self.playback_generation);
        }
        self.save();
    }

    pub fn effective_skip_segments(&self, entry: &Entry) -> Vec<skip_segments::SkipSegment> {
        self.skip_segments.effective_segments(
            self.data.skip_segments_enabled,
            &self.playback_state.chapters,
            entry.duration,
        )
    }

    pub fn active_skip_segment(&self, entry: &Entry) -> Option<skip_segments::SkipSegment> {
        if !self.data.skip_segments_enabled
            || self.player_menu != PlayerMenu::None
            || self.next_episode_countdown(entry).is_some()
        {
            return None;
        }
        self.skip_segments.active_segment(
            self.data.skip_segments_enabled,
            &self.playback_state.chapters,
            entry.duration,
            entry.position,
            Instant::now(),
        )
    }

    pub fn active_skip_segment_id(&self) -> Option<String> {
        self.playing
            .as_ref()
            .and_then(|entry| self.active_skip_segment(entry))
            .map(|segment| segment.id())
    }

    pub fn skip_active_segment(&mut self) -> bool {
        let Some((segment, duration)) = self.playing.as_ref().and_then(|entry| {
            self.active_skip_segment(entry)
                .map(|segment| (segment, entry.duration))
        }) else {
            return false;
        };
        let target = if duration.is_finite() && duration > 1.0 {
            segment.end_time.min((duration - 0.5).max(0.0))
        } else {
            segment.end_time
        };
        self.skip_segments
            .mark_skipped(segment.id(), Instant::now());
        self.frame_metrics.clear_gap();
        self.send_control(player::Control::SeekAbsolute(target));
        true
    }

    fn has_visible_next_episode_card(&self) -> bool {
        self.player_menu == PlayerMenu::None
            && self
                .playing
                .as_ref()
                .and_then(|entry| self.next_episode_countdown(entry))
                .is_some()
    }

    fn should_notify_after_receive(
        &self,
        kind: PlaybackMsgNotifyKind,
        toast_seq_before: u64,
        playing_before: bool,
        native_ready_before: bool,
        active_skip_before: Option<&str>,
    ) -> bool {
        let active_skip_after = self.active_skip_segment_id();
        should_notify_for_receive(ReceiveNotifyCheck {
            kind,
            toast_changed: toast_seq_before != self.toast_seq,
            playing_changed: playing_before != self.playing.is_some(),
            native_ready_changed: native_ready_before != self.native_video_ready,
            active_skip_changed: active_skip_before != active_skip_after.as_deref(),
            playing: self.playing.is_some(),
            external_player: self.data.external_player,
            paused: self.playback_state.paused,
            native_video_ready: self.native_video_ready,
            has_frame: self.frame.is_some(),
            hud_needs_telemetry: !self.player_overlay.is_hidden()
                || self.player_menu != PlayerMenu::None
                || self.player_stats_open
                || self.has_visible_next_episode_card(),
        })
    }

    pub fn task(&self, f: impl FnOnce() -> Message + Send + 'static) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send_blocking(f());
        });
    }

    pub fn list_addons(&mut self, community: bool) {
        self.screen.listings.clear();
        self.screen.pending = 1;
        self.generation += 1;
        let g = self.generation;
        self.task(move || Message::Directory(g, addon::directory(community)))
    }

    pub fn open_files(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add local media files".into()),
        });
        cx.spawn(async move |this, cx| {
            let paths = match paths.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Ok(None)) => return,
                Ok(Err(_)) | Err(_) => {
                    let _ = this.update(cx, |s, cx| {
                        s.show_toast("Could not open the file picker.");
                        cx.notify();
                    });
                    return;
                }
            };
            let _ = this.update(cx, |s, cx| {
                let mut added = 0usize;
                let mut skipped = 0usize;
                for path in paths {
                    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                        skipped += 1;
                        continue;
                    };
                    if ![
                        "mkv", "mp4", "webm", "avi", "m4v", "mov", "ts", "mpg", "mpeg", "wmv",
                        "flv", "ogv", "m2ts",
                    ]
                    .contains(&ext.to_lowercase().as_str())
                    {
                        skipped += 1;
                        continue;
                    }
                    let Ok(url) = url::Url::from_file_path(&path) else {
                        skipped += 1;
                        continue;
                    };
                    let Some(name) = path.file_name() else {
                        skipped += 1;
                        continue;
                    };
                    let meta = Meta {
                        id: url.to_string(),
                        kind: "local".into(),
                        name: name.to_string_lossy().into_owned(),
                        local: Some(path),
                        ..Default::default()
                    };
                    s.data.add_local_file(meta);
                    added += 1;
                }
                if added > 0 {
                    s.save();
                }
                match (added, skipped) {
                    (a, 0) if a > 0 => s.show_toast(format!(
                        "Added {a} local file{} to Local Files.",
                        if a == 1 { "" } else { "s" }
                    )),
                    (a, sk) if a > 0 => s.show_toast(format!(
                        "Added {a} local file{} to Local Files ({sk} skipped).",
                        if a == 1 { "" } else { "s" }
                    )),
                    (0, sk) if sk > 0 => s.show_toast(format!(
                        "Skipped {sk} unsupported file{}.",
                        if sk == 1 { "" } else { "s" }
                    )),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach()
    }

    pub fn install(&mut self, url: String, initial: bool) {
        if self.installing {
            return;
        }
        self.installing = true;
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = None;
        self.toast_timer = None;
        self.status = "Checking the add-on manifest…".into();
        self.task(move || Message::Installed(Addon::install(url.trim()), initial));
    }

    pub fn uninstall_addon(&mut self, url: &str) {
        if url == CINEMA {
            self.show_toast("Cinemeta is a core add-on and cannot be removed.");
            return;
        }
        let before = self.data.addons.len();
        self.data.addons.retain(|a| a.url.as_str() != url);
        if self.data.addons.len() == before {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.streams_generation = self.streams_generation.wrapping_add(1);
        self.calendar_fetched = false;
        self.nav_history.clear();
        self.save();
        self.show_toast("Add-on uninstalled.");
    }

    pub fn fetch_calendar(&mut self, force: bool) {
        if self.calendar_loading {
            return;
        }
        let calendar_series = self.data.calendar_series();
        let mut series_ids: Vec<(String, String)> = calendar_series
            .iter()
            .map(|m| (m.kind.clone(), m.id.clone()))
            .collect();
        series_ids.sort();
        series_ids.dedup();
        if series_ids.is_empty() {
            if force {
                self.show_toast("Follow a series or start watching one first.");
            }
            return;
        }
        if !force && self.calendar_fetched && self.calendar_fetched_series == series_ids {
            return;
        }
        self.calendar_generation = self.calendar_generation.wrapping_add(1);
        let g = self.calendar_generation;
        self.calendar_loading = true;
        self.calendar_fetched_series = series_ids;
        let addons = self.data.addons.clone();
        self.task(move || {
            Message::CalendarLoaded(
                g,
                calendar::fetch_library_series_metas_report(&calendar_series, &addons),
            )
        });
    }

    pub fn refresh_calendar(&mut self) {
        if self.calendar_loading {
            return;
        }
        self.calendar_fetched = false;
        self.fetch_calendar(true);
        if !self.data.release_notifications.is_empty() {
            self.check_release_notifications(None);
        }
    }

    pub fn open_calendar_episode(
        &mut self,
        meta: Meta,
        video_id: String,
        season: u32,
        cx: &mut Context<Self>,
    ) {
        self.open_details(meta, Some(video_id));
        self.screen.season = season;
        cx.notify();
    }

    pub fn play_direct_url(&mut self, raw: &str) {
        if self.playing.is_some() {
            self.show_toast("Close the current player first.");
            return;
        }
        let trimmed = raw.trim();
        let (url, canonical_id, label) = if trimmed.to_ascii_lowercase().starts_with("magnet:") {
            let Some(eng) = &self.engine else {
                self.show_toast(
                    "Built-in streaming engine is still starting. Try again in a moment.",
                );
                return;
            };
            match eng.resolve_magnet(trimmed) {
                Ok(stream_url) => {
                    let hash = stream_url
                        .path_segments()
                        .and_then(|mut s| {
                            let _ = s.next();
                            s.next()
                        })
                        .filter(|h| h.len() == 40)
                        .map(str::to_ascii_lowercase);
                    let canonical = hash
                        .map(|h| format!("magnet:btih:{h}"))
                        .unwrap_or_else(|| stream_url.to_string());
                    let display_name = url::Url::parse(trimmed)
                        .ok()
                        .and_then(|u| {
                            u.query_pairs()
                                .find(|(k, _)| k == "dn")
                                .map(|(_, v)| v.trim().to_owned())
                        })
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| "Magnet Torrent".to_owned());
                    (stream_url, canonical, display_name)
                }
                Err(e) => {
                    self.show_toast(e);
                    return;
                }
            }
        } else {
            let Ok(url) = url::Url::parse(trimmed) else {
                self.show_toast("Clipboard does not contain a valid HTTP(S) or magnet stream URL.");
                return;
            };
            if !matches!(url.scheme(), "http" | "https") {
                self.show_toast("Only HTTP(S) stream URLs and magnet links are supported.");
                return;
            }
            let title = url
                .path_segments()
                .and_then(|mut s| s.next_back())
                .filter(|s| !s.is_empty())
                .unwrap_or("Direct Stream")
                .to_owned();
            let canonical = url.to_string();
            (url, canonical, title)
        };
        let meta = Arc::new(Meta {
            id: canonical_id.clone(),
            kind: "other".into(),
            name: label,
            ..Default::default()
        });
        self.screen.subtitles.clear();
        self.start_playback(
            meta,
            canonical_id,
            Stream {
                binge_group: None,
                name: "Direct URL".into(),
                description: url.to_string(),
                label: url.to_string(),
                url,
                external: false,
                informational: false,
                headers: Default::default(),
                subtitles: vec![],
            },
            None,
        );
    }

    fn receive(&mut self, msg: Message) {
        match msg {
            Message::EngineReady(result) => {
                self.engine_starting = false;
                match result {
                    Ok(eng) => {
                        self.engine_stats = eng.stats();
                        if let Some(old) = self.engine.replace(eng) {
                            thread::spawn(move || old.shutdown());
                        }
                        self.server_online = Some(true);
                    }
                    Err(err) => {
                        self.server_online = Some(false);
                        self.engine_stats = engine::EngineStats {
                            online: false,
                            error: Some(err),
                            ..Default::default()
                        };
                    }
                }
            }
            Message::EngineStats(stats) => {
                self.server_online = Some(stats.online);
                self.engine_stats = stats;
            }
            Message::CacheCleared(result) => match result {
                Ok(()) => {
                    if let Some(eng) = self.engine.clone() {
                        self.task(move || Message::EngineStats(eng.stats()));
                    }
                    self.show_toast("Torrent cache cleared.");
                }
                Err(e) => self.show_toast(e),
            },
            Message::DownloadEvent(event) => match event {
                downloads::DownloadEvent::Progress {
                    id,
                    bytes_downloaded,
                    total_bytes,
                } => {
                    if let Some(item) = self.data.downloads.iter_mut().find(|d| d.id == id) {
                        item.bytes_downloaded = bytes_downloaded;
                        if total_bytes.is_some() {
                            item.total_bytes = total_bytes;
                        }
                    }
                }
                downloads::DownloadEvent::Completed {
                    id,
                    bytes_downloaded,
                    file_path,
                } => {
                    self.download_cancels.remove(&id);
                    let mut toast_title = None;
                    if let Some(item) = self.data.downloads.iter_mut().find(|d| d.id == id) {
                        item.status = downloads::DownloadStatus::Completed;
                        item.bytes_downloaded = bytes_downloaded;
                        item.total_bytes = item.total_bytes.or(Some(bytes_downloaded));
                        item.file_path = file_path;
                        toast_title = Some(item.title.clone());
                    }
                    self.save();
                    if let Some(title) = toast_title {
                        self.show_toast(format!("Downloaded \"{title}\"."));
                    }
                }
                downloads::DownloadEvent::Failed { id, error } => {
                    self.download_cancels.remove(&id);
                    if let Some(item) = self.data.downloads.iter_mut().find(|d| d.id == id) {
                        item.status = downloads::DownloadStatus::Failed(error.clone());
                    }
                    self.save();
                    self.show_toast(format!("Download failed: {error}"));
                }
                downloads::DownloadEvent::Cancelled { id } => {
                    self.download_cancels.remove(&id);
                    if let Some(item) = self.data.downloads.iter_mut().find(|d| d.id == id) {
                        item.status = downloads::DownloadStatus::Cancelled;
                    }
                    self.save();
                    self.show_toast("Download cancelled.");
                }
            },
            Message::SubtitleDownloadFetched(title, meta_id, meta_kind, poster, subs) => {
                if let Some(sub) = self.pick_preferred_subtitle(&subs) {
                    self.enqueue_subtitle_download(title, meta_id, meta_kind, poster, sub);
                } else {
                    self.show_toast("No downloadable external subtitles found for this video.");
                }
            }
            Message::ReleaseAvailabilityLoaded(g, report)
                if g == self.release_check_generation =>
            {
                self.release_check_in_flight = false;
                let newly_available: Vec<_> = report
                    .available
                    .into_iter()
                    .filter(|item| {
                        self.data.release_notifications.contains(&item.key)
                            && !self.data.notified_releases.contains(&item.key)
                    })
                    .collect();
                if !newly_available.is_empty() {
                    for item in &newly_available {
                        self.data.notified_releases.insert(item.key.clone());
                    }
                    self.save();
                    if let Some((summary, body)) =
                        release_notifications::notification_text(&newly_available)
                    {
                        self.show_toast(format!("{summary} — {body}"));
                        calendar::send_desktop_notification(&summary, &body);
                    }
                }
            }
            Message::CalendarLoaded(g, report) if g == self.calendar_generation => {
                self.calendar_loading = false;
                self.calendar_fetched = report.attempted == 0 || report.failed < report.attempted;
                let mut count = 0usize;
                for (kind, id, videos) in report.updated {
                    if videos.is_empty() {
                        continue;
                    }
                    let mut updated_any = false;
                    if let Some(old) = self.data.saved_meta_mut(&kind, &id) {
                        old.videos = videos.clone();
                        updated_any = true;
                    }
                    for entry in &mut self.data.history {
                        if entry.meta.kind == kind && entry.meta.id == id {
                            entry.meta.videos = videos.clone();
                            updated_any = true;
                        }
                    }
                    if updated_any {
                        count += 1;
                    }
                }
                if count > 0 {
                    self.save();
                    self.show_toast(format!(
                        "Updated calendar for {count} show{}.",
                        if count == 1 { "" } else { "s" }
                    ));
                    self.check_episode_notifications();
                } else if report.attempted > 0 && report.failed == report.attempted {
                    self.show_toast("Could not update series schedules.");
                } else {
                    self.show_toast("No series schedule updates found.");
                    self.check_episode_notifications();
                }
            }
            Message::SyncAuth(g, result) if g == self.sync_generation => {
                self.sync_busy = false;
                match result {
                    Ok(account) => {
                        let email = account.email.clone();
                        self.sync_server_input = account.server_url.clone();
                        self.sync_password_input.clear();
                        self.sync_confirm_password_input.clear();
                        self.account_security_form = AccountSecurityFormState::default();
                        self.active_input = ActiveInput::None;
                        self.data.sync_account = Some(account);
                        self.sync_status_text = Some("Signed in — syncing…".into());
                        self.save();
                        self.show_toast(format!("Signed in as {email}."));
                        self.sync_now(true);
                    }
                    Err(err) => {
                        self.sync_status_text = Some(err.clone());
                        self.show_toast(err);
                    }
                }
            }
            Message::SyncFull(g, silent, result) if g == self.sync_generation => {
                self.sync_busy = false;
                let mut followup_needed = false;
                match result {
                    Ok((pulled, pushed_progress, pushed_lists, needs_followup_push)) => {
                        let summary = apply_sync_pull(&mut self.data, pulled);
                        let lists_changed = summary.lists_updated > 0
                            || summary.list_items_added > 0
                            || summary.list_items_removed > 0
                            || summary.library_added > 0
                            || summary.library_removed > 0;
                        let list_items_pulled =
                            summary.list_items_added + summary.lists_updated + summary.library_added;
                        if lists_changed {
                            self.calendar_fetched = false;
                        }
                        if summary.progress_updated > 0 || list_items_pulled > 0 {
                            self.hydrated_cw_meta.clear();
                            self.hydrated_watched_meta.clear();
                        }
                        self.save();
                        if summary.progress_updated > 0 || list_items_pulled > 0 {
                            self.hydrate_continue_watching_meta_if_needed();
                        }
                        if summary.release_notifications_added > 0
                            || summary.release_notifications_rearmed > 0
                        {
                            self.check_release_notifications(None);
                        }
                        let updated = summary.progress_updated
                            + list_items_pulled
                            + summary.release_notifications_added;
                        self.sync_status_text = Some(format!(
                            "Synced ({} pulled, {} pushed)",
                            updated,
                            pushed_progress + pushed_lists
                        ));
                        if !silent {
                            self.show_toast(format!(
                                "Sync complete: {} progress, {} list items updated.",
                                summary.progress_updated, list_items_pulled
                            ));
                        }
                        followup_needed = needs_followup_push;
                    }
                    Err(err) => {
                        self.sync_status_text = Some(err.clone());
                        if !silent {
                            self.show_toast(err);
                        }
                    }
                }
                if self.sync_pending || followup_needed {
                    let next_silent = if self.sync_pending {
                        self.sync_pending_silent
                    } else {
                        true
                    };
                    self.sync_pending = false;
                    self.sync_pending_silent = true;
                    self.sync_now(next_silent);
                }
            }
            Message::SyncPull(g, result) if g == self.sync_generation => {
                self.sync_busy = false;
                if let Ok(pulled) = result {
                    let changed = !pulled.progress.is_empty()
                        || !pulled.library.is_empty()
                        || !pulled.lists.is_empty()
                        || !pulled.list_items.is_empty()
                        || !pulled.release_notifications.is_empty();
                    let summary = apply_sync_pull(&mut self.data, pulled);
                    if changed {
                        if summary.lists_updated > 0
                            || summary.list_items_added > 0
                            || summary.list_items_removed > 0
                            || summary.library_added > 0
                            || summary.library_removed > 0
                        {
                            self.calendar_fetched = false;
                        }
                        self.hydrated_cw_meta.clear();
                        self.hydrated_watched_meta.clear();
                        self.save();
                        self.hydrate_continue_watching_meta_if_needed();
                        if summary.release_notifications_added > 0
                            || summary.release_notifications_rearmed > 0
                        {
                            self.check_release_notifications(None);
                        }
                        self.sync_status_text = Some("Synced".into());
                    }
                }
                if self.sync_pending {
                    let next_silent = self.sync_pending_silent;
                    self.sync_pending = false;
                    self.sync_pending_silent = true;
                    self.sync_now(next_silent);
                }
            }
            Message::SyncProgressPushed(g, result) if g == self.sync_generation => {
                self.sync_status_text = Some(handle_progress_push(&mut self.data, result));
            }
            Message::SyncListsPushed(g, result) if g == self.sync_generation => {
                match result {
                    Ok(_) => {
                        if let Some(acc) = self.data.sync_account.as_mut() {
                            acc.last_synced_at_ms = chrono::Utc::now().timestamp_millis();
                        }
                        self.sync_status_text = Some("Synced".into());
                    }
                    Err(err) => {
                        self.sync_status_text = Some(err);
                    }
                }
            }
            Message::SyncLoggedOut(_) => {}
            Message::SyncPasswordChanged(g, result) if g == self.sync_generation => {
                self.account_security_form.busy = false;
                match result {
                    Ok(resp) => {
                        self.close_modal();
                        if resp.revoked_sessions > 0 {
                            self.account_security_form.sessions_loaded = false;
                            self.show_toast(format!(
                                "Password updated. Signed out {} other session{}.",
                                resp.revoked_sessions,
                                if resp.revoked_sessions == 1 { "" } else { "s" }
                            ));
                        } else {
                            self.show_toast("Password updated.");
                        }
                    }
                    Err(err) => {
                        self.account_security_form.error = Some(err.clone());
                        self.show_toast(err);
                    }
                }
            }
            Message::SyncSessionsLoaded(g, result) if g == self.sync_generation => {
                self.account_security_form.sessions_loading = false;
                match result {
                    Ok(sessions) => {
                        self.account_security_form.sessions = sessions;
                        self.account_security_form.sessions_loaded = true;
                        self.account_security_form.error = None;
                    }
                    Err(err) => {
                        self.account_security_form.error = Some(err.clone());
                        self.show_toast(err);
                    }
                }
            }
            Message::SyncOtherSessionsRevoked(g, result) if g == self.sync_generation => {
                self.account_security_form.busy = false;
                match result {
                    Ok(resp) => {
                        let n = resp.revoked_sessions;
                        self.show_toast(if n == 0 {
                            "No other active sessions found.".to_owned()
                        } else {
                            format!(
                                "Signed out {n} other session{}.",
                                if n == 1 { "" } else { "s" }
                            )
                        });
                        self.refresh_active_sessions();
                    }
                    Err(err) => {
                        self.account_security_form.error = Some(err.clone());
                        self.show_toast(err);
                    }
                }
            }
            Message::SyncSessionRevoked(g, session_id, result) if g == self.sync_generation => {
                self.account_security_form.busy = false;
                match result {
                    Ok(resp) => {
                        if resp.revoked_current {
                            self.close_modal();
                            self.sign_out_sync();
                        } else {
                            self.account_security_form
                                .sessions
                                .retain(|s| s.id != session_id);
                            self.show_toast("Session revoked.");
                        }
                    }
                    Err(err) => {
                        self.account_security_form.error = Some(err.clone());
                        self.show_toast(err);
                    }
                }
            }
            Message::SyncHistoryCleared(g, result) if g == self.sync_generation => {
                self.sync_busy = false;
                self.account_security_form.busy = false;
                match result {
                    Ok(resp) => {
                        self.data.history.clear();
                        if let Some(acc) = &mut self.data.sync_account {
                            acc.last_synced_at_ms = chrono::Utc::now().timestamp_millis();
                        }
                        self.save();
                        self.close_modal();
                        self.show_toast(if resp.cleared == 0 {
                            "Watch history cleared.".to_owned()
                        } else {
                            format!(
                                "Cleared {} synced watch history {}.",
                                resp.cleared,
                                if resp.cleared == 1 {
                                    "entry"
                                } else {
                                    "entries"
                                }
                            )
                        });
                    }
                    Err(err) => {
                        self.account_security_form.error = Some(err.clone());
                        self.show_toast(err);
                    }
                }
            }
            Message::SyncAccountExported(g, result) if g == self.sync_generation => match result {
                Ok((path, included_cloud)) => {
                    let scope = if included_cloud {
                        "local + cloud"
                    } else {
                        "local"
                    };
                    self.show_toast(format!(
                        "Exported {scope} account data to {}",
                        path.display()
                    ));
                }
                Err(err) => self.show_toast(err),
            },
            Message::SyncAccountDeleted(g, result) if g == self.sync_generation => {
                self.account_security_form.busy = false;
                match result {
                    Ok(()) => {
                        self.sync_generation = self.sync_generation.wrapping_add(1);
                        self.data.sync_account = None;
                        self.sync_busy = false;
                        self.sync_status_text = None;
                        self.sync_email_input.clear();
                        self.sync_password_input.clear();
                        self.sync_confirm_password_input.clear();
                        self.account_security_form = AccountSecurityFormState::default();
                        self.save();
                        self.close_modal();
                        self.show_toast("Lumenfin account deleted.");
                    }
                    Err(err) => {
                        self.account_security_form.error = Some(err.clone());
                        self.show_toast(err);
                    }
                }
            }
            Message::Devices(g, result) if g == self.devices_generation => match result {
                Ok(devices) => {
                    let msg = if devices.is_empty() {
                        "No cast devices found."
                    } else {
                        "Select a device to cast."
                    };
                    self.show_toast(msg);
                    self.screen.devices = devices
                }
                Err(e) => self.show_toast(e),
            },
            Message::Cast(g, result) if g == self.cast_generation => {
                let msg = result
                    .map(|_| "Sent to the selected device.".to_owned())
                    .unwrap_or_else(|e| e);
                self.show_toast(msg);
            }
            Message::Directory(g, res) if self.generation == g => {
                self.screen.pending = 0;
                match res {
                    Ok(list) => self.screen.listings = list,
                    Err(err) => self.show_toast(err),
                }
            }
            Message::Installed(result, initial) => {
                self.installing = false;
                self.status.clear();
                match result {
                    Ok(addon) => {
                        let was_installed = self.data.addons.iter().any(|a| a.url == addon.url);
                        let name = addon.name.clone();
                        self.data.install(addon);
                        self.calendar_fetched = false;
                        self.hydrated_cw_meta.clear();
                        self.hydrated_watched_meta.clear();
                        self.nav_history.clear();
                        if initial && self.screen.page == Page::Board {
                            self.navigate_root(Page::Board)
                        }
                        if !initial {
                            self.show_toast(if was_installed {
                                format!("Refreshed {name}")
                            } else {
                                format!("Installed {name}")
                            });
                        }
                        self.save();
                    }
                    Err(e) => self.show_toast(e),
                }
            }
            Message::Art(url, result) => {
                let entry = match result {
                    ArtFetchResult::Loaded(img) => ArtEntry::Loaded(img),
                    ArtFetchResult::NotFound => ArtEntry::Failed {
                        at: Instant::now(),
                        retry_after: ART_NOT_FOUND_RETRY_COOLDOWN,
                    },
                    ArtFetchResult::Failed => ArtEntry::Failed {
                        at: Instant::now(),
                        retry_after: ART_RETRY_COOLDOWN,
                    },
                };
                if !self.art.contains_key(&url) {
                    self.evict_art_if_needed();
                    self.art_order.push_back(url.clone());
                }
                if let Some(ArtEntry::Loaded(old)) = self.art.insert(url, entry) {
                    self.stale_frames.push(old);
                }
            }
            Message::SpotlightBackdrop(url, aspect_bucket, backdrop) => {
                self.receive_spotlight_backdrop(url, aspect_bucket, backdrop);
            }
            Message::Suggestions(revision, items) => self.receive_suggestions(revision, items),
            Message::Shelf(g, i, res) if g == self.generation => {
                if let Some(row) = self.screen.shelves.get_mut(i) {
                    row.loading = false;
                    match res {
                        Ok(items) => {
                            let before = row.items.len();
                            for item in items {
                                if !row.items.iter().any(|m| m.id == item.id) {
                                    row.items.push(item)
                                }
                            }
                            row.more = row.catalog.paginate && row.items.len() > before;
                        }
                        Err(e) => row.error = Some(e),
                    }
                }
            }
            Message::Details(g, result) if g == self.generation => {
                self.screen.pending = 0;
                match result {
                    Ok(m) => {
                        let m = *m;
                        let last = self
                            .data
                            .history
                            .iter()
                            .find(|e| e.meta.kind == m.kind && e.meta.id == m.id);
                        let target_video =
                            (!self.screen.video.is_empty()).then_some(self.screen.video.as_str());
                        let prev_season = self.screen.season;
                        self.screen.season = target_video
                            .and_then(|vid| m.videos.iter().find(|v| v.id == vid))
                            .or_else(|| {
                                m.videos
                                    .iter()
                                    .find(|v| last.is_some_and(|e| e.video_id == v.id))
                            })
                            .or_else(|| m.videos.iter().find(|v| v.season > 0))
                            .or(m.videos.first())
                            .map_or(self.screen.season, |v| v.season);
                        if self.screen.season != prev_season {
                            self.screen.details_seasons_auto_scrolled = false;
                            self.screen.details_episodes_auto_scrolled_season = None;
                        }
                        let stored_changed = enrich_stored_meta(&mut self.data, &m);
                        let arc = Arc::new(m);
                        let is_movie = arc.videos.is_empty();
                        let default_vid = arc.video_id().to_owned();
                        self.screen.title = Some(arc.clone());
                        self.maybe_fetch_details_enrichment(&arc);
                        self.maybe_fetch_certification(&arc);
                        if stored_changed {
                            self.save();
                        }
                        if is_movie
                            && !self.screen.video.is_empty()
                            && default_vid != self.screen.video
                        {
                            self.fetch_streams(arc, default_vid);
                        }
                    }
                    Err(e) => {
                        self.screen.errors.push(e);
                        if let Some(title) = self.screen.title.clone() {
                            self.maybe_fetch_certification(&title);
                        }
                    }
                }
            }
            Message::DetailsEnriched(g, meta_id, enrichment) if g == self.generation => {
                if let Some(current_meta) = self
                    .screen
                    .title
                    .as_ref()
                    .filter(|m| m.id == meta_id)
                    .cloned()
                {
                    self.screen.details_enrichment_in_flight = false;
                    if let Some(incoming) = enrichment {
                        self.screen
                            .details_enrichment
                            .get_or_insert_default()
                            .merge(incoming);
                    }
                    self.maybe_fetch_cast_photos(&current_meta);
                }
            }
            Message::CastPhotosEnriched(g, meta_id, members) if g == self.generation => {
                if self.screen.title.as_ref().is_some_and(|m| m.id == meta_id)
                    && !members.is_empty()
                {
                    self.screen
                        .details_enrichment
                        .get_or_insert_default()
                        .merge(details_enrichment::DetailsEnrichment {
                            cast: members,
                            ..Default::default()
                        });
                }
            }
            Message::CertificationEnriched(g, meta_id, certification) if g == self.generation => {
                if self.screen.title.as_ref().is_some_and(|m| m.id == meta_id)
                    && let Some(cert) = certification
                {
                    self.screen
                        .details_enrichment
                        .get_or_insert_default()
                        .merge(details_enrichment::DetailsEnrichment {
                            certification: Some(cert),
                            ..Default::default()
                        });
                }
            }
            Message::PlayingMeta(g, result) if g == self.playback_generation => {
                if let Ok(loaded) = result
                    && !loaded.videos.is_empty()
                {
                    let loaded = *loaded;
                    if let Some(playing) = self.playing.as_mut()
                        && playing.meta.kind == loaded.kind
                        && playing.meta.id == loaded.id
                    {
                        if self.player_menu != PlayerMenu::SideDrawer
                            && let Some(ep_season) = loaded
                                .videos
                                .iter()
                                .find(|v| v.id == playing.video_id)
                                .map(|v| v.season)
                        {
                            self.screen.season = ep_season;
                        }
                        playing.meta = loaded.clone();
                        self.sync_mpris();
                    }
                    if enrich_stored_meta(&mut self.data, &loaded) {
                        self.save();
                    }
                }
            }
            Message::HistoryMeta(meta) => {
                if enrich_stored_meta(&mut self.data, &meta) {
                    self.save();
                }
            }
            Message::Sources(g, provider, res) if g == self.streams_generation => {
                self.screen.streams_pending = self.screen.streams_pending.saturating_sub(1);
                match res {
                    Ok(streams) => {
                        if let Some((target, group)) = &self.screen.autoplay_group
                            && provider == *target
                            && let Some(stream) = streams.iter().find(|s| s.can_continue(group))
                        {
                            self.screen.selected = Some((provider, stream.clone()));
                        }
                        let insert_at = self
                            .screen
                            .sources
                            .iter()
                            .position(|(p, _)| *p > provider)
                            .unwrap_or(self.screen.sources.len());
                        self.screen.sources.splice(
                            insert_at..insert_at,
                            streams.into_iter().map(|s| (provider, s)),
                        );
                    }
                    Err(e) => {
                        let name = self
                            .data
                            .addons
                            .get(provider)
                            .map_or("Add-on", |a| a.name.as_str());
                        self.screen.errors.push(format!("{name} · {e}"));
                    }
                }
                self.maybe_finish_pending_episode();
                self.start_selected();
            }
            Message::Subs(g, res) if g == self.streams_generation => {
                self.screen.waiting_subs = self.screen.waiting_subs.saturating_sub(1);
                match res {
                    Ok(v) => {
                        for sub in v {
                            if !self.screen.subtitles.iter().any(|s| s.url == sub.url) {
                                self.screen.subtitles.push(sub);
                            }
                        }
                    }
                    Err(e) => self.screen.errors.push(e),
                }
                self.start_selected();
            }
            Message::Playback(g, event) if g == self.playback_generation => self.playback(event),
            Message::SkipSegments(g, segments) if g == self.playback_generation => {
                self.skip_segments.set_remote_segments(segments);
            }
            Message::DiscordStatus(status) => self.discord_status = status,
            Message::Mpris(cmd) => self.handle_mpris_command(cmd),
            Message::SaveError(err) => self.status = err,
            _ => {}
        }
    }

    pub fn reset(&mut self, page: Page) {
        self.generation = self.generation.wrapping_add(1);
        self.streams_generation = self.streams_generation.wrapping_add(1);
        self.screen = Screen::new(page);
        let cleared_pending = self.pending_episode.take().is_some();
        if cleared_pending {
            self.sync_mpris();
        }
        self.status.clear();
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = None;
        self.toast_timer = None;
        self.input.clear();
        self.search_state.reset(0);
        self.dropdown = Dropdown::None;
        self.cw_context_menu = None;
        self.close_modal();
        self.active_input = ActiveInput::None;
    }

    pub fn push(&mut self, page: Page) {
        self.nav_history.record(self.screen.clone());
        self.reset(page);
    }

    fn restore_screen(&mut self, screen: Screen) {
        let needs_details_meta = screen.page == Page::Details
            && (screen.pending > 0
                || screen.title.as_ref().is_some_and(|meta| {
                    meta.local.is_none() && meta.videos.is_empty() && meta.kind == "series"
                }));
        let needs_streams =
            screen.page == Page::Details && screen.streams_pending > 0 && !screen.video.is_empty();
        self.reset(screen.page);
        self.screen = screen;
        self.screen.pending = 0;
        self.screen.streams_pending = 0;
        self.screen.waiting_subs = 0;
        self.screen.selected = None;
        self.input = self.screen.query.clone();
        self.search_state.reset(self.input.len());
        for i in 0..self.screen.shelves.len() {
            if self.screen.shelves[i].loading {
                self.load(i)
            }
        }
        if needs_details_meta
            && let Some(meta) = self.screen.title.clone()
            && meta.local.is_none()
        {
            self.fetch_details_meta((*meta).clone());
        }
        if needs_streams && let Some(meta) = self.screen.title.clone() {
            let video_id = self.screen.video.clone();
            self.fetch_streams(meta, video_id);
        }
        if self.screen.page == Page::Calendar && !self.calendar_fetched {
            self.fetch_calendar(false);
        }
    }

    pub fn previous(&mut self) -> bool {
        if let Some(screen) = self.nav_history.go_back(self.screen.clone()) {
            self.restore_screen(screen);
            true
        } else if self.screen.page != Page::Board {
            self.navigate_root(Page::Board);
            true
        } else {
            false
        }
    }

    pub fn forward(&mut self) -> bool {
        if let Some(screen) = self.nav_history.go_forward(self.screen.clone()) {
            self.restore_screen(screen);
            true
        } else {
            false
        }
    }

    pub fn handle_nav_direction(&mut self, direction: NavigationDirection) -> bool {
        let action = resolve_nav_button_action(
            direction,
            self.profile_lock.is_locked(),
            self.data.external_player,
            self.pending_episode.is_some(),
            self.playing.is_some(),
            self.modal != Modal::None,
        );
        if action == NavButtonAction::Ignore {
            return false;
        }
        self.record_profile_activity();
        match action {
            NavButtonAction::Ignore => false,
            NavButtonAction::CancelPendingEpisode => {
                self.cancel_pending_episode();
                true
            }
            NavButtonAction::StopPlayback => {
                self.stop_playback();
                true
            }
            NavButtonAction::CloseModal => {
                self.close_modal();
                true
            }
            NavButtonAction::GoBack => self.previous(),
            NavButtonAction::GoForward => self.forward(),
        }
    }

    pub fn catalogs(&self) -> impl Iterator<Item = (usize, &Catalog)> {
        self.data
            .addons
            .iter()
            .enumerate()
            .flat_map(|(i, a)| a.catalogs.iter().map(move |c| (i, c)))
    }

    pub fn open_search(&mut self) {
        if self.screen.page != Page::Search {
            self.push(Page::Search);
        }
        self.active_input = ActiveInput::Search;
        self.show_search_history();
    }

    pub fn submit_search(&mut self) {
        self.dropdown = Dropdown::None;
        match classify_search_input(&self.input) {
            SearchAction::Empty => {}
            SearchAction::InstallAddon(url) => self.install(url, false),
            SearchAction::PlayDirectUrl(url) => self.play_direct_url(&url),
            SearchAction::SearchQuery => self.search(),
        }
    }

    fn load_page(&mut self, page: Page) {
        self.reset(page);
        match page {
            Page::Board => {
                self.spotlight.reset_board(self.data.spotlight_autoplay);
                let choices: Vec<_> = self
                    .catalogs()
                    .filter(|(_, c)| c.required.is_empty())
                    .take(8)
                    .map(|(i, c)| (i, c.clone()))
                    .collect();
                for (i, c) in choices {
                    self.add_row(i, c)
                }
            }
            Page::Discover => {
                let choice = self
                    .catalogs()
                    .find(|(_, c)| c.required.iter().all(|r| r == "genre"))
                    .map(|(i, c)| (i, c.clone()));
                if let Some((i, c)) = choice {
                    self.screen.discover_type = c.kind.clone();
                    self.discover(i, c, String::new());
                }
            }
            Page::Calendar => {
                self.fetch_calendar(false);
            }
            _ => {}
        }
    }

    pub fn navigate_root(&mut self, page: Page) {
        self.nav_history.clear();
        if page == Page::Search {
            self.open_search();
            return;
        }
        self.load_page(page);
    }

    pub fn navigate(&mut self, page: Page) {
        if page == Page::Search {
            self.open_search();
            return;
        }
        if self.screen.page != page {
            self.nav_history.record(self.screen.clone());
        }
        self.load_page(page);
        if page == Page::Library && self.data.sync_account.is_some() {
            self.sync_pull_background();
        }
    }

    pub fn search(&mut self) {
        let query = self.input.trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.remember_search(&query);

        if self.screen.page == Page::Search
            && (self.screen.query.is_empty() || self.screen.query == query)
        {
            self.reset(Page::Search);
        } else {
            self.push(Page::Search);
        }
        self.active_input = ActiveInput::Search;
        self.input = query.clone();
        self.search_state.reset(query.len());
        self.screen.query = query;
        let choices: Vec<_> = self
            .search_catalogs()
            .map(|(i, c)| (i, c.clone()))
            .collect();
        for (i, c) in choices {
            self.add_row(i, c)
        }
    }

    pub fn discover(&mut self, i: usize, c: Catalog, genre: String) {
        let kind = c.kind.clone();
        self.reset(Page::Discover);
        self.screen.discover_type = kind;
        self.screen.discover_selected = 0;
        self.screen.genre = if genre.is_empty() && c.required.iter().any(|v| v == "genre") {
            c.genres.first().cloned().unwrap_or_default()
        } else {
            genre
        };
        self.add_row(i, c);
    }

    pub fn add_row(&mut self, i: usize, catalog: Catalog) {
        let index = self.screen.shelves.len();
        let more = catalog.paginate;
        self.screen.shelves.push(Shelf {
            addon: i,
            catalog,
            items: vec![],
            error: None,
            loading: true,
            more,
        });
        self.load(index)
    }

    pub fn load(&mut self, index: usize) {
        let Some(row) = self.screen.shelves.get_mut(index) else {
            return;
        };
        let Some(addon) = self.data.addons.get(row.addon).cloned() else {
            row.loading = false;
            row.more = false;
            return;
        };
        row.loading = true;
        row.error = None;
        let catalog = row.catalog.clone();
        let skip = row.items.len();
        let g = self.generation;
        let query = self.screen.query.clone();
        let genre = self.screen.genre.clone();
        self.task(move || Message::Shelf(g, index, addon.catalog(&catalog, &query, &genre, skip)));
    }

    fn has_remote_meta_addon(&self, meta: &Meta) -> bool {
        self.data
            .addons
            .iter()
            .any(|a| a.supports("meta", &meta.kind, &meta.id) && !addon::is_loopback_url(&a.url))
    }

    fn maybe_fetch_cast_photos(&mut self, meta: &Meta) {
        if meta.local.is_some() || !self.has_remote_meta_addon(meta) {
            return;
        }
        let names = details_enrichment::missing_cast_photo_names(
            meta,
            self.screen.details_enrichment.as_ref(),
            &self.screen.details_cast_photos_requested,
        );
        if names.is_empty() {
            return;
        }
        for name in &names {
            self.screen
                .details_cast_photos_requested
                .insert(name.to_ascii_lowercase());
        }
        let g = self.generation;
        let meta_id = meta.id.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let members = details_enrichment::fetch_cast_photos(&names);
            if !members.is_empty() {
                let _ = tx.send_blocking(Message::CastPhotosEnriched(g, meta_id, members));
            }
        });
    }

    fn maybe_fetch_details_enrichment(&mut self, meta: &Meta) {
        if meta.local.is_some() || !self.has_remote_meta_addon(meta) {
            return;
        }
        let is_series = meta.kind == "series" || !meta.videos.is_empty();
        if is_series
            && !self.screen.details_enrichment_requested
            && let Some(imdb_id) = details_enrichment::resolve_imdb_id(meta)
        {
            self.screen.details_enrichment_requested = true;
            self.screen.details_enrichment_in_flight = true;
            let g = self.generation;
            let meta_id = meta.id.clone();
            let tx = self.tx.clone();
            thread::spawn(move || {
                let enrichment = details_enrichment::fetch_tvmaze_enrichment(&imdb_id);
                let _ = tx.send_blocking(Message::DetailsEnriched(g, meta_id, enrichment));
            });
            return;
        }
        if !self.screen.details_enrichment_in_flight {
            self.maybe_fetch_cast_photos(meta);
        }
    }

    fn maybe_fetch_certification(&mut self, meta: &Meta) {
        if meta.local.is_some()
            || !self.has_remote_meta_addon(meta)
            || self.screen.details_certification_requested
        {
            return;
        }
        if meta
            .certification
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
        {
            return;
        }
        let Some(query) = details_enrichment::CertificationQuery::from_meta(meta) else {
            return;
        };
        self.screen.details_certification_requested = true;
        let g = self.generation;
        let meta_id = meta.id.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let cert = details_enrichment::fetch_certification(&query);
            let _ = tx.send_blocking(Message::CertificationEnriched(g, meta_id, cert));
        });
    }

    fn fetch_details_meta(&mut self, m: Meta) {
        self.maybe_fetch_details_enrichment(&m);
        let g = self.generation;
        let addons = self.data.addons.clone();
        self.screen.pending = 1;
        self.task(move || {
            Message::Details(
                g,
                fetch_meta_from_addons(&addons, &m.kind, &m.id).map(Box::new),
            )
        });
    }

    fn open_details(&mut self, m: Meta, prefetch_video: Option<String>) {
        self.push(Page::Details);
        let arc = Arc::new(m.clone());
        self.screen.title = Some(arc.clone());
        if !m.videos.is_empty() {
            let last = self
                .data
                .history
                .iter()
                .find(|e| e.meta.kind == m.kind && e.meta.id == m.id);
            self.screen.season = prefetch_video
                .as_deref()
                .and_then(|vid| m.videos.iter().find(|v| v.id == vid))
                .or_else(|| {
                    m.videos
                        .iter()
                        .find(|v| last.is_some_and(|e| e.video_id == v.id))
                })
                .or_else(|| m.videos.iter().find(|v| v.season > 0))
                .or(m.videos.first())
                .map_or(1, |v| v.season);
        }
        if m.local.is_some() {
            if let Some(video_id) = prefetch_video {
                self.screen.video = video_id;
            }
            return;
        }
        self.fetch_details_meta(m.clone());
        if let Some(video_id) = prefetch_video.or_else(|| auto_prefetch_details_video(&m)) {
            self.fetch_streams(arc, video_id);
        }
    }

    pub fn details(&mut self, m: Meta) {
        self.open_details(m, None);
    }

    pub fn details_with_episode(&mut self, m: Meta, video_id: String) {
        self.open_details(m, Some(video_id));
    }

    pub fn fetch_streams(&mut self, m: Arc<Meta>, video: String) {
        self.streams_generation += 1;
        self.screen.title = Some(m.clone());
        self.screen.video = video.clone();
        self.screen.sources.clear();
        self.screen.subtitles.clear();
        self.screen.errors.clear();
        self.screen.details_addon_filter = None;
        self.screen.torbox_only = false;
        self.screen.streams_pending = 0;
        self.screen.waiting_subs = 0;
        self.screen.selected = None;

        if let Some(path) = &m.local {
            if !path.is_file() {
                self.show_toast("The local file is no longer available.");
                return;
            }
            if let Ok(url) = url::Url::from_file_path(path) {
                self.play(Stream {
                    binge_group: None,
                    name: "Local file".into(),
                    description: path.display().to_string(),
                    label: m.name.clone(),
                    url,
                    external: false,
                    informational: false,
                    headers: Default::default(),
                    subtitles: vec![],
                });
            }
            return;
        }
        let g = self.streams_generation;
        for (provider, a) in self.data.addons.iter().enumerate() {
            if a.supports("stream", &m.kind, &video) {
                self.screen.streams_pending += 1;
                let (a, kind, id) = (a.clone(), m.kind.clone(), video.clone());
                self.task(move || Message::Sources(g, provider, a.streams(&kind, &id)));
            }
            if a.supports("subtitles", &m.kind, &video) {
                self.screen.waiting_subs += 1;
                let (a, kind, id) = (a.clone(), m.kind.clone(), video.clone());
                self.task(move || Message::Subs(g, a.subtitles(&kind, &id)));
            }
        }
    }

    pub fn select_stream(&mut self, provider: usize, stream: Stream) {
        self.screen.autoplay_group = None;
        self.screen.selected = Some((provider, stream));
        self.start_selected()
    }

    pub fn start_selected(&mut self) {
        if self.screen.waiting_subs > 0 || self.playing.is_some() {
            return;
        }
        if let Some((provider, stream)) = self.screen.selected.take() {
            self.screen.autoplay_group = stream.binge_group.clone().map(|group| (provider, group));
            let provider_url = self.data.addons.get(provider).map(|a| a.url.clone());
            self.play_with_provider(stream, provider_url)
        }
    }

    pub fn resume_continue_watching(&mut self, target: ContinueWatchingTarget) {
        self.cw_context_menu = None;
        if self.playing.is_some() {
            self.show_toast("Close the current player first.");
            return;
        }
        match resolve_continue_watching_resume(&self.data.history, &self.data.addons, &target) {
            ContinueWatchingResumePlan::StartSavedStream {
                meta,
                video_id,
                stream,
                provider_url,
                autoplay_group,
            } => {
                if self.screen.video != video_id {
                    self.screen.subtitles.clear();
                }
                self.screen.autoplay_group = autoplay_group;
                self.start_playback(Arc::new(meta), video_id, stream, provider_url);
            }
            ContinueWatchingResumePlan::StartLocalFile {
                meta,
                video_id,
                stream,
            } => {
                if self.screen.video != video_id {
                    self.screen.subtitles.clear();
                }
                self.screen.autoplay_group = None;
                self.start_playback(Arc::new(meta), video_id, stream, None);
            }
            ContinueWatchingResumePlan::MissingLocalFile => {
                self.show_toast("The local file is no longer available.");
            }
            ContinueWatchingResumePlan::FallbackToDetails { meta, video_id } => {
                self.details_with_episode(meta, video_id);
            }
            ContinueWatchingResumePlan::MissingEntry => {}
        }
    }

    pub fn open_continue_watching_details(&mut self, target: &ContinueWatchingTarget) {
        self.cw_context_menu = None;
        let meta = self
            .data
            .history
            .iter()
            .find(|h| {
                h.meta.kind == target.kind
                    && h.meta.id == target.id
                    && h.video_id == target.video_id
                    && !h.watched
            })
            .or_else(|| {
                self.data.history.iter().find(|h| {
                    h.meta.kind == target.kind
                        && h.meta.id == target.id
                        && h.video_id == target.video_id
                })
            })
            .map(|h| h.meta.clone());
        if let Some(meta) = meta {
            self.details(meta);
        }
    }

    pub fn dismiss_continue_watching(
        &mut self,
        target: &ContinueWatchingTarget,
        scope: ContinueWatchingDismissScope,
    ) {
        self.cw_context_menu = None;
        match scope {
            ContinueWatchingDismissScope::Title => {
                self.data
                    .history
                    .retain(|h| h.watched || h.meta.kind != target.kind || h.meta.id != target.id);
            }
            ContinueWatchingDismissScope::Episode => {
                self.data.history.retain(|h| {
                    !(h.meta.kind == target.kind
                        && h.meta.id == target.id
                        && h.video_id == target.video_id)
                });
            }
        }
        self.save();
        self.show_toast("Removed from Continue Watching.");
    }

    pub fn open_cw_context_menu(
        &mut self,
        target: ContinueWatchingTarget,
        position: Point<Pixels>,
        dismiss_scope: ContinueWatchingDismissScope,
    ) {
        self.dropdown = Dropdown::None;
        self.cw_context_menu = Some(ContinueWatchingContextMenu {
            target,
            position,
            dismiss_scope,
        });
    }

    pub fn resume(&mut self, meta: Arc<Meta>, video_id: String) {
        if self.playing.is_some() {
            self.show_toast("Close the current player first.");
            return;
        }
        if let Some(path) = &meta.local
            && !path.is_file()
        {
            self.show_toast("The local file is no longer available.");
            return;
        }
        let saved = self
            .data
            .history
            .iter()
            .find(|e| {
                e.meta.kind == meta.kind
                    && e.video_id == video_id
                    && !e.watched
                    && e.last_stream.is_some()
            })
            .or_else(|| {
                self.data.history.iter().find(|e| {
                    e.meta.kind == meta.kind && e.video_id == video_id && e.last_stream.is_some()
                })
            })
            .and_then(|e| e.last_stream.clone());

        let Some(saved) = saved else {
            self.fetch_streams(meta, video_id);
            self.show_toast("Select a stream once to enable instant Resume.");
            return;
        };

        if self.screen.video == video_id && !self.screen.sources.is_empty() {
            let candidates: Vec<(usize, &Stream)> =
                self.screen.sources.iter().map(|(p, s)| (*p, s)).collect();
            if let Some(idx) = saved.find_match_index(&candidates, &self.data.addons) {
                let (provider, fresh_stream) = self.screen.sources[idx].clone();
                self.select_stream(provider, fresh_stream);
                return;
            }
        }

        if self.screen.video != video_id {
            self.screen.subtitles.clear();
        }
        self.screen.autoplay_group = saved.binge_group.clone().and_then(|group| {
            let provider = saved
                .provider_url
                .as_ref()
                .and_then(|pu| self.data.addons.iter().position(|a| &a.url == pu))?;
            Some((provider, group))
        });
        let provider_url = saved.provider_url.clone();
        self.start_playback(meta, video_id, saved.to_stream(), provider_url);
    }

    pub fn play(&mut self, stream: Stream) {
        self.play_with_provider(stream, None);
    }

    pub fn play_with_provider(&mut self, stream: Stream, provider_url: Option<url::Url>) {
        if self.playing.is_some() {
            self.show_toast("Close the current player first.");
            return;
        }
        let Some(meta) = self.screen.title.clone() else {
            return;
        };
        let id = if self.screen.video.is_empty() {
            meta.video_id().to_owned()
        } else {
            self.screen.video.clone()
        };
        self.start_playback(meta, id, stream, provider_url);
    }

    fn start_playback(
        &mut self,
        meta: Arc<Meta>,
        id: String,
        mut stream: Stream,
        provider_url: Option<url::Url>,
    ) {
        if self.playing.is_some() {
            self.show_toast("Close the current player first.");
            return;
        }
        self.cw_context_menu = None;
        self.pending_episode = None;
        let hydrate_meta = should_hydrate_playing_meta(&meta, &id);
        let saved_stream = store::SavedStream::from_stream(&stream, provider_url);
        if engine::is_local_torrent_url(&stream.url) {
            if let Some(eng) = &self.engine {
                stream.url = eng.resolve_playback_url(&stream.url);
            } else {
                let reason = self
                    .engine_stats
                    .error
                    .clone()
                    .unwrap_or_else(|| "Built-in streaming engine is still starting.".into());
                self.show_toast(reason);
                return;
            }
        }
        let existing = self.data.history_entry(&meta.kind, &id);
        let (start, prev_duration) = existing
            .filter(|e| !e.watched)
            .map_or((0., 0.), |e| (e.position, e.duration));
        let prev_times = existing.map_or(0, |e| e.times_watched);
        if let Some(ep_season) = meta.videos.iter().find(|v| v.id == id).map(|v| v.season) {
            self.screen.season = ep_season;
        }
        let entry = Entry {
            meta: (*meta).clone(),
            video_id: id,
            position: start,
            duration: prev_duration,
            watched: false,
            times_watched: prev_times,
            last_stream: Some(saved_stream),
            updated_at: 0,
        };
        let prefs = self.data.player_prefs.sanitized();
        self.playback_generation = self.playback_generation.wrapping_add(1);
        let playback_gen = self.playback_generation;
        self.clear_frame();
        self.native_video_ready = false;
        self.shutdown_native_video();
        if let Some(handle) = self.player_thread.take()
            && handle.is_finished()
        {
            let _ = handle.join();
        }
        self.playing = Some(entry);
        self.playing_auto_watch = AutoWatchState::Armed;
        self.player_pip = false;
        self.playing_stream_url = Some(stream.url.to_string());
        self.playing_stream_label = Some(stream.label.clone());
        self.playing_stream_headers = stream.headers.clone();
        self.playing_subtitles = stream.subtitles.clone();
        for sub in &self.screen.subtitles {
            if !self.playing_subtitles.iter().any(|s| s.url == sub.url) {
                self.playing_subtitles.push(sub.clone());
            }
        }
        self.next_episode_dismissed_for = None;
        self.skip_segments.reset();
        if let Some(active_entry) = self.playing.as_ref() {
            self.request_skip_segments_for_entry(active_entry, playback_gen);
        }
        if hydrate_meta {
            let addons = self.data.addons.clone();
            let kind = meta.kind.clone();
            let meta_id = meta.id.clone();
            self.task(move || {
                Message::PlayingMeta(
                    playback_gen,
                    fetch_meta_from_addons(&addons, &kind, &meta_id).map(Box::new),
                )
            });
        }
        self.playback_state = player::PlaybackState {
            volume: prefs.volume,
            speed: prefs.playback_speed,
            sub_scale: prefs.mpv_sub_scale(),
            ..Default::default()
        };
        self.player_stats = player::PlayerStats {
            render_mode: if self.data.external_player {
                "External mpv".into()
            } else {
                String::new()
            },
            ..Default::default()
        };
        self.frame_metrics.reset();
        self.player_menu = PlayerMenu::None;
        self.player_hud_hovered = false;
        self.player_volume_scroll_accum = 0.0;
        self.player_overlay.reset();
        self.player_overlay.wake();
        self.player_overlay_timer = None;
        self.player_stats_open = self.data.show_player_stats;
        stream.subtitles.extend(self.screen.subtitles.clone());
        let config = player::PlaybackConfig {
            language: self.data.language.clone(),
            prefs,
            custom_mpv_config_path: None,
        };
        let tx = self.tx.clone();
        self.status.clear();
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = None;
        self.toast_timer = None;
        let (control, rx) = std::sync::mpsc::channel();
        self.controls = Some(control);
        if self.player_stats_open {
            self.send_control(player::Control::SetStatsTelemetry(true));
        }
        let frame_sink = (!self.data.external_player).then(|| {
            let (sink, frames) = async_channel::bounded(1);
            self.video_rx = Some(frames);
            sink
        });
        let native_target = (!self.data.external_player)
            .then_some(self.wayland_target)
            .flatten()
            .map(|wayland| {
                let ready_tx = tx.clone();
                player::NativePlaybackTarget {
                    wayland,
                    geometry: self.window_video_geometry,
                    active_handle: Arc::clone(&self.native_video_handle),
                    on_ready: Arc::new(move || {
                        let _ = ready_tx.send_blocking(Message::Playback(
                            playback_gen,
                            player::Event::VideoReady,
                        ));
                    }),
                }
            });
        let handle = thread::spawn(move || {
            player::play_with_native(stream, start, config, frame_sink, native_target, rx, |e| {
                let _ = tx.send_blocking(Message::Playback(playback_gen, e));
            });
        });
        self.player_thread = Some(handle);
        if should_pause_for_window_visibility(
            self.window_visibility,
            &self.data,
            true,
            &self.playback_state,
        ) {
            self.send_control(player::Control::SetPause(true));
        }
        self.sync_discord_presence();
        self.sync_mpris();
    }

    fn maybe_finish_pending_episode(&mut self) {
        if self.pending_episode.is_none()
            || self.screen.selected.is_some()
            || self.screen.streams_pending > 0
        {
            return;
        }
        let preferred_provider = self.screen.autoplay_group.as_ref().map(|(p, _)| *p);
        if let Some((provider, stream)) =
            pick_fallback_stream(&self.screen.sources, preferred_provider)
        {
            self.screen.selected = Some((provider, stream));
        } else {
            self.pending_episode = None;
            self.sync_mpris();
            self.show_toast("No streams found for next episode.");
        }
    }

    pub fn switch_to_episode(&mut self, meta: Arc<Meta>, video_id: String, season: u32) {
        let group = self.screen.autoplay_group.take();
        if let Some(playing) = self.playing.as_ref() {
            let reason = if is_advancing_to_next_episode(playing, &meta, &video_id) {
                PlaybackStopReason::AdvanceNextEpisode
            } else {
                PlaybackStopReason::UserStop
            };
            self.stop_playback_with_reason(reason);
        }
        if self.screen.page != Page::Details {
            self.push(Page::Details);
        }
        self.screen.season = season;
        self.fetch_streams(meta.clone(), video_id.clone());
        self.screen.autoplay_group = group;
        if self.playing.is_none() {
            if self.screen.streams_pending == 0 {
                self.pending_episode = None;
                self.show_toast("No streams found for next episode.");
            } else {
                self.pending_episode = Some(PendingEpisodeTransition { meta, video_id });
            }
        }
        self.sync_mpris();
    }

    pub fn play_next_episode(&mut self) {
        let Some(current) = self.playing.as_ref() else {
            return;
        };
        let Some((next_meta, next_id, next_season)) = current
            .meta
            .videos
            .windows(2)
            .find(|v| v[0].id == current.video_id)
            .map(|v| (Arc::new(current.meta.clone()), v[1].id.clone(), v[1].season))
        else {
            self.show_toast("No next episode available.");
            return;
        };
        self.switch_to_episode(next_meta, next_id, next_season);
    }

    pub fn play_previous_episode(&mut self) {
        let Some(current) = self.playing.as_ref() else {
            return;
        };
        let Some((prev_meta, prev_id, prev_season)) = current
            .meta
            .videos
            .windows(2)
            .find(|v| v[1].id == current.video_id)
            .map(|v| (Arc::new(current.meta.clone()), v[0].id.clone(), v[0].season))
        else {
            self.show_toast("No previous episode available.");
            return;
        };
        self.switch_to_episode(prev_meta, prev_id, prev_season);
    }

    fn playback(&mut self, event: player::Event) {
        use player::Event::*;
        match event {
            State(state) => {
                let prev_paused = self.playback_state.paused;
                let now_paused = state.paused;
                if apply_playback_state(&mut self.data, &mut self.playback_state, state) {
                    self.volume_save_dirty = true;
                    self.volume_save_gen = self.volume_save_gen.wrapping_add(1);
                }
                if prev_paused != now_paused {
                    self.frame_metrics.clear_gap();
                    if now_paused && self.player_overlay.is_hidden() {
                        self.player_overlay.wake();
                    }
                    self.sync_discord_presence();
                }
                self.sync_mpris();
                return;
            }
            Stats(stats) => {
                self.player_stats = stats;
                let handle = self
                    .native_video_handle
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if let Some(handle) = handle {
                    self.frame_metrics.sync_from_native(
                        handle.telemetry(),
                        &self.player_stats,
                        self.playback_state.paused,
                    );
                }
                return;
            }
            VideoReady => {
                self.native_video_ready = true;
                return;
            }
            _ => {}
        }
        let dismissed_for = if !matches!(event, Progress(..)) {
            self.controls = None;
            self.player_menu = PlayerMenu::None;
            self.player_hud_hovered = false;
            self.player_volume_scroll_accum = 0.0;
            self.player_overlay.reset();
            self.player_overlay_timer = None;
            self.playing_stream_url = None;
            self.playing_stream_label = None;
            self.clear_frame();
            self.native_video_ready = false;
            self.shutdown_native_video();
            self.flush_volume_save();
            self.skip_segments.reset();
            self.next_episode_dismissed_for.take()
        } else {
            None
        };
        let Some(mut e) = self.playing.take() else {
            return;
        };
        let became_watched;
        match event {
            Progress(pos, dur) => {
                if dur <= 0.0 {
                    e.position = pos;
                    self.playing = Some(e);
                    self.sync_discord_presence();
                    self.sync_mpris();
                    return;
                }
                e.position = pos;
                e.duration = dur;
                became_watched = apply_playback_watch_completion(
                    &mut e,
                    &mut self.playing_auto_watch,
                    false,
                    false,
                );
                let save = became_watched
                    || self
                        .data
                        .history_entry(&e.meta.kind, &e.video_id)
                        .is_none_or(|h| {
                            h.watched != e.watched
                                || h.last_stream != e.last_stream
                                || (h.position - pos).abs() >= 5.
                                || (h.duration == 0. && dur > 0.)
                        });
                self.playing = Some(e.clone());
                self.sync_discord_presence();
                self.sync_mpris();
                if !save {
                    return;
                }
            }
            Ended => {
                became_watched = apply_playback_watch_completion(
                    &mut e,
                    &mut self.playing_auto_watch,
                    false,
                    true,
                );
                e.position = if e.watched { e.duration } else { 0.0 };
                self.playing_auto_watch = AutoWatchState::Armed;
                self.sync_discord_presence();
                self.sync_mpris();
            }
            Stopped => {
                became_watched = apply_playback_watch_completion(
                    &mut e,
                    &mut self.playing_auto_watch,
                    false,
                    false,
                );
                self.playing_auto_watch = AutoWatchState::Armed;
                self.sync_discord_presence();
                self.sync_mpris();
                if e.duration == 0. {
                    return;
                }
            }
            Error(err) => {
                self.playing_auto_watch = AutoWatchState::Armed;
                self.sync_discord_presence();
                self.sync_mpris();
                self.show_toast(err);
                return;
            }
            State(_) | Stats(_) | VideoReady => unreachable!(),
        }
        if matches!(event, Ended)
            && e.watched
            && self.data.autoplay
            && (self.screen.video.is_empty() || self.screen.video == e.video_id)
            && dismissed_for.as_deref() != Some(e.video_id.as_str())
            && let Some(next) = e.meta.videos.windows(2).find(|v| v[0].id == e.video_id)
        {
            let id = next[1].id.clone();
            let season = next[1].season;
            self.switch_to_episode(Arc::new(e.meta.clone()), id, season);
        }
        let is_terminal = matches!(event, Ended | Stopped);
        let now = chrono::Utc::now().timestamp_millis();
        let started_or_watched = e.watched || e.position > 0.0;
        let transition = self.data.apply_watch_later_auto_transition(
            &e.meta,
            started_or_watched,
            e.watched,
            now,
        );
        self.data.record(e);
        if is_terminal || transition != store::WatchLaterTransition::None {
            self.save();
        } else {
            self.save_async();
        }
        let saved_entry = self.data.history.first().cloned();
        if let Some(saved_entry) = saved_entry.as_ref()
            && let Some(playing) = self.playing.as_mut()
            && playing.meta.kind == saved_entry.meta.kind
            && playing.video_id == saved_entry.video_id
        {
            playing.times_watched = saved_entry.times_watched;
        }
        if transition != store::WatchLaterTransition::None {
            match transition {
                store::WatchLaterTransition::RemovedCompletedMovie => {
                    self.show_toast("Marked watched · Removed from Watch Later.");
                }
                store::WatchLaterTransition::MovedSeriesToFollowing => {
                    self.calendar_fetched = false;
                    self.show_toast("Moved from Watch Later to Following.");
                }
                store::WatchLaterTransition::None => {}
            }
            if let Some(saved_entry) = saved_entry {
                self.push_entry_to_sync(&saved_entry);
            }
            self.sync_lists_now();
        } else if let Some(saved_entry) = saved_entry {
            let should_push = is_terminal
                || became_watched
                || self
                    .last_sync_push_at
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(8));
            if should_push {
                self.push_entry_to_sync(&saved_entry);
            }
        }
    }
}

struct ReceiveNotifyCheck {
    kind: PlaybackMsgNotifyKind,
    toast_changed: bool,
    playing_changed: bool,
    native_ready_changed: bool,
    active_skip_changed: bool,
    playing: bool,
    external_player: bool,
    paused: bool,
    native_video_ready: bool,
    has_frame: bool,
    hud_needs_telemetry: bool,
}

fn should_notify_for_receive(check: ReceiveNotifyCheck) -> bool {
    if check.playing_changed
        || check.native_ready_changed
        || check.toast_changed
        || check.active_skip_changed
    {
        return true;
    }
    if !check.playing
        || check.external_player
        || check.paused
        || (!check.native_video_ready && !check.has_frame)
    {
        return true;
    }
    match check.kind {
        PlaybackMsgNotifyKind::AlwaysNotify => true,
        PlaybackMsgNotifyKind::BackgroundQuiet => false,
        PlaybackMsgNotifyKind::TelemetryOrHud => {
            check.native_video_ready && check.hud_needs_telemetry
        }
    }
}

fn apply_sync_pull(data: &mut Data, pulled: sync::SyncPullResponse) -> sync::MergeSummary {
    let summary = sync::merge_remote(
        data,
        pulled.progress,
        pulled.library,
        pulled.lists,
        pulled.list_items,
        pulled.release_notifications,
    );
    if let Some(account) = &mut data.sync_account {
        account.cursor = account.cursor.max(pulled.cursor);
        account.last_synced_at_ms = chrono::Utc::now().timestamp_millis();
    }
    summary
}

fn handle_progress_push(
    data: &mut Data,
    result: Result<sync::ProgressPutResponse, String>,
) -> String {
    match result {
        Ok(_) => {
            if let Some(account) = &mut data.sync_account {
                account.last_synced_at_ms = chrono::Utc::now().timestamp_millis();
            }
            "Synced".into()
        }
        Err(err) => err,
    }
}

fn apply_playback_state(
    data: &mut Data,
    playback_state: &mut player::PlaybackState,
    state: player::PlaybackState,
) -> bool {
    let volume_changed = data.player_prefs.update_volume(state.volume);
    *playback_state = state;
    volume_changed
}

fn should_pause_for_window_visibility(
    visibility: WindowVisibility,
    data: &Data,
    is_playing: bool,
    playback: &player::PlaybackState,
) -> bool {
    visibility == WindowVisibility::Hidden
        && data.player_prefs.pause_on_minimize
        && is_playing
        && !data.external_player
        && !playback.paused
}

fn import_addon(check: bool) -> Result<(), String> {
    let mut input = String::new();
    std::io::stdin()
        .read_line(&mut input)
        .map_err(|_| "Cannot read manifest link.")?;
    let addon = Addon::install(input.trim())?;
    let mut data = Data::load()?;
    if data.addons.is_empty() && addon.url.as_str() != CINEMA {
        data.addons.push(Addon::install(CINEMA)?);
    }
    data.install(addon.clone());
    data.save()?;
    let saved = Data::load()?
        .addons
        .into_iter()
        .find(|a| a.url == addon.url)
        .ok_or("Add-on was not saved.")?;
    println!(
        "Saved and verified the configured add-on. Movie streams supported: {}. Series streams supported: {}.",
        saved.supports("stream", "movie", "tt0133093"),
        saved.supports("stream", "series", "tt0903747:1:1")
    );
    if check {
        if !saved.supports("stream", "movie", "tt0133093") {
            return Err("The manifest does not advertise IMDb movie streams.".into());
        }
        let streams = saved.streams("movie", "tt0133093")?;
        let direct: Vec<_> = streams
            .iter()
            .filter(|s| !s.external && !s.url.as_str().starts_with(server::LOCAL))
            .collect();
        let torbox = direct.iter().filter(|s| s.is_torbox()).count();
        println!(
            "Direct streams: {}. TorBox labels, hosts or paths: {torbox}. No video requested.",
            direct.len()
        );
        if direct.is_empty() {
            return Err("No direct streams returned.".into());
        }
    }
    Ok(())
}

fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    image::load_from_memory_with_format(ICON_PNG_128, image::ImageFormat::Png)
        .ok()
        .map(|img| Arc::new(img.to_rgba8()))
}

fn write_if_changed(path: &std::path::Path, bytes: &[u8]) -> bool {
    if std::fs::read(path).ok().as_deref() == Some(bytes) {
        return false;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, bytes).is_ok()
}

// EXTERNAL(wayland xdg-shell / gpui-0.3): WindowOptions::icon is X11-only; Wayland compositors resolve app_id via Freedesktop .desktop and hicolor icons.
fn install_desktop_integration() {
    let Some(data_dir) = dirs::data_local_dir() else {
        return;
    };
    let mut changed = false;
    changed |= write_if_changed(
        &data_dir.join("icons/hicolor/scalable/apps/lumenfin.svg"),
        ICON_SVG,
    );
    changed |= write_if_changed(
        &data_dir.join("icons/hicolor/256x256/apps/lumenfin.png"),
        ICON_PNG_256,
    );
    changed |= write_if_changed(
        &data_dir.join("icons/hicolor/128x128/apps/lumenfin.png"),
        ICON_PNG_128,
    );
    let exec_cmd = std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok().or(Some(p)))
        .map(|p| {
            let s = p.to_string_lossy();
            if s.contains(' ') {
                format!("\"{s}\"")
            } else {
                s.into_owned()
            }
        })
        .unwrap_or_else(|| "lumenfin".into());
    let desktop_entry = format!(
        "[Desktop Entry]\nType=Application\nName=Lumenfin\nComment=Native media player with built-in Rust streaming engine\nExec={exec_cmd}\nIcon={APP_ID}\nTerminal=false\nCategories=AudioVideo;Video;Player;\nStartupNotify=true\nStartupWMClass={APP_ID}\n"
    );
    let apps_dir = data_dir.join("applications");
    changed |= write_if_changed(&apps_dir.join("lumenfin.desktop"), desktop_entry.as_bytes());

    if changed {
        let hicolor_dir = data_dir.join("icons/hicolor");
        thread::spawn(move || {
            let _ = std::process::Command::new("gtk-update-icon-cache")
                .args(["-f", "-t"])
                .arg(&hicolor_dir)
                .status();
            let _ = std::process::Command::new("update-desktop-database")
                .arg(&apps_dir)
                .status();
            let _ = std::process::Command::new("kbuildsycoca6").status();
        });
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--import-addon") {
        if let Err(e) = import_addon(std::env::args().nth(2).as_deref() == Some("--check")) {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    let dev_launch = std::env::var_os("CARGO_MANIFEST_DIR").as_deref()
        == Some(std::ffi::OsStr::new(env!("CARGO_MANIFEST_DIR")));
    if !dev_launch {
        thread::spawn(install_desktop_integration);
    }
    let platform = gpui_platform::current_platform(false);
    gpui::Application::with_platform(platform.clone())
        .with_assets(ui::icons::IconAssets)
        .run(move |cx| {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let loaded_data = Data::load();
            let initial_window = loaded_data
                .as_ref()
                .map(|d| d.window.sanitized())
                .unwrap_or_default();
            let rect = Bounds::centered(
                None,
                size(px(initial_window.width), px(initial_window.height)),
                cx,
            );
            let window_bounds = if initial_window.maximized {
                WindowBounds::Maximized(rect)
            } else {
                WindowBounds::Windowed(rect)
            };
            let window_platform = platform.clone();
            let mut loaded_data = Some(loaded_data);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(window_bounds),
                    app_id: Some(APP_ID.into()),
                    icon: load_window_icon(),
                    window_background: WindowBackgroundAppearance::Blurred,
                    inactive_frame_interval: None,
                    low_power_frame_interval: None,
                    thermal_frame_interval: None,
                    ..Default::default()
                },
                move |w, cx| {
                    w.set_window_title(if dev_launch {
                        "Lumenfin (Dev)"
                    } else {
                        "Lumenfin"
                    });
                    let data_result = loaded_data.take().unwrap_or_else(Data::load);
                    let entity = cx.new(|cx| {
                        Session::new(window_platform.clone(), dev_launch, data_result, w, cx)
                    });
                    let close_entity = entity.downgrade();
                    w.on_window_should_close(cx, move |w, cx| {
                        let _ = close_entity.update(cx, |s, _| {
                            s.shutdown_player();
                            s.shutdown_mpris();
                            s.shutdown_discord();
                            s.flush_window_state(w);
                            s.shutdown_engine();
                            let _ = s.profile_saver.flush();
                        });
                        true
                    });
                    entity
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    use super::{
        BinaryIdentity, Data, DropCounts, FrameMetrics, MAX_NAV_HISTORY, NavButtonAction,
        NavigationHistory, PLAYER_OVERLAY_IDLE_TIMEOUT, Page, PlayerOverlayIdle, Screen,
        SearchAction, UpdateWatchState, WindowVisibility, apply_playback_state,
        classify_search_input, player, resolve_nav_button_action,
        should_pause_for_window_visibility, store,
    };
    use gpui::{NavigationDirection, point, px};
    use std::time::{Duration, Instant};

    #[test]
    fn local_push_does_not_skip_another_devices_progress() {
        use super::{apply_sync_pull, handle_progress_push, sync};

        for push_first in [false, true] {
            let mut data = Data {
                sync_account: Some(sync::SyncAccount {
                    server_url: "https://sync.example".into(),
                    account_id: "test".into(),
                    email: "test@example.org".into(),
                    token: "test".into(),
                    cursor: 10,
                    last_synced_at_ms: 0,
                }),
                ..Data::default()
            };
            let remote_cursor = 12;
            let pull = sync::SyncPullResponse {
                cursor: 11,
                ..Default::default()
            };
            let push = sync::ProgressPutResponse {
                cursor: 13,
                applied: true,
                record: None,
            };
            if push_first {
                handle_progress_push(&mut data, Ok(push));
                assert_eq!(data.sync_account.as_ref().unwrap().cursor, 10);
                apply_sync_pull(&mut data, pull);
            } else {
                apply_sync_pull(&mut data, pull);
                handle_progress_push(&mut data, Ok(push));
            }

            let since = data.sync_account.as_ref().unwrap().cursor;
            let remote = sync::ProgressRecord {
                kind: "movie".into(),
                meta_id: "tt123".into(),
                video_id: "tt123".into(),
                title: "Remote movie".into(),
                poster: None,
                position_ms: 42000,
                duration_ms: 120000,
                watched: false,
                times_watched: 0,
                updated_at_ms: 1000,
                removed: false,
            };
            let next = sync::SyncPullResponse {
                cursor: 13,
                progress: (since < remote_cursor)
                    .then_some(remote)
                    .into_iter()
                    .collect(),
                library: vec![],
                lists: vec![],
                list_items: vec![],
                release_notifications: vec![],
            };
            apply_sync_pull(&mut data, next);
            assert_eq!(data.history.len(), 1);
            assert_eq!(data.history[0].video_id, "tt123");
            assert_eq!(data.history[0].position, 42.0);
            assert_eq!(since, 11);
            assert_eq!(data.sync_account.as_ref().unwrap().cursor, 13);
        }
    }

    #[test]
    fn apply_sync_pull_never_regresses_cursor() {
        use super::{apply_sync_pull, sync};

        let mut data = Data {
            sync_account: Some(sync::SyncAccount {
                server_url: "https://sync.example".into(),
                account_id: "test".into(),
                email: "test@example.org".into(),
                token: "test".into(),
                cursor: 5,
                last_synced_at_ms: 0,
            }),
            ..Data::default()
        };

        apply_sync_pull(
            &mut data,
            sync::SyncPullResponse {
                cursor: 2,
                ..Default::default()
            },
        );
        assert_eq!(data.sync_account.as_ref().unwrap().cursor, 5);
    }

    #[test]
    fn apply_sync_pull_merges_lists_and_list_items_and_advances_cursor() {
        use super::{apply_sync_pull, sync};

        let mut data = Data {
            sync_account: Some(sync::SyncAccount {
                server_url: "https://sync.example".into(),
                account_id: "test".into(),
                email: "test@example.org".into(),
                token: "test".into(),
                cursor: 3,
                last_synced_at_ms: 0,
            }),
            ..Data::default()
        };

        let summary = apply_sync_pull(
            &mut data,
            sync::SyncPullResponse {
                cursor: 9,
                progress: vec![],
                library: vec![],
                lists: vec![sync::ListRecord {
                    id: "list_1234".into(),
                    name: "Cozy Nights".into(),
                    position: 0,
                    removed: false,
                    updated_at_ms: 5_000,
                }],
                list_items: vec![sync::ListItemRecord {
                    list_id: "list_1234".into(),
                    kind: "movie".into(),
                    meta_id: "tt42".into(),
                    title: "Cozy Film".into(),
                    poster: Some("https://img.example/cozy.jpg".into()),
                    removed: false,
                    updated_at_ms: 5_100,
                }],
                release_notifications: vec![],
            },
        );
        assert_eq!(summary.lists_updated, 1);
        assert_eq!(summary.list_items_added, 1);
        assert!(data.is_in_list("list_1234", "movie", "tt42"));
        assert_eq!(data.sync_account.as_ref().unwrap().cursor, 9);
    }

    #[test]
    fn apply_sync_pull_merges_release_notifications_and_advances_cursor() {
        use super::{apply_sync_pull, sync};

        let mut data = Data {
            sync_account: Some(sync::SyncAccount {
                server_url: "https://sync.example".into(),
                account_id: "test".into(),
                email: "test@example.org".into(),
                token: "test".into(),
                cursor: 4,
                last_synced_at_ms: 0,
            }),
            ..Data::default()
        };

        let enable = apply_sync_pull(
            &mut data,
            sync::SyncPullResponse {
                cursor: 12,
                progress: vec![],
                library: vec![],
                lists: vec![],
                list_items: vec![],
                release_notifications: vec![sync::ReleaseNotificationRecord {
                    kind: "movie".into(),
                    meta_id: "tt900".into(),
                    title: "Upcoming Premiere".into(),
                    poster: Some("https://img.example/premiere.jpg".into()),
                    removed: false,
                    updated_at_ms: 8_000,
                }],
            },
        );
        assert_eq!(enable.release_notifications_added, 1);
        assert!(data.release_notifications_enabled("movie", "tt900"));
        assert_eq!(data.release_notification_metas().len(), 1);
        assert_eq!(data.sync_account.as_ref().unwrap().cursor, 12);

        let disable = apply_sync_pull(
            &mut data,
            sync::SyncPullResponse {
                cursor: 10,
                progress: vec![],
                library: vec![],
                lists: vec![],
                list_items: vec![],
                release_notifications: vec![sync::ReleaseNotificationRecord {
                    kind: "movie".into(),
                    meta_id: "tt900".into(),
                    title: String::new(),
                    poster: None,
                    removed: true,
                    updated_at_ms: 9_000,
                }],
            },
        );
        assert_eq!(disable.release_notifications_removed, 1);
        assert!(!data.release_notifications_enabled("movie", "tt900"));
        assert!(data.saved_meta("movie", "tt900").is_none());
        assert_eq!(data.sync_account.as_ref().unwrap().cursor, 12);
    }

    #[test]
    fn timeout_is_three_seconds() {
        assert_eq!(PLAYER_OVERLAY_IDLE_TIMEOUT, Duration::from_secs(3));
    }

    #[test]
    fn wake_reveals_overlay_and_arms_timer_once() {
        let mut idle = PlayerOverlayIdle::default();
        assert!(!idle.is_hidden());
        assert_eq!(idle.take_timer_to_arm(false), None);

        idle.wake();
        assert!(!idle.is_hidden());
        let seq = idle.take_timer_to_arm(false);
        assert!(seq.is_some());
        assert_eq!(idle.take_timer_to_arm(false), None);

        let seq = seq.unwrap();
        assert!(idle.try_hide(seq, true, false, false));
        assert!(idle.is_hidden());
        assert_eq!(idle.take_timer_to_arm(false), None);

        idle.wake();
        assert!(!idle.is_hidden());
        let next_seq = idle.take_timer_to_arm(false);
        assert!(next_seq.is_some());
        assert_ne!(next_seq, Some(seq));
    }

    #[test]
    fn try_hide_requires_matching_seq_embedded_playback_and_closed_menu() {
        let mut idle = PlayerOverlayIdle::default();
        idle.wake();
        let seq = idle.take_timer_to_arm(false).unwrap();

        assert!(!idle.try_hide(seq, false, false, false));
        assert!(!idle.is_hidden());

        assert!(!idle.try_hide(seq, true, true, false));
        assert!(!idle.is_hidden());

        assert!(!idle.try_hide(seq.wrapping_add(1), true, false, false));
        assert!(!idle.is_hidden());

        assert!(idle.try_hide(seq, true, false, false));
        assert!(idle.is_hidden());

        assert!(!idle.try_hide(seq, true, false, false));
        assert!(idle.is_hidden());
    }

    #[test]
    fn stale_timer_does_not_hide_after_mouse_move() {
        let mut idle = PlayerOverlayIdle::default();
        idle.wake();
        let first_seq = idle.take_timer_to_arm(false).unwrap();

        assert!(idle.on_mouse_move((120.0, 200.0)));
        let second_seq = idle.take_timer_to_arm(false).unwrap();
        assert_ne!(first_seq, second_seq);

        assert!(!idle.try_hide(first_seq, true, false, false));
        assert!(!idle.is_hidden());

        assert!(idle.try_hide(second_seq, true, false, false));
        assert!(idle.is_hidden());
    }

    #[test]
    fn mouse_move_ignores_subpixel_jitter_and_wakes_on_real_motion() {
        let mut idle = PlayerOverlayIdle::default();
        assert!(idle.on_mouse_move((300.0, 400.0)));
        let seq = idle.take_timer_to_arm(false).unwrap();
        assert!(idle.try_hide(seq, true, false, false));
        assert!(idle.is_hidden());

        assert!(!idle.on_mouse_move((300.0, 400.0)));
        assert!(idle.is_hidden());

        assert!(!idle.on_mouse_move((300.6, 400.7)));
        assert!(idle.is_hidden());

        assert!(idle.on_mouse_move((301.0, 400.0)));
        assert!(!idle.is_hidden());
        assert!(idle.take_timer_to_arm(false).is_some());
    }

    #[test]
    fn seed_mouse_pos_blocks_synthetic_same_coordinate_move_after_hide() {
        let mut idle = PlayerOverlayIdle::default();
        idle.reset();
        idle.wake();
        idle.seed_mouse_pos((500.0, 350.0));
        let seq = idle.take_timer_to_arm(false).unwrap();
        assert!(idle.try_hide(seq, true, false, false));
        assert!(idle.is_hidden());

        assert!(!idle.on_mouse_move((500.0, 350.0)));
        assert!(idle.is_hidden());

        assert!(idle.on_mouse_move((501.5, 350.0)));
        assert!(!idle.is_hidden());
    }

    #[test]
    fn open_menu_defers_hiding_and_rearms_when_closed() {
        let mut idle = PlayerOverlayIdle::default();
        idle.wake();
        assert_eq!(idle.take_timer_to_arm(true), None);

        let seq = idle.take_timer_to_arm(false).unwrap();
        assert!(!idle.try_hide(seq, true, false, true));
        assert!(!idle.is_hidden());

        assert_eq!(idle.take_timer_to_arm(true), None);
        let rearmed = idle.take_timer_to_arm(false);
        assert_eq!(rearmed, Some(seq));
        assert_eq!(idle.take_timer_to_arm(false), None);

        assert!(idle.try_hide(seq, true, false, false));
        assert!(idle.is_hidden());
    }

    #[test]
    fn reset_clears_hidden_state_and_invalidates_prior_timers() {
        let mut idle = PlayerOverlayIdle::default();
        assert!(idle.on_mouse_move((50.0, 60.0)));
        let seq = idle.take_timer_to_arm(false).unwrap();
        assert!(idle.try_hide(seq, true, false, false));
        assert!(idle.is_hidden());

        idle.reset();
        assert!(!idle.is_hidden());
        assert_eq!(idle.take_timer_to_arm(false), None);
        assert!(!idle.try_hide(seq, true, false, false));
        assert!(!idle.is_hidden());

        assert!(idle.on_mouse_move((50.0, 60.0)));
        let next_seq = idle.take_timer_to_arm(false).unwrap();
        assert_ne!(next_seq, seq);
    }

    #[test]
    fn playback_state_updates_persisted_volume_only_on_change() {
        let mut data = Data::default();
        let mut playback_state = player::PlaybackState {
            volume: data.player_prefs.volume,
            ..Default::default()
        };

        assert!(!apply_playback_state(
            &mut data,
            &mut playback_state,
            player::PlaybackState {
                paused: true,
                volume: 100.005,
                ..Default::default()
            },
        ));
        assert!(playback_state.paused);
        assert_eq!(data.player_prefs.volume, store::VOLUME_DEFAULT);

        assert!(apply_playback_state(
            &mut data,
            &mut playback_state,
            player::PlaybackState {
                volume: 62.0,
                ..Default::default()
            },
        ));
        assert_eq!(data.player_prefs.volume, 62.0);
        assert_eq!(playback_state.volume, 62.0);

        assert!(!apply_playback_state(
            &mut data,
            &mut playback_state,
            player::PlaybackState {
                volume: 62.0,
                muted: true,
                ..Default::default()
            },
        ));
        assert!(playback_state.muted);
        assert_eq!(data.player_prefs.volume, 62.0);

        assert!(apply_playback_state(
            &mut data,
            &mut playback_state,
            player::PlaybackState {
                volume: 180.0,
                ..Default::default()
            },
        ));
        assert_eq!(data.player_prefs.volume, store::VOLUME_MAX);
    }

    #[test]
    fn overlay_stays_visible_while_paused_loading_or_hovered_then_rearms() {
        let mut idle = PlayerOverlayIdle::default();
        idle.wake();
        assert_eq!(idle.take_timer_to_arm(true), None);

        let seq = idle.take_timer_to_arm(false).unwrap();
        assert!(!idle.try_hide(seq, true, false, true));
        assert!(!idle.is_hidden());

        idle.defer_hide();
        let rearmed = idle.take_timer_to_arm(false).unwrap();
        assert_eq!(rearmed, seq);
        assert!(idle.try_hide(rearmed, true, false, false));
        assert!(idle.is_hidden());
    }

    #[test]
    fn hide_immediately_hides_active_overlay_and_invalidates_pending_timer() {
        let mut idle = PlayerOverlayIdle::default();
        assert!(idle.on_mouse_move((200.0, 200.0)));
        let pending_seq = idle.take_timer_to_arm(false).unwrap();

        assert!(idle.hide_immediately(true, false, false));
        assert!(idle.is_hidden());
        assert!(!idle.hide_immediately(true, false, false));
        assert_eq!(idle.take_timer_to_arm(false), None);
        assert!(!idle.try_hide(pending_seq, true, false, false));

        assert!(idle.on_mouse_move((220.0, 200.0)));
        assert!(!idle.is_hidden());
        let next_seq = idle.take_timer_to_arm(false).unwrap();
        assert_ne!(next_seq, pending_seq);
        assert!(!idle.try_hide(pending_seq, true, false, false));
        assert!(idle.try_hide(next_seq, true, false, false));
        assert!(idle.is_hidden());
    }

    #[test]
    fn hide_immediately_respects_playback_mode_and_keep_visible() {
        let mut idle = PlayerOverlayIdle::default();
        idle.wake();
        let seq = idle.take_timer_to_arm(false).unwrap();

        assert!(!idle.hide_immediately(false, false, false));
        assert!(!idle.is_hidden());

        assert!(!idle.hide_immediately(true, true, false));
        assert!(!idle.is_hidden());

        assert!(!idle.hide_immediately(true, false, true));
        assert!(!idle.is_hidden());
        assert_eq!(idle.take_timer_to_arm(false), Some(seq));

        assert!(idle.hide_immediately(true, false, false));
        assert!(idle.is_hidden());
    }

    #[test]
    fn frame_metrics_count_new_draws_and_expire_old_drops() {
        let mut metrics = FrameMetrics::default();
        let stats = player::PlayerStats::default();
        metrics.queue_frame();
        metrics.queue_frame();
        metrics.draw_pending(&stats, false);
        metrics.draw_pending(&stats, false);
        assert_eq!(metrics.presented_frames, 1);
        assert_eq!(metrics.total_drops(&stats), 1);
        let start = metrics.window_times.back().unwrap().0;
        let drops = DropCounts {
            ui_pipe: 16,
            ..DropCounts::default()
        };
        for i in 1..=80 {
            metrics.record_frame_at(start + Duration::from_secs_f64(f64::from(i) / 60.), drops);
            if i == 10 {
                assert_eq!(metrics.recent_drops.ui_pipe, 15);
            }
        }
        assert_eq!(metrics.recent_drops.total(), 0);
        assert!((metrics.presented_fps - 60.).abs() < 0.01);
        metrics.queue_frame();
        metrics.draw_pending(&stats, true);
        assert_eq!(metrics.presented_fps, 0.);
        assert_eq!(metrics.frame_ms_max, 0.);
    }

    #[test]
    fn drop_counts_expire_independently_when_one_counter_resets() {
        let mut metrics = FrameMetrics::default();
        let start = Instant::now();
        let mut counts = DropCounts {
            ui_pipe: 1265,
            vo: 30,
            decoder: 0,
        };
        metrics.record_frame_at(start, counts);
        counts.vo = 0;
        counts.decoder = 2;
        metrics.record_frame_at(start + Duration::from_millis(400), counts);
        assert_eq!(metrics.recent_drops.decoder, 2);
        assert_eq!(metrics.recent_drops.total(), 2);
        counts.ui_pipe += 1;
        metrics.record_frame_at(start + Duration::from_millis(800), counts);
        metrics.record_frame_at(start + Duration::from_millis(1200), counts);
        assert_eq!(metrics.recent_drops.ui_pipe, 1);
        assert_eq!(metrics.recent_drops.total(), 1);
        metrics.clear_gap();
        assert_eq!(metrics.recent_drops, DropCounts::default());
    }

    #[test]
    fn frame_metrics_ignores_pause_and_seek_gaps_over_500ms() {
        let mut metrics = FrameMetrics::default();
        let t0 = Instant::now();
        let drops = DropCounts::default();
        metrics.record_frame_at(t0, drops);
        metrics.record_frame_at(t0 + Duration::from_millis(16), drops);
        metrics.record_frame_at(t0 + Duration::from_millis(33), drops);
        assert!(metrics.frame_ms_max < 20.0);

        let t_resume = t0 + Duration::from_secs(4);
        metrics.record_frame_at(t_resume, drops);
        metrics.record_frame_at(t_resume + Duration::from_millis(16), drops);
        assert!(
            metrics.frame_ms_max < 25.0,
            "pause gap should not poison frame_ms_max: {}",
            metrics.frame_ms_max
        );
        assert!(metrics.frame_ms_avg < 25.0);
    }

    #[test]
    fn submit_search_classifies_addon_manifests_magnets_urls_and_queries() {
        assert_eq!(classify_search_input("   "), SearchAction::Empty);
        assert_eq!(
            classify_search_input("stremio://v3-cinemeta.strem.io/manifest.json"),
            SearchAction::InstallAddon("stremio://v3-cinemeta.strem.io/manifest.json".into())
        );
        assert_eq!(
            classify_search_input("https://addon.example/config/manifest.json?key=1"),
            SearchAction::InstallAddon("https://addon.example/config/manifest.json?key=1".into())
        );
        assert_eq!(
            classify_search_input("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567"),
            SearchAction::PlayDirectUrl(
                "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into()
            )
        );
        assert_eq!(
            classify_search_input("https://cdn.example/video/movie.mp4"),
            SearchAction::PlayDirectUrl("https://cdn.example/video/movie.mp4".into())
        );
        assert_eq!(
            classify_search_input("Blade Runner 2049"),
            SearchAction::SearchQuery
        );
    }

    #[test]
    fn should_pause_for_window_visibility_checks_all_preconditions() {
        let mut enabled = Data::default();
        enabled.player_prefs.pause_on_minimize = true;
        let playing = player::PlaybackState::default();
        let paused = player::PlaybackState {
            paused: true,
            ..Default::default()
        };

        assert!(should_pause_for_window_visibility(
            WindowVisibility::Hidden,
            &enabled,
            true,
            &playing,
        ));
        assert!(!should_pause_for_window_visibility(
            WindowVisibility::Visible,
            &enabled,
            true,
            &playing,
        ));

        let disabled = Data::default();
        assert!(!should_pause_for_window_visibility(
            WindowVisibility::Hidden,
            &disabled,
            true,
            &playing,
        ));
        assert!(!should_pause_for_window_visibility(
            WindowVisibility::Hidden,
            &enabled,
            false,
            &playing,
        ));

        let mut external = enabled.clone();
        external.external_player = true;
        assert!(!should_pause_for_window_visibility(
            WindowVisibility::Hidden,
            &external,
            true,
            &playing,
        ));
        assert!(!should_pause_for_window_visibility(
            WindowVisibility::Hidden,
            &enabled,
            true,
            &paused,
        ));
    }

    #[test]
    fn form_secret_clearing_wipes_pins_passwords_and_errors() {
        let mut pin_form = super::PinFormState {
            current_pin: "1234".into(),
            new_pin: "5678".into(),
            confirm_pin: "5678".into(),
            error: Some("Incorrect PIN".into()),
        };
        pin_form.clear();
        assert!(pin_form.current_pin.is_empty());
        assert!(pin_form.new_pin.is_empty());
        assert!(pin_form.confirm_pin.is_empty());
        assert!(pin_form.error.is_none());

        let mut sec_form = super::AccountSecurityFormState {
            current_password: "old-password".into(),
            new_password: "new-password".into(),
            confirm_password: "new-password".into(),
            revoke_other_sessions: false,
            delete_password: "delete-secret".into(),
            sessions: vec![],
            sessions_loading: false,
            sessions_loaded: true,
            busy: false,
            error: Some("Invalid password".into()),
        };
        sec_form.clear_secrets();
        assert!(sec_form.current_password.is_empty());
        assert!(sec_form.new_password.is_empty());
        assert!(sec_form.confirm_password.is_empty());
        assert!(sec_form.delete_password.is_empty());
        assert!(sec_form.error.is_none());
        assert!(sec_form.sessions_loaded);
        assert!(!sec_form.revoke_other_sessions);
    }

    #[test]
    fn frame_metrics_tracks_late_frames_and_syncs_native_telemetry() {
        let mut metrics = FrameMetrics::default();
        let t0 = Instant::now();
        let drops = DropCounts::default();
        metrics.record_frame_at_with_target(t0, drops, 24.0);
        metrics.record_frame_at_with_target(t0 + Duration::from_millis(42), drops, 24.0);
        assert_eq!(metrics.late_frames, 0);
        assert_eq!(metrics.recent_late_frames, 0);

        metrics.record_frame_at_with_target(t0 + Duration::from_millis(120), drops, 24.0);
        assert_eq!(metrics.late_frames, 1);
        assert_eq!(metrics.recent_late_frames, 1);

        let native = wayland_video::NativeFrameTelemetry {
            presented_frames: 120,
            presented_fps: 23.98,
            frame_ms_avg: 41.7,
            frame_ms_max: 42.1,
            late_frames_recent: 2,
            late_frames_total: 5,
            first_frame_ready: true,
        };
        let stats = player::PlayerStats {
            mpv_vo_drops: 1,
            ..Default::default()
        };
        metrics.sync_from_native(native, &stats, false);
        assert!(!metrics.measuring());
        assert_eq!(metrics.presented_frames, 120);
        assert!((metrics.presented_fps - 23.98).abs() < 0.001);
        assert_eq!(metrics.recent_late_frames, 2);
        assert_eq!(metrics.late_frames, 5);
    }

    #[test]
    fn classify_message_for_notify_separates_cadence_events() {
        use super::{Message, PlaybackMsgNotifyKind, classify_message_for_notify};

        assert_eq!(
            classify_message_for_notify(&Message::Playback(1, player::Event::Progress(1.0, 10.0))),
            PlaybackMsgNotifyKind::TelemetryOrHud
        );
        assert_eq!(
            classify_message_for_notify(&Message::Playback(
                1,
                player::Event::Stats(player::PlayerStats::default())
            )),
            PlaybackMsgNotifyKind::TelemetryOrHud
        );
        assert_eq!(
            classify_message_for_notify(&Message::Playback(1, player::Event::VideoReady)),
            PlaybackMsgNotifyKind::AlwaysNotify
        );
        assert_eq!(
            classify_message_for_notify(&Message::DiscordStatus(super::discord::Status::Disabled)),
            PlaybackMsgNotifyKind::BackgroundQuiet
        );
        assert_eq!(
            classify_message_for_notify(&Message::SkipSegments(1, vec![])),
            PlaybackMsgNotifyKind::AlwaysNotify
        );
        assert_eq!(
            classify_message_for_notify(&Message::SaveError("err".into())),
            PlaybackMsgNotifyKind::AlwaysNotify
        );
        assert_eq!(
            classify_message_for_notify(&Message::Mpris(super::mpris::MprisCommand::Pause)),
            PlaybackMsgNotifyKind::AlwaysNotify
        );
    }

    #[test]
    fn resolve_mpris_command_maps_playback_controls_and_validates_bounds() {
        use super::{Entry, Meta, MprisAction, mpris, resolve_mpris_command};
        use mpris::MprisCommand;

        let entry = Entry {
            meta: Meta {
                id: "tt123".into(),
                kind: "series".into(),
                name: "Show".into(),
                ..Default::default()
            },
            video_id: "tt123:1:1".into(),
            position: 30.0,
            duration: 600.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        };
        let track_id = mpris::track_id_for_entry(&entry);
        let state = player::PlaybackState::default();

        assert_eq!(
            resolve_mpris_command(MprisCommand::Pause, None, false, &state),
            MprisAction::None
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::Play, None, false, &state),
            MprisAction::None
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::PlayPause, None, false, &state),
            MprisAction::None
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::Stop, None, true, &state),
            MprisAction::Stop
        );

        assert_eq!(
            resolve_mpris_command(MprisCommand::Pause, Some(&entry), false, &state),
            MprisAction::Control(player::Control::SetPause(true))
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::Play, Some(&entry), false, &state),
            MprisAction::Control(player::Control::SetPause(false))
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::PlayPause, Some(&entry), false, &state),
            MprisAction::Control(player::Control::Pause)
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::Stop, Some(&entry), false, &state),
            MprisAction::Stop
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::Next, Some(&entry), false, &state),
            MprisAction::NextEpisode
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::Previous, Some(&entry), false, &state),
            MprisAction::PreviousEpisode
        );
        assert_eq!(
            resolve_mpris_command(
                MprisCommand::Seek { offset_secs: -15.0 },
                Some(&entry),
                false,
                &state,
            ),
            MprisAction::Control(player::Control::SeekRelative(-15.0))
        );

        assert_eq!(
            resolve_mpris_command(
                MprisCommand::SetPosition {
                    track_id: track_id.clone(),
                    position_secs: 120.0,
                },
                Some(&entry),
                false,
                &state,
            ),
            MprisAction::Control(player::Control::SeekAbsolute(120.0))
        );
        assert_eq!(
            resolve_mpris_command(
                MprisCommand::SetPosition {
                    track_id: "/org/lumenfin/track/wrong".into(),
                    position_secs: 120.0,
                },
                Some(&entry),
                false,
                &state,
            ),
            MprisAction::None
        );
        assert_eq!(
            resolve_mpris_command(
                MprisCommand::SetPosition {
                    track_id: track_id.clone(),
                    position_secs: -1.0,
                },
                Some(&entry),
                false,
                &state,
            ),
            MprisAction::None
        );
        assert_eq!(
            resolve_mpris_command(
                MprisCommand::SetPosition {
                    track_id,
                    position_secs: 601.0,
                },
                Some(&entry),
                false,
                &state,
            ),
            MprisAction::None
        );

        let muted_state = player::PlaybackState {
            muted: true,
            volume: 40.0,
            ..Default::default()
        };
        assert_eq!(
            resolve_mpris_command(
                MprisCommand::SetVolume(0.75),
                Some(&entry),
                false,
                &muted_state
            ),
            MprisAction::Controls(vec![
                player::Control::SetMute(false),
                player::Control::SetVolume(75.0),
            ])
        );
        assert_eq!(
            resolve_mpris_command(
                MprisCommand::SetVolume(0.0),
                Some(&entry),
                false,
                &muted_state
            ),
            MprisAction::Control(player::Control::SetVolume(0.0))
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::SetVolume(-0.5), Some(&entry), false, &state),
            MprisAction::Control(player::Control::SetVolume(0.0))
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::SetVolume(2.0), Some(&entry), false, &state),
            MprisAction::Control(player::Control::SetVolume(store::VOLUME_MAX))
        );

        assert_eq!(
            resolve_mpris_command(MprisCommand::SetRate(0.0), Some(&entry), false, &state),
            MprisAction::Control(player::Control::SetPause(true))
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::SetRate(-1.0), Some(&entry), false, &state),
            MprisAction::Control(player::Control::SetPause(true))
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::SetRate(1.5), Some(&entry), false, &state),
            MprisAction::SetSpeed(1.5)
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::SetRate(f64::NAN), Some(&entry), false, &state),
            MprisAction::None
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::Raise, None, false, &state),
            MprisAction::Raise
        );
        assert_eq!(
            resolve_mpris_command(MprisCommand::Quit, None, false, &state),
            MprisAction::Quit
        );
    }

    #[test]
    fn should_notify_for_receive_notifies_when_active_skip_changes_with_hidden_hud() {
        use super::{PlaybackMsgNotifyKind, ReceiveNotifyCheck, should_notify_for_receive};

        for (native_video_ready, has_frame) in [(true, false), (false, true)] {
            let quiet = ReceiveNotifyCheck {
                kind: PlaybackMsgNotifyKind::TelemetryOrHud,
                toast_changed: false,
                playing_changed: false,
                native_ready_changed: false,
                active_skip_changed: false,
                playing: true,
                external_player: false,
                paused: false,
                native_video_ready,
                has_frame,
                hud_needs_telemetry: false,
            };
            assert!(!should_notify_for_receive(quiet));

            let skip_toggled = ReceiveNotifyCheck {
                kind: PlaybackMsgNotifyKind::TelemetryOrHud,
                toast_changed: false,
                playing_changed: false,
                native_ready_changed: false,
                active_skip_changed: true,
                playing: true,
                external_player: false,
                paused: false,
                native_video_ready,
                has_frame,
                hud_needs_telemetry: false,
            };
            assert!(should_notify_for_receive(skip_toggled));
        }
    }

    #[test]
    fn in_player_view_stays_active_during_pending_episode_transition() {
        use super::is_in_player_view;

        assert!(is_in_player_view(false, true, false));
        assert!(is_in_player_view(false, false, true));
        assert!(is_in_player_view(false, true, true));
        assert!(!is_in_player_view(false, false, false));
        assert!(!is_in_player_view(true, true, false));
        assert!(!is_in_player_view(true, false, true));
    }

    #[test]
    fn pick_fallback_stream_prefers_provider_and_skips_external() {
        use super::{Stream, pick_fallback_stream};

        let make_stream = |label: &str, external: bool| Stream {
            binge_group: None,
            name: label.into(),
            description: String::new(),
            label: label.into(),
            url: url::Url::parse("https://example.com/video.mp4").unwrap(),
            external,
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };

        let sources = vec![
            (0, make_stream("ext-0", true)),
            (0, make_stream("ok-0", false)),
            (1, make_stream("ext-1", true)),
            (1, make_stream("ok-1", false)),
        ];

        let preferred = pick_fallback_stream(&sources, Some(1)).unwrap();
        assert_eq!(preferred.0, 1);
        assert_eq!(preferred.1.label, "ok-1");

        let fallback_any = pick_fallback_stream(&sources, Some(2)).unwrap();
        assert_eq!(fallback_any.0, 0);
        assert_eq!(fallback_any.1.label, "ok-0");

        let no_pref = pick_fallback_stream(&sources, None).unwrap();
        assert_eq!(no_pref.0, 0);
        assert_eq!(no_pref.1.label, "ok-0");

        let only_external = vec![(0, make_stream("ext-only", true))];
        assert!(pick_fallback_stream(&only_external, Some(0)).is_none());
        assert!(pick_fallback_stream(&[], None).is_none());
    }

    #[test]
    fn resolve_continue_watching_resume_handles_saved_local_fallback_and_unwatched_priority() {
        use super::{
            Addon, ContinueWatchingResumePlan, ContinueWatchingTarget, Entry, Meta,
            resolve_continue_watching_resume,
        };
        use crate::store::SavedStream;
        use std::time::{SystemTime, UNIX_EPOCH};

        let provider_url = url::Url::parse("https://addon.example/manifest.json").unwrap();
        let addon = Addon {
            name: "Provider".into(),
            version: None,
            description: None,
            logo: None,
            url: provider_url.clone(),
            catalogs: vec![],
            resources: vec![],
            types: vec![],
            configurable: false,
        };
        let stream_url = url::Url::parse("https://cdn.example/video.mkv").unwrap();
        let saved_with_binge = SavedStream {
            url: stream_url.clone(),
            name: "1080p".into(),
            description: "WEB-DL".into(),
            label: "1080p WEB-DL".into(),
            binge_group: Some("binge-1".into()),
            headers: Default::default(),
            provider_url: Some(provider_url.clone()),
        };

        let series_meta = Meta {
            id: "tt100".into(),
            kind: "series".into(),
            name: "Show".into(),
            ..Default::default()
        };
        let target = ContinueWatchingTarget {
            kind: "series".into(),
            id: "tt100".into(),
            video_id: "tt100:1:2".into(),
        };

        assert!(matches!(
            resolve_continue_watching_resume(&[], std::slice::from_ref(&addon), &target),
            ContinueWatchingResumePlan::MissingEntry
        ));

        let watched_entry = Entry {
            meta: series_meta.clone(),
            video_id: "tt100:1:2".into(),
            position: 2400.0,
            duration: 2400.0,
            watched: true,
            times_watched: 1,
            last_stream: None,
            updated_at: 100,
        };
        let unwatched_entry = Entry {
            meta: series_meta.clone(),
            video_id: "tt100:1:2".into(),
            position: 420.0,
            duration: 2400.0,
            watched: false,
            times_watched: 0,
            last_stream: Some(saved_with_binge.clone()),
            updated_at: 200,
        };
        match resolve_continue_watching_resume(
            &[watched_entry, unwatched_entry],
            std::slice::from_ref(&addon),
            &target,
        ) {
            ContinueWatchingResumePlan::StartSavedStream {
                video_id,
                stream,
                provider_url: got_provider,
                autoplay_group,
                ..
            } => {
                assert_eq!(video_id, "tt100:1:2");
                assert_eq!(stream.url, stream_url);
                assert_eq!(got_provider, Some(provider_url.clone()));
                assert_eq!(autoplay_group, Some((0, "binge-1".into())));
            }
            other => panic!("expected StartSavedStream, got {other:?}"),
        }

        let entry_unmatched_addon = Entry {
            meta: series_meta.clone(),
            video_id: "tt100:1:2".into(),
            position: 100.0,
            duration: 2400.0,
            watched: false,
            times_watched: 0,
            last_stream: Some(saved_with_binge.clone()),
            updated_at: 200,
        };
        match resolve_continue_watching_resume(&[entry_unmatched_addon], &[], &target) {
            ContinueWatchingResumePlan::StartSavedStream { autoplay_group, .. } => {
                assert_eq!(autoplay_group, None);
            }
            other => panic!("expected StartSavedStream, got {other:?}"),
        }

        let no_stream_entry = Entry {
            meta: series_meta.clone(),
            video_id: "tt100:1:2".into(),
            position: 100.0,
            duration: 2400.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 200,
        };
        match resolve_continue_watching_resume(&[no_stream_entry], &[addon], &target) {
            ContinueWatchingResumePlan::FallbackToDetails { meta, video_id } => {
                assert_eq!(meta.id, "tt100");
                assert_eq!(video_id, "tt100:1:2");
            }
            other => panic!("expected FallbackToDetails, got {other:?}"),
        }

        let missing_path = std::env::temp_dir().join(format!(
            "lumenfin_missing_cw_test_{}.mkv",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let local_target = ContinueWatchingTarget {
            kind: "local".into(),
            id: "local-1".into(),
            video_id: "local-1".into(),
        };
        let missing_local = Entry {
            meta: Meta {
                id: "local-1".into(),
                kind: "local".into(),
                name: "Local Clip".into(),
                local: Some(missing_path.clone()),
                ..Default::default()
            },
            video_id: "local-1".into(),
            position: 30.0,
            duration: 300.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 300,
        };
        assert!(matches!(
            resolve_continue_watching_resume(&[missing_local], &[], &local_target),
            ContinueWatchingResumePlan::MissingLocalFile
        ));

        let existing_path = std::env::temp_dir().join(format!(
            "lumenfin_existing_cw_test_{}_{}.mkv",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&existing_path, b"test").unwrap();

        let existing_local_no_saved = Entry {
            meta: Meta {
                id: "local-1".into(),
                kind: "local".into(),
                name: "Local Clip".into(),
                local: Some(existing_path.clone()),
                ..Default::default()
            },
            video_id: "local-1".into(),
            position: 30.0,
            duration: 300.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 300,
        };
        match resolve_continue_watching_resume(&[existing_local_no_saved], &[], &local_target) {
            ContinueWatchingResumePlan::StartLocalFile {
                video_id, stream, ..
            } => {
                assert_eq!(video_id, "local-1");
                assert_eq!(stream.name, "Local file");
                assert_eq!(stream.label, "Local Clip");
                assert_eq!(
                    stream.url,
                    url::Url::from_file_path(&existing_path).unwrap()
                );
            }
            other => panic!("expected StartLocalFile, got {other:?}"),
        }

        let existing_local_with_saved = Entry {
            meta: Meta {
                id: "local-1".into(),
                kind: "local".into(),
                name: "Local Clip".into(),
                local: Some(existing_path.clone()),
                ..Default::default()
            },
            video_id: "local-1".into(),
            position: 30.0,
            duration: 300.0,
            watched: false,
            times_watched: 0,
            last_stream: Some(saved_with_binge),
            updated_at: 300,
        };
        match resolve_continue_watching_resume(&[existing_local_with_saved], &[], &local_target) {
            ContinueWatchingResumePlan::StartSavedStream {
                stream,
                autoplay_group,
                ..
            } => {
                assert_eq!(stream.url, stream_url);
                assert_eq!(autoplay_group, None);
            }
            other => panic!("expected StartSavedStream for local file, got {other:?}"),
        }

        let _ = std::fs::remove_file(&existing_path);
    }

    #[test]
    fn should_hydrate_playing_meta_checks_slim_episodic_and_local_metadata() {
        use super::{Meta, should_hydrate_playing_meta};
        use crate::addon::Video;
        use std::path::PathBuf;

        let slim_series = Meta {
            id: "tt123".into(),
            kind: "series".into(),
            name: "Series".into(),
            ..Default::default()
        };
        assert!(should_hydrate_playing_meta(&slim_series, "tt123:1:1"));

        let slim_anime = Meta {
            id: "kitsu:1".into(),
            kind: "anime".into(),
            name: "Anime".into(),
            ..Default::default()
        };
        assert!(should_hydrate_playing_meta(&slim_anime, "kitsu:1"));

        let populated_series = Meta {
            videos: vec![Video {
                id: "tt123:1:1".into(),
                season: 1,
                episode: 1,
                ..Default::default()
            }],
            ..slim_series.clone()
        };
        assert!(!should_hydrate_playing_meta(&populated_series, "tt123:1:1"));

        let movie = Meta {
            id: "tt999".into(),
            kind: "movie".into(),
            name: "Movie".into(),
            ..Default::default()
        };
        assert!(!should_hydrate_playing_meta(&movie, "tt999"));
        assert!(should_hydrate_playing_meta(&movie, "tt999:1:2"));

        let local_series = Meta {
            local: Some(PathBuf::from("/tmp/show.mkv")),
            ..slim_series
        };
        assert!(!should_hydrate_playing_meta(&local_series, "tt123:1:1"));
    }

    #[test]
    fn metahub_stale_404_retry_url_handles_cache_headers_and_hosts() {
        use super::{
            METAHUB_CACHE_BUST_BUCKET_SECS, METAHUB_STALE_404_MIN_AGE_SECS,
            metahub_stale_404_retry_url,
        };
        use reqwest::StatusCode;

        let ep_url = "https://episodes.metahub.space/tt1234567/1/2/w780.jpg";
        let img_url = "https://images.metahub.space/background/medium/tt1234567/img";
        let now = METAHUB_CACHE_BUST_BUCKET_SECS * 10 + 42;

        assert_eq!(
            metahub_stale_404_retry_url(
                ep_url,
                StatusCode::NOT_FOUND,
                Some("HIT"),
                Some(METAHUB_STALE_404_MIN_AGE_SECS),
                now,
            ),
            Some(format!("{ep_url}?r=10"))
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                img_url,
                StatusCode::NOT_FOUND,
                Some(" hit "),
                Some(METAHUB_STALE_404_MIN_AGE_SECS + 500),
                METAHUB_CACHE_BUST_BUCKET_SECS - 1,
            ),
            Some(format!("{img_url}?r=0"))
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                img_url,
                StatusCode::NOT_FOUND,
                Some("HIT"),
                Some(METAHUB_STALE_404_MIN_AGE_SECS),
                METAHUB_CACHE_BUST_BUCKET_SECS,
            ),
            Some(format!("{img_url}?r=1"))
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                ep_url,
                StatusCode::NOT_FOUND,
                Some("HIT"),
                Some(METAHUB_STALE_404_MIN_AGE_SECS - 1),
                now,
            ),
            None
        );
        assert_eq!(
            metahub_stale_404_retry_url(ep_url, StatusCode::NOT_FOUND, Some("HIT"), None, now),
            None
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                ep_url,
                StatusCode::NOT_FOUND,
                Some("MISS"),
                Some(METAHUB_STALE_404_MIN_AGE_SECS),
                now,
            ),
            None
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                ep_url,
                StatusCode::NOT_FOUND,
                None,
                Some(METAHUB_STALE_404_MIN_AGE_SECS),
                now,
            ),
            None
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                ep_url,
                StatusCode::OK,
                Some("HIT"),
                Some(METAHUB_STALE_404_MIN_AGE_SECS),
                now,
            ),
            None
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                "https://episodes.metahub.space/tt1234567/1/2/w780.jpg?r=9",
                StatusCode::NOT_FOUND,
                Some("HIT"),
                Some(METAHUB_STALE_404_MIN_AGE_SECS),
                now,
            ),
            None
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                "http://episodes.metahub.space/tt1234567/1/2/w780.jpg",
                StatusCode::NOT_FOUND,
                Some("HIT"),
                Some(METAHUB_STALE_404_MIN_AGE_SECS),
                now,
            ),
            None
        );
        assert_eq!(
            metahub_stale_404_retry_url(
                "https://cdn.example.com/tt1234567/1/2/w780.jpg",
                StatusCode::NOT_FOUND,
                Some("HIT"),
                Some(METAHUB_STALE_404_MIN_AGE_SECS),
                now,
            ),
            None
        );
    }

    #[test]
    fn art_chain_resolution_advances_through_fallbacks_and_retries_primary() {
        use super::{
            ART_NOT_FOUND_RETRY_COOLDOWN, ART_RETRY_COOLDOWN, ArtEntry, loaded_art_url_in_chain,
            next_art_url_in_chain,
        };
        use gpui::RenderImage;
        use std::collections::HashMap;
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        let make_img = || {
            Arc::new(RenderImage::new([image::Frame::new(
                image::RgbaImage::new(1, 1),
            )]))
        };

        let empty = String::new();
        let ep = "https://episodes.metahub.space/tt1/1/1/w780.jpg".to_owned();
        let bg = "https://images.metahub.space/background/medium/tt1/img".to_owned();
        let poster = "https://images.metahub.space/poster/medium/tt1/img".to_owned();
        let chain = [
            None,
            Some(&empty),
            Some(&ep),
            Some(&ep),
            Some(&bg),
            Some(&poster),
        ];

        let mut art: HashMap<String, ArtEntry> = HashMap::new();
        assert_eq!(next_art_url_in_chain(&art, &chain), Some(ep.as_str()));
        assert_eq!(loaded_art_url_in_chain(&art, &chain), None);

        art.insert(ep.clone(), ArtEntry::Pending);
        assert_eq!(next_art_url_in_chain(&art, &chain), None);
        assert_eq!(loaded_art_url_in_chain(&art, &chain), None);

        art.insert(bg.clone(), ArtEntry::Loaded(make_img()));
        assert_eq!(next_art_url_in_chain(&art, &chain), None);
        assert_eq!(loaded_art_url_in_chain(&art, &chain), Some(bg.as_str()));

        art.remove(&bg);
        art.insert(
            ep.clone(),
            ArtEntry::Failed {
                at: Instant::now(),
                retry_after: ART_NOT_FOUND_RETRY_COOLDOWN,
            },
        );
        assert_eq!(next_art_url_in_chain(&art, &chain), Some(bg.as_str()));
        assert_eq!(loaded_art_url_in_chain(&art, &chain), None);

        art.insert(
            bg.clone(),
            ArtEntry::Failed {
                at: Instant::now(),
                retry_after: ART_RETRY_COOLDOWN,
            },
        );
        assert_eq!(next_art_url_in_chain(&art, &chain), Some(poster.as_str()));

        art.insert(poster.clone(), ArtEntry::Loaded(make_img()));
        assert_eq!(next_art_url_in_chain(&art, &chain), None);
        assert_eq!(loaded_art_url_in_chain(&art, &chain), Some(poster.as_str()));

        art.insert(
            ep.clone(),
            ArtEntry::Failed {
                at: Instant::now() - Duration::from_secs(60),
                retry_after: ART_RETRY_COOLDOWN,
            },
        );
        assert_eq!(next_art_url_in_chain(&art, &chain), Some(ep.as_str()));
        assert_eq!(loaded_art_url_in_chain(&art, &chain), Some(poster.as_str()));

        art.insert(ep.clone(), ArtEntry::Loaded(make_img()));
        assert_eq!(next_art_url_in_chain(&art, &chain), None);
        assert_eq!(loaded_art_url_in_chain(&art, &chain), Some(ep.as_str()));
    }

    #[test]
    fn enrich_stored_meta_updates_library_and_history_preserving_entry_state() {
        use super::{Data, Entry, Meta, enrich_stored_meta};
        use crate::addon::Video;
        use crate::store::SavedStream;

        let slim = Meta {
            id: "tt777".into(),
            kind: "series".into(),
            name: "Show".into(),
            ..Default::default()
        };
        let other_kind = Meta {
            id: "tt777".into(),
            kind: "movie".into(),
            name: "Movie".into(),
            ..Default::default()
        };
        let fresh = Meta {
            id: "tt777".into(),
            kind: "series".into(),
            name: "Show".into(),
            background: Some("https://images.metahub.space/background/medium/tt777/img".into()),
            poster: Some("https://images.metahub.space/poster/medium/tt777/img".into()),
            videos: vec![Video {
                id: "tt777:1:3".into(),
                title: "Episode 3".into(),
                season: 1,
                episode: 3,
                thumbnail: Some("https://episodes.metahub.space/tt777/1/3/w780.jpg".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let saved_stream = SavedStream {
            url: url::Url::parse("https://cdn.example.com/ep3.mkv").unwrap(),
            name: "1080p".into(),
            description: String::new(),
            label: "Show S01E03".into(),
            binge_group: Some("group-1".into()),
            headers: Default::default(),
            provider_url: None,
        };

        let mut data = Data {
            history: vec![
                Entry {
                    meta: slim.clone(),
                    video_id: "tt777:1:3".into(),
                    position: 412.5,
                    duration: 2800.0,
                    watched: false,
                    times_watched: 2,
                    last_stream: Some(saved_stream.clone()),
                    updated_at: 1_700_000_123,
                },
                Entry {
                    meta: other_kind.clone(),
                    video_id: "tt777".into(),
                    position: 100.0,
                    duration: 5000.0,
                    watched: false,
                    times_watched: 0,
                    last_stream: None,
                    updated_at: 1_700_000_000,
                },
            ],
            ..Default::default()
        };
        data.add_to_list(crate::store::LIST_FOLLOWING, slim, 1_700_000_000);
        data.add_to_list(
            crate::store::LIST_WATCH_LATER,
            other_kind.clone(),
            1_700_000_001,
        );

        assert!(enrich_stored_meta(&mut data, &fresh));
        assert_eq!(data.saved_meta("series", "tt777"), Some(&fresh));
        assert_eq!(data.saved_meta("movie", "tt777"), Some(&other_kind));
        assert!(data.history[0].meta == fresh);
        assert_eq!(data.history[0].video_id, "tt777:1:3");
        assert_eq!(data.history[0].position, 412.5);
        assert_eq!(data.history[0].duration, 2800.0);
        assert!(!data.history[0].watched);
        assert_eq!(data.history[0].times_watched, 2);
        assert_eq!(data.history[0].last_stream, Some(saved_stream));
        assert_eq!(data.history[0].updated_at, 1_700_000_123);
        assert!(data.history[1].meta == other_kind);
        assert!(!enrich_stored_meta(&mut data, &fresh));
    }

    #[test]
    fn entry_needs_watched_meta_hydration_covers_all_cases() {
        use super::{Entry, Meta, entry_needs_watched_meta_hydration};
        use std::path::PathBuf;

        let make_entry = |meta: Meta, watched: bool| Entry {
            video_id: meta.id.clone(),
            meta,
            position: 0.0,
            duration: 1800.0,
            watched,
            times_watched: 1,
            last_stream: None,
            updated_at: 100,
        };

        let local_entry = make_entry(
            Meta {
                id: "local-1".into(),
                kind: "local".into(),
                local: Some(PathBuf::from("/tmp/movie.mkv")),
                ..Default::default()
            },
            true,
        );
        assert!(!entry_needs_watched_meta_hydration(&local_entry, false));

        let unwatched_slim = make_entry(
            Meta {
                id: "tt1".into(),
                kind: "movie".into(),
                ..Default::default()
            },
            false,
        );
        assert!(!entry_needs_watched_meta_hydration(&unwatched_slim, false));

        let missing_poster = make_entry(
            Meta {
                id: "tt2".into(),
                kind: "movie".into(),
                name: "Movie".into(),
                ..Default::default()
            },
            true,
        );
        assert!(entry_needs_watched_meta_hydration(&missing_poster, false));

        let empty_name = make_entry(
            Meta {
                id: "tt3".into(),
                kind: "movie".into(),
                name: "   ".into(),
                poster: Some("https://img.example/p.jpg".into()),
                ..Default::default()
            },
            true,
        );
        assert!(entry_needs_watched_meta_hydration(&empty_name, false));

        let slim_series = make_entry(
            Meta {
                id: "tt4".into(),
                kind: "series".into(),
                name: "Show".into(),
                poster: Some("https://img.example/s.jpg".into()),
                ..Default::default()
            },
            true,
        );
        assert!(entry_needs_watched_meta_hydration(&slim_series, false));
        assert!(!entry_needs_watched_meta_hydration(&slim_series, true));

        let complete_movie = make_entry(
            Meta {
                id: "tt5".into(),
                kind: "movie".into(),
                name: "Complete".into(),
                poster: Some("https://img.example/c.jpg".into()),
                ..Default::default()
            },
            true,
        );
        assert!(!entry_needs_watched_meta_hydration(&complete_movie, false));
    }

    #[test]
    fn entry_needs_continue_watching_meta_hydration_covers_all_cases() {
        use super::{
            Entry, Meta, entry_needs_continue_watching_meta_hydration, is_richer_meta_for_entry,
        };
        use crate::addon::Video;
        use std::path::PathBuf;

        let make_entry = |meta: Meta, video_id: &str, watched: bool| Entry {
            meta,
            video_id: video_id.into(),
            position: 60.0,
            duration: 1800.0,
            watched,
            times_watched: 0,
            last_stream: None,
            updated_at: 100,
        };

        let watched_slim = make_entry(
            Meta {
                id: "tt1".into(),
                kind: "series".into(),
                ..Default::default()
            },
            "tt1:1:1",
            true,
        );
        assert!(!entry_needs_continue_watching_meta_hydration(&watched_slim));

        let local_entry = make_entry(
            Meta {
                id: "local-1".into(),
                kind: "local".into(),
                local: Some(PathBuf::from("/tmp/ep.mkv")),
                ..Default::default()
            },
            "local-1",
            false,
        );
        assert!(!entry_needs_continue_watching_meta_hydration(&local_entry));

        let movie_no_bg = make_entry(
            Meta {
                id: "tt2".into(),
                kind: "movie".into(),
                ..Default::default()
            },
            "tt2",
            false,
        );
        assert!(entry_needs_continue_watching_meta_hydration(&movie_no_bg));

        let movie_with_bg = make_entry(
            Meta {
                id: "tt2".into(),
                kind: "movie".into(),
                background: Some("https://images.metahub.space/background/medium/tt2/img".into()),
                ..Default::default()
            },
            "tt2",
            false,
        );
        assert!(!entry_needs_continue_watching_meta_hydration(
            &movie_with_bg
        ));

        let series_missing_video = make_entry(
            Meta {
                id: "tt3".into(),
                kind: "series".into(),
                background: Some("https://images.metahub.space/background/medium/tt3/img".into()),
                ..Default::default()
            },
            "tt3:1:2",
            false,
        );
        assert!(entry_needs_continue_watching_meta_hydration(
            &series_missing_video
        ));

        let series_video_without_thumb = make_entry(
            Meta {
                id: "tt3".into(),
                kind: "series".into(),
                background: Some("https://images.metahub.space/background/medium/tt3/img".into()),
                videos: vec![Video {
                    id: "tt3:1:2".into(),
                    season: 1,
                    episode: 2,
                    thumbnail: None,
                    ..Default::default()
                }],
                ..Default::default()
            },
            "tt3:1:2",
            false,
        );
        assert!(entry_needs_continue_watching_meta_hydration(
            &series_video_without_thumb
        ));

        let series_complete = make_entry(
            Meta {
                id: "tt3".into(),
                kind: "series".into(),
                background: Some("https://images.metahub.space/background/medium/tt3/img".into()),
                videos: vec![Video {
                    id: "tt3:1:2".into(),
                    season: 1,
                    episode: 2,
                    thumbnail: Some("https://episodes.metahub.space/tt3/1/2/w780.jpg".into()),
                    ..Default::default()
                }],
                ..Default::default()
            },
            "tt3:1:2",
            false,
        );
        assert!(!entry_needs_continue_watching_meta_hydration(
            &series_complete
        ));

        let episodic_by_video_id = make_entry(
            Meta {
                id: "tt4".into(),
                kind: "movie".into(),
                background: Some("https://images.metahub.space/background/medium/tt4/img".into()),
                ..Default::default()
            },
            "tt4:1:1",
            false,
        );
        assert!(entry_needs_continue_watching_meta_hydration(
            &episodic_by_video_id
        ));

        assert!(is_richer_meta_for_entry(
            &series_complete.meta,
            &series_video_without_thumb
        ));
        assert!(!is_richer_meta_for_entry(
            &series_missing_video.meta,
            &series_video_without_thumb
        ));
    }

    #[test]
    fn navigation_history_roundtrips_back_and_forward_and_clears_forward_on_record() {
        let mut history = NavigationHistory::default();
        let mut current = Screen::new(Page::Board);

        assert!(history.go_back(current.clone()).is_none());
        assert!(history.go_forward(current.clone()).is_none());

        history.record(current);
        current = Screen::new(Page::Discover);

        history.record(current);
        current = Screen::new(Page::Search);
        current.query = "matrix".to_owned();

        history.record(current);
        current = Screen::new(Page::Details);

        current = history.go_back(current).unwrap();
        assert_eq!(current.page, Page::Search);
        assert_eq!(current.query, "matrix");

        current = history.go_back(current).unwrap();
        assert_eq!(current.page, Page::Discover);

        current = history.go_forward(current).unwrap();
        assert_eq!(current.page, Page::Search);
        assert_eq!(current.query, "matrix");

        current = history.go_forward(current).unwrap();
        assert_eq!(current.page, Page::Details);
        assert!(history.go_forward(current.clone()).is_none());

        current = history.go_back(current).unwrap();
        assert_eq!(current.page, Page::Search);

        history.record(current);
        current = Screen::new(Page::Library);
        assert!(history.go_forward(current.clone()).is_none());

        current = history.go_back(current).unwrap();
        assert_eq!(current.page, Page::Search);

        history.clear();
        assert!(history.go_back(current.clone()).is_none());
        assert!(history.go_forward(current).is_none());
    }

    #[test]
    fn navigation_history_preserves_page_scroll_offset_per_screen() {
        let mut history = NavigationHistory::default();
        let mut current = Screen::new(Page::Discover);
        current.page_scroll.set_offset(point(px(0.), px(-420.)));

        history.record(current);
        current = Screen::new(Page::Details);
        assert_eq!(current.page_scroll.offset(), point(px(0.), px(0.)));
        current.page_scroll.set_offset(point(px(0.), px(-180.)));

        current = history.go_back(current).unwrap();
        assert_eq!(current.page, Page::Discover);
        assert_eq!(current.page_scroll.offset(), point(px(0.), px(-420.)));

        current = history.go_forward(current).unwrap();
        assert_eq!(current.page, Page::Details);
        assert_eq!(current.page_scroll.offset(), point(px(0.), px(-180.)));
        current.page_scroll.set_offset(point(px(0.), px(-900.)));

        current = history.go_back(current).unwrap();
        assert_eq!(current.page, Page::Discover);
        assert_eq!(current.page_scroll.offset(), point(px(0.), px(-420.)));
    }

    #[test]
    fn navigation_history_enforces_max_depth() {
        let mut history = NavigationHistory::default();
        for i in 0..(MAX_NAV_HISTORY + 10) {
            let mut screen = Screen::new(Page::Search);
            screen.query = format!("q{i}");
            history.record(screen);
        }
        assert_eq!(history.back_screens().len(), MAX_NAV_HISTORY);
        assert_eq!(history.back_screens()[0].query, "q10");
        assert_eq!(
            history.back_screens().last().unwrap().query,
            format!("q{}", MAX_NAV_HISTORY + 9)
        );
    }

    #[test]
    fn resolve_nav_button_action_handles_lock_player_modal_and_pages() {
        assert_eq!(
            resolve_nav_button_action(NavigationDirection::Back, true, false, false, false, false),
            NavButtonAction::Ignore
        );
        assert_eq!(
            resolve_nav_button_action(
                NavigationDirection::Forward,
                true,
                false,
                false,
                false,
                false
            ),
            NavButtonAction::Ignore
        );

        assert_eq!(
            resolve_nav_button_action(NavigationDirection::Back, false, false, true, false, false),
            NavButtonAction::CancelPendingEpisode
        );
        assert_eq!(
            resolve_nav_button_action(
                NavigationDirection::Forward,
                false,
                false,
                true,
                false,
                false
            ),
            NavButtonAction::Ignore
        );

        assert_eq!(
            resolve_nav_button_action(NavigationDirection::Back, false, false, false, true, false),
            NavButtonAction::StopPlayback
        );
        assert_eq!(
            resolve_nav_button_action(
                NavigationDirection::Forward,
                false,
                false,
                false,
                true,
                false
            ),
            NavButtonAction::Ignore
        );

        assert_eq!(
            resolve_nav_button_action(NavigationDirection::Back, false, true, false, true, false),
            NavButtonAction::GoBack
        );
        assert_eq!(
            resolve_nav_button_action(
                NavigationDirection::Forward,
                false,
                true,
                false,
                true,
                false
            ),
            NavButtonAction::GoForward
        );

        assert_eq!(
            resolve_nav_button_action(NavigationDirection::Back, false, false, false, false, true),
            NavButtonAction::CloseModal
        );
        assert_eq!(
            resolve_nav_button_action(
                NavigationDirection::Forward,
                false,
                false,
                false,
                false,
                true
            ),
            NavButtonAction::Ignore
        );

        assert_eq!(
            resolve_nav_button_action(NavigationDirection::Back, false, false, false, false, false),
            NavButtonAction::GoBack
        );
        assert_eq!(
            resolve_nav_button_action(
                NavigationDirection::Forward,
                false,
                false,
                false,
                false,
                false
            ),
            NavButtonAction::GoForward
        );
    }

    #[test]
    fn update_watch_state_detects_replacement_respects_dismiss_and_retriggers_on_newer_build() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("lumenfin");
        std::fs::write(&exe, b"v1").unwrap();
        let id1 = BinaryIdentity::from_path(&exe).unwrap();

        let mut watch = UpdateWatchState {
            exe_path: Some(exe.clone()),
            initial: Some(id1.clone()),
            detected: None,
            dismissed: None,
        };
        assert!(!watch.banner_visible());
        assert!(!watch.observe(Some(id1)));
        assert!(!watch.banner_visible());

        let staged2 = dir.path().join("lumenfin.v2");
        std::fs::write(&staged2, b"v2-longer").unwrap();
        std::fs::rename(&staged2, &exe).unwrap();
        let id2 = BinaryIdentity::from_path(&exe).unwrap();

        assert!(watch.observe(Some(id2.clone())));
        assert!(watch.banner_visible());
        assert!(!watch.observe(Some(id2)));

        assert!(watch.dismiss());
        assert!(!watch.banner_visible());
        assert!(!watch.dismiss());

        assert!(!watch.observe(None));
        assert!(!watch.banner_visible());

        let staged3 = dir.path().join("lumenfin.v3");
        std::fs::write(&staged3, b"v3-even-longer").unwrap();
        std::fs::rename(&staged3, &exe).unwrap();
        let id3 = BinaryIdentity::from_path(&exe).unwrap();

        assert!(watch.observe(Some(id3)));
        assert!(watch.banner_visible());
    }

    #[test]
    fn pip_geometry_positions_all_corners_above_parent() {
        use super::{PipCorner, compute_pip_video_geometry_from_dims};
        let br = compute_pip_video_geometry_from_dims(
            1280.0,
            820.0,
            2.0,
            0.0,
            1.0,
            PipCorner::BottomRight,
        );
        assert!(br.above);
        assert_eq!(br.logical_width, 384);
        assert_eq!(br.logical_height, 216);
        assert_eq!(br.physical_width, 768);
        assert_eq!(br.physical_height, 432);
        assert_eq!(br.x, 1280 - 20 - 384);
        assert_eq!(br.y, 820 - 20 - (216 + 44));

        let tl =
            compute_pip_video_geometry_from_dims(1280.0, 820.0, 1.0, 0.0, 1.0, PipCorner::TopLeft);
        assert!(tl.above);
        assert_eq!(tl.x, 20);
        assert_eq!(tl.y, 76);

        let mut corner = PipCorner::BottomRight;
        for _ in 0..4 {
            corner = corner.next();
        }
        assert_eq!(corner, PipCorner::BottomRight);
    }

    #[test]
    fn auto_prefetch_details_video_targets_only_remote_movies() {
        use super::{Meta, addon::Video, auto_prefetch_details_video};
        use std::path::PathBuf;

        let remote_movie = Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Default::default()
        };
        assert_eq!(
            auto_prefetch_details_video(&remote_movie).as_deref(),
            Some("tt0133093")
        );

        let remote_movie_with_default_video = Meta {
            id: "tt0133093".into(),
            kind: "Movie".into(),
            name: "The Matrix".into(),
            default_video: Some("tt0133093:alt".into()),
            ..Default::default()
        };
        assert_eq!(
            auto_prefetch_details_video(&remote_movie_with_default_video).as_deref(),
            Some("tt0133093:alt")
        );

        let empty_series = Meta {
            id: "tt0944947".into(),
            kind: "series".into(),
            name: "Example Series".into(),
            ..Default::default()
        };
        assert_eq!(auto_prefetch_details_video(&empty_series), None);

        let populated_series = Meta {
            id: "tt0944947".into(),
            kind: "series".into(),
            name: "Example Series".into(),
            videos: vec![Video {
                id: "tt0944947:1:1".into(),
                season: 1,
                episode: 1,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(auto_prefetch_details_video(&populated_series), None);

        let movie_with_videos = Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "Anthology".into(),
            videos: vec![Video {
                id: "tt0133093:1:1".into(),
                season: 1,
                episode: 1,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(auto_prefetch_details_video(&movie_with_videos), None);

        let anime = Meta {
            id: "kitsu:1".into(),
            kind: "anime".into(),
            name: "Example Anime".into(),
            ..Default::default()
        };
        assert_eq!(auto_prefetch_details_video(&anime), None);

        let local_movie = Meta {
            id: "local:matrix".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            local: Some(PathBuf::from("/movies/matrix.mkv")),
            ..Default::default()
        };
        assert_eq!(auto_prefetch_details_video(&local_movie), None);

        let empty_id_movie = Meta {
            id: String::new(),
            kind: "movie".into(),
            name: "Nameless".into(),
            ..Default::default()
        };
        assert_eq!(auto_prefetch_details_video(&empty_id_movie), None);
    }

    #[test]
    fn watchlist_view_resolution_falls_back_on_missing_list_or_empty_local_files() {
        use super::{
            LibrarySort, Meta, Page, Screen, WatchlistView, resolve_watchlist_view,
            store::Data,
        };
        use std::path::PathBuf;

        let mut data = Data::default();
        assert_eq!(LibrarySort::default(), LibrarySort::LastAdded);
        let screen = Screen::new(Page::Library);
        assert_eq!(screen.watchlist_view, WatchlistView::WatchLater);
        assert_eq!(screen.library_sort, LibrarySort::LastAdded);
        assert_eq!(
            LibrarySort::available_for(&WatchlistView::WatchLater),
            &[
                LibrarySort::LastAdded,
                LibrarySort::Name,
                LibrarySort::NameReverse,
            ]
        );
        assert_eq!(
            LibrarySort::available_for(&WatchlistView::Following),
            &LibrarySort::ALL
        );
        assert_eq!(
            LibrarySort::available_for(&WatchlistView::Watched),
            &[
                LibrarySort::LastWatched,
                LibrarySort::Name,
                LibrarySort::NameReverse,
            ]
        );
        assert_eq!(
            LibrarySort::LastAdded.resolve_for(&WatchlistView::Watched),
            LibrarySort::LastWatched
        );
        assert_eq!(
            LibrarySort::Watched.resolve_for(&WatchlistView::Watched),
            LibrarySort::LastWatched
        );
        assert_eq!(
            LibrarySort::NotWatched.resolve_for(&WatchlistView::Watched),
            LibrarySort::LastWatched
        );
        assert_eq!(
            LibrarySort::Name.resolve_for(&WatchlistView::Watched),
            LibrarySort::Name
        );
        assert_eq!(
            LibrarySort::NameReverse.resolve_for(&WatchlistView::Watched),
            LibrarySort::NameReverse
        );
        assert_eq!(
            LibrarySort::Watched.resolve_for(&WatchlistView::WatchLater),
            LibrarySort::LastAdded
        );
        assert_eq!(
            LibrarySort::NotWatched.resolve_for(&WatchlistView::WatchLater),
            LibrarySort::LastAdded
        );
        assert_eq!(
            LibrarySort::LastWatched.resolve_for(&WatchlistView::WatchLater),
            LibrarySort::LastAdded
        );
        assert_eq!(
            LibrarySort::Watched.resolve_for(&WatchlistView::Favorites),
            LibrarySort::Watched
        );
        assert_eq!(
            resolve_watchlist_view(&data, &WatchlistView::Watched),
            WatchlistView::Watched
        );
        assert!(LibrarySort::Watched.is_watch_filter());
        assert!(LibrarySort::NotWatched.is_watch_filter());
        assert!(!LibrarySort::LastWatched.is_watch_filter());

        assert_eq!(
            resolve_watchlist_view(&data, &WatchlistView::LocalFiles),
            WatchlistView::WatchLater
        );
        assert_eq!(
            resolve_watchlist_view(&data, &WatchlistView::Custom("list_missing".into())),
            WatchlistView::WatchLater
        );

        let list = data.create_custom_list("Sci-Fi", 1_000).unwrap();
        assert_eq!(
            resolve_watchlist_view(&data, &WatchlistView::Custom(list.id.clone())),
            WatchlistView::Custom(list.id.clone())
        );

        data.delete_custom_list(&list.id, 2_000);
        assert_eq!(
            resolve_watchlist_view(&data, &WatchlistView::Custom(list.id)),
            WatchlistView::WatchLater
        );

        data.add_local_file(Meta {
            id: "file:///tmp/movie.mkv".into(),
            kind: "local".into(),
            name: "movie.mkv".into(),
            local: Some(PathBuf::from("/tmp/movie.mkv")),
            ..Default::default()
        });
        assert_eq!(
            resolve_watchlist_view(&data, &WatchlistView::LocalFiles),
            WatchlistView::LocalFiles
        );
    }

    #[test]
    fn create_list_modal_action_validates_and_attaches_meta() {
        use super::{Meta, store::Data, submit_create_list_action};

        let mut data = Data::default();
        assert!(submit_create_list_action(&mut data, "   ", None, 1_000).is_err());
        assert!(submit_create_list_action(&mut data, "Watch Later", None, 1_000).is_err());

        let movie = Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Default::default()
        };
        let (list, attached) =
            submit_create_list_action(&mut data, "  Weekend Movies ", Some(movie.clone()), 2_000)
                .unwrap();
        assert_eq!(list.name, "Weekend Movies");
        assert!(attached);
        assert!(data.is_in_list(&list.id, "movie", "tt0133093"));

        assert!(submit_create_list_action(&mut data, "weekend movies", None, 3_000).is_err());
    }

    #[test]
    fn apply_playback_watch_completion_marks_once_without_double_incrementing() {
        use super::{AutoWatchState, Data, Entry, Meta, apply_playback_watch_completion};

        let mut data = Data::default();
        let meta = Meta {
            id: "tt0944947".into(),
            kind: "series".into(),
            name: "Game of Thrones".into(),
            ..Default::default()
        };
        let mut entry = Entry {
            meta,
            video_id: "tt0944947:1:1".into(),
            position: 1200.0,
            duration: 2640.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        };
        let mut auto_watch = AutoWatchState::Armed;

        assert!(!apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            false,
            false
        ));
        assert!(!entry.watched);
        assert_eq!(auto_watch, AutoWatchState::Armed);

        entry.position = 2400.0;
        assert!(apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            false,
            false
        ));
        assert!(entry.watched);
        assert_eq!(auto_watch, AutoWatchState::Marked);
        data.record(entry.clone());
        entry.times_watched = data.history[0].times_watched;
        assert_eq!(entry.times_watched, 1);

        entry.position = 2500.0;
        assert!(!apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            false,
            false
        ));
        data.record(entry.clone());
        entry.times_watched = data.history[0].times_watched;
        assert_eq!(entry.times_watched, 1);

        entry.position = entry.duration;
        assert!(!apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            false,
            true
        ));
        data.record(entry);
        assert_eq!(data.history[0].times_watched, 1);
        assert!(data.history[0].watched);
    }

    #[test]
    fn apply_playback_watch_completion_respects_suppressed_state() {
        use super::{AutoWatchState, Entry, Meta, apply_playback_watch_completion};

        let meta = Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Default::default()
        };
        let mut entry = Entry {
            meta,
            video_id: "tt0133093".into(),
            position: 6900.0,
            duration: 7200.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        };
        let mut auto_watch = AutoWatchState::Suppressed;

        assert!(!apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            false,
            false
        ));
        assert!(!entry.watched);
        assert_eq!(auto_watch, AutoWatchState::Suppressed);

        assert!(!apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            true,
            false
        ));
        assert!(!entry.watched);
        assert_eq!(auto_watch, AutoWatchState::Suppressed);

        assert!(!apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            false,
            true
        ));
        assert!(!entry.watched);
        assert_eq!(auto_watch, AutoWatchState::Suppressed);
    }

    #[test]
    fn apply_playback_watch_completion_marks_watched_on_next_episode_advance() {
        use super::{AutoWatchState, Entry, Meta, apply_playback_watch_completion};

        let meta = Meta {
            id: "tt0944947".into(),
            kind: "series".into(),
            name: "Game of Thrones".into(),
            ..Default::default()
        };
        let mut entry = Entry {
            meta,
            video_id: "tt0944947:1:1".into(),
            position: 2260.0,
            duration: 2640.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        };
        let mut auto_watch = AutoWatchState::Armed;

        assert!(!apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            false,
            false
        ));
        assert!(!entry.watched);

        assert!(apply_playback_watch_completion(
            &mut entry,
            &mut auto_watch,
            true,
            false
        ));
        assert!(entry.watched);
        assert_eq!(auto_watch, AutoWatchState::Marked);
    }

    #[test]
    fn is_advancing_to_next_episode_checks_adjacent_same_show_episodes() {
        use super::{Entry, Meta, addon::Video, is_advancing_to_next_episode};

        let videos = vec![
            Video {
                id: "tt0944947:1:1".into(),
                season: 1,
                episode: 1,
                ..Default::default()
            },
            Video {
                id: "tt0944947:1:2".into(),
                season: 1,
                episode: 2,
                ..Default::default()
            },
            Video {
                id: "tt0944947:1:3".into(),
                season: 1,
                episode: 3,
                ..Default::default()
            },
        ];
        let show = Meta {
            id: "tt0944947".into(),
            kind: "series".into(),
            name: "Game of Thrones".into(),
            videos: videos.clone(),
            ..Default::default()
        };
        let other_show = Meta {
            id: "tt0903747".into(),
            kind: "series".into(),
            name: "Breaking Bad".into(),
            videos,
            ..Default::default()
        };
        let playing = Entry {
            meta: show.clone(),
            video_id: "tt0944947:1:1".into(),
            position: 2260.0,
            duration: 2640.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        };

        assert!(is_advancing_to_next_episode(
            &playing,
            &show,
            "tt0944947:1:2"
        ));
        assert!(!is_advancing_to_next_episode(
            &playing,
            &show,
            "tt0944947:1:3"
        ));
        assert!(!is_advancing_to_next_episode(
            &playing,
            &show,
            "tt0944947:1:1"
        ));
        assert!(!is_advancing_to_next_episode(
            &playing,
            &other_show,
            "tt0944947:1:2"
        ));
    }
}
