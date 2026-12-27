mod art_cache;
mod downloads;
mod integrations;
mod navigation;
mod playback;
mod playback_types;
mod player_controls;
mod prefetch;
mod profiles;
mod ratings;
mod receive;
mod state;
mod sync;
mod window;

#[cfg(test)]
mod tests_art_meta;
#[cfg(test)]
mod tests_nav;
#[cfg(test)]
mod tests_playback;
#[cfg(test)]
mod tests_resume;
#[cfg(test)]
mod tests_sync;

pub use art_cache::*;
pub use integrations::*;
pub(crate) use navigation::*;
pub use playback_types::*;
use ratings::should_prompt_rating;
pub use state::*;
use sync::*;

use crate::{
    addon::{Meta, Subtitle},
    calendar, discord,
    downloads::DownloadStatus,
    engine, i18n, mpris, player, profiles as user_profiles, release_notifications, skip_segments,
    store::{self, Data, Entry},
    sync as cloud_sync, ui,
};
use async_channel::{Receiver, Sender};
use gpui::{prelude::*, *};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    sync::{Arc, Mutex, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};

pub const CINEMA: &str = "https://v3-cinemeta.strem.io/manifest.json";
pub const APP_ID: &str = "lumenfin";
pub const PLAYER_OVERLAY_IDLE_TIMEOUT: Duration = Duration::from_secs(3);
pub const TOAST_AUTO_DISMISS: Duration = Duration::from_millis(3500);
const VOLUME_SAVE_DEBOUNCE: Duration = Duration::from_millis(350);
const HISTORY_META_SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
const MAX_NAV_HISTORY: usize = 64;
const UPDATE_POLL_INTERVAL: Duration = Duration::from_secs(60);

pub(crate) struct WatchStatsCache {
    data_rev: u64,
    sort: store::WatchSort,
    today: chrono::NaiveDate,
    stats: Arc<store::OwnedWatchStats>,
}

impl WatchStatsCache {
    pub(crate) fn get_or_build(
        slot: &mut Option<Self>,
        data: &Data,
        now: chrono::DateTime<chrono::Local>,
        sort: store::WatchSort,
    ) -> Arc<store::OwnedWatchStats> {
        let data_rev = data.revision();
        let today = now.date_naive();
        if let Some(cached) = slot.as_ref()
            && cached.data_rev == data_rev
            && cached.sort == sort
            && cached.today == today
        {
            return Arc::clone(&cached.stats);
        }
        let stats = Arc::new(store::OwnedWatchStats::build(data, now, sort));
        *slot = Some(Self {
            data_rev,
            sort,
            today,
            stats: Arc::clone(&stats),
        });
        stats
    }
}

pub(crate) struct CalendarCache {
    data_rev: u64,
    year: i32,
    month: u32,
    today: chrono::NaiveDate,
    view: Arc<calendar::CalendarViewData>,
}

