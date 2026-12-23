use super::{
    MprisCommand, MprisDiff, MprisService, MprisSnapshot, OBJECT_PATH, dbus::PlayerInterface,
    state::MprisState, track_id_for_entry,
};
use crate::{
    addon::{Meta, Video},
    player::PlaybackState,
    store::Entry,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
        mpsc as std_mpsc,
    },
    time::{Duration, Instant},
};
use zbus::{
    Connection,
    wire::{OwnedObjectPath, OwnedVariant, Variant},
};

fn sample_meta(kind: &str, name: &str) -> Meta {
    Meta {
        id: "tt1234567".into(),
        kind: kind.into(),
        name: name.into(),
        poster: Some("https://example.com/poster.jpg".into()),
        background: Some("https://example.com/bg.jpg".into()),
        year: Some("2024".into()),
        directors: vec!["Jane Doe".into()],
        ..Default::default()
    }
}

fn sample_video(id: &str, season: u32, episode: u32, title: &str) -> Video {
    Video {
        id: id.into(),
        title: title.into(),
        season,
        episode,
        released: None,
        description: None,
        thumbnail: Some(format!("https://example.com/ep-{season}-{episode}.jpg")),
        rating: None,
        runtime: None,
        season_poster: None,
    }
}

fn sample_entry(meta: Meta, video_id: &str, position: f64, duration: f64) -> Entry {
    Entry {
        meta,
        video_id: video_id.into(),
        position,
        duration,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    }
}

async fn name_has_owner(conn: &Connection, name: &str) -> bool {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "NameHasOwner",
        &(name,),
    )
    .await
    .expect("NameHasOwner")
    .body()
    .deserialize()
    .expect("deserialize bool")
}

#[test]
fn track_id_encoding_always_produces_valid_dbus_object_path() {
    let cases = [
        ("series", "tt0944947:1:2"),
        ("movie", "tt1375666"),
        ("", ""),
        ("custom/kind with spaces", "a/b:c d?e=f&g=h#i_j"),
        ("series", "unicode-日本語-émoji-🎬"),
    ];
    let mut seen = std::collections::HashSet::new();
    for (kind, video_id) in cases {
        let entry = sample_entry(sample_meta(kind, "Title"), video_id, 0.0, 0.0);
        let track_id = track_id_for_entry(&entry);
        assert!(
            track_id.starts_with("/org/lumenfin/track/"),
            "unexpected prefix: {track_id}"
        );
        let parsed = OwnedObjectPath::try_from(track_id.as_str());
        assert!(parsed.is_ok(), "invalid D-Bus path {track_id}: {parsed:?}");
        assert!(seen.insert(track_id), "track_id collision");
    }
}

#[test]
fn snapshot_inactive_and_stopped_states() {
    let state = PlaybackState::default();
    assert_eq!(
        MprisSnapshot::from_session(None, false, &state),
        MprisSnapshot::Inactive
    );
    assert_eq!(
        MprisSnapshot::from_session(None, true, &state),
        MprisSnapshot::Stopped
    );
    assert_eq!(MprisSnapshot::Inactive.playback_status(), "Stopped");
    assert_eq!(MprisSnapshot::Stopped.playback_status(), "Stopped");
    assert!(MprisSnapshot::Inactive.metadata_map().is_empty());
    assert!(MprisSnapshot::Stopped.metadata_map().is_empty());
}

