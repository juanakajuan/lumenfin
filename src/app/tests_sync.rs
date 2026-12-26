use super::{
    BinaryIdentity, Message, MprisAction, PlaybackMsgNotifyKind, ReceiveNotifyCheck,
    UpdateWatchState, apply_sync_pull, apply_sync_push_ack, classify_message_for_notify,
    handle_sync_push, pull_requires_save, resolve_mpris_command, should_notify_for_receive,
};
use crate::{
    addon::Meta,
    mpris, player,
    store::{self, Data, Entry},
    sync,
};

fn signed_in(cursor: i64) -> Data {
    Data {
        active: std::sync::Arc::new(store::ProfilePayload {
            sync_account: Some(sync::SyncAccount {
                server_url: "https://sync.example".into(),
                account_id: "test".into(),
                email: "test@example.org".into(),
                token: "test".into(),
                cursor,
                last_synced_at_ms: 0,
                ratings_backfilled: true,
                dirty_initialized: true,
                dirty: sync::SyncDirtyState::default(),
            }),
            ..Default::default()
        }),
        ..Data::default()
    }
}

#[test]
fn empty_background_pulls_persist_backfill_and_cursor_once() {
    let mut data = signed_in(10);
    data.sync_account.as_mut().unwrap().ratings_backfilled = false;
    let mut pull = sync::SyncPullResponse::default();
    assert!(pull_requires_save(&data, &pull));
    apply_sync_pull(&mut data, pull.clone());
    let mut data: Data = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(!pull_requires_save(&data, &pull));
    pull.cursor = 11;
    assert!(pull_requires_save(&data, &pull));
    apply_sync_pull(&mut data, pull.clone());
    assert!(!pull_requires_save(&data, &pull));
    assert_eq!(data.sync_account.as_ref().unwrap().pull_cursor(), 11);
}

#[test]
fn sync_totals_include_removals_and_rearmed_notifications() {
    let summary = sync::MergeSummary {
        progress_removed: 1,
        list_items_removed: 2,
        release_notifications_removed: 3,
        release_notifications_rearmed: 4,
        ..Default::default()
    };
    assert_eq!(summary.total_changes(), 10);
}

#[test]
fn local_push_does_not_skip_another_devices_progress() {
    for push_first in [false, true] {
        let mut data = signed_in(10);
        let remote_cursor = 12;
        let pull = sync::SyncPullResponse {
            cursor: 11,
            ..Default::default()
        };
        if push_first {
            handle_sync_push(&mut data, Ok(()), &sync::PushAck::default());
            assert_eq!(data.sync_account.as_ref().unwrap().cursor, 10);
            apply_sync_pull(&mut data, pull);
        } else {
            apply_sync_pull(&mut data, pull);
            handle_sync_push(&mut data, Ok(()), &sync::PushAck::default());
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
            watch_periods: None,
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
            ratings: vec![],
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
    let mut data = signed_in(5);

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
    let mut data = signed_in(3);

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
            ratings: vec![],
        },
    );
    assert_eq!(summary.lists_updated, 1);
    assert_eq!(summary.list_items_added, 1);
    assert!(data.is_in_list("list_1234", "movie", "tt42"));
    assert_eq!(data.sync_account.as_ref().unwrap().cursor, 9);
}

#[test]
fn apply_sync_pull_merges_release_notifications_and_advances_cursor() {
    let mut data = signed_in(4);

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
            ratings: vec![],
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
            ratings: vec![],
        },
    );
    assert_eq!(disable.release_notifications_removed, 1);
    assert!(!data.release_notifications_enabled("movie", "tt900"));
    assert!(data.saved_meta("movie", "tt900").is_none());
    assert_eq!(data.sync_account.as_ref().unwrap().cursor, 12);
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
fn classify_message_for_notify_separates_cadence_events() {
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
        watch_periods: None,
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
            on_downloads_page: false,
            player_pip: false,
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
            on_downloads_page: false,
            player_pip: false,
        };
        assert!(should_notify_for_receive(skip_toggled));
    }
}

