use super::{
    BinaryIdentity, MprisAction, PlaybackMsgNotifyKind, ReceiveNotifyCheck, UpdateWatchState,
    apply_sync_pull, handle_sync_push, pull_requires_save, resolve_mpris_command,
    should_notify_for_receive,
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
fn local_push_does_not_skip_another_devices_progress() {
    for push_first in [false, true] {
        let mut data = signed_in(10);
        let remote_cursor = 12;
        let pull = sync::SyncPullResponse {
            cursor: 11,
            ..Default::default()
        };
        if push_first {
            handle_sync_push(&mut data, Ok(()));
            assert_eq!(data.sync_account.as_ref().unwrap().cursor, 10);
            apply_sync_pull(&mut data, pull);
        } else {
            apply_sync_pull(&mut data, pull);
            handle_sync_push(&mut data, Ok(()));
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