#[test]
fn snapshot_for_series_episode_populates_metadata_and_nav_flags() {
    let mut meta = sample_meta("series", "Severance");
    meta.videos = vec![
        sample_video("tt11280740:1:1", 1, 1, "Good News About Hell"),
        sample_video("tt11280740:1:2", 1, 2, "Half Loop"),
        sample_video("tt11280740:1:3", 1, 3, "In Perpetuity"),
    ];
    let entry = sample_entry(meta, "tt11280740:1:2", 125.5, 3000.0);
    let playback_state = PlaybackState {
        paused: false,
        volume: 75.0,
        muted: false,
        speed: 1.25,
        ..Default::default()
    };

    let snap = MprisSnapshot::from_session(Some(&entry), false, &playback_state);
    let MprisSnapshot::Active(media) = &snap else {
        panic!("expected Active snapshot");
    };
    assert_eq!(media.title, "S01E02 · Half Loop");
    assert_eq!(media.artist, vec!["Severance"]);
    assert_eq!(media.album.as_deref(), Some("Severance — Season 1"));
    assert_eq!(
        media.art_url.as_deref(),
        Some("https://example.com/ep-1-2.jpg")
    );
    assert_eq!(media.length_us, Some(3_000_000_000));
    assert_eq!(media.position_us, 125_500_000);
    assert!(!media.paused);
    assert!((media.rate - 1.25).abs() < 1e-6);
    assert!((media.volume - 0.75).abs() < 1e-6);
    assert!(media.can_go_next);
    assert!(media.can_go_previous);
    assert!(media.can_seek);

    let metadata = snap.metadata_map();
    assert!(metadata.contains_key("mpris:trackid"));
    assert!(metadata.contains_key("mpris:length"));
    assert!(metadata.contains_key("mpris:artUrl"));
    assert!(metadata.contains_key("xesam:title"));
    assert!(metadata.contains_key("xesam:artist"));
    assert!(metadata.contains_key("xesam:album"));
}

#[test]
fn snapshot_for_series_episode_handles_empty_or_redundant_title_and_video_id_fallback() {
    let mut meta = sample_meta("series", "Andor");
    meta.videos = vec![sample_video("tt9253284:1:4", 1, 4, "S01E04")];
    let entry = sample_entry(meta.clone(), "tt9253284:1:4", 10.0, 0.0);
    let snap = MprisSnapshot::from_session(Some(&entry), false, &PlaybackState::default());
    let MprisSnapshot::Active(media) = snap else {
        panic!("expected Active snapshot");
    };
    assert_eq!(media.title, "S01E04");
    assert!(!media.can_go_next);
    assert!(!media.can_go_previous);
    assert!(!media.can_seek);
    assert_eq!(media.length_us, None);

    let fallback_entry = sample_entry(sample_meta("series", "Andor"), "tt9253284:2:5", 5.0, 100.0);
    let fallback_snap =
        MprisSnapshot::from_session(Some(&fallback_entry), false, &PlaybackState::default());
    let MprisSnapshot::Active(fallback_media) = fallback_snap else {
        panic!("expected Active snapshot");
    };
    assert_eq!(fallback_media.title, "S02E05");
    assert_eq!(fallback_media.album.as_deref(), Some("Andor — Season 2"));
}

#[test]
fn snapshot_for_movie_uses_directors_year_and_art_fallbacks_and_mute_volume() {
    let mut meta = sample_meta("movie", "Dune");
    meta.poster = Some("javascript:alert(1)".into());
    meta.background = Some("https://example.com/dune-bg.jpg".into());
    let entry = sample_entry(meta, "tt1160419", 9999.0, 9000.0);
    let playback_state = PlaybackState {
        paused: true,
        volume: 80.0,
        muted: true,
        speed: 5.0,
        ..Default::default()
    };

    let snap = MprisSnapshot::from_session(Some(&entry), false, &playback_state);
    let MprisSnapshot::Active(media) = snap else {
        panic!("expected Active snapshot");
    };
    assert_eq!(media.title, "Dune");
    assert_eq!(media.artist, vec!["Jane Doe"]);
    assert_eq!(media.album.as_deref(), Some("2024"));
    assert_eq!(
        media.art_url.as_deref(),
        Some("https://example.com/dune-bg.jpg")
    );
    assert_eq!(media.position_us, 9_000_000_000);
    assert_eq!(media.volume, 0.0);
    assert_eq!(media.rate, crate::store::PLAYBACK_SPEED_MAX);
    assert!(media.paused);
}

