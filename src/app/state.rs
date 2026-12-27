use super::{ArtFetchResult, ArtKey, MAX_NAV_HISTORY};
use crate::{
    addon::{self, Addon, Catalog, Meta, Stream, Subtitle},
    calendar, details_enrichment, discord, downloads, engine, mpris, player, profiles,
    release_notifications, server, skip_segments,
    store::{self, Data},
    sync,
    ui::{self, smooth_scroll::SmoothHandle},
};
use chrono::Datelike;
use gpui::{NavigationDirection, Pixels, Point};
use std::{collections::HashSet, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Board,
    Discover,
    Library,
    ContinueWatching,
    WatchStats,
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
    Rated,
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
    HighestRated,
    LastRated,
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

    pub const RATED: [Self; 4] = [
        Self::HighestRated,
        Self::LastRated,
        Self::Name,
        Self::NameReverse,
    ];

    pub fn available_for(view: &WatchlistView) -> &'static [Self] {
        match view {
            WatchlistView::WatchLater => &Self::WATCH_LATER,
            WatchlistView::Watched => &Self::WATCHED,
            WatchlistView::Rated => &Self::RATED,
            WatchlistView::Following
            | WatchlistView::Favorites
            | WatchlistView::Custom(_)
            | WatchlistView::LocalFiles => &Self::ALL,
        }
    }

    pub fn is_watch_filter(self) -> bool {
        matches!(self, Self::NotWatched | Self::Watched)
    }

    pub fn resolve_for(self, view: &WatchlistView) -> Self {
        let available = Self::available_for(view);
        if available.contains(&self) {
            self
        } else {
            available[0]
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
            Self::HighestRated => "Highest Rated",
            Self::LastRated => "Last Rated",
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
pub enum CardContextMenuTarget {
    ContinueWatching {
        target: ContinueWatchingTarget,
        dismiss_scope: ContinueWatchingDismissScope,
    },
    Watchlist {
        meta: Box<Meta>,
        view: WatchlistView,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardContextMenu {
    pub target: CardContextMenuTarget,
    pub position: Point<Pixels>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SeasonDisplayMode {
    #[default]
    Posters,
    Chips,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsMenu {
    InterfaceLanguage,
    DefaultLanguage,
    SecondarySubtitles,
    SubtitlePreset,
    SubtitleFont,
    OutlineThickness,
    SecondaryAudio,
    VolumeLeveling,
    SkipInterval,
    PlaybackSpeed,
    NextVideoPopup,
    AudioChannels,
    HardwareDecoding,
    CacheLimit,
    TorrentProfile,
    ProfileLockTimeout,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Dropdown {
    #[default]
    None,
    ProfileMenu,
    SearchDropdown,
    DiscoverCatalog,
    DiscoverGenre,
    LibrarySort,
    AddonsType,
    Settings(SettingsMenu),
    DetailsAddon,
    DetailsActions,
    DetailsLists,
    DetailsTrailerCategory,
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
    RateTitle {
        meta: Box<addon::Meta>,
        finished: bool,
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
    pub page_scroll: SmoothHandle,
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
    pub details_episodes_scroll: SmoothHandle,
    pub details_seasons_scroll: SmoothHandle,
    pub details_seasons_auto_scrolled: bool,
    pub details_episodes_auto_scrolled_season: Option<u32>,
    pub details_cast_scroll: SmoothHandle,
    pub details_trailers_scroll: SmoothHandle,
    pub sources: Vec<(usize, Stream)>,
    pub details_addon_filter: Option<usize>,
    pub watchlist_view: WatchlistView,
    pub library_type: Option<String>,
    pub library_sort: LibrarySort,
    pub watch_sort: store::WatchSort,
    pub calendar_year: i32,
    pub calendar_month: u32,
    pub calendar_selected_day: u32,
    pub calendar_side_scroll: SmoothHandle,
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
            page_scroll: SmoothHandle::new(),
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
            details_episodes_scroll: SmoothHandle::new(),
            details_seasons_scroll: SmoothHandle::new(),
            details_seasons_auto_scrolled: false,
            details_episodes_auto_scrolled_season: None,
            details_cast_scroll: SmoothHandle::new(),
            details_trailers_scroll: SmoothHandle::new(),
            sources: vec![],
            details_addon_filter: None,
            watchlist_view: WatchlistView::WatchLater,
            library_type: None,
            library_sort: LibrarySort::default(),
            watch_sort: store::WatchSort::default(),
            calendar_year: today.year(),
            calendar_month: today.month(),
            calendar_selected_day: today.day(),
            calendar_side_scroll: SmoothHandle::new(),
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
pub(super) enum NavButtonAction {
    Ignore,
    CancelPendingEpisode,
    StopPlayback,
    CloseModal,
    GoBack,
    GoForward,
}

pub(super) fn resolve_nav_button_action(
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

pub enum Message {
    CalendarLoaded(u64, calendar::CalendarFetchReport),
    ReleaseAvailabilityLoaded(u64, release_notifications::ReleaseCheckReport),
    SyncAuth(u64, Result<sync::SyncAccount, String>),
    SyncFull(
        u64,
        bool,
        Result<(sync::SyncPullResponse, usize, bool, bool, sync::PushAck), String>,
    ),
    SyncPull(u64, Result<sync::SyncPullResponse, String>),
    SyncPushed(u64, Result<(), String>, sync::PushAck),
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
    SeriesPostersPrefetched(
        String,
        String,
        Option<details_enrichment::DetailsEnrichment>,
    ),
    CertificationPrefetched(String, String, Option<String>),
    PreviewMeta(u64, Option<Box<Meta>>),
    PreviewCast(std::sync::Weak<()>, String, Vec<addon::CastMember>),
    CastPhotosEnriched(u64, String, Vec<addon::CastMember>),
    CertificationEnriched(u64, String, Option<String>),
    PlayingMeta(u64, Result<Box<Meta>, String>),
    HistoryMeta(Box<Meta>),
    Sources(u64, usize, Result<Vec<Stream>, String>),
    Subs(u64, String, Result<Vec<Subtitle>, String>),
    Playback(u64, player::Event),
    SkipSegments(u64, Vec<skip_segments::SkipSegment>),
    DiscordStatus(discord::Status),
    Mpris(mpris::MprisCommand),
    Art(ArtKey, u64, bool, ArtFetchResult),
    SpotlightBackdrop(String, u32, Option<Arc<ui::spotlight::PreparedBackdrop>>),
    SaveError(String),
}

pub(super) enum PendingEngineAction {
    PlayStream {
        meta: Arc<Meta>,
        video_id: String,
        stream: Stream,
        provider_url: Option<url::Url>,
    },
    PlayMagnet(String),
    CastTorrent {
        device: server::Device,
        info_hash: String,
        file_idx: Option<usize>,
        trackers: Vec<String>,
        file_filters: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlaybackMsgNotifyKind {
    TelemetryOrHud,
    BackgroundQuiet,
    DownloadProgress,
    QuietAlways,
    AlwaysNotify,
}

pub(super) fn classify_message_for_notify(msg: &Message) -> PlaybackMsgNotifyKind {
    match msg {
        Message::Playback(_, player::Event::Progress(..) | player::Event::Stats(..))
        | Message::EngineStats(_) => PlaybackMsgNotifyKind::TelemetryOrHud,
        Message::DownloadEvent(downloads::DownloadEvent::Progress { .. }) => {
            PlaybackMsgNotifyKind::DownloadProgress
        }
        Message::SyncPull(_, Ok(pulled)) if pulled.is_empty_delta() => {
            PlaybackMsgNotifyKind::QuietAlways
        }
        Message::SyncPull(_, Err(_)) => PlaybackMsgNotifyKind::QuietAlways,
        Message::SyncPushed(..)
        | Message::DiscordStatus(_)
        | Message::Art(..)
        | Message::SeriesPostersPrefetched(..)
        | Message::CertificationPrefetched(..)
        | Message::HistoryMeta(..) => PlaybackMsgNotifyKind::BackgroundQuiet,
        _ => PlaybackMsgNotifyKind::AlwaysNotify,
    }
}

pub(super) struct ReceiveNotifyCheck {
    pub(super) kind: PlaybackMsgNotifyKind,
    pub(super) toast_changed: bool,
    pub(super) playing_changed: bool,
    pub(super) native_ready_changed: bool,
    pub(super) active_skip_changed: bool,
    pub(super) playing: bool,
    pub(super) external_player: bool,
    pub(super) paused: bool,
    pub(super) native_video_ready: bool,
    pub(super) has_frame: bool,
    pub(super) hud_needs_telemetry: bool,
    pub(super) on_downloads_page: bool,
    pub(super) player_pip: bool,
}

pub(super) fn should_notify_for_receive(check: ReceiveNotifyCheck) -> bool {
    if check.playing_changed
        || check.native_ready_changed
        || check.toast_changed
        || check.active_skip_changed
    {
        return true;
    }
    match check.kind {
        PlaybackMsgNotifyKind::QuietAlways => return false,
        PlaybackMsgNotifyKind::DownloadProgress => {
            return check.on_downloads_page
                && (!check.playing || check.external_player || check.player_pip);
        }
        _ => {}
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
        PlaybackMsgNotifyKind::BackgroundQuiet
        | PlaybackMsgNotifyKind::QuietAlways
        | PlaybackMsgNotifyKind::DownloadProgress => false,
        PlaybackMsgNotifyKind::TelemetryOrHud => {
            check.native_video_ready && check.hud_needs_telemetry
        }
    }
}
