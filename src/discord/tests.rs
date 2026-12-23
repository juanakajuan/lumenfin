use super::{
    ipc::{read_frame, socket_candidates, write_frame},
    presence::{MAX_DISCORD_TEXT_CHARS, expected_start_epoch},
    *,
};
use crate::{
    addon::{Meta, Video},
    store::Entry,
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    os::unix::net::UnixListener,
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

fn sample_movie_entry() -> Entry {
    Entry {
        meta: Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            poster: Some("https://images.example/matrix.jpg".into()),
            year: Some("1999".into()),
            ..Meta::default()
        },
        video_id: "tt0133093".into(),
        position: 615.4,
        duration: 8160.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    }
}

fn sample_series_entry() -> Entry {
    Entry {
        meta: Meta {
            id: "tt0903747".into(),
            kind: "series".into(),
            name: "Breaking Bad".into(),
            poster: Some("https://images.example/bb.jpg".into()),
            year: Some("2008".into()),
            videos: vec![Video {
                id: "tt0903747:5:14".into(),
                title: "Ozymandias".into(),
                season: 5,
                episode: 14,
                ..Video::default()
            }],
            ..Meta::default()
        },
        video_id: "tt0903747:5:14".into(),
        position: 1200.0,
        duration: 2880.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    }
}

fn wait_for_status(rx: &mpsc::Receiver<Status>, target: &Status) {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(status) => {
                if &status == target {
                    return;
                }
                seen.push(status);
            }
            Err(_) => break,
        }
    }
    panic!("did not reach status {target:?}; observed {seen:?}");
}

#[test]
fn client_id_parsing_and_env_precedence() {
    assert_eq!(ClientId::parse(""), Err(ClientIdError::Empty));
    assert_eq!(ClientId::parse("   "), Err(ClientIdError::Empty));
    assert_eq!(
        ClientId::parse("1234567890123456"),
        Err(ClientIdError::InvalidFormat)
    );
    assert_eq!(
        ClientId::parse("12345678901234567890123"),
        Err(ClientIdError::InvalidFormat)
    );
    assert_eq!(
        ClientId::parse("000000000000000000"),
        Err(ClientIdError::InvalidFormat)
    );
    assert_eq!(
        ClientId::parse("999999999999999999999"),
        Err(ClientIdError::InvalidFormat)
    );
    assert_eq!(
        ClientId::parse("12345678901234567a"),
        Err(ClientIdError::InvalidFormat)
    );

    let valid = ClientId::parse("  1234567890123456789  ").unwrap();
    assert_eq!(valid.as_str(), "1234567890123456789");

    assert_eq!(
        resolve_client_id("111111111111111111", Some("222222222222222222")),
        ClientIdSource::EnvOverride(ClientId::parse("222222222222222222").unwrap())
    );
    assert_eq!(
        resolve_client_id("111111111111111111", Some("   ")),
        ClientIdSource::Configured(ClientId::parse("111111111111111111").unwrap())
    );
    assert_eq!(
        resolve_client_id("111111111111111111", Some("not-a-snowflake")),
        ClientIdSource::InvalidEnvOverride
    );
    assert_eq!(
        resolve_client_id("bad-id", None),
        ClientIdSource::InvalidConfigured
    );
    assert_eq!(resolve_client_id("", None), ClientIdSource::Missing);
}

#[test]
fn socket_candidates_honors_override_and_deduplicates_paths() {
    let explicit = socket_candidates(
        Some(" /custom/discord.sock "),
        &[PathBuf::from("/run/user/1000")],
    );
    assert_eq!(explicit, vec![PathBuf::from("/custom/discord.sock")]);

    let dirs = vec![
        PathBuf::from("/run/user/1000"),
        PathBuf::from("/tmp"),
        PathBuf::from("/tmp"),
    ];
    let paths = socket_candidates(None, &dirs);
    assert!(paths.contains(&PathBuf::from("/run/user/1000/discord-ipc-0")));
    assert!(paths.contains(&PathBuf::from("/run/user/1000/discord-ipc-9")));
    assert!(paths.contains(&PathBuf::from(
        "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0"
    )));
    assert!(paths.contains(&PathBuf::from("/run/user/1000/snap.discord/discord-ipc-0")));
    assert!(paths.contains(&PathBuf::from(
        "/run/user/1000/.flatpak/com.discordapp.Discord/xdg-run/discord-ipc-0"
    )));
    assert!(paths.contains(&PathBuf::from("/tmp/discord-ipc-0")));
    let unique: HashSet<_> = paths.iter().collect();
    assert_eq!(unique.len(), paths.len());
}