#[test]
fn position_anchor_interpolates_when_playing_and_freezes_when_paused() {
    let t0 = Instant::now();
    let entry = sample_entry(sample_meta("movie", "Test"), "tt1", 10.0, 20.0);
    let playing_snap = MprisSnapshot::from_session(
        Some(&entry),
        false,
        &PlaybackState {
            paused: false,
            speed: 1.5,
            ..Default::default()
        },
    );
    let mut state = MprisState::default();
    state.apply(playing_snap, t0);

    assert_eq!(state.current_position_us(t0), 10_000_000);
    assert_eq!(
        state.current_position_us(t0 + Duration::from_secs(2)),
        13_000_000
    );
    assert_eq!(
        state.current_position_us(t0 + Duration::from_secs(30)),
        20_000_000
    );

    let paused_snap = MprisSnapshot::from_session(
        Some(&entry),
        false,
        &PlaybackState {
            paused: true,
            speed: 1.5,
            ..Default::default()
        },
    );
    state.apply(paused_snap, t0 + Duration::from_secs(2));
    assert_eq!(
        state.current_position_us(t0 + Duration::from_secs(10)),
        10_000_000
    );

    state.apply(MprisSnapshot::Stopped, t0 + Duration::from_secs(11));
    assert_eq!(state.current_position_us(t0 + Duration::from_secs(12)), 0);
}

#[test]
fn seek_jump_detection_emits_only_on_large_same_track_jumps() {
    let t0 = Instant::now();
    let meta = sample_meta("movie", "SeekTest");
    let e1 = sample_entry(meta.clone(), "tt1", 10.0, 100.0);
    let e2_normal = sample_entry(meta.clone(), "tt1", 12.1, 100.0);
    let e3_seek = sample_entry(meta.clone(), "tt1", 40.0, 100.0);
    let e4_new_track = sample_entry(meta, "tt2", 0.0, 100.0);

    let ps = PlaybackState::default();
    let mut state = MprisState::default();

    let first = state.apply(MprisSnapshot::from_session(Some(&e1), false, &ps), t0);
    assert_eq!(first.seeked_us, None);

    let normal = state.apply(
        MprisSnapshot::from_session(Some(&e2_normal), false, &ps),
        t0 + Duration::from_secs(2),
    );
    assert_eq!(normal.seeked_us, None);

    let seeked = state.apply(
        MprisSnapshot::from_session(Some(&e3_seek), false, &ps),
        t0 + Duration::from_secs(3),
    );
    assert_eq!(seeked.seeked_us, Some(40_000_000));

    let track_change = state.apply(
        MprisSnapshot::from_session(Some(&e4_new_track), false, &ps),
        t0 + Duration::from_secs(4),
    );
    assert_eq!(track_change.seeked_us, None);
}

#[test]
fn set_position_ignores_negative_positions() {
    let (tx, rx) = std_mpsc::channel();
    let iface = PlayerInterface {
        state: Arc::new(RwLock::new(MprisState::default())),
        on_command: Arc::new(move |cmd| {
            let _ = tx.send(cmd);
        }),
    };
    let track_id = OwnedObjectPath::try_from("/org/lumenfin/track/1").unwrap();

    iface.set_position(track_id.clone(), -1);
    iface.set_position(track_id.clone(), i64::MIN);
    assert!(rx.try_recv().is_err());

    iface.set_position(track_id.clone(), 0);
    assert_eq!(
        rx.try_recv().unwrap(),
        MprisCommand::SetPosition {
            track_id: "/org/lumenfin/track/1".into(),
            position_secs: 0.0,
        }
    );

    iface.set_position(track_id, 90_500_000);
    assert_eq!(
        rx.try_recv().unwrap(),
        MprisCommand::SetPosition {
            track_id: "/org/lumenfin/track/1".into(),
            position_secs: 90.5,
        }
    );
}

#[test]
fn property_diff_ignores_position_ticks_and_flags_real_changes() {
    let meta = sample_meta("movie", "DiffTest");
    let e1 = sample_entry(meta.clone(), "tt1", 10.0, 100.0);
    let e2 = sample_entry(meta, "tt1", 10.5, 100.0);
    let ps = PlaybackState::default();

    let s1 = MprisSnapshot::from_session(Some(&e1), false, &ps);
    let s2 = MprisSnapshot::from_session(Some(&e2), false, &ps);
    assert!(!MprisDiff::between(&s1, &s2).any());

    let paused_ps = PlaybackState {
        paused: true,
        volume: 50.0,
        ..Default::default()
    };
    let s3 = MprisSnapshot::from_session(Some(&e2), false, &paused_ps);
    let diff = MprisDiff::between(&s2, &s3);
    assert!(diff.playback_status);
    assert!(diff.volume);
    assert!(!diff.metadata);
    assert!(!diff.rate);
    assert!(!diff.can_seek);
}

