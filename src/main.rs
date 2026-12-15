mod account;
mod addon;
mod calendar;
mod engine;
mod player;
mod server;
mod store;
mod ui;

use addon::{Addon, Catalog, Meta, Stream, Subtitle};
use async_channel::Sender;
use chrono::Datelike;
use gpui::{prelude::*, *};
use std::{
    collections::{HashMap, VecDeque},
    io::Read,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use store::{Data, Entry};

pub const CINEMA: &str = "https://v3-cinemeta.strem.io/manifest.json";
pub const APP_ID: &str = "lumenfin";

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
    Intro,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LibrarySort {
    #[default]
    LastWatched,
    Name,
    NameReverse,
    TimesWatched,
    NotWatched,
    Watched,
    LastAdded,
}

impl LibrarySort {
    pub const ALL: [Self; 7] = [
        Self::LastWatched,
        Self::Name,
        Self::NameReverse,
        Self::TimesWatched,
        Self::NotWatched,
        Self::Watched,
        Self::LastAdded,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LastWatched => "Last Watched",
            Self::Name => "Name",
            Self::NameReverse => "Name Z–A",
            Self::TimesWatched => "Times Watched",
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
    Content,
    Player,
    Integrations,
    Device,
    Streaming,
    ManageProfiles,
    Shortcuts,
    Help,
}

impl SettingsSection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Interface => "Interface",
            Self::Content => "Content",
            Self::Player => "Player",
            Self::Integrations => "Integrations",
            Self::Device => "Playback & App",
            Self::Streaming => "Streaming",
            Self::ManageProfiles => "Manage Profiles",
            Self::Shortcuts => "Shortcuts",
            Self::Help => "Help & About",
        }
    }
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
    DetailsSeason,
    DetailsAddon,
    CardMenu(String),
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
    NotImplemented {
        feature: String,
        detail: String,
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

#[derive(Default)]
pub struct FrameMetrics {
    pub presented_frames: u64,
    pub presented_fps: f64,
    pub frame_ms_avg: f64,
    pub frame_ms_max: f64,
    last_frame_at: Option<Instant>,
    window_times: VecDeque<Instant>,
    recent_deltas_ms: VecDeque<f64>,
}

impl FrameMetrics {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn record_frame(&mut self) {
        let now = Instant::now();
        self.presented_frames += 1;
        if let Some(prev) = self.last_frame_at {
            let dt = now.duration_since(prev).as_secs_f64() * 1000.0;
            self.recent_deltas_ms.push_back(dt);
            while self.recent_deltas_ms.len() > 60 {
                self.recent_deltas_ms.pop_front();
            }
            let sum: f64 = self.recent_deltas_ms.iter().sum();
            self.frame_ms_avg = sum / self.recent_deltas_ms.len() as f64;
            self.frame_ms_max = self
                .recent_deltas_ms
                .iter()
                .copied()
                .fold(0.0_f64, f64::max);
        }
        self.last_frame_at = Some(now);
        self.window_times.push_back(now);
        while let Some(front) = self.window_times.front() {
            if now.duration_since(*front) > Duration::from_secs(1) {
                self.window_times.pop_front();
            } else {
                break;
            }
        }
        self.presented_fps = self.window_times.len() as f64;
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
    pub shelves: Vec<Shelf>,
    pub query: String,
    pub genre: String,
    pub discover_type: String,
    pub discover_selected: usize,
    pub discover_epg_mode: bool,
    pub spotlight_index: usize,
    pub spotlight_paused: bool,
    pub title: Option<Arc<Meta>>,
    pub season: u32,
    pub video: String,
    pub episode_search: String,
    pub description_expanded: bool,
    pub sources: Vec<(usize, Stream)>,
    pub details_addon_filter: Option<usize>,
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
    pub downloads_filter: u8,
    pub intro_login_mode: bool,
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
            shelves: vec![],
            query: String::new(),
            genre: String::new(),
            discover_type: "movie".into(),
            discover_selected: 0,
            discover_epg_mode: false,
            spotlight_index: 0,
            spotlight_paused: false,
            title: None,
            season: 1,
            video: String::new(),
            episode_search: String::new(),
            description_expanded: false,
            sources: vec![],
            details_addon_filter: None,
            library_type: None,
            library_sort: LibrarySort::LastWatched,
            calendar_year: today.year(),
            calendar_month: today.month(),
            calendar_selected_day: today.day(),
            addons_catalog: AddonsCatalog::Installed,
            addons_type: None,
            addons_filter: String::new(),
            settings_section: SettingsSection::Interface,
            settings_search: String::new(),
            downloads_filter: 0,
            intro_login_mode: true,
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

pub enum Message {
    CalendarLoaded(u64, Vec<(String, Vec<addon::Video>)>),
    Link(Result<account::Link, String>),
    Login(Result<account::Account, String>),
    Download(Result<Vec<account::Record>, String>),
    Upload(Result<usize, String>),
    Devices(u64, Result<Vec<server::Device>, String>),
    EngineReady(Result<Arc<engine::StreamingEngine>, String>),
    EngineStats(engine::EngineStats),
    CacheCleared(Result<(), String>),
    Cast(u64, Result<(), String>),
    Directory(u64, Result<Vec<addon::Listing>, String>),
    Installed(Result<Addon, String>, bool),
    Shelf(u64, usize, Result<Vec<Meta>, String>),
    Details(u64, Result<Box<Meta>, String>),
    Sources(u64, usize, Result<Vec<Stream>, String>),
    Subs(u64, Result<Vec<Subtitle>, String>),
    Playback(player::Event),
    Art(String, Option<Arc<Image>>),
}

pub struct Session {
    pub data: Data,
    pub link: Option<account::Link>,
    pub syncing: bool,
    pub calendar_loading: bool,
    pub calendar_fetched: bool,
    calendar_generation: u64,
    calendar_fetched_series: Vec<String>,
    pub screen: Screen,
    pub back: Vec<Screen>,
    pub generation: u64,
    pub streams_generation: u64,
    pub focus: FocusHandle,
    pub tx: Sender<Message>,
    pub art_tx: Sender<String>,
    pub art: HashMap<String, Option<Arc<Image>>>,
    pub status: String,
    pub toast: Option<String>,
    pub installing: bool,
    pub playing: Option<Entry>,
    pub playing_stream_url: Option<String>,
    pub playing_stream_label: Option<String>,
    pub frame: Option<Arc<RenderImage>>,
    pub frames: player::VideoSink,
    pub controls: Option<std::sync::mpsc::Sender<player::Control>>,
    pub playback_state: player::PlaybackState,
    pub player_stats: player::PlayerStats,
    pub frame_metrics: FrameMetrics,
    pub player_menu: PlayerMenu,
    pub player_stats_open: bool,
    pub player_time_remaining: bool,
    pub next_episode_dismissed_for: Option<String>,
    pub input: String,
    pub addon_url_input: String,
    pub active_input: ActiveInput,
    pub dropdown: Dropdown,
    pub modal: Modal,
    pub server_online: Option<bool>,
    pub engine: Option<Arc<engine::StreamingEngine>>,
    pub engine_stats: engine::EngineStats,
    pub read_only: bool,
    opened_at: Instant,
    awaiting_initial_maximize: bool,
    window_save_dirty: bool,
    window_save_gen: u64,
}

fn fetch_art(client: &reqwest::blocking::Client, src: &str) -> Option<Arc<Image>> {
    let response = client.get(src).send().ok()?.error_for_status().ok()?;
    let mut bytes = vec![];
    response.take(8_000_001).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 8_000_000 {
        return None;
    }
    let format = match bytes.as_slice() {
        [255, 216, ..] => ImageFormat::Jpeg,
        [137, 80, 78, 71, ..] => ImageFormat::Png,
        [82, 73, 70, 70, ..] => ImageFormat::Webp,
        _ => return None,
    };
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

impl Session {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, rx) = async_channel::unbounded();
        let (frames, video) = async_channel::bounded::<image::RgbaImage>(1);
        cx.spawn(async move |this, cx| {
            while let Ok(buffer) = video.recv().await {
                if this
                    .update(cx, |s, cx| {
                        if s.playing.is_none() {
                            return;
                        }
                        s.frame_metrics.record_frame();
                        let frame = Arc::new(RenderImage::new([image::Frame::new(buffer)]));
                        if let Some(old) = s.frame.replace(frame) {
                            cx.drop_image(old, None)
                        }
                        cx.notify()
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let (art_tx, requests) = async_channel::unbounded::<String>();
        for _ in 0..8 {
            let requests = requests.clone();
            let sender = tx.clone();
            thread::spawn(move || {
                let Ok(client) = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(14))
                    .build()
                else {
                    return;
                };
                while let Ok(url) = requests.recv_blocking() {
                    let image = fetch_art(&client, &url);
                    if sender.send_blocking(Message::Art(url, image)).is_err() {
                        break;
                    }
                }
            });
        }
        cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                if this
                    .update(cx, |s, cx| {
                        s.receive(msg);
                        if s.playing.is_none()
                            && let Some(old) = s.frame.take()
                        {
                            cx.drop_image(old, None)
                        }
                        cx.notify()
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let (mut data, status, read_only) = match Data::load() {
            Ok(data) => (data, String::new(), false),
            Err(e) => (Data::default(), e, true),
        };
        data.ui_scale = store::clamp_ui_scale(data.ui_scale);
        data.window = data.window.sanitized();
        data.player_prefs = data.player_prefs.sanitized();
        if data.seek_seconds <= 0 {
            data.seek_seconds = 10;
        }
        let awaiting_initial_maximize = data.window.maximized;
        window.set_rem_size(px(16.0 * f32::from(data.ui_scale) / 100.0));
        let show_stats_default = data.show_player_stats;
        let mut s = Self {
            data,
            link: None,
            syncing: false,
            calendar_loading: false,
            calendar_fetched: false,
            calendar_generation: 0,
            calendar_fetched_series: vec![],
            screen: Screen::new(Page::Board),
            back: vec![],
            generation: 0,
            streams_generation: 0,
            focus,
            tx,
            art_tx,
            art: HashMap::new(),
            status,
            toast: None,
            installing: false,
            playing: None,
            playing_stream_url: None,
            playing_stream_label: None,
            frame: None,
            frames,
            controls: None,
            playback_state: player::PlaybackState::default(),
            player_stats: player::PlayerStats::default(),
            frame_metrics: FrameMetrics::default(),
            player_menu: PlayerMenu::None,
            player_stats_open: show_stats_default,
            player_time_remaining: false,
            next_episode_dismissed_for: None,
            input: String::new(),
            addon_url_input: String::new(),
            active_input: ActiveInput::None,
            dropdown: Dropdown::None,
            modal: Modal::None,
            server_online: None,
            engine: None,
            engine_stats: engine::EngineStats::default(),
            read_only,
            opened_at: Instant::now(),
            awaiting_initial_maximize,
            window_save_dirty: false,
            window_save_gen: 0,
        };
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
                            cx.notify();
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
                            s.save();
                        }
                    });
                })
                .detach();
            }
        })
        .detach();
        s.start_engine();
        if !s.read_only && s.data.addons.is_empty() {
            s.install(CINEMA.into(), true)
        } else if !s.read_only {
            s.navigate(Page::Board)
        }
        s
    }

    pub fn start_engine(&mut self) {
        if let Some(eng) = self.engine.clone() {
            self.task(move || Message::EngineStats(eng.stats()));
            return;
        }
        let profile = self.data.torrent_profile;
        let cache_gb = self.data.cache_size_gb;
        let cache_dir = engine::default_cache_dir();
        self.server_online = None;
        self.task(move || {
            Message::EngineReady(engine::StreamingEngine::start(cache_dir, profile, cache_gb))
        });
    }

    pub fn set_torrent_profile(&mut self, profile: store::TorrentProfile) {
        if self.data.torrent_profile != profile {
            self.data.torrent_profile = profile;
            self.save();
        }
        if let Some(eng) = &self.engine {
            eng.set_profile(profile);
        }
        self.show_toast(format!("Torrent profile: {}", profile.label()));
    }

    pub fn set_cache_size_gb(&mut self, cache_size_gb: Option<u32>) {
        if self.data.cache_size_gb != cache_size_gb {
            self.data.cache_size_gb = cache_size_gb;
            self.save();
        }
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
        let Some(eng) = self.engine.clone() else {
            self.show_toast("Built-in streaming engine is not running.");
            return;
        };
        self.task(move || Message::CacheCleared(eng.clear_cache()));
    }

    pub fn shutdown_engine(&mut self) {
        if let Some(eng) = self.engine.take() {
            eng.shutdown();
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
        if self.data.ui_scale != clamped {
            self.data.ui_scale = clamped;
            self.save();
        }
        self.show_toast(format!("Zoom: {clamped}%"));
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
        self.toast = Some(msg.into());
    }

    pub fn show_not_implemented(&mut self, feature: impl Into<String>, detail: impl Into<String>) {
        self.modal = Modal::NotImplemented {
            feature: feature.into(),
            detail: detail.into(),
        };
    }

    pub fn close_modal(&mut self) {
        self.modal = Modal::None;
        if self.active_input == ActiveInput::AddAddonUrl {
            self.active_input = ActiveInput::None;
        }
    }

    pub fn send_control(&self, control: player::Control) {
        if let Some(tx) = &self.controls {
            let _ = tx.send(control);
        }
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

    pub fn set_playback_speed(&mut self, speed: f64) {
        let live_speed = if speed.is_finite() {
            speed.clamp(0.1, 4.0)
        } else {
            store::PLAYBACK_SPEED_DEFAULT
        };
        let persisted = live_speed.clamp(store::PLAYBACK_SPEED_MIN, store::PLAYBACK_SPEED_MAX);
        self.data.player_prefs.playback_speed = persisted;
        self.playback_state.speed = live_speed;
        self.send_control(player::Control::SetSpeed(live_speed));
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

    pub fn next_episode_countdown<'a>(&self, entry: &'a Entry) -> Option<(&'a addon::Video, u64)> {
        let countdown_secs = self.data.player_prefs.next_video_countdown_secs;
        if !self.data.autoplay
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

    pub fn save(&mut self) {
        if self.read_only {
            self.status = "Could not load your profile. Changes are temporary.".into()
        } else if let Err(e) = self.data.save() {
            self.status = e
        }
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
            prompt: Some("Add media to library".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                for path in paths {
                    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                        continue;
                    };
                    if ![
                        "mkv", "mp4", "webm", "avi", "m4v", "mov", "ts", "mpg", "mpeg", "wmv",
                        "flv", "ogv", "m2ts",
                    ]
                    .contains(&ext.to_lowercase().as_str())
                    {
                        s.show_toast("Skipped a file with an unsupported extension.");
                        continue;
                    }
                    let Ok(url) = url::Url::from_file_path(&path) else {
                        continue;
                    };
                    let Some(name) = path.file_name() else {
                        continue;
                    };
                    let meta = Meta {
                        id: url.to_string(),
                        kind: "local".into(),
                        name: name.to_string_lossy().into_owned(),
                        local: Some(path),
                        ..Default::default()
                    };
                    s.data.library.retain(|m| m.id != meta.id);
                    s.data.library.insert(0, meta);
                }
                s.save();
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
        self.status = "Checking the add-on manifest…".into();
        self.task(move || Message::Installed(Addon::install(url.trim()), initial));
    }

    pub fn fetch_calendar(&mut self, force: bool) {
        if self.calendar_loading && !force {
            return;
        }
        let mut series_ids: Vec<String> = self
            .data
            .library
            .iter()
            .filter(|m| m.kind == "series" && m.local.is_none())
            .map(|m| m.id.clone())
            .collect();
        series_ids.sort();
        series_ids.dedup();
        if series_ids.is_empty() {
            if force {
                self.show_toast("Save a series in your library first.");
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
        let library = self.data.library.clone();
        let addons = self.data.addons.clone();
        self.task(move || {
            Message::CalendarLoaded(g, calendar::fetch_library_series_metas(&library, &addons))
        });
    }

    pub fn refresh_calendar(&mut self) {
        self.calendar_fetched = false;
        self.fetch_calendar(true);
    }

    pub fn open_calendar_episode(
        &mut self,
        meta: Meta,
        video_id: String,
        season: u32,
        cx: &mut Context<Self>,
    ) {
        self.details(meta);
        self.screen.season = season;
        if let Some(arc) = self.screen.title.clone() {
            self.fetch_streams(arc, video_id);
        }
        cx.notify();
    }

    pub fn export_calendar_ics(&mut self, cx: &mut Context<Self>) {
        let today = chrono::Local::now().date_naive();
        let episodes = calendar::collect_export_episodes(
            &self.data.library,
            &self.data.history,
            self.screen.calendar_year,
            self.screen.calendar_month.clamp(1, 12),
            today,
        );
        if episodes.is_empty() {
            self.show_toast("No episodes to export yet. Refresh your series first.");
            cx.notify();
            return;
        }
        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
            self.show_toast("Could not locate your Downloads or Home directory.");
            cx.notify();
            return;
        };
        let path = dir.join("lumenfin-calendar.ics");
        let ics = calendar::build_ics(&episodes);
        match std::fs::write(&path, ics) {
            Ok(()) => {
                let count = episodes.len();
                self.show_toast(format!(
                    "Exported {count} episode{} to {}",
                    if count == 1 { "" } else { "s" },
                    path.display()
                ));
            }
            Err(err) => {
                self.show_toast(format!("Failed to export calendar: {err}"));
            }
        }
        cx.notify();
    }

    pub fn play_direct_url(&mut self, raw: &str) {
        let trimmed = raw.trim();
        let (url, label) = if trimmed.starts_with("magnet:") {
            let Some(eng) = &self.engine else {
                self.show_toast(
                    "Built-in streaming engine is still starting. Try again in a moment.",
                );
                return;
            };
            match eng.resolve_magnet(trimmed) {
                Ok(stream_url) => (stream_url, "Magnet Torrent".to_owned()),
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
            (url, title)
        };
        let meta = Meta {
            id: url.to_string(),
            kind: "other".into(),
            name: label,
            ..Default::default()
        };
        self.screen.title = Some(Arc::new(meta.clone()));
        self.screen.video = meta.id;
        self.play(Stream {
            binge_group: None,
            name: "Direct URL".into(),
            description: url.to_string(),
            label: url.to_string(),
            url,
            external: false,
            headers: Default::default(),
            subtitles: vec![],
        });
    }

    fn receive(&mut self, msg: Message) {
        match msg {
            Message::EngineReady(result) => match result {
                Ok(eng) => {
                    self.engine_stats = eng.stats();
                    self.engine = Some(eng);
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
            },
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
            Message::CalendarLoaded(g, results) if g == self.calendar_generation => {
                self.calendar_loading = false;
                self.calendar_fetched = true;
                let mut count = 0usize;
                for (id, videos) in results {
                    if let Some(old) = self
                        .data
                        .library
                        .iter_mut()
                        .find(|old| old.kind == "series" && old.id == id)
                    {
                        old.videos = videos;
                        count += 1;
                    }
                }
                self.save();
                if count > 0 {
                    self.show_toast(format!(
                        "Updated calendar for {count} show{}.",
                        if count == 1 { "" } else { "s" }
                    ));
                } else {
                    self.show_toast("No series schedule updates found.");
                }
            }
            Message::Link(result) => {
                self.syncing = false;
                match result {
                    Ok(link) => {
                        self.link = Some(link);
                        self.status.clear()
                    }
                    Err(e) => self.show_toast(e),
                }
            }
            Message::Login(result) => {
                self.syncing = false;
                match result {
                    Ok(account) => {
                        self.link = None;
                        self.data.account = Some(account);
                        self.show_toast("Stremio account linked.");
                        self.save()
                    }
                    Err(e) => self.show_toast(e),
                }
            }
            Message::Download(result) => {
                self.syncing = false;
                match result {
                    Ok(records) => {
                        let (titles, history) = account::merge(&mut self.data, records);
                        self.calendar_fetched = false;
                        self.show_toast(format!(
                            "Imported {titles} titles and {history} history entries."
                        ));
                        self.save()
                    }
                    Err(e) => self.show_toast(e),
                }
            }
            Message::Upload(result) => {
                self.syncing = false;
                let msg = match result {
                    Ok(count) => format!("Sent {count} new titles to Stremio."),
                    Err(e) => e,
                };
                self.show_toast(msg);
            }
            Message::Devices(g, result) if self.generation == g => match result {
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
            Message::Cast(g, result) if self.generation == g => {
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
                        let name = addon.name.clone();
                        self.data.install(addon);
                        self.back.clear();
                        if initial && self.screen.page == Page::Board {
                            self.navigate(Page::Board)
                        }
                        if !initial {
                            self.show_toast(format!("Installed {name}"));
                        }
                        self.save();
                    }
                    Err(e) => self.show_toast(e),
                }
            }
            Message::Art(url, image) => {
                self.art.insert(url, image);
            }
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
                            row.more = row.items.len() > before;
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
                        let last = self.data.history.iter().find(|e| e.meta.id == m.id);
                        let target_video =
                            (!self.screen.video.is_empty()).then_some(self.screen.video.as_str());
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
                        for saved in &mut self.data.library {
                            if saved.id == m.id && saved.kind == m.kind {
                                *saved = m.clone()
                            }
                        }
                        let arc = Arc::new(m);
                        let is_movie = arc.videos.is_empty();
                        let default_vid = arc.video_id().to_owned();
                        self.screen.title = Some(arc.clone());
                        self.save();
                        // Stremio 1:1 behavior: movies automatically fetch streams inside Details right panel.
                        if is_movie
                            && self.screen.video.is_empty()
                            && self.screen.sources.is_empty()
                        {
                            self.fetch_streams(arc, default_vid);
                        }
                    }
                    Err(e) => self.screen.errors.push(e),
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
                        self.screen
                            .sources
                            .extend(streams.into_iter().map(|s| (provider, s)));
                        self.start_selected()
                    }
                    Err(e) => self
                        .screen
                        .errors
                        .push(format!("{} · {e}", self.data.addons[provider].name)),
                }
            }
            Message::Subs(g, res) if g == self.streams_generation => {
                self.screen.waiting_subs = self.screen.waiting_subs.saturating_sub(1);
                match res {
                    Ok(v) => self.screen.subtitles.extend(v),
                    Err(e) => self.screen.errors.push(e),
                }
                self.start_selected();
            }
            Message::Playback(event) => self.playback(event),
            _ => {}
        }
    }

    pub fn reset(&mut self, page: Page) {
        self.generation += 1;
        self.streams_generation += 1;
        self.screen = Screen::new(page);
        self.status.clear();
        self.toast = None;
        self.input.clear();
        self.dropdown = Dropdown::None;
        self.active_input = ActiveInput::None;
        if self.art.len() > 450 {
            self.art.clear()
        }
    }

    pub fn push(&mut self, page: Page) {
        self.back.push(self.screen.clone());
        self.reset(page);
    }

    pub fn previous(&mut self) {
        if let Some(screen) = self.back.pop() {
            self.reset(screen.page);
            self.screen = screen;
            self.input = self.screen.query.clone();
            for i in 0..self.screen.shelves.len() {
                if self.screen.shelves[i].loading {
                    self.load(i)
                }
            }
        } else {
            self.navigate(Page::Board)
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
            self.navigate(Page::Search);
        }
        self.active_input = ActiveInput::Search;
        if !self.data.search_history.is_empty() {
            self.dropdown = Dropdown::SearchDropdown;
        }
    }

    pub fn navigate(&mut self, page: Page) {
        self.back.clear();
        self.reset(page);
        match page {
            Page::Board => {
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
            Page::Search => {
                self.active_input = ActiveInput::Search;
            }
            _ => {}
        }
    }

    pub fn search(&mut self) {
        let query = self.input.trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.data.search_history.retain(|q| q != &query);
        self.data.search_history.insert(0, query.clone());
        self.data.search_history.truncate(12);
        self.save();

        self.navigate(Page::Search);
        self.input = query.clone();
        self.screen.query = query;
        let choices: Vec<_> = self
            .catalogs()
            .filter(|(_, c)| c.search)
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
        self.screen.shelves.push(Shelf {
            addon: i,
            catalog,
            items: vec![],
            error: None,
            loading: true,
            more: true,
        });
        self.load(index)
    }

    pub fn load(&mut self, index: usize) {
        let row = &mut self.screen.shelves[index];
        row.loading = true;
        row.error = None;
        let addon = self.data.addons[row.addon].clone();
        let catalog = row.catalog.clone();
        let skip = row.items.len();
        let g = self.generation;
        let query = self.screen.query.clone();
        let genre = self.screen.genre.clone();
        self.task(move || Message::Shelf(g, index, addon.catalog(&catalog, &query, &genre, skip)));
    }

    pub fn details(&mut self, m: Meta) {
        self.push(Page::Details);
        let arc = Arc::new(m.clone());
        self.screen.title = Some(arc.clone());
        if m.local.is_some() {
            self.screen.video = m.video_id().to_owned();
            return;
        }
        let g = self.generation;
        let addons = self.data.addons.clone();
        self.screen.pending = 1;
        // For movies we can start fetching streams right away if we already have an id.
        if m.kind == "movie" {
            self.fetch_streams(arc, m.video_id().to_owned());
        }
        self.task(move || {
            let mut result = Err("No metadata provider for this title.".into());
            for a in addons.iter().filter(|a| a.supports("meta", &m.kind, &m.id)) {
                result = a.meta(&m.kind, &m.id);
                if result.is_ok() {
                    break;
                }
            }
            Message::Details(g, result.map(Box::new))
        })
    }

    pub fn details_with_episode(&mut self, m: Meta, video_id: String) {
        self.details(m.clone());
        if let Some(arc) = self.screen.title.clone() {
            self.fetch_streams(arc, video_id);
        }
    }

    /// Fetch streams in-place inside `Page::Details` (1:1 Stremio right panel behavior).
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

    pub fn resume(&mut self, meta: Arc<Meta>, video_id: String) {
        let saved = self
            .data
            .history
            .iter()
            .find(|e| e.video_id == video_id && !e.watched && e.last_stream.is_some())
            .or_else(|| {
                self.data
                    .history
                    .iter()
                    .find(|e| e.video_id == video_id && e.last_stream.is_some())
            })
            .and_then(|e| e.last_stream.clone());

        let Some(saved) = saved else {
            self.fetch_streams(meta, video_id);
            self.show_toast("Select a stream once to enable instant Resume.");
            return;
        };

        // If streams for this exact video are already loaded, prefer the fresh matching stream
        // (avoids stale expiring tokens on AIOStreams/Debrid addons).
        if self.screen.video == video_id && !self.screen.sources.is_empty() {
            let candidates: Vec<(usize, &Stream)> =
                self.screen.sources.iter().map(|(p, s)| (*p, s)).collect();
            if let Some(idx) = saved.find_match_index(&candidates, &self.data.addons) {
                let (provider, fresh_stream) = self.screen.sources[idx].clone();
                self.select_stream(provider, fresh_stream);
                return;
            }
        }

        // Otherwise immediately resume the saved stream directly at the saved timestamp.
        self.screen.title = Some(meta);
        self.screen.video = video_id;
        let provider_url = saved.provider_url.clone();
        self.play_with_provider(saved.to_stream(), provider_url);
    }

    pub fn play(&mut self, stream: Stream) {
        self.play_with_provider(stream, None);
    }

    pub fn play_with_provider(&mut self, mut stream: Stream, provider_url: Option<url::Url>) {
        if self.playing.is_some() {
            self.show_toast("Close the current player first.");
            return;
        }
        let Some(meta) = self.screen.title.clone() else {
            return;
        };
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
        let id = if self.screen.video.is_empty() {
            meta.video_id().to_owned()
        } else {
            self.screen.video.clone()
        };
        let (start, prev_duration) = self
            .data
            .history
            .iter()
            .find(|e| e.video_id == id && !e.watched)
            .map_or((0., 0.), |e| (e.position, e.duration));
        let entry = Entry {
            meta: (*meta).clone(),
            video_id: id,
            position: start,
            duration: prev_duration,
            watched: false,
            last_stream: Some(saved_stream),
        };
        // Persist last_stream immediately so Resume & "Last used" work even after brief playback.
        self.data.record(entry.clone());
        self.save();
        let prefs = self.data.player_prefs.sanitized();
        self.playing = Some(entry);
        self.playing_stream_url = Some(stream.url.to_string());
        self.playing_stream_label = Some(stream.label.clone());
        self.next_episode_dismissed_for = None;
        self.playback_state = player::PlaybackState {
            speed: prefs.playback_speed,
            sub_scale: prefs.mpv_sub_scale(),
            ..Default::default()
        };
        self.player_stats = player::PlayerStats {
            render_mode: if self.data.external_player {
                "External mpv".into()
            } else {
                "Embedded SW Pipe".into()
            },
            ..Default::default()
        };
        self.frame_metrics.reset();
        self.player_menu = PlayerMenu::None;
        self.player_stats_open = self.data.show_player_stats;
        stream.subtitles.extend(self.screen.subtitles.clone());
        let config = player::PlaybackConfig {
            language: self.data.language.clone(),
            prefs,
        };
        let tx = self.tx.clone();
        self.status.clear();
        self.toast = None;
        let (control, rx) = std::sync::mpsc::channel();
        self.controls = Some(control);
        let video = (!self.data.external_player).then(|| self.frames.clone());
        thread::spawn(move || {
            player::play(stream, start, config, video, rx, |e| {
                let _ = tx.send_blocking(Message::Playback(e));
            })
        });
    }

    pub fn play_next_episode(&mut self) {
        let Some(current) = self.playing.as_ref() else {
            return;
        };
        let Some(next) = current
            .meta
            .videos
            .windows(2)
            .find(|v| v[0].id == current.video_id)
            .map(|v| (Arc::new(current.meta.clone()), v[1].id.clone()))
        else {
            self.show_toast("No next episode available.");
            return;
        };
        let group = self.screen.autoplay_group.take();
        self.next_episode_dismissed_for = None;
        self.send_control(player::Control::Stop);
        self.playing = None;
        self.controls = None;
        self.fetch_streams(next.0, next.1);
        self.screen.autoplay_group = group;
    }

    fn playback(&mut self, event: player::Event) {
        use player::Event::*;
        match event {
            State(state) => {
                self.playback_state = state;
                return;
            }
            Stats(stats) => {
                self.player_stats = stats;
                return;
            }
            _ => {}
        }
        let dismissed_for = if !matches!(event, Progress(..)) {
            self.controls = None;
            self.player_menu = PlayerMenu::None;
            self.next_episode_dismissed_for.take()
        } else {
            None
        };
        let Some(mut e) = self.playing.take() else {
            return;
        };
        match event {
            Progress(pos, dur) => {
                let save = self
                    .data
                    .history
                    .iter()
                    .find(|h| h.video_id == e.video_id && h.meta.kind == e.meta.kind)
                    .is_none_or(|h| {
                        h.watched
                            || (h.position - pos).abs() >= 5.
                            || (h.duration == 0. && dur > 0.)
                    });
                e.position = pos;
                e.duration = dur;
                self.playing = Some(e.clone());
                if !save {
                    return;
                }
            }
            Ended => {
                e.watched = true;
                e.position = e.duration;
            }
            Stopped => {
                if e.duration == 0. {
                    return;
                }
            }
            Error(err) => {
                self.show_toast(err);
                return;
            }
            State(_) | Stats(_) => unreachable!(),
        }
        if e.watched
            && self.data.autoplay
            && self.screen.video == e.video_id
            && dismissed_for.as_deref() != Some(e.video_id.as_str())
            && let Some(next) = e.meta.videos.windows(2).find(|v| v[0].id == e.video_id)
        {
            let id = next[1].id.clone();
            let group = self.screen.autoplay_group.take();
            self.fetch_streams(Arc::new(e.meta.clone()), id);
            self.screen.autoplay_group = group;
        }
        self.data.record(e);
        self.save();
    }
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

/// Ensures Wayland compositors (KDE Plasma / GNOME / Sway) and X11 docks can resolve
/// our `app_id` ("lumenfin") to the real Lumenfin icon instead of the generic Wayland icon.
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
        "[Desktop Entry]\nType=Application\nName=Lumenfin\nComment=Native Stremio-compatible media player with built-in Rust streaming engine\nExec={exec_cmd}\nIcon={APP_ID}\nTerminal=false\nCategories=AudioVideo;Video;Player;\nStartupNotify=true\nStartupWMClass={APP_ID}\n"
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
    install_desktop_integration();
    gpui_platform::application().run(|cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let initial_window = Data::load()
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
        cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                app_id: Some(APP_ID.into()),
                icon: load_window_icon(),
                ..Default::default()
            },
            |w, cx| {
                w.set_window_title("Lumenfin");
                let entity = cx.new(|cx| Session::new(w, cx));
                let close_entity = entity.downgrade();
                w.on_window_should_close(cx, move |w, cx| {
                    let _ = close_entity.update(cx, |s, _| {
                        s.flush_window_state(w);
                        s.shutdown_engine();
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