#[test]
fn snapshot_extraction_sanitizes_fields_and_parses_episode_fallback() {
    assert_eq!(
        PresenceSnapshot::from_session(None, false),
        PresenceSnapshot::Idle
    );

    let mut series = sample_series_entry();
    series.meta.rating = Some(" 9.5/10 ".into());
    series.meta.genres = vec![
        " Crime ".into(),
        "crime".into(),
        "Drama".into(),
        "Thriller".into(),
    ];
    let PresenceSnapshot::Watching(media) = PresenceSnapshot::from_session(Some(&series), false)
    else {
        panic!("expected Watching snapshot");
    };
    assert_eq!(media.kind, MediaKind::Series);
    assert_eq!(media.imdb_id.as_deref(), Some("tt0903747"));
    assert_eq!(media.rating.as_deref(), Some("9.5"));
    assert_eq!(media.genres, vec!["Crime".to_owned(), "Drama".to_owned()]);
    assert_eq!(
        media.episode,
        Some(EpisodeInfo {
            season: 5,
            episode: 14,
            title: "Ozymandias".into(),
        })
    );
    assert_eq!(
        media.poster.as_deref(),
        Some("https://images.example/bb.jpg")
    );

    series.meta.id = "kitsu:42".into();
    series.meta.imdb_id = Some("TT0903747:5:14".into());
    let PresenceSnapshot::Watching(imdb_from_field) =
        PresenceSnapshot::from_session(Some(&series), false)
    else {
        panic!("expected Watching snapshot");
    };
    assert_eq!(imdb_from_field.imdb_id.as_deref(), Some("tt0903747"));

    series.meta.imdb_id = None;
    series.meta.id = "TT0133093:1:1".into();
    let PresenceSnapshot::Watching(imdb_from_id) =
        PresenceSnapshot::from_session(Some(&series), false)
    else {
        panic!("expected Watching snapshot");
    };
    assert_eq!(imdb_from_id.imdb_id.as_deref(), Some("tt0133093"));

    series.meta.id = "kitsu:42".into();
    series.meta.videos.clear();
    series.video_id = "kitsu:42:2:7".into();
    series.meta.poster = Some(format!("https://images.example/{}", "a".repeat(260)));
    series.meta.rating = Some("11.0".into());
    series.position = 9999.0;
    series.duration = 2400.0;
    let PresenceSnapshot::Watching(fallback) = PresenceSnapshot::from_session(Some(&series), true)
    else {
        panic!("expected Watching snapshot");
    };
    assert_eq!(
        fallback.episode,
        Some(EpisodeInfo {
            season: 2,
            episode: 7,
            title: String::new(),
        })
    );
    assert!(fallback.imdb_id.is_none());
    assert!(fallback.rating.is_none());
    assert!(fallback.poster.is_none());
    assert_eq!(fallback.position_secs, 2400.0);
    assert!(fallback.paused);

    let mut bad_numbers = sample_movie_entry();
    bad_numbers.meta.id = "tt123456".into();
    bad_numbers.meta.imdb_id = Some("tt12345678901".into());
    bad_numbers.meta.rating = Some("0.0".into());
    bad_numbers.meta.poster = Some("ftp://invalid.example/poster.jpg".into());
    bad_numbers.position = f64::NAN;
    bad_numbers.duration = -15.0;
    let PresenceSnapshot::Watching(sanitized) =
        PresenceSnapshot::from_session(Some(&bad_numbers), false)
    else {
        panic!("expected Watching snapshot");
    };
    assert!(sanitized.imdb_id.is_none());
    assert!(sanitized.rating.is_none());
    assert!(sanitized.poster.is_none());
    assert_eq!(sanitized.position_secs, 0.0);
    assert_eq!(sanitized.duration_secs, 0.0);
}

#[test]
fn poster_precedence_prefers_video_season_poster_then_map_then_meta_then_thumbnail() {
    let mut entry = sample_series_entry();
    entry.meta.poster = Some("https://images.example/meta-poster.jpg".into());
    entry
        .meta
        .season_posters
        .insert(5, "https://images.example/map-s5.jpg".into());
    entry.meta.videos[0].season_poster = Some("https://images.example/video-s5.jpg".into());
    entry.meta.videos[0].thumbnail = Some("https://images.example/ep-thumb.jpg".into());

    let PresenceSnapshot::Watching(p1) = PresenceSnapshot::from_session(Some(&entry), false) else {
        panic!("expected Watching");
    };
    assert_eq!(
        p1.poster.as_deref(),
        Some("https://images.example/video-s5.jpg")
    );

    entry.meta.videos[0].season_poster = Some("ftp://invalid.example/bad.jpg".into());
    let PresenceSnapshot::Watching(p2) = PresenceSnapshot::from_session(Some(&entry), false) else {
        panic!("expected Watching");
    };
    assert_eq!(
        p2.poster.as_deref(),
        Some("https://images.example/map-s5.jpg")
    );

    entry.meta.season_posters.clear();
    let PresenceSnapshot::Watching(p3) = PresenceSnapshot::from_session(Some(&entry), false) else {
        panic!("expected Watching");
    };
    assert_eq!(
        p3.poster.as_deref(),
        Some("https://images.example/meta-poster.jpg")
    );

    entry.meta.poster = None;
    let PresenceSnapshot::Watching(p4) = PresenceSnapshot::from_session(Some(&entry), false) else {
        panic!("expected Watching");
    };
    assert_eq!(
        p4.poster.as_deref(),
        Some("https://images.example/ep-thumb.jpg")
    );
}