#[test]
fn live_session_dbus_mpris_roundtrip() {
    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build test tokio runtime");

    let client_conn = match runtime.block_on(Connection::session()) {
        Ok(conn) => conn,
        Err(_) => return,
    };

    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let bus_prefix = format!(
        "org.mpris.MediaPlayer2.lumenfin_test_{}_{}",
        std::process::id(),
        seq
    );
    let (cmd_tx, cmd_rx) = std_mpsc::channel();
    let mut service = MprisService::with_bus_name_prefix(bus_prefix.clone(), move |cmd| {
        let _ = cmd_tx.send(cmd);
    });

    assert_eq!(service.sync_ready(), None);
    assert!(!runtime.block_on(name_has_owner(&client_conn, &bus_prefix)));

    let mut meta = sample_meta("series", "The Bear");
    meta.videos = vec![
        sample_video("tt14452776:1:1", 1, 1, "System"),
        sample_video("tt14452776:1:2", 1, 2, "Hands"),
    ];
    let entry = sample_entry(meta, "tt14452776:1:1", 42.0, 1800.0);
    let track_id = track_id_for_entry(&entry);
    let active_snap = MprisSnapshot::from_session(
        Some(&entry),
        false,
        &PlaybackState {
            paused: false,
            volume: 85.0,
            muted: false,
            speed: 1.0,
            ..Default::default()
        },
    );
    service.update(active_snap);
    let owned = service.sync_ready().expect("expected acquired bus name");
    assert_eq!(owned, bus_prefix);

    runtime.block_on(async {
        let root_props: HashMap<String, OwnedVariant> = client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "GetAll",
                &("org.mpris.MediaPlayer2",),
            )
            .await
            .expect("GetAll root")
            .body()
            .deserialize()
            .expect("deserialize root props");
        assert_eq!(
            String::try_from(root_props.get("Identity").unwrap().try_clone().unwrap()).unwrap(),
            "Lumenfin"
        );
        assert_eq!(
            String::try_from(root_props.get("DesktopEntry").unwrap().try_clone().unwrap()).unwrap(),
            "lumenfin"
        );
        assert!(bool::try_from(root_props.get("CanRaise").unwrap()).unwrap());
        assert!(bool::try_from(root_props.get("CanQuit").unwrap()).unwrap());

        let player_props: HashMap<String, OwnedVariant> = client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "GetAll",
                &("org.mpris.MediaPlayer2.Player",),
            )
            .await
            .expect("GetAll player")
            .body()
            .deserialize()
            .expect("deserialize player props");
        assert_eq!(
            String::try_from(
                player_props
                    .get("PlaybackStatus")
                    .unwrap()
                    .try_clone()
                    .unwrap()
            )
            .unwrap(),
            "Playing"
        );
        assert!(bool::try_from(player_props.get("CanGoNext").unwrap()).unwrap());
        assert!(!bool::try_from(player_props.get("CanGoPrevious").unwrap()).unwrap());
        assert!(bool::try_from(player_props.get("CanSeek").unwrap()).unwrap());
        assert!(bool::try_from(player_props.get("CanControl").unwrap()).unwrap());

        let metadata: HashMap<String, OwnedVariant> =
            HashMap::try_from(player_props.get("Metadata").unwrap().try_clone().unwrap())
                .expect("deserialize metadata");
        assert_eq!(
            String::try_from(metadata.get("xesam:title").unwrap().try_clone().unwrap()).unwrap(),
            "S01E01 · System"
        );
        let meta_track_id =
            OwnedObjectPath::try_from(metadata.get("mpris:trackid").unwrap().try_clone().unwrap())
                .unwrap();
        assert_eq!(meta_track_id.as_str(), track_id.as_str());
        assert_eq!(
            i64::try_from(metadata.get("mpris:length").unwrap()).unwrap(),
            1_800_000_000
        );
        assert_eq!(
            String::try_from(metadata.get("mpris:artUrl").unwrap().try_clone().unwrap()).unwrap(),
            "https://example.com/ep-1-1.jpg"
        );
        assert_eq!(
            Vec::<String>::try_from(metadata.get("xesam:artist").unwrap().try_clone().unwrap())
                .unwrap(),
            vec!["The Bear".to_owned()]
        );
        assert_eq!(
            String::try_from(metadata.get("xesam:album").unwrap().try_clone().unwrap()).unwrap(),
            "The Bear — Season 1"
        );
        let position = i64::try_from(player_props.get("Position").unwrap()).unwrap();
        assert!(
            (42_000_000..=1_800_000_000).contains(&position),
            "unexpected position: {position}"
        );

        let introspect_xml: String = client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.freedesktop.DBus.Introspectable"),
                "Introspect",
                &(),
            )
            .await
            .expect("Introspect")
            .body()
            .deserialize()
            .expect("deserialize xml");
        assert!(introspect_xml.contains("org.mpris.MediaPlayer2.Player"));
        assert!(introspect_xml.contains("EmitsChangedSignal\" value=\"false\""));

        for method in ["Pause", "Play", "PlayPause", "Stop", "Next", "Previous"] {
            client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.mpris.MediaPlayer2.Player"),
                    method,
                    &(),
                )
                .await
                .unwrap_or_else(|e| panic!("call {method} failed: {e}"));
        }

        client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.mpris.MediaPlayer2.Player"),
                "Seek",
                &(10_000_000i64,),
            )
            .await
            .expect("Seek");

        let path_arg = OwnedObjectPath::try_from(track_id.as_str()).unwrap();
        client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.mpris.MediaPlayer2.Player"),
                "SetPosition",
                &(path_arg, 120_000_000i64),
            )
            .await
            .expect("SetPosition");

        client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &(
                    "org.mpris.MediaPlayer2.Player",
                    "Volume",
                    Variant::from(0.65f64),
                ),
            )
            .await
            .expect("Set Volume");

        client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &(
                    "org.mpris.MediaPlayer2.Player",
                    "Rate",
                    Variant::from(1.5f64),
                ),
            )
            .await
            .expect("Set Rate");

        client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.mpris.MediaPlayer2"),
                "Raise",
                &(),
            )
            .await
            .expect("Raise");

        client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.mpris.MediaPlayer2"),
                "Quit",
                &(),
            )
            .await
            .expect("Quit");
    });

    let received: Vec<MprisCommand> = (0..12)
        .map(|_| {
            cmd_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("expected MPRIS command")
        })
        .collect();
    assert_eq!(
        received,
        vec![
            MprisCommand::Pause,
            MprisCommand::Play,
            MprisCommand::PlayPause,
            MprisCommand::Stop,
            MprisCommand::Next,
            MprisCommand::Previous,
            MprisCommand::Seek { offset_secs: 10.0 },
            MprisCommand::SetPosition {
                track_id: track_id.clone(),
                position_secs: 120.0,
            },
            MprisCommand::SetVolume(0.65),
            MprisCommand::SetRate(1.5),
            MprisCommand::Raise,
            MprisCommand::Quit,
        ]
    );

    let (mut props_stream, mut seeked_stream) = runtime.block_on(async {
        let props_rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(owned.as_str())
            .path(OBJECT_PATH)
            .interface("org.freedesktop.DBus.Properties")
            .member("PropertiesChanged")
            .build()
            .expect("props match rule");
        let seeked_rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(owned.as_str())
            .path(OBJECT_PATH)
            .interface("org.mpris.MediaPlayer2.Player")
            .member("Seeked")
            .build()
            .expect("seeked match rule");
        let props = zbus::MessageStream::for_match_rule(props_rule, &client_conn, None)
            .await
            .expect("subscribe PropertiesChanged");
        let seeked = zbus::MessageStream::for_match_rule(seeked_rule, &client_conn, None)
            .await
            .expect("subscribe Seeked");
        (props, seeked)
    });

    let mut seeked_entry = entry.clone();
    seeked_entry.position = 300.0;
    let paused_snap = MprisSnapshot::from_session(
        Some(&seeked_entry),
        false,
        &PlaybackState {
            paused: true,
            volume: 65.0,
            speed: 1.5,
            ..Default::default()
        },
    );
    service.update(paused_snap.clone());
    assert_eq!(service.sync_ready().as_deref(), Some(owned.as_str()));

    let status_after: String = runtime.block_on(async {
        use std::pin::Pin;
        use std::task::{Context, Poll};
        use zbus::export::futures_core::Stream;

        async fn next_msg(stream: &mut zbus::MessageStream) -> zbus::Result<zbus::Message> {
            std::future::poll_fn(|cx: &mut Context<'_>| {
                match Pin::new(&mut *stream).poll_next(cx) {
                    Poll::Ready(Some(item)) => Poll::Ready(item),
                    Poll::Ready(None) => {
                        Poll::Ready(Err(zbus::Error::Failure("stream ended".into())))
                    }
                    Poll::Pending => Poll::Pending,
                }
            })
            .await
        }

        let mut saw_paused_signal = false;
        for _ in 0..8 {
            let msg = tokio::time::timeout(Duration::from_secs(2), next_msg(&mut props_stream))
                .await
                .expect("PropertiesChanged timeout")
                .expect("PropertiesChanged message");
            let (iface, changed, _invalidated): (
                String,
                HashMap<String, OwnedVariant>,
                Vec<String>,
            ) = msg
                .body()
                .deserialize()
                .expect("deserialize PropertiesChanged");
            if iface == "org.mpris.MediaPlayer2.Player"
                && let Some(val) = changed.get("PlaybackStatus")
                && String::try_from(val.try_clone().unwrap()).as_deref() == Ok("Paused")
            {
                saw_paused_signal = true;
                break;
            }
        }
        assert!(
            saw_paused_signal,
            "expected PropertiesChanged with PlaybackStatus=Paused"
        );

        let seeked_msg = tokio::time::timeout(Duration::from_secs(2), next_msg(&mut seeked_stream))
            .await
            .expect("Seeked timeout")
            .expect("Seeked message");
        let seeked_pos: i64 = seeked_msg.body().deserialize().expect("deserialize Seeked");
        assert_eq!(seeked_pos, 300_000_000);

        if let Ok(output) = std::process::Command::new("busctl")
            .args(["--user", "introspect", owned.as_str(), OBJECT_PATH])
            .output()
        {
            assert!(
                output.status.success(),
                "busctl introspect failed: {output:?}"
            );
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(stdout.contains("org.mpris.MediaPlayer2.Player"));
            assert!(stdout.contains(".PlaybackStatus"));
            assert!(stdout.contains("\"Paused\""));
        }

        let val: OwnedVariant = client_conn
            .call_method(
                Some(owned.as_str()),
                OBJECT_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.mpris.MediaPlayer2.Player", "PlaybackStatus"),
            )
            .await
            .expect("Get PlaybackStatus")
            .body()
            .deserialize()
            .expect("deserialize status variant");
        String::try_from(val).expect("string status")
    });
    assert_eq!(status_after, "Paused");

    service.update(MprisSnapshot::Inactive);
    assert_eq!(service.sync_ready(), None);
    assert!(!runtime.block_on(name_has_owner(&client_conn, &owned)));

    service.update(paused_snap.clone());
    assert_eq!(service.sync_ready().as_deref(), Some(bus_prefix.as_str()));

    let mut second = MprisService::with_bus_name_prefix(bus_prefix.clone(), |_| {});
    second.update(paused_snap);
    let fallback_name = second.sync_ready().expect("expected fallback bus name");
    assert_eq!(
        fallback_name,
        format!("{bus_prefix}.instance{}", std::process::id())
    );

    second.shutdown();
    service.shutdown();

    for name in [bus_prefix.as_str(), fallback_name.as_str()] {
        let owned_after_shutdown = runtime.block_on(name_has_owner(&client_conn, name));
        assert!(
            !owned_after_shutdown,
            "expected {name} to be released after shutdown"
        );
    }
}