#[test]
fn download_progress_notifies_only_when_downloads_page_is_visible() {
    use crate::downloads::DownloadEvent;
    use std::path::PathBuf;

    assert_eq!(
        classify_message_for_notify(&Message::DownloadEvent(DownloadEvent::Progress {
            id: "dl-1".into(),
            bytes_downloaded: 1024,
            total_bytes: Some(2048),
        })),
        PlaybackMsgNotifyKind::DownloadProgress
    );
    assert_eq!(
        classify_message_for_notify(&Message::DownloadEvent(DownloadEvent::Completed {
            id: "dl-1".into(),
            bytes_downloaded: 2048,
            file_path: PathBuf::from("/tmp/video.mp4"),
        })),
        PlaybackMsgNotifyKind::AlwaysNotify
    );
    assert_eq!(
        classify_message_for_notify(&Message::DownloadEvent(DownloadEvent::Failed {
            id: "dl-1".into(),
            error: "reset".into(),
        })),
        PlaybackMsgNotifyKind::AlwaysNotify
    );
    assert_eq!(
        classify_message_for_notify(&Message::DownloadEvent(DownloadEvent::Cancelled {
            id: "dl-1".into(),
        })),
        PlaybackMsgNotifyKind::AlwaysNotify
    );

    let idle_on_library = ReceiveNotifyCheck {
        kind: PlaybackMsgNotifyKind::DownloadProgress,
        toast_changed: false,
        playing_changed: false,
        native_ready_changed: false,
        active_skip_changed: false,
        playing: false,
        external_player: false,
        paused: false,
        native_video_ready: false,
        has_frame: false,
        hud_needs_telemetry: false,
        on_downloads_page: false,
        player_pip: false,
    };
    assert!(!should_notify_for_receive(idle_on_library));

    let idle_on_downloads = ReceiveNotifyCheck {
        kind: PlaybackMsgNotifyKind::DownloadProgress,
        toast_changed: false,
        playing_changed: false,
        native_ready_changed: false,
        active_skip_changed: false,
        playing: false,
        external_player: false,
        paused: false,
        native_video_ready: false,
        has_frame: false,
        hud_needs_telemetry: false,
        on_downloads_page: true,
        player_pip: false,
    };
    assert!(should_notify_for_receive(idle_on_downloads));

    let fullscreen_playing_from_downloads = ReceiveNotifyCheck {
        kind: PlaybackMsgNotifyKind::DownloadProgress,
        toast_changed: false,
        playing_changed: false,
        native_ready_changed: false,
        active_skip_changed: false,
        playing: true,
        external_player: false,
        paused: false,
        native_video_ready: true,
        has_frame: true,
        hud_needs_telemetry: false,
        on_downloads_page: true,
        player_pip: false,
    };
    assert!(!should_notify_for_receive(
        fullscreen_playing_from_downloads
    ));

    let pip_on_downloads = ReceiveNotifyCheck {
        kind: PlaybackMsgNotifyKind::DownloadProgress,
        toast_changed: false,
        playing_changed: false,
        native_ready_changed: false,
        active_skip_changed: false,
        playing: true,
        external_player: false,
        paused: false,
        native_video_ready: true,
        has_frame: true,
        hud_needs_telemetry: false,
        on_downloads_page: true,
        player_pip: true,
    };
    assert!(should_notify_for_receive(pip_on_downloads));
}

#[test]
fn empty_sync_pull_is_classified_quiet_and_skips_idle_repaint() {
    assert_eq!(
        classify_message_for_notify(&Message::SyncPull(1, Ok(sync::SyncPullResponse::default()))),
        PlaybackMsgNotifyKind::QuietAlways
    );
    assert_eq!(
        classify_message_for_notify(&Message::SyncPull(1, Err("offline".into()))),
        PlaybackMsgNotifyKind::QuietAlways
    );
    let non_empty = sync::SyncPullResponse {
        cursor: 5,
        progress: vec![sync::ProgressRecord {
            kind: "movie".into(),
            meta_id: "tt1".into(),
            video_id: "tt1".into(),
            title: "Movie".into(),
            poster: None,
            position_ms: 10_000,
            duration_ms: 100_000,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            removed: false,
            updated_at_ms: 100,
        }],
        ..Default::default()
    };
    assert_eq!(
        classify_message_for_notify(&Message::SyncPull(1, Ok(non_empty))),
        PlaybackMsgNotifyKind::AlwaysNotify
    );

    let idle_empty_pull = ReceiveNotifyCheck {
        kind: PlaybackMsgNotifyKind::QuietAlways,
        toast_changed: false,
        playing_changed: false,
        native_ready_changed: false,
        active_skip_changed: false,
        playing: false,
        external_player: false,
        paused: false,
        native_video_ready: false,
        has_frame: false,
        hud_needs_telemetry: false,
        on_downloads_page: false,
        player_pip: false,
    };
    assert!(!should_notify_for_receive(idle_empty_pull));
}