#[test]
fn activity_payload_formats_movies_series_paused_short_and_long_utf8_titles() {
    let mut movie_entry = sample_movie_entry();
    movie_entry.meta.rating = Some("8.7/10".into());
    movie_entry.meta.genres = vec!["Sci-Fi".into(), "Action".into(), "Thriller".into()];
    let PresenceSnapshot::Watching(movie) =
        PresenceSnapshot::from_session(Some(&movie_entry), false)
    else {
        panic!("expected movie snapshot");
    };
    let payload = build_activity_payload(&movie, 1_700_000_000, 4242, "n1");
    assert_eq!(payload["cmd"], "SET_ACTIVITY");
    assert_eq!(payload["args"]["pid"], 4242);
    assert_eq!(payload["nonce"], "n1");
    let activity = &payload["args"]["activity"];
    assert_eq!(activity["type"], 3);
    assert_eq!(activity["status_display_type"], 0);
    assert_eq!(activity["instance"], false);
    assert_eq!(activity["details"], "The Matrix (1999)");
    assert_eq!(activity["state"], "Movie · Sci-Fi, Action");
    assert_eq!(activity["timestamps"]["start"], 1_700_000_000 - 615);
    assert_eq!(activity["timestamps"]["end"], 1_700_000_000 - 615 + 8160);
    assert_eq!(
        activity["assets"]["large_image"],
        "https://images.example/matrix.jpg"
    );
    assert_eq!(
        activity["assets"]["large_text"],
        "The Matrix (1999) · IMDb 8.7"
    );
    assert_eq!(
        activity["buttons"],
        json!([{
            "label": "View on IMDb",
            "url": "https://www.imdb.com/title/tt0133093/",
        }])
    );

    let movie_with_year_in_title = WatchingMedia {
        title: "The Matrix (1999)".into(),
        genres: Vec::new(),
        ..(*movie).clone()
    };
    let rating_fallback_payload =
        build_activity_payload(&movie_with_year_in_title, 1_700_000_000, 4242, "n1b");
    assert_eq!(
        rating_fallback_payload["args"]["activity"]["details"],
        "The Matrix (1999)"
    );
    assert_eq!(
        rating_fallback_payload["args"]["activity"]["state"],
        "Movie · IMDb 8.7"
    );
    assert_eq!(
        rating_fallback_payload["args"]["activity"]["assets"]["large_text"],
        "The Matrix (1999) · IMDb 8.7"
    );

    let plain_movie = WatchingMedia {
        genres: Vec::new(),
        rating: None,
        imdb_id: None,
        ..*movie
    };
    let plain_movie_payload = build_activity_payload(&plain_movie, 1_700_000_000, 4242, "n1c");
    assert_eq!(plain_movie_payload["args"]["activity"]["state"], "Movie");
    assert_eq!(
        plain_movie_payload["args"]["activity"]["assets"]["large_text"],
        "The Matrix (1999)"
    );
    assert!(
        plain_movie_payload["args"]["activity"]
            .get("buttons")
            .is_none()
    );

    let mut series_entry = sample_series_entry();
    series_entry.meta.rating = Some("9.5".into());
    let PresenceSnapshot::Watching(series_playing) =
        PresenceSnapshot::from_session(Some(&series_entry), false)
    else {
        panic!("expected series snapshot");
    };
    let series_payload = build_activity_payload(&series_playing, 1_700_001_000, 100, "n2");
    assert_eq!(series_payload["args"]["activity"]["status_display_type"], 0);
    assert_eq!(
        series_payload["args"]["activity"]["details"],
        "Breaking Bad"
    );
    assert_eq!(
        series_payload["args"]["activity"]["state"],
        "S05E14 · Ozymandias"
    );
    assert_eq!(
        series_payload["args"]["activity"]["assets"]["large_text"],
        "Breaking Bad (2008) · Season 5"
    );
    assert_eq!(
        series_payload["args"]["activity"]["buttons"],
        json!([{
            "label": "View on IMDb",
            "url": "https://www.imdb.com/title/tt0903747/",
        }])
    );

    for redundant in [
        "Episode 14",
        "EPISODE 14",
        "ep 14",
        "Ep. 14",
        "e14",
        "E014",
        "S05E14",
    ] {
        let mut ep_media = series_playing.clone();
        ep_media.episode.as_mut().unwrap().title = redundant.into();
        let p = build_activity_payload(&ep_media, 1_700_001_000, 100, "n2r");
        assert_eq!(
            p["args"]["activity"]["state"], "S05E14",
            "expected redundant title {redundant:?} to be omitted"
        );
    }

    let mut ep_special = series_playing.clone();
    ep_special.episode = Some(EpisodeInfo {
        season: 0,
        episode: 1,
        title: "Episode 1: Pilot".into(),
    });
    let special_payload = build_activity_payload(&ep_special, 1_700_001_000, 100, "n2s");
    assert_eq!(
        special_payload["args"]["activity"]["state"],
        "S00E01 · Episode 1: Pilot"
    );
    assert_eq!(
        special_payload["args"]["activity"]["assets"]["large_text"],
        "Breaking Bad (2008) · IMDb 9.5"
    );

    let PresenceSnapshot::Watching(series_paused) =
        PresenceSnapshot::from_session(Some(&sample_series_entry()), true)
    else {
        panic!("expected paused series snapshot");
    };
    let paused_payload = build_activity_payload(&series_paused, 1_700_001_000, 100, "n3");
    assert_eq!(
        paused_payload["args"]["activity"]["state"],
        "Paused · S05E14 · 20:00 / 48:00"
    );
    assert!(
        paused_payload["args"]["activity"]
            .get("timestamps")
            .is_none()
    );

    let short_with_year = WatchingMedia {
        title: "M".into(),
        kind: MediaKind::Movie,
        video_id: "tt0022100".into(),
        imdb_id: Some("tt0022100".into()),
        year: Some("1931".into()),
        rating: None,
        genres: Vec::new(),
        poster: None,
        episode: None,
        position_secs: 30.0,
        duration_secs: 0.0,
        paused: false,
    };
    let short_year_payload = build_activity_payload(&short_with_year, 1_700_000_100, 7, "n4");
    assert_eq!(
        short_year_payload["args"]["activity"]["details"],
        "M (1931)"
    );
    assert_eq!(
        short_year_payload["args"]["activity"]["timestamps"]["start"],
        1_700_000_070
    );
    assert!(
        short_year_payload["args"]["activity"]["timestamps"]
            .get("end")
            .is_none()
    );

    let short_no_year = WatchingMedia {
        title: "X".into(),
        year: None,
        poster: Some("https://images.example/x.jpg".into()),
        ..short_with_year.clone()
    };
    let short_plain_payload = build_activity_payload(&short_no_year, 1_700_000_100, 7, "n5");
    assert_eq!(
        short_plain_payload["args"]["activity"]["details"],
        "X · Lumenfin"
    );
    assert_eq!(
        short_plain_payload["args"]["activity"]["assets"]["large_text"],
        "X · Lumenfin"
    );

    let series_no_ep = WatchingMedia {
        title: "Dark".into(),
        kind: MediaKind::Series,
        year: Some("2017".into()),
        genres: vec!["Sci-Fi".into(), "Mystery".into()],
        ..short_with_year.clone()
    };
    assert_eq!(
        build_activity_payload(&series_no_ep, 1_700_000_100, 7, "n5s1")["args"]["activity"]["state"],
        "Series · Sci-Fi, Mystery"
    );
    let series_no_ep_no_genres = WatchingMedia {
        genres: Vec::new(),
        ..series_no_ep.clone()
    };
    assert_eq!(
        build_activity_payload(&series_no_ep_no_genres, 1_700_000_100, 7, "n5s2")["args"]["activity"]
            ["state"],
        "Series (2017)"
    );
    let other_kind = WatchingMedia {
        title: "Live Concert".into(),
        kind: MediaKind::Other,
        year: Some("2024".into()),
        ..short_with_year.clone()
    };
    assert_eq!(
        build_activity_payload(&other_kind, 1_700_000_100, 7, "n5o")["args"]["activity"]["state"],
        "Watching on Lumenfin (2024)"
    );

    let long_utf8 = WatchingMedia {
        title: "日本語タイトル🎬".repeat(30),
        ..short_with_year
    };
    let long_payload = build_activity_payload(&long_utf8, 1_700_000_100, 7, "n6");
    let details = long_payload["args"]["activity"]["details"]
        .as_str()
        .unwrap();
    assert_eq!(details.chars().count(), MAX_DISCORD_TEXT_CHARS);
    assert!(details.ends_with('…'));

    let clear = build_clear_payload(4242, "clear-1");
    assert_eq!(clear["cmd"], "SET_ACTIVITY");
    assert_eq!(clear["args"]["pid"], 4242);
    assert!(clear["args"]["activity"].is_null());
    assert_eq!(clear["nonce"], "clear-1");
}

