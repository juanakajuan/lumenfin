use super::{
    ActivePlaybackTeardown, AutoWatchState, Dropdown, Message, PLAYER_OVERLAY_IDLE_TIMEOUT,
    PlaybackStopReason, PlayerMenu, Session, VOLUME_SAVE_DEBOUNCE, apply_playback_watch_completion,
    compute_pip_video_geometry_from_dims, compute_video_geometry, is_in_player_view,
    should_prompt_rating,
};
use crate::{
    addon::{self, Meta},
    player, skip_segments,
    store::{self, Entry},
};
use gpui::{Context, Decorations, Pixels, Point, Window, WindowBackgroundAppearance};
use std::{
    thread,
    time::{Duration, Instant},
};

impl Session {
    pub(super) fn schedule_volume_save(&mut self, cx: &Context<Self>) {
        self.volume_save_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(VOLUME_SAVE_DEBOUNCE).await;
            let _ = this.update(cx, |s, _| {
                if s.volume_save_dirty {
                    s.volume_save_dirty = false;
                    s.volume_save_timer = None;
                    s.save();
                }
            });
        }));
    }

    pub(super) fn flush_volume_save(&mut self) {
        if self.volume_save_dirty {
            self.volume_save_dirty = false;
            self.volume_save_timer = None;
            self.save();
        }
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
        let finished = self.stop_playback_with_reason(PlaybackStopReason::UserStop);
        self.prompt_finished_rating(finished);
    }

    pub(super) fn stop_playback_with_reason(&mut self, reason: PlaybackStopReason) -> Option<Meta> {
        let mut finished = None;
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
            finished = should_prompt_rating(
                &self.data,
                &entry.meta,
                &entry.video_id,
                self.playing_auto_watch,
            )
            .then(|| entry.meta.clone());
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
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.clear_active_playback_state();
        self.clear_toast();
        match stop_transition {
            store::WatchLaterTransition::RemovedCompletedMovie => {
                self.show_toast("Marked watched · Removed from Watch Later.");
            }
            store::WatchLaterTransition::MovedSeriesToFollowing => {
                self.show_toast("Moved from Watch Later to Following.");
            }
            store::WatchLaterTransition::None => {}
        }
        self.card_context_menu = None;
        self.pending_engine_action = None;
        self.sync_discord_presence();
        self.sync_mpris();
        finished
    }

    pub(super) fn clear_active_playback_state(&mut self) -> Option<String> {
        let dismissed = ActivePlaybackTeardown {
            controls: &mut self.controls,
            playing_stream_url: &mut self.playing_stream_url,
            playing_stream_label: &mut self.playing_stream_label,
            playing_stream_headers: &mut self.playing_stream_headers,
            playing_subtitles: &mut self.playing_subtitles,
            pending_episode: &mut self.pending_episode,
            last_playback_progress_at: &mut self.last_playback_progress_at,
            player_pip: &mut self.player_pip,
            native_video_ready: &mut self.native_video_ready,
            player_menu: &mut self.player_menu,
            player_hud_hovered: &mut self.player_hud_hovered,
            player_volume_scroll_accum: &mut self.player_volume_scroll_accum,
            player_overlay: &mut self.player_overlay,
            player_overlay_timer: &mut self.player_overlay_timer,
            next_episode_dismissed_for: &mut self.next_episode_dismissed_for,
            skip_segments: &mut self.skip_segments,
        }
        .reset();
        self.clear_frame();
        self.shutdown_native_video();
        dismissed
    }

    pub(super) fn shutdown_native_video(&mut self) {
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

    fn sync_subtitle_controls(&self) {
        let prefs = &self.data.player_prefs;
        self.send_control(player::Control::SetSubScale(prefs.mpv_sub_scale()));
        self.send_control(player::Control::SetSubPos(prefs.mpv_sub_pos()));
        self.send_control(player::Control::SetSubFont(prefs.mpv_sub_font()));
        self.send_control(player::Control::SetSubColor(prefs.sub_color.clone()));
        self.send_control(player::Control::SetSubBackColor(
            prefs.subtitle_back_color_css(),
        ));
        self.send_control(player::Control::SetSubBorderColor(
            prefs.sub_outline_color.clone(),
        ));
        self.send_control(player::Control::SetSubBorderSize(
            prefs.mpv_sub_border_size(),
        ));
        self.send_control(player::Control::SetSubBorderStyle(
            prefs.mpv_sub_border_style(),
        ));
        self.send_control(player::Control::SetSubShadowOffset(
            prefs.mpv_sub_shadow_offset(),
        ));
        self.send_control(player::Control::SetSubBold(prefs.sub_bold));
    }

    fn commit_subtitle_style(&mut self) {
        self.data.player_prefs = self.data.player_prefs.sanitized();
        self.playback_state.sub_scale = self.data.player_prefs.mpv_sub_scale();
        self.sync_subtitle_controls();
        self.save();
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
        self.commit_subtitle_style();
    }

    pub fn set_sub_font(&mut self, font: store::SubtitleFontFamily) {
        self.data.player_prefs.sub_font = font;
        self.commit_subtitle_style();
    }

    pub fn set_sub_bold(&mut self, bold: bool) {
        self.data.player_prefs.sub_bold = bold;
        self.commit_subtitle_style();
    }

    pub fn set_sub_outline_thickness(&mut self, thickness: store::SubtitleOutlineThickness) {
        self.data.player_prefs.sub_outline_thickness = thickness;
        if thickness == store::SubtitleOutlineThickness::None {
            self.data.player_prefs.sub_outline_color = "#00000000".into();
        } else if !self.data.player_prefs.subtitle_outline_enabled() {
            self.data.player_prefs.sub_outline_color = "#000000".into();
        }
        self.commit_subtitle_style();
    }

    pub fn set_sub_outline_color(&mut self, hex: &str) {
        self.data.player_prefs.sub_outline_color = hex.to_owned();
        let enabled = store::parse_css_hex_rgba(hex).is_some_and(|rgba| (rgba & 0xFF) > 2);
        if !enabled {
            self.data.player_prefs.sub_outline_thickness = store::SubtitleOutlineThickness::None;
        } else if self.data.player_prefs.sub_outline_thickness
            == store::SubtitleOutlineThickness::None
        {
            self.data.player_prefs.sub_outline_thickness = store::SubtitleOutlineThickness::Medium;
        }
        self.commit_subtitle_style();
    }

    pub fn set_sub_drop_shadow(&mut self, enabled: bool) {
        self.data.player_prefs.sub_drop_shadow = enabled;
        self.commit_subtitle_style();
    }

    pub fn set_sub_background_color(&mut self, color: store::SubtitleBackgroundColor) {
        self.data.player_prefs.set_subtitle_background_color(color);
        self.commit_subtitle_style();
    }

    pub fn set_sub_background_opacity_pct(&mut self, pct: u8) {
        self.data
            .player_prefs
            .set_subtitle_background_opacity_pct(pct);
        self.commit_subtitle_style();
    }

    pub fn set_sub_bg_color(&mut self, hex: &str) {
        self.data.player_prefs.sub_bg_color = hex.to_owned();
        self.commit_subtitle_style();
    }

    pub fn apply_subtitle_preset(&mut self, preset: store::SubtitleStylePreset) {
        self.data.player_prefs.apply_subtitle_preset(preset);
        self.commit_subtitle_style();
    }

    pub fn reset_subtitle_style(&mut self) {
        self.data.player_prefs.reset_subtitle_style();
        self.commit_subtitle_style();
    }

    pub fn set_sub_delay(&mut self, delay: f64) {
        let delay = if delay.is_finite() {
            delay.clamp(store::SUB_DELAY_MIN, store::SUB_DELAY_MAX)
        } else {
            store::SUB_DELAY_DEFAULT
        };
        self.playback_state.sub_delay = delay;
        self.send_control(player::Control::SetSubDelay(delay));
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
        let Some(path) = player::custom_mpv_config_path() else {
            self.show_toast("Cannot find your config directory.");
            return;
        };
        if let Err(msg) = player::ensure_custom_mpv_config_file(&path) {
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
        let next = entry.meta.next_video(&entry.video_id)?;
        Some((next, remaining.ceil().max(1.0) as u64))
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
        let tx = self.tx.clone();
        thread::spawn(move || {
            skip_segments::fetch_segments_streaming(&query, 0.0, |segments| {
                let _ = tx.send_blocking(Message::SkipSegments(playback_gen, segments));
            });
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

    pub(super) fn has_visible_next_episode_card(&self) -> bool {
        self.player_menu == PlayerMenu::None
            && self
                .playing
                .as_ref()
                .and_then(|entry| self.next_episode_countdown(entry))
                .is_some()
    }
}
