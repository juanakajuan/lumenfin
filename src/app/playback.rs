use super::{
    AutoWatchState, ContinueWatchingResumePlan, ContinueWatchingTarget, Message, Page,
    PendingEngineAction, PendingEpisodeTransition, PlaybackProgressSaveCheck, PlaybackStopReason,
    PlayerMenu, Session, apply_playback_state, apply_playback_watch_completion,
    fetch_meta_from_addons, is_advancing_to_next_episode, pick_fallback_stream,
    resolve_continue_watching_resume, should_hydrate_playing_meta,
    should_pause_for_window_visibility, should_prompt_rating, should_save_playback_progress,
};
use crate::{
    addon::{self, Meta, Stream},
    player,
    store::{self, Entry},
};
use gpui::{Context, PathPromptOptions};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

impl Session {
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

    pub fn play_direct_url(&mut self, raw: &str) {
        if self.playing.is_some() {
            self.show_toast("Close the current player first.");
            return;
        }
        let trimmed = raw.trim();
        let (url, canonical_id, label) = if trimmed.to_ascii_lowercase().starts_with("magnet:") {
            let Some(eng) = &self.engine else {
                self.pending_engine_action =
                    Some(PendingEngineAction::PlayMagnet(trimmed.to_owned()));
                self.start_engine();
                self.show_toast("Starting built-in streaming engine…");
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
                source: addon::StreamSource::Direct(url),
                informational: false,
                headers: Default::default(),
                subtitles: vec![],
            },
            None,
        );
    }

    pub fn select_stream(&mut self, provider: usize, stream: Stream) {
        self.screen.autoplay_group = None;
        self.screen.selected = Some((provider, stream));
        self.start_selected()
    }

    pub fn start_selected(&mut self) {
        if self.playing.is_some() {
            return;
        }
        if let Some((provider, stream)) = self.screen.selected.take() {
            self.screen.autoplay_group = stream.binge_group.clone().map(|group| (provider, group));
            let provider_url = self.data.addons.get(provider).map(|a| a.url.clone());
            self.play_with_provider(stream, provider_url)
        }
    }