#[test]
fn throttle_logic_handles_transitions_drift_seeks_and_pause() {
    let PresenceSnapshot::Watching(base) =
        PresenceSnapshot::from_session(Some(&sample_movie_entry()), false)
    else {
        panic!("expected Watching");
    };

    assert!(!should_publish(
        None,
        &PresenceSnapshot::Idle,
        1_000,
        Duration::from_secs(10)
    ));
    assert!(should_publish(
        None,
        &PresenceSnapshot::Watching(base.clone()),
        1_000,
        Duration::ZERO
    ));

    let published = PublishedPresence {
        media: (*base).clone(),
        start_epoch_secs: Some(expected_start_epoch(&base, 1_000)),
    };

    assert!(should_publish(
        Some(&published),
        &PresenceSnapshot::Idle,
        1_000,
        Duration::ZERO
    ));

    let mut steady = base.clone();
    steady.position_secs += 5.0;
    assert!(!should_publish(
        Some(&published),
        &PresenceSnapshot::Watching(steady),
        1_005,
        Duration::from_secs(5)
    ));

    let mut sought = base.clone();
    sought.position_secs += 15.0;
    assert!(!should_publish(
        Some(&published),
        &PresenceSnapshot::Watching(sought.clone()),
        1_000,
        Duration::from_millis(400)
    ));
    assert!(should_publish(
        Some(&published),
        &PresenceSnapshot::Watching(sought),
        1_001,
        Duration::from_secs(1)
    ));

    let mut paused = base.clone();
    paused.paused = true;
    assert!(should_publish(
        Some(&published),
        &PresenceSnapshot::Watching(paused.clone()),
        1_000,
        Duration::ZERO
    ));

    let published_paused = PublishedPresence {
        media: (*paused).clone(),
        start_epoch_secs: None,
    };
    let mut tiny_seek = paused.clone();
    tiny_seek.position_secs += 1.0;
    assert!(!should_publish(
        Some(&published_paused),
        &PresenceSnapshot::Watching(tiny_seek),
        1_005,
        Duration::from_secs(5)
    ));
    let mut real_seek = paused;
    real_seek.position_secs += 3.0;
    assert!(should_publish(
        Some(&published_paused),
        &PresenceSnapshot::Watching(real_seek),
        1_005,
        Duration::from_secs(2)
    ));

    let mut duration_changed = base.clone();
    duration_changed.duration_secs += 2.0;
    assert!(should_publish(
        Some(&published),
        &PresenceSnapshot::Watching(duration_changed),
        1_000,
        Duration::ZERO
    ));

    let mut imdb_hydrated = base.clone();
    imdb_hydrated.imdb_id = Some("tt9999999".into());
    assert!(should_publish(
        Some(&published),
        &PresenceSnapshot::Watching(imdb_hydrated),
        1_000,
        Duration::ZERO
    ));

    let mut rating_hydrated = base.clone();
    rating_hydrated.rating = Some("8.7".into());
    assert!(should_publish(
        Some(&published),
        &PresenceSnapshot::Watching(rating_hydrated),
        1_000,
        Duration::ZERO
    ));

    let mut genres_hydrated = base;
    genres_hydrated.genres = vec!["Sci-Fi".into()];
    assert!(should_publish(
        Some(&published),
        &PresenceSnapshot::Watching(genres_hydrated),
        1_000,
        Duration::ZERO
    ));
}

