use super::{
    BinaryIdentity, Message, MprisAction, PlaybackMsgNotifyKind, ReceiveNotifyCheck,
    SyncPushOutcome, UpdateWatchState, apply_sync_full_error, apply_sync_pull,
    build_sync_push_plan, classify_message_for_notify, execute_sync_full, handle_sync_push,
    pull_requires_save, resolve_mpris_command, should_notify_for_receive,
};
use crate::{
    addon::Meta,
    mpris, player,
    store::{self, Data, Entry},
    sync,
};

fn signed_in(cursor: i64) -> Data {
    Data {
        active: store::ProfilePayload {
            sync_account: Some(sync::SyncAccount {
                server_url: "https://sync.example".into(),
                account_id: "test".into(),
                email: "test@example.org".into(),
                token: "test".into(),
                cursor,
                last_synced_at_ms: 0,
                ratings_backfilled: true,
            }),
            ..Default::default()
        },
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
            handle_sync_push(&mut data, SyncPushOutcome::Ack(sync::PushAck::default()));
            assert_eq!(data.sync_account.as_ref().unwrap().cursor, 10);
            apply_sync_pull(&mut data, pull);
        } else {
            apply_sync_pull(&mut data, pull);
            handle_sync_push(&mut data, SyncPushOutcome::Ack(sync::PushAck::default()));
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
fn offline_edit_survives_restart_and_pushes_only_dirty_delta() {
    let mut data = Data::default();
    for i in 0..1_000 {
        data.add_to_list(
            store::LIST_WATCH_LATER,
            Meta {
                id: format!("tt_clean_{i:04}"),
                kind: "movie".into(),
                name: format!("Clean {i}"),
                ..Default::default()
            },
            1_000 + i as i64,
        );
    }
    for i in 0..500 {
        data.rate_title(
            Meta {
                id: format!("tt_rate_{i:04}"),
                kind: "movie".into(),
                name: format!("Rated {i}"),
                ..Default::default()
            },
            store::StarRating::try_from(((i % 5) + 1) as u8).unwrap(),
            3_000 + i as i64,
        );
    }
    for i in 0..5_000 {
        data.history.push(Entry {
            meta: Meta {
                id: format!("tt_h_{i:05}"),
                kind: "movie".into(),
                name: format!("Hist {i}"),
                ..Default::default()
            },
            video_id: format!("tt_h_{i:05}"),
            position: 100.0,
            duration: 200.0,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            last_stream: None,
            updated_at: 5_000 + i as i64,
        });
    }
    data.sync_account = Some(sync::SyncAccount {
        server_url: "https://sync.example".into(),
        account_id: "acc_clean".into(),
        email: "clean@example.org".into(),
        token: "tok_clean".into(),
        cursor: 6_500,
        last_synced_at_ms: 10_000,
        ratings_backfilled: true,
    });
    assert!(data.pending_sync.is_empty());

    let (clean_plan, is_full) = build_sync_push_plan(&data);
    assert!(!is_full);
    assert!(clean_plan.is_empty());

    let serialized_clean = serde_json::to_string(&data).unwrap();
    assert!(!serialized_clean.contains("pending_sync"));

    assert!(data.add_to_list(
        store::LIST_WATCH_LATER,
        Meta {
            id: "tt_offline_edit".into(),
            kind: "movie".into(),
            name: "Offline Edit".into(),
            ..Default::default()
        },
        20_000,
    ));
    assert!(data.rate_title(
        Meta {
            id: "tt_offline_rate".into(),
            kind: "movie".into(),
            name: "Offline Rated".into(),
            ..Default::default()
        },
        store::StarRating::try_from(4).unwrap(),
        20_100,
    ));

    let mut restarted: Data =
        serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    let (delta_plan, is_full_after_restart) = build_sync_push_plan(&restarted);
    assert!(!is_full_after_restart);
    assert_eq!(delta_plan.list_items.len(), 1);
    assert_eq!(delta_plan.list_items[0].meta_id, "tt_offline_edit");
    assert_eq!(delta_plan.ratings.len(), 1);
    assert_eq!(delta_plan.ratings[0].meta_id, "tt_offline_rate");
    assert!(delta_plan.progress.is_empty());
    assert!(delta_plan.lists.is_empty());

    let mut ack = sync::PushAck {
        was_full_push: false,
        complete: true,
        ..Default::default()
    };
    ack.record_chunk(
        &delta_plan.lists,
        &delta_plan.list_items,
        &delta_plan.release_notifications,
        &delta_plan.ratings,
        &delta_plan.progress,
    );
    let (_, should_save) = handle_sync_push(&mut restarted, SyncPushOutcome::Ack(ack));
    assert!(should_save);
    assert!(restarted.pending_sync.is_empty());
    assert_eq!(restarted.sync_account.as_ref().unwrap().cursor, 6_500);

    let (next_plan, next_full) = build_sync_push_plan(&restarted);
    assert!(!next_full);
    assert!(next_plan.is_empty());
}

#[test]
fn concurrent_edit_during_inflight_push_stays_dirty_after_older_ack() {
    let mut data = signed_in(10);
    let movie = Meta {
        id: "tt_race".into(),
        kind: "movie".into(),
        name: "Race Movie".into(),
        ..Default::default()
    };
    assert!(data.add_to_list(store::LIST_WATCH_LATER, movie.clone(), 1_000));
    let (_, items_t1) = sync::build_pending_lists_push_payload(&data);
    assert_eq!(items_t1.len(), 1);

    assert!(data.remove_from_list(store::LIST_WATCH_LATER, "movie", "tt_race", 2_000));

    let mut ack_t1 = sync::PushAck {
        was_full_push: false,
        complete: true,
        ..Default::default()
    };
    ack_t1.record_chunk(&[], &items_t1, &[], &[], &[]);
    sync::apply_push_ack(&mut data, &ack_t1);

    let (_, items_after) = sync::build_pending_lists_push_payload(&data);
    assert_eq!(items_after.len(), 1);
    assert!(items_after[0].removed);
    assert_eq!(items_after[0].updated_at_ms, 2_000);
}

#[test]
fn dropped_connection_mid_push_preserves_remaining_and_retries_without_loss() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    let total = sync::PUSH_BATCH_CHUNK_SIZE * 2 + 17;
    let mut data = Data::default();
    for i in 0..total {
        data.history.push(Entry {
            meta: Meta {
                id: format!("tt_drop_{i:04}"),
                kind: "movie".into(),
                name: format!("Drop Movie {i}"),
                ..Default::default()
            },
            video_id: format!("tt_drop_{i:04}"),
            position: 60.0,
            duration: 120.0,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            last_stream: None,
            updated_at: 10_000 + i as i64,
        });
    }

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let received_push_chunks = Arc::new(AtomicUsize::new(0));
    let received_push_items = Arc::new(AtomicUsize::new(0));
    let push_chunks_clone = received_push_chunks.clone();
    let push_items_clone = received_push_items.clone();

    let server = thread::spawn(move || {
        let mut cursor = 0i64;
        let mut dropped_once = false;
        let mut total_reqs = 0usize;
        while total_reqs < 7 {
            let (mut stream, _) = listener.accept().unwrap();
            total_reqs += 1;
            let mut buf = Vec::new();
            let mut tmp = [0u8; 16384];
            let sep = loop {
                let n = stream.read(&mut tmp).unwrap();
                assert!(n > 0);
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos;
                }
            };
            let header_text = String::from_utf8_lossy(&buf[..sep]).into_owned();
            let first_line = header_text.lines().next().unwrap_or("");
            let content_len = header_text
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            while buf.len() < sep + 4 + content_len {
                let n = stream.read(&mut tmp).unwrap();
                assert!(n > 0);
                buf.extend_from_slice(&tmp[..n]);
            }

            if first_line.starts_with("GET /v1/sync/pull") {
                let body = serde_json::json!({
                    "cursor": cursor,
                    "progress": [],
                    "library": [],
                    "lists": [],
                    "list_items": [],
                    "release_notifications": [],
                    "ratings": []
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).unwrap();
            } else if first_line.starts_with("POST /v1/sync/push") {
                let chunk_no = push_chunks_clone.fetch_add(1, Ordering::SeqCst) + 1;
                if chunk_no == 2 && !dropped_once {
                    dropped_once = true;
                    drop(stream);
                    continue;
                }
                let parsed: serde_json::Value =
                    serde_json::from_slice(&buf[sep + 4..sep + 4 + content_len]).unwrap();
                let p = parsed["progress"].as_array().unwrap().len();
                push_items_clone.fetch_add(p, Ordering::SeqCst);
                cursor += p as i64;
                let body = serde_json::json!({
                    "cursor": cursor,
                    "applied_progress": p,
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        }
    });

    data.sync_account = Some(sync::SyncAccount {
        server_url: format!("http://{addr}"),
        account_id: "acc_drop".into(),
        email: "drop@example.org".into(),
        token: "tok_drop".into(),
        cursor: 0,
        last_synced_at_ms: 0,
        ratings_backfilled: false,
    });
    data.pending_sync.full_push_needed = true;

    let account = data.sync_account.clone().unwrap();
    let (plan1, is_full1) = build_sync_push_plan(&data);
    assert!(is_full1);
    assert_eq!(plan1.progress.len(), total);
    let err = execute_sync_full(&account, account.pull_cursor(), &plan1, is_full1).unwrap_err();
    assert!(apply_sync_full_error(&mut data, &err));
    assert_eq!(data.sync_account.as_ref().unwrap().cursor, 0);
    assert!(!data.pending_sync.full_push_needed);
    assert_eq!(
        data.pending_sync.progress.len(),
        sync::PUSH_BATCH_CHUNK_SIZE + 17
    );

    let (plan2, is_full2) = build_sync_push_plan(&data);
    assert!(!is_full2);
    assert_eq!(plan2.progress.len(), sync::PUSH_BATCH_CHUNK_SIZE + 17);
    let outcome2 =
        execute_sync_full(&account, account.pull_cursor(), &plan2, is_full2).unwrap();
    assert!(outcome2.followup);
    assert!(!outcome2.force_full_followup);
    apply_sync_pull(&mut data, outcome2.pulled);
    assert_eq!(
        data.sync_account.as_ref().unwrap().cursor,
        sync::PUSH_BATCH_CHUNK_SIZE as i64
    );

    let account3 = data.sync_account.clone().unwrap();
    let (plan3, is_full3) = build_sync_push_plan(&data);
    assert!(!is_full3);
    assert_eq!(plan3.progress.len(), sync::PUSH_BATCH_CHUNK_SIZE + 17);
    let outcome3 =
        execute_sync_full(&account3, account3.pull_cursor(), &plan3, is_full3).unwrap();
    assert!(!outcome3.followup);
    if let Some(ack) = outcome3.ack.as_ref() {
        sync::apply_push_ack(&mut data, ack);
    }
    apply_sync_pull(&mut data, outcome3.pulled);

    server.join().unwrap();
    assert!(data.pending_sync.is_empty());
    assert_eq!(received_push_items.load(Ordering::SeqCst), total);
    assert_eq!(received_push_chunks.load(Ordering::SeqCst), 4);
    assert_eq!(data.sync_account.as_ref().unwrap().cursor, total as i64);
}

#[test]
fn offline_unwatched_and_dismiss_tombstones_survive_restart_and_push_on_reconnect() {
    let mut data = signed_in(50);
    let movie = Meta {
        id: "tt_tomb".into(),
        kind: "movie".into(),
        name: "Tomb Movie".into(),
        ..Default::default()
    };
    data.record(Entry {
        meta: movie.clone(),
        video_id: "tt_tomb".into(),
        position: 500.0,
        duration: 1000.0,
        watched: true,
        times_watched: 1,
        watch_periods: None,
        last_stream: None,
        updated_at: 1_000,
    });
    data.pending_sync.clear();

    let unwatched_records = data.set_videos_watched(&movie, &["tt_tomb".into()], false, 2_000);
    assert_eq!(unwatched_records.len(), 1);
    assert!(data.history.is_empty());

    let restarted: Data = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    let (plan, is_full) = build_sync_push_plan(&restarted);
    assert!(!is_full);
    assert_eq!(plan.progress.len(), 1);
    assert_eq!(plan.progress[0].video_id, "tt_tomb");
    assert!(!plan.progress[0].watched);
    assert_eq!(plan.progress[0].updated_at_ms, 2_000);

    let mut data_dismiss = signed_in(50);
    data_dismiss.pending_sync.mark_progress(sync::ProgressRecord {
        kind: "movie".into(),
        meta_id: "tt_dismiss".into(),
        video_id: "tt_dismiss".into(),
        title: String::new(),
        poster: None,
        position_ms: 0,
        duration_ms: 0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        updated_at_ms: 3_000,
        removed: true,
    });
    let restarted_dismiss: Data =
        serde_json::from_slice(&serde_json::to_vec(&data_dismiss).unwrap()).unwrap();
    let (dismiss_plan, _) = build_sync_push_plan(&restarted_dismiss);
    assert_eq!(dismiss_plan.progress.len(), 1);
    assert!(dismiss_plan.progress[0].removed);
    assert_eq!(dismiss_plan.progress[0].video_id, "tt_dismiss");
}

#[test]
fn fresh_login_cursor_zero_does_full_push_in_500_item_chunks() {
    let mut data = Data::default();
    for i in 0..600 {
        data.add_to_list(
            store::LIST_WATCH_LATER,
            Meta {
                id: format!("tt_init_{i:04}"),
                kind: "movie".into(),
                name: format!("Init {i}"),
                ..Default::default()
            },
            1_000 + i as i64,
        );
    }
    data.sync_account = Some(sync::SyncAccount {
        server_url: "https://sync.example".into(),
        account_id: "acc_new".into(),
        email: "new@example.org".into(),
        token: "tok_new".into(),
        cursor: 0,
        last_synced_at_ms: 0,
        ratings_backfilled: false,
    });
    let (plan, is_full) = build_sync_push_plan(&data);
    assert!(is_full);
    assert_eq!(plan.list_items.len(), 600);
}