impl CalendarCache {
    pub(crate) fn get_or_build(
        slot: &mut Option<Self>,
        data: &Data,
        year: i32,
        month: u32,
        today: chrono::NaiveDate,
    ) -> Arc<calendar::CalendarViewData> {
        let data_rev = data.revision();
        if let Some(cached) = slot.as_ref()
            && cached.data_rev == data_rev
            && cached.year == year
            && cached.month == month
            && cached.today == today
        {
            return Arc::clone(&cached.view);
        }
        let series = data.calendar_series_refs();
        let view = Arc::new(calendar::collect_calendar_view(
            &series,
            &data.history,
            year,
            month,
            today,
            14,
        ));
        *slot = Some(Self {
            data_rev,
            year,
            month,
            today,
            view: Arc::clone(&view),
        });
        view
    }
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
    mpris_last_sync: Option<MprisSyncAnchor>,
    sync_generation: u64,
    last_sync_push_at: Option<Instant>,
    pub calendar_loading: bool,
    pub calendar_fetched: bool,
    calendar_generation: u64,
    calendar_fetched_series: Vec<(String, String)>,
    release_check_generation: u64,
    release_check_in_flight: bool,
    pub screen: Screen,
    pub smooth_scroll: ui::smooth_scroll::SmoothScroll,
    pub nav_history: NavigationHistory,
    pub update_watch: UpdateWatchState,
    pub generation: u64,
    prefetch: prefetch::Prefetch,
    pub streams_generation: u64,
    pub playback_generation: u64,
    pub devices_generation: u64,
    pub cast_generation: u64,
    pub focus: FocusHandle,
    pub tx: Sender<Message>,
    pub(super) art_queue: Arc<ArtQueue>,
    pub(crate) art: ArtCache,
    hydrated_cw_meta: HashSet<(String, String)>,
    hydrated_watched_meta: HashSet<(String, String)>,
    series_posters_requested: HashSet<(String, String)>,
    series_posters_in_flight: HashSet<(String, String)>,
    certifications_requested: HashSet<(String, String)>,
    certifications_in_flight: HashSet<(String, String)>,
    pub status: String,
    pub toast: Option<String>,
    toast_seq: u64,
    toast_armed_seq: u64,
    toast_timer: Option<Task<()>>,
    pub installing: bool,
    pub playing: Option<Entry>,
    pub(crate) playing_auto_watch: AutoWatchState,
    pub(crate) last_playback_progress_at: Option<Instant>,
    pub pending_episode: Option<PendingEpisodeTransition>,
    pub playing_stream_url: Option<String>,
    pub playing_stream_label: Option<String>,
    pub playing_stream_headers: BTreeMap<String, String>,
    pub playing_subtitles: Vec<Subtitle>,
    download_cancels: HashMap<String, Arc<AtomicBool>>,
    download_seq: u64,
    pub frame: Option<Arc<RenderImage>>,
    stale_frames: Vec<Arc<RenderImage>>,
    pub(crate) video_rx: Option<async_channel::Receiver<image::RgbaImage>>,
    pub(crate) video_viewport: Option<(u32, u32)>,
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
    pub(crate) dev_launch: bool,
    pub input: String,
    pub(crate) search_state: ui::search::SearchState,
    pub(crate) spotlight: ui::spotlight::SpotlightState,
    pub(crate) spotlight_view: Entity<ui::spotlight::SpotlightView>,
    pub(crate) board_history_cache: Option<ui::components::BoardHistoryCache>,
    pub addon_url_input: String,
    pub list_name_input: String,
    pub list_modal_error: Option<String>,
    pub rating_hover: Option<store::StarRating>,
    pub active_input: ActiveInput,
    pub dropdown: Dropdown,
    pub card_context_menu: Option<CardContextMenu>,
    pub modal: Modal,
    pub profile_lock: user_profiles::ProfileLockState,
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
    pending_engine_action: Option<PendingEngineAction>,
    profile_inactivity_timer: Option<Task<()>>,
    sync_pull_timer: Option<Task<()>>,
    engine_stats_timer: Option<Task<()>>,
    pub read_only: bool,
    opened_at: Instant,
    awaiting_initial_maximize: bool,
    pub(crate) window_visibility: WindowVisibility,
    pub(crate) window_active: bool,
    window_save_dirty: bool,
    window_save_gen: u64,
    volume_save_dirty: bool,
    volume_save_gen: u64,
    volume_save_timer: Option<Task<()>>,
    history_meta_save_dirty: bool,
    history_meta_save_gen: u64,
    history_meta_save_timer: Option<Task<()>>,
    watch_stats_cache: Option<WatchStatsCache>,
    calendar_cache: Option<CalendarCache>,
    profile_saver: store::ProfileSaver,
    applied_window_bg: WindowBackgroundAppearance,
}

fn normalize_loaded_data(loaded_data: Result<Data, String>) -> (Data, String, bool) {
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
        if matches!(item.status, DownloadStatus::InProgress) {
            item.status = DownloadStatus::Failed("Interrupted when Lumenfin closed.".into());
        }
    }
    if data.seek_seconds <= 0 {
        data.seek_seconds = 10;
    }
    (data, status, read_only)
}