#[test]
fn ipc_worker_connects_publishes_updates_clears_and_shuts_down_over_unix_socket() {
    let dir = tempfile::tempdir().unwrap();
    let sock_path = dir.path().join("discord-ipc-0");
    let listener = UnixListener::bind(&sock_path).unwrap();

    let (received_tx, received_rx) = mpsc::channel::<(Opcode, Value)>();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

        let (op, body) = read_frame(&mut stream).unwrap();
        let handshake: Value = serde_json::from_slice(&body).unwrap();
        received_tx.send((op, handshake)).unwrap();

        write_frame(&mut stream, Opcode::Ping, br#"{"ping":1}"#).unwrap();
        let (pong_op, pong_body) = read_frame(&mut stream).unwrap();
        assert_eq!(pong_op, Opcode::Pong);
        assert_eq!(pong_body, br#"{"ping":1}"#);

        let ready = serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
        write_frame(&mut stream, Opcode::Frame, &ready).unwrap();

        while let Ok((op, body)) = read_frame(&mut stream) {
            let value: Value = serde_json::from_slice(&body).unwrap();
            let nonce = value["nonce"].as_str().unwrap_or_default().to_owned();
            let is_clear = value["args"]["activity"].is_null();
            received_tx.send((op, value)).unwrap();
            let ack = serde_json::to_vec(&json!({
                "cmd": "SET_ACTIVITY",
                "evt": Value::Null,
                "nonce": nonce,
            }))
            .unwrap();
            let _ = write_frame(&mut stream, Opcode::Frame, &ack);
            if is_clear
                && received_tx
                    .send((Opcode::Pong, json!({"cleared": true})))
                    .is_err()
            {
                break;
            }
        }
    });

    let (status_tx, status_rx) = mpsc::channel();
    let mut presence = DiscordPresence::with_socket_paths(vec![sock_path], move |status| {
        let _ = status_tx.send(status);
    });

    let valid_id = ClientId::parse("1234567890123456789").unwrap();
    presence.configure_with_source(true, ClientIdSource::Configured(valid_id));
    wait_for_status(&status_rx, &Status::Connected);

    let (op, handshake) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(op, Opcode::Handshake);
    assert_eq!(handshake["v"], 1);
    assert_eq!(handshake["client_id"], "1234567890123456789");

    assert!(
        received_rx
            .recv_timeout(Duration::from_millis(120))
            .is_err()
    );

    let movie = sample_movie_entry();
    presence.update(PresenceSnapshot::from_session(Some(&movie), false));
    let (op, playing_msg) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(op, Opcode::Frame);
    assert_eq!(playing_msg["cmd"], "SET_ACTIVITY");
    assert_eq!(playing_msg["args"]["activity"]["status_display_type"], 0);
    assert_eq!(
        playing_msg["args"]["activity"]["details"],
        "The Matrix (1999)"
    );
    assert_eq!(playing_msg["args"]["activity"]["state"], "Movie");
    assert_eq!(
        playing_msg["args"]["activity"]["assets"]["large_text"],
        "The Matrix (1999)"
    );
    assert_eq!(
        playing_msg["args"]["activity"]["buttons"],
        json!([{
            "label": "View on IMDb",
            "url": "https://www.imdb.com/title/tt0133093/",
        }])
    );
    assert!(playing_msg["args"]["activity"].get("timestamps").is_some());

    presence.update(PresenceSnapshot::from_session(Some(&movie), true));
    let (op, paused_msg) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(op, Opcode::Frame);
    assert_eq!(
        paused_msg["args"]["activity"]["state"],
        "Paused · 10:15 / 2:16:00"
    );
    assert!(paused_msg["args"]["activity"].get("timestamps").is_none());

    presence.update(PresenceSnapshot::Idle);
    let (op, clear_msg) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(op, Opcode::Frame);
    assert!(clear_msg["args"]["activity"].is_null());
    let _ = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    presence.update(PresenceSnapshot::from_session(Some(&movie), false));
    let (_, resumed_msg) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(
        resumed_msg["args"]["activity"]["details"],
        "The Matrix (1999)"
    );

    presence.configure_with_source(false, ClientIdSource::Missing);
    wait_for_status(&status_rx, &Status::Disabled);
    let (op, disable_clear) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(op, Opcode::Frame);
    assert!(disable_clear["args"]["activity"].is_null());

    presence.shutdown();
    server.join().unwrap();
}

