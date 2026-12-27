use super::{
    AccountSecurityFormState, ActiveInput, ArtBucket, Message, Page, PendingEngineAction,
    PlaybackMsgNotifyKind, PlayerMenu, ReceiveNotifyCheck, Session, apply_sync_pull,
    apply_sync_push_ack, enrich_stored_meta, enrich_stored_metas_batch, handle_sync_push,
    pull_requires_save, should_notify_for_receive,
};
use crate::{
    addon::{self, Meta},
    calendar, details_enrichment, discord, downloads, engine, player, release_notifications, store,
    sync,
};
use std::{sync::Arc, thread};

impl Session {
    pub(super) fn should_notify_after_receive(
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
            on_downloads_page: self.screen.page == Page::Downloads,
            player_pip: self.player_pip,
        })
    }

    pub(super) fn receive(&mut self, msg: Message) {
        match msg {
            Message::EngineReady(_) | Message::EngineStats(_) | Message::CacheCleared(_) => {
                self.receive_engine(msg);
            }
            Message::DownloadEvent(_) | Message::SubtitleDownloadFetched(..) => {
                self.receive_downloads(msg);
            }
            Message::ReleaseAvailabilityLoaded(..) | Message::CalendarLoaded(..) => {
                self.receive_notifications(msg);
            }
            Message::SyncAuth(..)
            | Message::SyncFull(..)
            | Message::SyncPull(..)
            | Message::SyncPushed(..)
            | Message::SyncPasswordChanged(..)
            | Message::SyncSessionsLoaded(..)
            | Message::SyncOtherSessionsRevoked(..)
            | Message::SyncSessionRevoked(..)
            | Message::SyncHistoryCleared(..)
            | Message::SyncAccountExported(..)
            | Message::SyncAccountDeleted(..) => {
                self.receive_sync(msg);
            }
            Message::Devices(..) | Message::Cast(..) => {
                self.receive_cast(msg);
            }
            Message::Directory(..)
            | Message::Installed(..)
            | Message::Art(..)
            | Message::SpotlightBackdrop(..)
            | Message::Suggestions(..)
            | Message::Shelf(..)
            | Message::Details(..)
            | Message::DetailsEnriched(..)
            | Message::SeriesPostersPrefetched(..)
            | Message::CertificationPrefetched(..)
            | Message::PreviewMeta(..)
            | Message::PreviewCast(..)
            | Message::CastPhotosEnriched(..)
            | Message::CertificationEnriched(..)
            | Message::PlayingMeta(..)
            | Message::HistoryMeta(_)
            | Message::Sources(..)
            | Message::Subs(..) => {
                self.receive_catalog(msg);
            }
            Message::Playback(..) | Message::SkipSegments(..) => {
                self.receive_playback(msg);
            }
            Message::DiscordStatus(status) => {
                let became_connected = self.discord_status != discord::Status::Connected
                    && status == discord::Status::Connected;
                self.discord_status = status;
                if became_connected && self.playing.is_some() {
                    self.sync_discord_presence();
                }
            }
            Message::Mpris(cmd) => self.handle_mpris_command(cmd),
            Message::SaveError(err) => self.status = err,
        }
    }

    fn receive_engine(&mut self, msg: Message) {
        match msg {
            Message::EngineReady(result) => {
                self.engine_starting = false;
                match result {
                    Ok(eng) => {
                        self.engine_stats = eng.stats();
                        if let Some(old) = self.engine.replace(eng.clone()) {
                            thread::spawn(move || old.shutdown());
                        }
                        self.server_online = Some(true);
                        if let Some(action) = self.pending_engine_action.take() {
                            match action {
                                PendingEngineAction::PlayStream {
                                    meta,
                                    video_id,
                                    stream,
                                    provider_url,
                                } => {
                                    self.start_playback(meta, video_id, stream, provider_url);
                                }
                                PendingEngineAction::PlayMagnet(magnet) => {
                                    self.play_direct_url(&magnet);
                                }
                                PendingEngineAction::CastTorrent {
                                    device,
                                    info_hash,
                                    file_idx,
                                    trackers,
                                    file_filters,
                                } => {
                                    let resolved = eng.url_for_torrent(
                                        &info_hash,
                                        file_idx,
                                        &trackers,
                                        &file_filters,
                                    );
                                    self.cast_to_device(device, resolved);
                                }
                            }
                        }
                    }
                    Err(err) => {
                        self.server_online = Some(false);
                        self.engine_stats = engine::EngineStats {
                            online: false,
                            error: Some(err.clone()),
                            ..Default::default()
                        };
                        if self.pending_engine_action.take().is_some() {
                            self.show_toast(err);
                        }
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
            _ => {}
        }
    }

    fn receive_downloads(&mut self, msg: Message) {
        match msg {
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
            _ => {}
        }
    }

    fn receive_notifications(&mut self, msg: Message) {
        match msg {
            Message::ReleaseAvailabilityLoaded(g, report) if g == self.release_check_generation => {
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
                        old.videos = videos;
                        updated_any = true;
                    } else if let Some(mut canonical) = self
                        .data
                        .history
                        .iter()
                        .find(|entry| entry.meta.kind == kind && entry.meta.id == id)
                        .map(|entry| entry.meta.clone())
                    {
                        canonical.videos = videos;
                        self.data.upsert_saved_meta(canonical);
                        updated_any = true;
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
            _ => {}
        }
    }

    fn merge_pull(&mut self, pulled: sync::SyncPullResponse) -> sync::MergeSummary {
        let summary = apply_sync_pull(&mut self.data, pulled);
        if summary.list_changes() > 0 {
            self.calendar_fetched = false;
        }
        self.save();
        if summary.progress_changes() > 0 || summary.list_changes() > 0 {
            self.hydrated_cw_meta.clear();
            self.hydrated_watched_meta.clear();
        }
        if summary.release_notifications_added > 0 || summary.release_notifications_rearmed > 0 {
            self.check_release_notifications(None);
        }
        summary
    }

    fn receive_sync(&mut self, msg: Message) {
        match msg {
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
                    Ok((pulled, pushed, needs_followup_push, followup_full_push, ack)) => {
                        let dirty_changed =
                            apply_sync_push_ack(&mut self.data, &ack, followup_full_push);
                        let needs_save = dirty_changed || pull_requires_save(&self.data, &pulled);
                        let summary = if needs_save {
                            self.merge_pull(pulled)
                        } else {
                            apply_sync_pull(&mut self.data, pulled)
                        };
                        let updated = summary.total_changes();
                        self.sync_status_text =
                            Some(format!("Synced ({updated} pulled, {pushed} pushed)"));
                        if !silent {
                            self.show_toast(format!(
                                "Sync complete: {updated} pulled, {pushed} pushed."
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
                    if pull_requires_save(&self.data, &pulled) {
                        self.merge_pull(pulled);
                        self.sync_status_text = Some("Synced".into());
                    } else {
                        apply_sync_pull(&mut self.data, pulled);
                    }
                }
                if self.sync_pending {
                    let next_silent = self.sync_pending_silent;
                    self.sync_pending = false;
                    self.sync_pending_silent = true;
                    self.sync_now(next_silent);
                }
            }
            Message::SyncPushed(g, result, ack) if g == self.sync_generation => {
                let (status, dirty_changed) = handle_sync_push(&mut self.data, result, &ack);
                self.sync_status_text = Some(status);
                if dirty_changed {
                    self.save();
                }
            }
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
                        self.data.prune_orphaned_saved_metas();
                        if let Some(acc) = &mut self.data.sync_account {
                            acc.dirty.clear_progress();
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
            _ => {}
        }
    }

    fn receive_cast(&mut self, msg: Message) {
        match msg {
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
            _ => {}
        }
    }

    fn receive_catalog(&mut self, msg: Message) {
        match msg {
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
                        addon::reset_addon_state(addon.url.as_str());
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
            Message::Art(key, generation, persistent, result) => {
                if persistent || generation == self.generation {
                    self.art.insert_result(key, result, &mut self.stale_frames);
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
                        let mut m = *m;
                        if let Some(saved) = self.data.saved_meta(&m.kind, &m.id) {
                            super::prefetch::fill_movie_photos(&mut m, &saved.cast_members);
                            store::merge_season_posters_into_meta(&mut m, &saved.season_posters);
                            if let Some(cert) = saved.certification.as_deref() {
                                store::merge_certification_into_meta(&mut m, cert);
                            }
                        }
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
                        let posters = incoming.season_posters.clone();
                        if self.data.merge_saved_season_posters(
                            &current_meta.kind,
                            &current_meta.id,
                            &posters,
                        ) {
                            self.save();
                        }
                        for url in posters.values() {
                            self.request_art_prefetch_in(url, ArtBucket::Poster);
                        }
                        let mut updated = (*current_meta).clone();
                        if store::merge_season_posters_into_meta(&mut updated, &posters) {
                            self.screen.title = Some(Arc::new(updated));
                        }
                        let current_meta = self.screen.title.clone().unwrap_or(current_meta);
                        self.screen
                            .details_enrichment
                            .get_or_insert_default()
                            .merge(incoming);
                        self.maybe_fetch_cast_photos(&current_meta);
                    } else {
                        self.maybe_fetch_cast_photos(&current_meta);
                    }
                }
            }
            Message::SeriesPostersPrefetched(kind, id, enrichment) => {
                let key = (kind, id);
                if !self.series_posters_in_flight.remove(&key) {
                    return;
                }
                let title_matches = self.screen.page == Page::Details
                    && self.screen.title.as_ref().is_some_and(|m| {
                        m.kind.as_str() == key.0.as_str() && m.id.as_str() == key.1.as_str()
                    });
                match enrichment {
                    Some(incoming) => {
                        self.warm_cast_art(&incoming.cast);
                        let posters = incoming.season_posters.clone();
                        if self
                            .data
                            .merge_saved_season_posters(&key.0, &key.1, &posters)
                        {
                            self.save();
                        }
                        for url in posters.values() {
                            self.request_art_prefetch_in(url, ArtBucket::Poster);
                        }
                        if title_matches && let Some(current_meta) = self.screen.title.clone() {
                            let mut updated = (*current_meta).clone();
                            if store::merge_season_posters_into_meta(&mut updated, &posters) {
                                self.screen.title = Some(Arc::new(updated));
                            }
                            self.screen
                                .details_enrichment
                                .get_or_insert_default()
                                .merge(incoming);
                            self.screen.details_enrichment_in_flight = false;
                            if let Some(current_meta) = self.screen.title.clone() {
                                self.maybe_fetch_cast_photos(&current_meta);
                            }
                        }
                    }
                    None if title_matches => {
                        self.screen.details_enrichment_in_flight = false;
                        if let Some(current_meta) = self.screen.title.clone() {
                            self.maybe_fetch_cast_photos(&current_meta);
                        }
                    }
                    None => {}
                }
            }
            Message::CertificationPrefetched(kind, id, certification) => {
                let key = (kind, id);
                if !self.certifications_in_flight.remove(&key) {
                    return;
                }
                let Some(cert) = certification
                    .map(|c| c.trim().to_owned())
                    .filter(|c| !c.is_empty())
                else {
                    return;
                };
                if self.data.merge_saved_certification(&key.0, &key.1, &cert) {
                    self.save();
                }
                let title_matches = self.screen.page == Page::Details
                    && self.screen.title.as_ref().is_some_and(|m| {
                        m.kind.as_str() == key.0.as_str() && m.id.as_str() == key.1.as_str()
                    });
                if title_matches && let Some(current_meta) = self.screen.title.clone() {
                    let mut updated = (*current_meta).clone();
                    if store::merge_certification_into_meta(&mut updated, &cert) {
                        self.screen.title = Some(Arc::new(updated));
                    }
                    self.screen
                        .details_enrichment
                        .get_or_insert_default()
                        .merge(details_enrichment::DetailsEnrichment {
                            certification: Some(cert),
                            ..Default::default()
                        });
                }
            }
            Message::PreviewMeta(g, Some(meta)) if g == self.generation => {
                self.receive_preview(meta)
            }
            Message::PreviewCast(scope, id, cast) if scope.upgrade().is_some() => {
                self.warm_cast_art(&cast);
                self.remember_movie_photos(&id, &cast);
            }
            Message::CastPhotosEnriched(g, meta_id, members) if g == self.generation => {
                if self
                    .screen
                    .title
                    .as_ref()
                    .is_some_and(|m| m.kind == "movie" && m.id == meta_id)
                {
                    self.remember_movie_photos(&meta_id, &members);
                }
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
                let Some(cert) = certification
                    .map(|c| c.trim().to_owned())
                    .filter(|c| !c.is_empty())
                else {
                    return;
                };
                let Some(current_meta) = self
                    .screen
                    .title
                    .as_ref()
                    .filter(|m| m.id == meta_id)
                    .cloned()
                else {
                    return;
                };
                if self
                    .data
                    .merge_saved_certification(&current_meta.kind, &current_meta.id, &cert)
                {
                    self.save();
                }
                let mut updated = (*current_meta).clone();
                if store::merge_certification_into_meta(&mut updated, &cert) {
                    self.screen.title = Some(Arc::new(updated));
                }
                self.screen
                    .details_enrichment
                    .get_or_insert_default()
                    .merge(details_enrichment::DetailsEnrichment {
                        certification: Some(cert),
                        ..Default::default()
                    });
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
                self.receive_history_metas(&[*meta]);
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
            Message::Subs(g, video_id, res) => {
                if g == self.streams_generation {
                    self.screen.waiting_subs = self.screen.waiting_subs.saturating_sub(1);
                    match &res {
                        Ok(v) => {
                            for sub in v {
                                if !self.screen.subtitles.iter().any(|s| s.url == sub.url) {
                                    self.screen.subtitles.push(sub.clone());
                                }
                            }
                        }
                        Err(e) => self.screen.errors.push(e.clone()),
                    }
                    self.start_selected();
                }
                if let Ok(incoming) = res
                    && self
                        .playing
                        .as_ref()
                        .is_some_and(|entry| entry.video_id == video_id)
                {
                    let mut newly_added = Vec::new();
                    for sub in incoming {
                        if !self.playing_subtitles.iter().any(|s| s.url == sub.url) {
                            self.playing_subtitles.push(sub.clone());
                            newly_added.push(sub);
                        }
                    }
                    if !newly_added.is_empty() {
                        self.send_control(player::Control::AddSubtitles(newly_added));
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn receive_history_metas(&mut self, metas: &[Meta]) {
        if enrich_stored_metas_batch(&mut self.data, metas) {
            self.history_meta_save_dirty = true;
            self.history_meta_save_gen = self.history_meta_save_gen.wrapping_add(1);
        }
    }

    fn receive_playback(&mut self, msg: Message) {
        match msg {
            Message::Playback(g, event) if g == self.playback_generation => self.playback(event),
            Message::SkipSegments(g, segments) if g == self.playback_generation => {
                self.skip_segments.set_remote_segments(segments);
            }
            _ => {}
        }
    }
}