    pub fn resume_continue_watching(&mut self, target: ContinueWatchingTarget) {
        self.card_context_menu = None;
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
                let meta = self
                    .data
                    .saved_meta(&meta.kind, &meta.id)
                    .filter(|saved| {
                        saved.videos.len() > meta.videos.len()
                            || (saved.videos.len() == meta.videos.len()
                                && saved.has_heavy_history_fields())
                    })
                    .cloned()
                    .unwrap_or(meta);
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
                let meta = self
                    .data
                    .saved_meta(&meta.kind, &meta.id)
                    .filter(|saved| {
                        saved.videos.len() > meta.videos.len()
                            || (saved.videos.len() == meta.videos.len()
                                && saved.has_heavy_history_fields())
                    })
                    .cloned()
                    .unwrap_or(meta);
                self.details_with_episode(meta, video_id);
            }
            ContinueWatchingResumePlan::MissingEntry => {}
        }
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

    fn resolve_playback_url(&self, stream: &Stream) -> Result<url::Url, String> {
        match &stream.source {
            addon::StreamSource::Direct(url) => Ok(url.clone()),
            addon::StreamSource::Torrent {
                info_hash,
                file_idx,
                trackers,
                file_filters,
            } => {
                if let Some(eng) = &self.engine {
                    Ok(eng.url_for_torrent(info_hash, *file_idx, trackers, file_filters))
                } else {
                    Err(self
                        .engine_stats
                        .error
                        .clone()
                        .unwrap_or_else(|| "Built-in streaming engine is still starting.".into()))
                }
            }
            addon::StreamSource::External(_) => Err("Unsupported stream link.".into()),
        }
    }

    fn reset_playback_runtime(
        &mut self,
        entry: Entry,
        playback_url: &url::Url,
        stream: &Stream,
        prefs: &store::PlayerPrefs,
    ) -> u64 {
        self.clear_spotlight_backdrops();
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
        self.last_playback_progress_at = None;
        self.player_pip = false;
        self.playing_stream_url = Some(playback_url.to_string());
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
        self.status.clear();
        self.clear_toast();
        playback_gen
    }

    fn spawn_player_backend(
        &mut self,
        stream: Stream,
        start: f64,
        prefs: store::PlayerPrefs,
        playback_gen: u64,
    ) {
        let config = player::PlaybackConfig {
            language: self.data.language.clone(),
            prefs,
            custom_mpv_config_path: None,
        };
        let tx = self.tx.clone();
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
    }

    pub(super) fn start_playback(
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
        self.card_context_menu = None;
        self.pending_episode = None;
        let meta = if meta.videos.is_empty()
            && let Some(saved) = self
                .data
                .saved_meta(&meta.kind, &meta.id)
                .filter(|saved| !saved.videos.is_empty())
        {
            Arc::new(saved.clone())
        } else {
            meta
        };
        if matches!(stream.source, addon::StreamSource::Torrent { .. }) && self.engine.is_none() {
            self.pending_engine_action = Some(PendingEngineAction::PlayStream {
                meta,
                video_id: id,
                stream,
                provider_url,
            });
            self.start_engine();
            self.show_toast("Starting built-in streaming engine…");
            return;
        }
        self.pending_engine_action = None;
        let hydrate_meta = should_hydrate_playing_meta(&meta, &id);
        let saved_stream = store::SavedStream::from_stream(&stream, provider_url);
        let playback_url = match self.resolve_playback_url(&stream) {
            Ok(url) => url,
            Err(reason) => {
                self.show_toast(reason);
                return;
            }
        };
        stream.source = addon::StreamSource::Direct(playback_url.clone());
        let existing = self.data.history_entry(&meta.kind, &id);
        let (start, prev_duration) = existing
            .filter(|e| !e.watched)
            .map_or((0., 0.), |e| (e.position, e.duration));
        let prev_times = existing.map_or(0, Entry::completions);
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
            watch_periods: None,
            last_stream: Some(saved_stream),
            updated_at: 0,
        };
        let prefs = self.data.player_prefs.sanitized();
        let playback_gen = self.reset_playback_runtime(entry, &playback_url, &stream, &prefs);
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
        stream.subtitles.extend(self.screen.subtitles.clone());
        self.spawn_player_backend(stream, start, prefs, playback_gen);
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

    pub(super) fn maybe_finish_pending_episode(&mut self) {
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
            .next_video(&current.video_id)
            .map(|v| (Arc::new(current.meta.clone()), v.id.clone(), v.season))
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
            .prev_video(&current.video_id)
            .map(|v| (Arc::new(current.meta.clone()), v.id.clone(), v.season))
        else {
            self.show_toast("No previous episode available.");
            return;
        };
        self.switch_to_episode(prev_meta, prev_id, prev_season);
    }

    fn save_playing_progress_if_dirty(&mut self) {
        let Some(e) = self.playing.as_ref() else {
            return;
        };
        if e.duration <= 0.0 {
            return;
        }
        let dirty = self
            .data
            .history_entry(&e.meta.kind, &e.video_id)
            .is_none_or(|h| {
                h.watched != e.watched
                    || h.last_stream != e.last_stream
                    || (h.position - e.position).abs() >= 0.5
                    || (h.duration == 0.0 && e.duration > 0.0)
            });
        if !dirty {
            return;
        }
        let snapshot = Self::slim_playing_snapshot(e);
        self.ensure_playing_meta_saved();
        self.record_and_sync_playback(snapshot, false, false);
    }

    fn slim_playing_snapshot(entry: &Entry) -> Entry {
        Entry {
            meta: entry.meta.slim_for_history(),
            video_id: entry.video_id.clone(),
            position: entry.position,
            duration: entry.duration,
            watched: entry.watched,
            times_watched: entry.times_watched,
            watch_periods: entry.watch_periods,
            last_stream: entry.last_stream.clone(),
            updated_at: entry.updated_at,
        }
    }

    fn ensure_playing_meta_saved(&mut self) {
        let Some(e) = self.playing.as_ref() else {
            return;
        };
        if !e.meta.has_heavy_history_fields() || !store::stores_meta(&e.meta) {
            return;
        }
        let needs_upsert = self
            .data
            .saved_meta(&e.meta.kind, &e.meta.id)
            .is_none_or(|saved| e.meta.videos.len() > saved.videos.len());
        if needs_upsert {
            self.data.upsert_saved_meta(e.meta.clone());
        }
    }

    fn handle_playback_state(&mut self, state: player::PlaybackState) {
        let prev_paused = self.playback_state.paused;
        let now_paused = state.paused;
        if apply_playback_state(&mut self.data, &mut self.playback_state, state) {
            self.volume_save_dirty = true;
            self.volume_save_gen = self.volume_save_gen.wrapping_add(1);
        }
        if prev_paused != now_paused {
            self.frame_metrics.clear_gap();
            if now_paused {
                if self.player_overlay.is_hidden() {
                    self.player_overlay.wake();
                }
                self.save_playing_progress_if_dirty();
            }
            self.sync_discord_presence();
        }
        self.sync_mpris();
    }

    fn handle_playback_stats(&mut self, stats: player::PlayerStats) {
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
    }

    fn record_and_sync_playback(&mut self, entry: Entry, is_terminal: bool, became_watched: bool) {
        let now = chrono::Utc::now().timestamp_millis();
        let started_or_watched = entry.watched || entry.position > 0.0;
        let transition = self.data.apply_watch_later_auto_transition(
            &entry.meta,
            started_or_watched,
            entry.watched,
            now,
        );
        self.data.record(entry);
        self.save();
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

    pub(super) fn playback(&mut self, event: player::Event) {
        use player::Event::*;
        match event {
            State(state) => {
                self.handle_playback_state(state);
                return;
            }
            Stats(stats) => {
                self.handle_playback_stats(stats);
                return;
            }
            VideoReady => {
                self.native_video_ready = true;
                return;
            }
            Progress(pos, dur) => {
                let Some(e) = self.playing.as_mut() else {
                    return;
                };
                if dur <= 0.0 {
                    e.position = pos;
                    self.sync_discord_presence_on_progress();
                    self.sync_mpris_on_progress(pos, dur);
                    return;
                }
                let prev_pos = e.position;
                let elapsed_wall_secs = self
                    .last_playback_progress_at
                    .replace(Instant::now())
                    .map(|prev| prev.elapsed().as_secs_f64());
                e.position = pos;
                e.duration = dur;
                let became_watched =
                    apply_playback_watch_completion(e, &mut self.playing_auto_watch, false, false);
                let save = should_save_playback_progress(PlaybackProgressSaveCheck {
                    existing: self.data.history_entry(&e.meta.kind, &e.video_id),
                    prev_pos,
                    new_pos: pos,
                    new_dur: dur,
                    watched: e.watched,
                    became_watched,
                    last_stream: &e.last_stream,
                    elapsed_wall_secs,
                    speed: self.playback_state.speed,
                    paused: self.playback_state.paused,
                });
                if !save {
                    self.sync_discord_presence_on_progress();
                    self.sync_mpris_on_progress(pos, dur);
                    return;
                }
                let snapshot = Self::slim_playing_snapshot(e);
                let finished =
                    should_prompt_rating(&self.data, &e.meta, &e.video_id, self.playing_auto_watch)
                        .then(|| e.meta.clone());
                self.ensure_playing_meta_saved();
                self.sync_discord_presence_on_progress();
                self.sync_mpris_on_progress(pos, dur);
                self.record_and_sync_playback(snapshot, false, became_watched);
                self.prompt_finished_rating(finished);
                return;
            }
            _ => {}
        }
        let dismissed_for = self.clear_active_playback_state();
        self.flush_volume_save();
        let Some(mut e) = self.playing.take() else {
            return;
        };
        let became_watched;
        let completion;
        match event {
            Ended => {
                became_watched = apply_playback_watch_completion(
                    &mut e,
                    &mut self.playing_auto_watch,
                    false,
                    true,
                );
                e.position = if e.watched { e.duration } else { 0.0 };
                completion = std::mem::take(&mut self.playing_auto_watch);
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
                completion = std::mem::take(&mut self.playing_auto_watch);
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
            State(_) | Stats(_) | VideoReady | Progress(..) => unreachable!(),
        }
        if matches!(event, Ended)
            && e.watched
            && self.data.autoplay
            && (self.screen.video.is_empty() || self.screen.video == e.video_id)
            && dismissed_for.as_deref() != Some(e.video_id.as_str())
            && let Some(next) = e.meta.next_video(&e.video_id)
        {
            let id = next.id.clone();
            let season = next.season;
            self.switch_to_episode(Arc::new(e.meta.clone()), id, season);
        }
        let is_terminal = matches!(event, Ended | Stopped);
        let finished = should_prompt_rating(&self.data, &e.meta, &e.video_id, completion)
            .then(|| e.meta.clone());
        self.record_and_sync_playback(e, is_terminal, became_watched);
        self.prompt_finished_rating(finished);
    }
}