#[test]
fn ipc_worker_maps_close_4000_to_invalid_client_id_and_reconnects_when_socket_appears() {
    let dir = tempfile::tempdir().unwrap();
    let reject_sock = dir.path().join("discord-ipc-0");
    let listener = UnixListener::bind(&reject_sock).unwrap();

    let reject_server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_frame(&mut stream).unwrap();
        let close = serde_json::to_vec(&json!({
            "code": 4000,
            "message": "Invalid Client ID",
        }))
        .unwrap();
        write_frame(&mut stream, Opcode::Close, &close).unwrap();
    });

    let (status_tx, status_rx) = mpsc::channel();
    let mut presence = DiscordPresence::with_socket_paths(vec![reject_sock], move |status| {
        let _ = status_tx.send(status);
    });
    let id = ClientId::parse("1234567890123456789").unwrap();
    presence.configure_with_source(true, ClientIdSource::Configured(id.clone()));
    wait_for_status(&status_rx, &Status::InvalidClientId);
    presence.shutdown();
    reject_server.join().unwrap();

    let delayed_sock = dir.path().join("discord-ipc-1");
    let (delayed_status_tx, delayed_status_rx) = mpsc::channel();
    let mut delayed_presence =
        DiscordPresence::with_socket_paths(vec![delayed_sock.clone()], move |status| {
            let _ = delayed_status_tx.send(status);
        });
    delayed_presence.update(PresenceSnapshot::from_session(
        Some(&sample_series_entry()),
        false,
    ));
    delayed_presence.configure_with_source(true, ClientIdSource::Configured(id));
    wait_for_status(&delayed_status_rx, &Status::WaitingForDiscord);

    let delayed_listener = UnixListener::bind(&delayed_sock).unwrap();
    let (frame_tx, frame_rx) = mpsc::channel::<Value>();
    let delayed_server = thread::spawn(move || {
        let (mut stream, _) = delayed_listener.accept().unwrap();
        let _ = read_frame(&mut stream).unwrap();
        let ready = serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
        write_frame(&mut stream, Opcode::Frame, &ready).unwrap();

        while let Ok((Opcode::Frame, body)) = read_frame(&mut stream) {
            let value: Value = serde_json::from_slice(&body).unwrap();
            let nonce = value["nonce"].as_str().unwrap_or_default().to_owned();
            let is_clear = value["args"]["activity"].is_null();
            let _ = frame_tx.send(value);
            let ack = serde_json::to_vec(&json!({
                "cmd": "SET_ACTIVITY",
                "evt": Value::Null,
                "nonce": nonce,
            }))
            .unwrap();
            let _ = write_frame(&mut stream, Opcode::Frame, &ack);
            if is_clear {
                break;
            }
        }
    });

    wait_for_status(&delayed_status_rx, &Status::Connected);
    let published = frame_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(published["args"]["activity"]["details"], "Breaking Bad");
    assert_eq!(
        published["args"]["activity"]["state"],
        "S05E14 · Ozymandias"
    );

    delayed_presence.shutdown();
    let shutdown_clear = frame_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(shutdown_clear["args"]["activity"].is_null());
    delayed_server.join().unwrap();
}