#[test]
fn mpris_and_discord_progress_sync_suppress_steady_and_disconnected_ticks() {
    use super::{MprisSyncAnchor, should_sync_discord_on_progress, should_sync_mpris_on_progress};
    use std::time::{Duration, Instant};

    let t0 = Instant::now();
    assert!(should_sync_mpris_on_progress(
        None, 1.0, 120.0, false, 1.0, t0
    ));

    let anchor = MprisSyncAnchor {
        position_secs: 10.0,
        duration_secs: 120.0,
        rate: 1.0,
        paused: false,
        synced_at: t0,
    };
    assert!(!should_sync_mpris_on_progress(
        Some(anchor),
        10.5,
        120.0,
        false,
        1.0,
        t0 + Duration::from_millis(500),
    ));
    assert!(!should_sync_mpris_on_progress(
        Some(anchor),
        11.2,
        120.0,
        false,
        1.0,
        t0 + Duration::from_secs(1),
    ));
    assert!(should_sync_mpris_on_progress(
        Some(anchor),
        40.0,
        120.0,
        false,
        1.0,
        t0 + Duration::from_millis(500),
    ));
    assert!(should_sync_mpris_on_progress(
        Some(anchor),
        10.5,
        125.0,
        false,
        1.0,
        t0 + Duration::from_millis(500),
    ));
    assert!(should_sync_mpris_on_progress(
        Some(anchor),
        10.5,
        120.0,
        true,
        1.0,
        t0 + Duration::from_millis(500),
    ));
    assert!(should_sync_mpris_on_progress(
        Some(anchor),
        10.5,
        120.0,
        false,
        1.5,
        t0 + Duration::from_millis(500),
    ));

    let unknown_dur = MprisSyncAnchor {
        duration_secs: 0.0,
        ..anchor
    };
    assert!(should_sync_mpris_on_progress(
        Some(unknown_dur),
        10.5,
        120.0,
        false,
        1.0,
        t0 + Duration::from_millis(500),
    ));

    assert!(!should_sync_discord_on_progress(
        false,
        &super::discord::Status::Connected
    ));
    assert!(!should_sync_discord_on_progress(
        true,
        &super::discord::Status::Disabled
    ));
    assert!(!should_sync_discord_on_progress(
        true,
        &super::discord::Status::WaitingForDiscord
    ));
    assert!(!should_sync_discord_on_progress(
        true,
        &super::discord::Status::Error("ipc".into())
    ));
    assert!(should_sync_discord_on_progress(
        true,
        &super::discord::Status::Connected
    ));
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
fn an_upgraded_device_repulls_everything_once_to_collect_ratings_it_skipped() {
    let mut data = Data::default();
    let mut account: sync::SyncAccount = serde_json::from_value(serde_json::json!({
        "server_url": "https://sync.example",
        "account_id": "test",
        "email": "test@example.org",
        "token": "test",
        "cursor": 40,
    }))
    .unwrap();
    assert_eq!(account.pull_cursor(), 0);

    data.sync_account = Some(account);
    let summary = apply_sync_pull(
        &mut data,
        sync::SyncPullResponse {
            cursor: 40,
            ratings: vec![sync::RatingRecord {
                kind: "movie".into(),
                meta_id: "tt900".into(),
                title: "Rated Elsewhere".into(),
                poster: None,
                stars: store::StarRating::try_from(4).ok(),
                updated_at_ms: 8_000,
            }],
            ..Default::default()
        },
    );
    assert_eq!(summary.ratings_updated, 1);
    assert_eq!(data.rated_metas()[0].0.name, "Rated Elsewhere");
    account = data.sync_account.clone().unwrap();
    assert_eq!(account.pull_cursor(), 40);
}

#[test]
fn failed_push_keeps_dirty_state_and_noop_sync_skips_save() {
    let mut data = signed_in(25);
    let movie = Meta {
        id: "tt777".into(),
        kind: "movie".into(),
        name: "Offline Film".into(),
        ..Default::default()
    };
    assert!(data.add_to_list(store::LIST_WATCH_LATER, movie, 5_000));
    let account = data.sync_account.clone().unwrap();
    let (payload, ack) = sync::build_dirty_lists_push_payload(&data, &account.dirty);
    assert_eq!(payload.list_items.len(), 1);
    assert_eq!(payload.list_items[0].meta_id, "tt777");

    let (err_status, err_changed) =
        handle_sync_push(&mut data, Err("503 Unavailable".into()), &ack);
    assert_eq!(err_status, "503 Unavailable");
    assert!(!err_changed);
    assert!(!data.sync_account.as_ref().unwrap().dirty.is_empty());

    let reloaded: Data = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    let (retry_payload, retry_ack) =
        sync::build_sync_push_payload(&reloaded, reloaded.sync_account.as_ref().unwrap());
    assert_eq!(retry_payload.list_items.len(), 1);
    assert_eq!(retry_payload.list_items[0].meta_id, "tt777");

    let mut data = reloaded;
    let (ok_status, ok_changed) = handle_sync_push(&mut data, Ok(()), &retry_ack);
    assert_eq!(ok_status, "Synced");
    assert!(ok_changed);
    assert!(data.sync_account.as_ref().unwrap().dirty.is_empty());

    let noop_pull = sync::SyncPullResponse {
        cursor: 25,
        ..Default::default()
    };
    let dirty_changed = apply_sync_push_ack(&mut data, &sync::PushAck::default(), false);
    assert!(!dirty_changed);
    assert!(!pull_requires_save(&data, &noop_pull));
}
