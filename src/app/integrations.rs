use super::{APP_ID, ActiveInput, CINEMA, Message, Session};
use crate::{
    addon::{Addon, Meta},
    calendar, discord, mpris, player, release_notifications,
    store::{self, Data, Entry},
};
use gpui::{Context, Window};
use std::{
    thread,
    time::{Instant, SystemTime},
};

const MPRIS_PROGRESS_JUMP_SECS: f64 = 1.5;
const MPRIS_DURATION_CHANGE_SECS: f64 = 0.5;
const MPRIS_RATE_EPSILON: f64 = 1e-4;

#[derive(Clone, Copy, Debug)]
pub(super) struct MprisSyncAnchor {
    pub(super) position_secs: f64,
    pub(super) duration_secs: f64,
    pub(super) rate: f64,
    pub(super) paused: bool,
    pub(super) synced_at: Instant,
}

pub(super) fn should_sync_mpris_on_progress(
    anchor: Option<MprisSyncAnchor>,
    pos: f64,
    dur: f64,
    paused: bool,
    rate: f64,
    now: Instant,
) -> bool {
    let Some(anchor) = anchor else {
        return true;
    };
    if anchor.paused != paused || (anchor.rate - rate).abs() > MPRIS_RATE_EPSILON {
        return true;
    }
    if (dur > 0.0) != (anchor.duration_secs > 0.0)
        || (dur - anchor.duration_secs).abs() > MPRIS_DURATION_CHANGE_SECS
    {
        return true;
    }
    let expected = if anchor.paused {
        anchor.position_secs
    } else {
        anchor.position_secs
            + now
                .saturating_duration_since(anchor.synced_at)
                .as_secs_f64()
                * anchor.rate
    };
    (pos - expected).abs() > MPRIS_PROGRESS_JUMP_SECS
}

pub(super) fn should_sync_discord_on_progress(enabled: bool, status: &discord::Status) -> bool {
    enabled && matches!(status, discord::Status::Connected)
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
    pub(crate) fn from_path(path: &std::path::Path) -> Option<Self> {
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
    pub(super) exe_path: Option<std::path::PathBuf>,
    pub(super) initial: Option<BinaryIdentity>,
    pub(super) detected: Option<BinaryIdentity>,
    pub(super) dismissed: Option<BinaryIdentity>,
}

impl UpdateWatchState {
    pub(crate) fn capture_current_exe() -> Self {
        let exe_path = std::env::current_exe().ok();
        let initial = exe_path.as_deref().and_then(BinaryIdentity::from_path);
        Self {
            exe_path,
            initial,
            detected: None,
            dismissed: None,
        }
    }

    pub(crate) fn observe(&mut self, current: Option<BinaryIdentity>) -> bool {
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

#[derive(Clone, Debug, PartialEq)]
pub(super) enum MprisAction {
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

pub(super) fn resolve_mpris_command(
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

pub(crate) fn import_addon(check: bool) -> Result<(), String> {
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
        .active
        .addons
        .iter()
        .find(|a| a.url == addon.url)
        .cloned()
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
        let direct: Vec<_> = streams.iter().filter(|s| s.source.is_direct()).collect();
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
pub(crate) fn install_desktop_integration() {
    let Some(data_dir) = dirs::data_local_dir() else {
        return;
    };
    let mut changed = false;
    changed |= write_if_changed(
        &data_dir.join("icons/hicolor/scalable/apps/lumenfin.svg"),
        crate::ICON_SVG,
    );
    changed |= write_if_changed(
        &data_dir.join("icons/hicolor/256x256/apps/lumenfin.png"),
        crate::ICON_PNG_256,
    );
    changed |= write_if_changed(
        &data_dir.join("icons/hicolor/128x128/apps/lumenfin.png"),
        crate::ICON_PNG_128,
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

impl Session {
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
        let had_engine = self.engine.is_some();
        self.shutdown_engine();
        let _ = self.flush_saves();
        match spawn_restarted_app(&exe) {
            Ok(()) => cx.quit(),
            Err(err) => {
                if had_engine {
                    self.start_engine();
                }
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

    pub(super) fn sync_discord_presence_on_progress(&self) {
        if should_sync_discord_on_progress(self.data.discord_rich_presence, &self.discord_status) {
            self.sync_discord_presence();
        }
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

    pub fn sync_mpris(&mut self) {
        let snapshot = mpris::MprisSnapshot::from_session(
            self.playing.as_ref(),
            self.pending_episode.is_some(),
            &self.playback_state,
        );
        self.mpris_last_sync = self.playing.as_ref().map(|entry| MprisSyncAnchor {
            position_secs: entry.position,
            duration_secs: entry.duration,
            rate: self.playback_state.speed,
            paused: self.playback_state.paused,
            synced_at: Instant::now(),
        });
        self.mpris.update(snapshot);
    }

    pub(super) fn sync_mpris_on_progress(&mut self, pos: f64, dur: f64) {
        if should_sync_mpris_on_progress(
            self.mpris_last_sync,
            pos,
            dur,
            self.playback_state.paused,
            self.playback_state.speed,
            Instant::now(),
        ) {
            self.sync_mpris();
        }
    }

    pub fn shutdown_mpris(&mut self) {
        self.mpris.shutdown();
    }

    pub(super) fn handle_mpris_command(&mut self, cmd: mpris::MprisCommand) {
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

    pub fn toggle_episode_notifications(&mut self, meta: Meta) {
        let enabled = self.data.toggle_episode_notifications(&meta.kind, &meta.id);
        let mut added_to_following = false;
        if enabled {
            let now = chrono::Utc::now().timestamp_millis();
            if !self.data.is_following(&meta.kind, &meta.id) {
                added_to_following =
                    self.data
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

    pub(super) fn check_episode_notifications(&mut self) {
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
                added_to_watch_later =
                    self.data
                        .add_to_list(store::LIST_WATCH_LATER, meta.clone(), now);
            } else {
                self.data.upsert_saved_meta(meta.clone());
            }
        }
        self.save();
        self.sync_release_notifications_now(added_to_watch_later);
        if enabled {
            self.show_toast(format!("Digital release alerts enabled for {}.", meta.name));
            self.check_release_notifications(Some(store::library_key(&meta.kind, &meta.id)));
        } else {
            self.show_toast(format!("Digital release alerts muted for {}.", meta.name));
        }
    }

    pub(super) fn check_release_notifications(&mut self, only_key: Option<String>) {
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
                calendar::fetch_library_series_metas_report_with_options(
                    &calendar_series,
                    &addons,
                    force,
                ),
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
}