#[test]
fn ipc_worker_answers_unsolicited_ping_handles_close_and_clears_on_client_id_change() {
    let dir = tempfile::tempdir().unwrap();
    let sock_path = dir.path().join("discord-ipc-0");
    let listener = UnixListener::bind(&sock_path).unwrap();

    let (events_tx, events_rx) = mpsc::channel::<String>();
    let server = thread::spawn(move || {
        let (mut s1, _) = listener.accept().unwrap();
        let _ = s1.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = s1.set_write_timeout(Some(Duration::from_secs(3)));

        let (_, hs1) = read_frame(&mut s1).unwrap();
        let hs1_json: Value = serde_json::from_slice(&hs1).unwrap();
        events_tx
            .send(format!(
                "hs1:{}",
                hs1_json["client_id"].as_str().unwrap_or_default()
            ))
            .unwrap();
        let ready = serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
        write_frame(&mut s1, Opcode::Frame, &ready).unwrap();

        write_frame(&mut s1, Opcode::Ping, br#"{"idle":true}"#).unwrap();
        let (pong_op, pong_body) = read_frame(&mut s1).unwrap();
        assert_eq!(pong_op, Opcode::Pong);
        assert_eq!(pong_body, br#"{"idle":true}"#);
        events_tx.send("idle_pong".into()).unwrap();

        let (_, act1) = read_frame(&mut s1).unwrap();
        let act1_json: Value = serde_json::from_slice(&act1).unwrap();
        let nonce1 = act1_json["nonce"].as_str().unwrap_or_default().to_owned();
        write_frame(
            &mut s1,
            Opcode::Frame,
            &serde_json::to_vec(
                &json!({ "cmd": "SET_ACTIVITY", "evt": Value::Null, "nonce": nonce1 }),
            )
            .unwrap(),
        )
        .unwrap();
        events_tx.send("act1".into()).unwrap();

        let (_, clear1) = read_frame(&mut s1).unwrap();
        let clear1_json: Value = serde_json::from_slice(&clear1).unwrap();
        assert!(clear1_json["args"]["activity"].is_null());
        let clear_nonce = clear1_json["nonce"].as_str().unwrap_or_default().to_owned();
        write_frame(
            &mut s1,
            Opcode::Frame,
            &serde_json::to_vec(
                &json!({ "cmd": "SET_ACTIVITY", "evt": Value::Null, "nonce": clear_nonce }),
            )
            .unwrap(),
        )
        .unwrap();
        events_tx.send("cleared_before_rotate".into()).unwrap();

        let (mut s2, _) = listener.accept().unwrap();
        let _ = s2.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = s2.set_write_timeout(Some(Duration::from_secs(3)));
        let (_, hs2) = read_frame(&mut s2).unwrap();
        let hs2_json: Value = serde_json::from_slice(&hs2).unwrap();
        events_tx
            .send(format!(
                "hs2:{}",
                hs2_json["client_id"].as_str().unwrap_or_default()
            ))
            .unwrap();
        write_frame(&mut s2, Opcode::Frame, &ready).unwrap();

        let (_, act2) = read_frame(&mut s2).unwrap();
        let act2_json: Value = serde_json::from_slice(&act2).unwrap();
        let nonce2 = act2_json["nonce"].as_str().unwrap_or_default().to_owned();
        write_frame(
            &mut s2,
            Opcode::Frame,
            &serde_json::to_vec(
                &json!({ "cmd": "SET_ACTIVITY", "evt": Value::Null, "nonce": nonce2 }),
            )
            .unwrap(),
        )
        .unwrap();
        events_tx.send("act2".into()).unwrap();

        write_frame(
            &mut s2,
            Opcode::Close,
            &serde_json::to_vec(&json!({ "code": 1000, "message": "Closing" })).unwrap(),
        )
        .unwrap();
    });

    let (status_tx, status_rx) = mpsc::channel();
    let mut presence = DiscordPresence::with_socket_paths(vec![sock_path], move |status| {
        let _ = status_tx.send(status);
    });

    let id1 = ClientId::parse("111111111111111111").unwrap();
    let id2 = ClientId::parse("222222222222222222").unwrap();
    presence.configure_with_source(true, ClientIdSource::Configured(id1));
    wait_for_status(&status_rx, &Status::Connected);

    assert_eq!(
        events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "hs1:111111111111111111"
    );
    assert_eq!(
        events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "idle_pong"
    );

    presence.update(PresenceSnapshot::from_session(
        Some(&sample_movie_entry()),
        false,
    ));
    assert_eq!(
        events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "act1"
    );

    presence.configure_with_source(true, ClientIdSource::Configured(id2));
    assert_eq!(
        events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "cleared_before_rotate"
    );
    assert_eq!(
        events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "hs2:222222222222222222"
    );
    assert_eq!(
        events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "act2"
    );

    wait_for_status(&status_rx, &Status::WaitingForDiscord);
    presence.shutdown();
    server.join().unwrap();
}

#[test]
fn ipc_worker_skips_broken_first_socket_and_ignores_unsolicited_dispatch_before_ack() {
    let dir = tempfile::tempdir().unwrap();
    let broken_sock = dir.path().join("discord-ipc-0");
    let good_sock = dir.path().join("discord-ipc-1");
    let broken_listener = UnixListener::bind(&broken_sock).unwrap();
    let good_listener = UnixListener::bind(&good_sock).unwrap();

    let broken_server = thread::spawn(move || {
        let (mut stream, _) = broken_listener.accept().unwrap();
        let _ = read_frame(&mut stream);
    });

    let (ack_tx, ack_rx) = mpsc::channel::<String>();
    let good_server = thread::spawn(move || {
        let (mut stream, _) = good_listener.accept().unwrap();
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

        let _ = read_frame(&mut stream).unwrap();
        let ready = serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
        write_frame(&mut stream, Opcode::Frame, &ready).unwrap();

        let (_, act_body) = read_frame(&mut stream).unwrap();
        let act_json: Value = serde_json::from_slice(&act_body).unwrap();
        let nonce = act_json["nonce"].as_str().unwrap_or_default().to_owned();
        let unrelated_dispatch =
            serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "ACTIVITY_JOIN" })).unwrap();
        write_frame(&mut stream, Opcode::Frame, &unrelated_dispatch).unwrap();
        let real_ack = serde_json::to_vec(&json!({
            "cmd": "SET_ACTIVITY",
            "evt": Value::Null,
            "nonce": nonce,
        }))
        .unwrap();
        write_frame(&mut stream, Opcode::Frame, &real_ack).unwrap();
        let _ = ack_tx.send(
            act_json["args"]["activity"]["details"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        );

        if let Ok((_, clear_body)) = read_frame(&mut stream) {
            let clear_json: Value = serde_json::from_slice(&clear_body).unwrap();
            let clear_nonce = clear_json["nonce"].as_str().unwrap_or_default().to_owned();
            let clear_ack = serde_json::to_vec(&json!({
                "cmd": "SET_ACTIVITY",
                "evt": Value::Null,
                "nonce": clear_nonce,
            }))
            .unwrap();
            let _ = write_frame(&mut stream, Opcode::Frame, &clear_ack);
        }
    });

    let (status_tx, status_rx) = mpsc::channel();
    let mut presence =
        DiscordPresence::with_socket_paths(vec![broken_sock, good_sock], move |status| {
            let _ = status_tx.send(status);
        });
    let id = ClientId::parse("1234567890123456789").unwrap();
    presence.configure_with_source(true, ClientIdSource::Configured(id));
    wait_for_status(&status_rx, &Status::Connected);

    presence.update(PresenceSnapshot::from_session(
        Some(&sample_movie_entry()),
        false,
    ));
    assert_eq!(
        ack_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "The Matrix (1999)"
    );

    presence.shutdown();
    broken_server.join().unwrap();
    good_server.join().unwrap();
}