impl Session {
    pub(crate) fn new(
        platform: Rc<dyn Platform>,
        dev_launch: bool,
        loaded_data: Result<Data, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (tx, rx) = async_channel::unbounded();
        let art_queue = art_cache::new_art_queue();
        art_cache::spawn_art_workers(Arc::clone(&art_queue), tx.clone(), cx.svg_renderer());
        Self::spawn_message_loop(rx, cx);

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let (data, status, read_only) = normalize_loaded_data(loaded_data);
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
            .unwrap_or_else(|| cloud_sync::DEFAULT_SYNC_URL.to_owned());
        let has_sync_account = data.sync_account.is_some();
        let wayland_target = wayland_video::WaylandTarget::from_window(window);
        let window_video_geometry = compute_video_geometry(window);
        let save_tx = tx.clone();
        let profile_saver = store::ProfileSaver::new(move |err| {
            let _ = save_tx.send_blocking(Message::SaveError(err));
        });
        let initial_profile_lock =
            user_profiles::ProfileLockState::initial_for(data.active_profile(), Instant::now());
        let session_weak = cx.weak_entity();
        let spotlight_view = cx.new(|_| ui::spotlight::SpotlightView::new(session_weak));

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
            mpris_last_sync: None,
            sync_generation: 0,
            last_sync_push_at: None,
            calendar_loading: false,
            calendar_fetched: false,
            calendar_generation: 0,
            calendar_fetched_series: vec![],
            release_check_generation: 0,
            release_check_in_flight: false,
            screen: Screen::new(Page::Board),
            smooth_scroll: ui::smooth_scroll::SmoothScroll::new(),
            nav_history: NavigationHistory::default(),
            update_watch: UpdateWatchState::capture_current_exe(),
            generation: 0,
            prefetch: Default::default(),
            streams_generation: 0,
            playback_generation: 0,
            devices_generation: 0,
            cast_generation: 0,
            focus,
            tx,
            art_queue,
            art: ArtCache::with_default_budget(),
            hydrated_cw_meta: HashSet::new(),
            hydrated_watched_meta: HashSet::new(),
            series_posters_requested: HashSet::new(),
            series_posters_in_flight: HashSet::new(),
            certifications_requested: HashSet::new(),
            certifications_in_flight: HashSet::new(),
            status,
            toast: None,
            toast_seq: 0,
            toast_armed_seq: 0,
            toast_timer: None,
            installing: false,
            playing: None,
            playing_auto_watch: AutoWatchState::Armed,
            last_playback_progress_at: None,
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
            spotlight_view,
            board_history_cache: None,
            addon_url_input: String::new(),
            list_name_input: String::new(),
            list_modal_error: None,
            rating_hover: None,
            active_input: ActiveInput::None,
            dropdown: Dropdown::None,
            card_context_menu: None,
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
            pending_engine_action: None,
            profile_inactivity_timer: None,
            sync_pull_timer: None,
            engine_stats_timer: None,
            read_only,
            opened_at: Instant::now(),
            awaiting_initial_maximize,
            window_visibility: window.visibility(),
            window_active: true,
            window_save_dirty: false,
            window_save_gen: 0,
            volume_save_dirty: false,
            volume_save_gen: 0,
            volume_save_timer: None,
            history_meta_save_dirty: false,
            history_meta_save_gen: 0,
            history_meta_save_timer: None,
            watch_stats_cache: None,
            calendar_cache: None,
            profile_saver,
            applied_window_bg: WindowBackgroundAppearance::Blurred,
        };
        if has_sync_account {
            s.sync_now(true);
        }
        s.start_background_timers(cx);
        s.sync_background_timers(cx);
        Self::install_window_observers(window, cx);
        s.reconfigure_discord();
        if !s.read_only && s.data.addons.is_empty() {
            s.install(CINEMA.into(), true)
        } else if !s.read_only {
            s.navigate_root(Page::Board)
        }
        s
    }

    fn spawn_message_loop(rx: Receiver<Message>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Ok(first_msg) = rx.recv().await {
                let mut mpris_raise = false;
                let mut mpris_quit = false;
                if this
                    .update(cx, |s, cx| {
                        let vol_gen_before = s.volume_save_gen;
                        let history_meta_gen_before = s.history_meta_save_gen;
                        let toast_seq_before = s.toast_seq;
                        let playing_before = s.playing.is_some();
                        let native_ready_before = s.native_video_ready;
                        let active_skip_before = s.active_skip_segment_id();
                        let mut should_notify = false;
                        let mut pending_history_metas: Vec<Meta> = Vec::new();
                        let flush_history_metas = |s: &mut Self, batch: &mut Vec<Meta>| {
                            if !batch.is_empty() {
                                s.receive_history_metas(batch);
                                batch.clear();
                            }
                        };
                        let mut process = |s: &mut Self, msg: Message| {
                            let mut msg_kind = classify_message_for_notify(&msg);
                            if let Message::SyncPull(g, Ok(pulled)) = &msg
                                && *g == s.sync_generation
                                && pull_requires_save(&s.data, pulled)
                            {
                                msg_kind = PlaybackMsgNotifyKind::AlwaysNotify;
                            }
                            match msg {
                                Message::HistoryMeta(meta) => {
                                    pending_history_metas.push(*meta);
                                }
                                Message::Mpris(mpris::MprisCommand::Raise) => {
                                    flush_history_metas(s, &mut pending_history_metas);
                                    mpris_raise = true;
                                }
                                Message::Mpris(mpris::MprisCommand::Quit) => {
                                    flush_history_metas(s, &mut pending_history_metas);
                                    mpris_quit = true;
                                }
                                other => {
                                    flush_history_metas(s, &mut pending_history_metas);
                                    s.receive(other);
                                }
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
                        flush_history_metas(s, &mut pending_history_metas);
                        if s.volume_save_dirty
                            && (vol_gen_before != s.volume_save_gen
                                || s.volume_save_timer.is_none())
                        {
                            s.schedule_volume_save(cx);
                        }
                        if s.history_meta_save_dirty
                            && (history_meta_gen_before != s.history_meta_save_gen
                                || s.history_meta_save_timer.is_none())
                        {
                            s.schedule_history_meta_save(cx);
                        }
                        if s.playing.is_none() {
                            s.clear_frame();
                        }
                        s.flush_stale_frames(cx);
                        s.sync_background_timers(cx);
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
                        let _ = s.flush_saves();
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
    }

    fn start_background_timers(&self, cx: &mut Context<Self>) {
        if let Some(exe_path) = self
            .update_watch
            .exe_path()
            .map(std::path::Path::to_path_buf)
        {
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
    }

    pub(crate) fn needs_profile_inactivity_timer(&self) -> bool {
        let active = self.data.active_profile();
        !self.profile_lock.is_locked()
            && active.has_pin()
            && active.lock_timeout.duration().is_some()
    }

    pub(crate) fn wants_engine_stats_poll(&self) -> bool {
        self.engine.is_some()
            && ((self.screen.page == Page::Settings
                && matches!(
                    self.screen.settings_section,
                    SettingsSection::Streaming | SettingsSection::Help
                ))
                || (self.playing.is_some() && self.player_stats_open))
    }

    pub(crate) fn sync_background_timers(&mut self, cx: &mut Context<Self>) {
        if self.needs_profile_inactivity_timer() {
            if self.profile_inactivity_timer.is_none() {
                self.profile_inactivity_timer = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(5)).await;
                        let keep_running = this
                            .update(cx, |s, cx| {
                                if s.check_profile_inactivity() {
                                    cx.notify();
                                }
                                let keep = s.needs_profile_inactivity_timer();
                                if !keep {
                                    s.profile_inactivity_timer = None;
                                }
                                keep
                            })
                            .unwrap_or(false);
                        if !keep_running {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.profile_inactivity_timer = None;
        }

        if self.data.sync_account.is_some() && self.playing.is_none() {
            if self.sync_pull_timer.is_none() {
                self.sync_pull_timer = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_secs(15))
                            .await;
                        let keep_running = this
                            .update(cx, |s, _| {
                                if s.data.sync_account.is_some() && s.playing.is_none() {
                                    if !s.sync_busy {
                                        s.sync_pull_background();
                                    }
                                    true
                                } else {
                                    s.sync_pull_timer = None;
                                    false
                                }
                            })
                            .unwrap_or(false);
                        if !keep_running {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.sync_pull_timer = None;
        }

        if self.wants_engine_stats_poll() {
            if self.engine_stats_timer.is_none() {
                self.engine_stats_timer = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(1200))
                            .await;
                        let engine_to_poll = this
                            .update(cx, |s, _| {
                                if s.wants_engine_stats_poll() {
                                    s.engine.clone()
                                } else {
                                    s.engine_stats_timer = None;
                                    None
                                }
                            })
                            .ok()
                            .flatten();
                        let Some(eng) = engine_to_poll else {
                            break;
                        };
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
                }));
            }
        } else {
            self.engine_stats_timer = None;
        }
    }

    pub fn ensure_engine_started(&mut self) {
        if self.engine.is_none() && !self.engine_starting && self.server_online.is_none() {
            self.start_engine();
        }
    }

    pub fn cast_torrent_stream(
        &mut self,
        device: crate::server::Device,
        info_hash: String,
        file_idx: Option<usize>,
        trackers: Vec<String>,
        file_filters: Vec<String>,
    ) {
        if let Some(eng) = self.engine.as_ref() {
            let resolved = eng.url_for_torrent(&info_hash, file_idx, &trackers, &file_filters);
            self.cast_to_device(device, resolved);
            return;
        }
        self.pending_engine_action = Some(PendingEngineAction::CastTorrent {
            device,
            info_hash,
            file_idx,
            trackers,
            file_filters,
        });
        self.start_engine();
        self.show_toast("Starting built-in streaming engine…");
    }

    pub fn task(&self, f: impl FnOnce() -> Message + Send + 'static) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send_blocking(f());
        });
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

    pub fn shutdown_engine(&mut self) {
        if let Some(eng) = self.engine.take() {
            eng.shutdown();
        }
    }

    pub fn check_server(&mut self) {
        self.start_engine();
    }

    pub(crate) fn cached_watch_stats(
        &mut self,
        sort: store::WatchSort,
    ) -> Arc<store::OwnedWatchStats> {
        WatchStatsCache::get_or_build(
            &mut self.watch_stats_cache,
            &self.data,
            chrono::Local::now(),
            sort,
        )
    }

    pub(crate) fn cached_calendar_view(
        &mut self,
        year: i32,
        month: u32,
        today: chrono::NaiveDate,
    ) -> Arc<calendar::CalendarViewData> {
        CalendarCache::get_or_build(&mut self.calendar_cache, &self.data, year, month, today)
    }

    pub(crate) fn ensure_board_history_cache(&mut self) -> &ui::components::BoardHistoryCache {
        let today = chrono::Local::now().date_naive();
        let data_rev = self.data.revision();
        let needs_rebuild = self
            .board_history_cache
            .as_ref()
            .is_none_or(|c| c.data_rev != data_rev || c.today != today);
        if needs_rebuild {
            self.board_history_cache = Some(ui::components::BoardHistoryCache::build(
                &self.data, data_rev, today,
            ));
        }
        self.board_history_cache
            .as_ref()
            .expect("initialized above")
    }

    fn schedule_history_meta_save(&mut self, cx: &Context<Self>) {
        let save_gen = self.history_meta_save_gen;
        self.history_meta_save_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(HISTORY_META_SAVE_DEBOUNCE)
                .await;
            let _ = this.update(cx, |s, _| {
                if s.history_meta_save_dirty && s.history_meta_save_gen == save_gen {
                    s.history_meta_save_dirty = false;
                    s.history_meta_save_timer = None;
                    s.save();
                }
            });
        }));
    }

    pub fn save(&mut self) {
        self.history_meta_save_dirty = false;
        self.history_meta_save_timer = None;
        if self.read_only {
            self.status = "Could not load your profile. Changes are temporary.".into();
        } else {
            self.profile_saver.enqueue(self.data.clone());
        }
    }

    pub fn flush_saves(&mut self) -> Result<(), String> {
        let needs_save = self.history_meta_save_dirty || self.volume_save_dirty;
        self.history_meta_save_dirty = false;
        self.history_meta_save_timer = None;
        self.volume_save_dirty = false;
        self.volume_save_timer = None;
        if needs_save {
            self.save();
        }
        self.profile_saver.flush()
    }
}
