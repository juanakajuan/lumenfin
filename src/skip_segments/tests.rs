use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[test]
fn parse_media_identifiers() {
    let imdb_ep = SkipLookupQuery::parse(
        "tt0903747",
        "series",
        Some("tt0903747:2:1"),
        Some(2),
        Some(1),
    );
    assert_eq!(imdb_ep.imdb_id.as_deref(), Some("tt0903747"));
    assert_eq!(imdb_ep.season, Some(2));
    assert_eq!(imdb_ep.episode, Some(1));
    assert!(imdb_ep.has_remote_lookup_key());
    assert!(!imdb_ep.is_movie);

    let tmdb_ep = SkipLookupQuery::parse("tmdb:1396", "series", Some("tmdb:1396:1:3"), None, None);
    assert_eq!(tmdb_ep.tmdb_id, Some(1396));
    assert_eq!(tmdb_ep.season, Some(1));
    assert_eq!(tmdb_ep.episode, Some(3));
    assert!(tmdb_ep.has_remote_lookup_key());

    let kitsu_ep = SkipLookupQuery::parse("kitsu:7442", "series", Some("kitsu:7442:5"), None, None);
    assert_eq!(kitsu_ep.kitsu_id, Some(7442));
    assert_eq!(kitsu_ep.episode, Some(5));
    assert!(kitsu_ep.has_remote_lookup_key());

    let mal_ep = SkipLookupQuery::parse("mal:16498", "series", Some("mal:16498:1"), None, Some(1));
    assert_eq!(mal_ep.mal_id, Some(16498));
    assert_eq!(mal_ep.episode, Some(1));
    assert!(mal_ep.has_remote_lookup_key());

    let movie = SkipLookupQuery::parse("tt0133093", "movie", Some("tt0133093"), None, None);
    assert!(movie.is_movie);
    assert!(!movie.has_remote_lookup_key());

    let invalid = SkipLookupQuery::parse(
        "verify::http://127.0.0.1/clip.mkv",
        "movie",
        None,
        None,
        None,
    );
    assert!(invalid.imdb_id.is_none());
    assert!(!invalid.has_remote_lookup_key());
}

#[test]
fn parse_intro_db_response() {
    let json = br#"{
          "imdb_id": "tt0903747",
          "media_type": "tv",
          "season": 2,
          "episode": 1,
          "intro": { "start_sec": 77, "end_sec": 94, "start_ms": 77000, "end_ms": 94000, "confidence": 1 },
          "recap": { "start_sec": 95, "end_sec": 259, "start_ms": 95000, "end_ms": 259000, "confidence": 1 },
          "outro": { "start_sec": 2791, "end_sec": 2843 }
        }"#;

    let segments = parse_intro_db(json);
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
    assert!((segments[0].start_time - 95.0).abs() < 0.01);
    assert!((segments[0].end_time - 259.0).abs() < 0.01);
    assert_eq!(segments[0].source, SkipSegmentSource::IntroDb);

    assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
    assert!((segments[1].start_time - 77.0).abs() < 0.01);
    assert!((segments[1].end_time - 94.0).abs() < 0.01);
    assert_eq!(segments[1].source, SkipSegmentSource::IntroDb);
}

#[test]
fn parse_the_intro_db_response_handles_null_start() {
    let json = br#"{
          "tmdb_id": 1399,
          "type": "tv",
          "season": 2,
          "episode": 1,
          "intro": [{ "start_ms": null, "end_ms": 113463 }],
          "recap": [{ "start_ms": 2000, "end_ms": 48000 }],
          "credits": [{ "start_ms": 3081419, "end_ms": null }]
        }"#;

    let segments = parse_the_intro_db(json);
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
    assert!((segments[0].start_time - 2.0).abs() < 0.01);
    assert!((segments[0].end_time - 48.0).abs() < 0.01);
    assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
    assert!((segments[1].start_time - 0.0).abs() < 0.01);
    assert!((segments[1].end_time - 113.463).abs() < 0.01);
}

#[test]
fn parse_ani_skip_response_filters_ending() {
    let json = br#"{
          "found": true,
          "results": [
            { "interval": { "startTime": 0.0, "endTime": 42.5 }, "skipType": "recap" },
            { "interval": { "startTime": 47.365, "endTime": 137.365 }, "skipType": "op" },
            { "interval": { "startTime": 1340.0, "endTime": 1430.0 }, "skipType": "ed" }
          ]
        }"#;

    let segments = parse_ani_skip(json);
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
    assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
    assert!((segments[1].start_time - 47.365).abs() < 0.001);
    assert!((segments[1].end_time - 137.365).abs() < 0.001);
}

#[test]
fn chapter_classification_and_inference() {
    let chapters = vec![
        MediaChapter {
            start: 0.0,
            end: 0.0,
            title: "01. Previously on Breaking Bad".into(),
        },
        MediaChapter {
            start: 45.0,
            end: 0.0,
            title: "Chapter 2: Opening Credits".into(),
        },
        MediaChapter {
            start: 135.0,
            end: 0.0,
            title: "Episode".into(),
        },
        MediaChapter {
            start: 2700.0,
            end: 2800.0,
            title: "Ending Credits".into(),
        },
    ];

    let segments = segments_from_chapters(&chapters, 2800.0);
    assert_eq!(segments.len(), 2);

    assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
    assert!((segments[0].start_time - 0.0).abs() < 0.01);
    assert!((segments[0].end_time - 45.0).abs() < 0.01);
    assert_eq!(segments[0].source, SkipSegmentSource::Chapter);

    assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
    assert!((segments[1].start_time - 45.0).abs() < 0.01);
    assert!((segments[1].end_time - 135.0).abs() < 0.01);
    assert_eq!(segments[1].source, SkipSegmentSource::Chapter);

    assert_eq!(classify_chapter_title("Opening Scene", 0.0), None);
    assert_eq!(classify_chapter_title("Outro", 2500.0), None);
    assert_eq!(classify_chapter_title("Post-Credits", 2750.0), None);
    assert_eq!(
        classify_chapter_title("[OP]", 90.0),
        Some(SkipSegmentKind::Intro)
    );
    assert_eq!(
        classify_chapter_title("Recap", 0.0),
        Some(SkipSegmentKind::Recap)
    );
    assert_eq!(
        classify_chapter_title("Summary", 120.0),
        Some(SkipSegmentKind::Recap)
    );
    assert_eq!(classify_chapter_title("Summary", 200.0), None);
}

#[test]
fn merge_prioritizes_chapters_over_remote_per_kind() {
    let chapter_intro = SkipSegment {
        kind: SkipSegmentKind::Intro,
        start_time: 82.0,
        end_time: 172.0,
        source: SkipSegmentSource::Chapter,
    };
    let remote_intro = SkipSegment {
        kind: SkipSegmentKind::Intro,
        start_time: 80.0,
        end_time: 170.0,
        source: SkipSegmentSource::IntroDb,
    };
    let remote_recap = SkipSegment {
        kind: SkipSegmentKind::Recap,
        start_time: 0.0,
        end_time: 40.0,
        source: SkipSegmentSource::IntroDb,
    };
    let fallback_recap = SkipSegment {
        kind: SkipSegmentKind::Recap,
        start_time: 2.0,
        end_time: 38.0,
        source: SkipSegmentSource::TheIntroDb,
    };

    let merged = merge(
        &[chapter_intro],
        &[remote_intro, remote_recap, fallback_recap],
        1440.0,
    );

    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].kind, SkipSegmentKind::Recap);
    assert_eq!(merged[0].source, SkipSegmentSource::IntroDb);
    assert!((merged[0].start_time - 0.0).abs() < 0.01);

    assert_eq!(merged[1].kind, SkipSegmentKind::Intro);
    assert_eq!(merged[1].source, SkipSegmentSource::Chapter);
    assert!((merged[1].start_time - 82.0).abs() < 0.01);
}

#[test]
fn active_segment_lookup_boundaries() {
    let recap = SkipSegment {
        kind: SkipSegmentKind::Recap,
        start_time: 0.0,
        end_time: 30.0,
        source: SkipSegmentSource::IntroDb,
    };
    let intro = SkipSegment {
        kind: SkipSegmentKind::Intro,
        start_time: 60.0,
        end_time: 150.0,
        source: SkipSegmentSource::Chapter,
    };
    assert_eq!(intro.duration(), 90.0);
    assert_eq!(intro.id(), "intro-600-1500");

    let segments = [recap, intro];

    assert_eq!(
        active_segment(&segments, 0.0, DEFAULT_EDGE_MARGIN).map(|s| s.kind),
        Some(SkipSegmentKind::Recap)
    );
    assert_eq!(
        active_segment(&segments, 29.5, DEFAULT_EDGE_MARGIN).map(|s| s.kind),
        Some(SkipSegmentKind::Recap)
    );
    assert!(active_segment(&segments, 29.8, DEFAULT_EDGE_MARGIN).is_none());
    assert!(active_segment(&segments, 45.0, DEFAULT_EDGE_MARGIN).is_none());
    assert_eq!(
        active_segment(&segments, 60.0, DEFAULT_EDGE_MARGIN).map(|s| s.kind),
        Some(SkipSegmentKind::Intro)
    );
    assert_eq!(
        active_segment(&segments, 120.0, DEFAULT_EDGE_MARGIN).map(|s| s.kind),
        Some(SkipSegmentKind::Intro)
    );
    assert!(active_segment(&segments, 150.0, DEFAULT_EDGE_MARGIN).is_none());
}

#[test]
fn session_state_cooldown_and_disabled_flag() {
    let mut session = SkipSessionState::default();
    let chapters = vec![
        MediaChapter {
            start: 10.0,
            end: 95.0,
            title: "Opening Credits".into(),
        },
        MediaChapter {
            start: 95.0,
            end: 1400.0,
            title: "Episode".into(),
        },
    ];
    let t0 = Instant::now();

    let seg = session
        .active_segment(true, &chapters, 1400.0, 20.0, t0)
        .expect("intro should be active");
    assert_eq!(seg.kind, SkipSegmentKind::Intro);

    assert!(
        session
            .active_segment(false, &chapters, 1400.0, 20.0, t0)
            .is_none()
    );
    assert!(
        session
            .effective_segments(false, &chapters, 1400.0)
            .is_empty()
    );

    session.mark_skipped(seg.id(), t0);
    assert!(
        session
            .active_segment(
                true,
                &chapters,
                1400.0,
                20.0,
                t0 + Duration::from_millis(500)
            )
            .is_none()
    );
    assert!(
        session
            .active_segment(
                true,
                &chapters,
                1400.0,
                20.0,
                t0 + Duration::from_millis(1250)
            )
            .is_some()
    );
}

fn spawn_mock_http_server(
    expected_requests: usize,
    handler: impl Fn(&str) -> (u16, String) + Send + Sync + 'static,
) -> (String, Arc<AtomicUsize>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);
    let handler = Arc::new(handler);

    let handle = thread::spawn(move || {
        for _ in 0..expected_requests {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            hits_clone.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let target = req
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, body) = handler(target);
            let reason = if status == 200 { "OK" } else { "Not Found" };
            let resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    (format!("http://{addr}"), hits, handle)
}

#[test]
fn fetch_segments_merges_introdb_and_theintrodb_and_caches() {
    let (base, hits, handle) = spawn_mock_http_server(2, |target| {
        if target.starts_with("/segments?") {
            (
                200,
                r#"{"intro":{"start_sec":80,"end_sec":170}}"#.to_owned(),
            )
        } else if target.starts_with("/v2/media?") {
            (
                200,
                r#"{"intro":[{"start_ms":85000,"end_ms":175000}],"recap":[{"start_ms":0,"end_ms":35000}]}"#
                    .to_owned(),
            )
        } else {
            (404, "{}".to_owned())
        }
    });

    let client = crate::http::external(Duration::from_secs(3)).unwrap();
    let bases = SkipApiBases {
        intro_db: base.clone(),
        the_intro_db: base.clone(),
        ani_skip: base.clone(),
        arm: base,
    };
    let query = SkipLookupQuery::parse(
        "tt0903747",
        "series",
        Some("tt0903747:2:1"),
        Some(2),
        Some(1),
    );

    let first = fetch_segments_with_bases(&client, &bases, &query, 2800.0);
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].kind, SkipSegmentKind::Recap);
    assert_eq!(first[0].source, SkipSegmentSource::TheIntroDb);
    assert_eq!(first[1].kind, SkipSegmentKind::Intro);
    assert_eq!(first[1].source, SkipSegmentSource::IntroDb);
    assert!((first[1].start_time - 80.0).abs() < 0.01);

    let second = fetch_segments_with_bases(&client, &bases, &query, 2800.0);
    assert_eq!(second, first);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    handle.join().unwrap();
}

#[test]
fn fetch_segments_falls_back_to_arm_and_aniskip_and_caches_single_request_for_mal() {
    let (base, hits, handle) = spawn_mock_http_server(5, |target| {
        if target.starts_with("/segments?") || target.starts_with("/v2/media?") {
            (404, "{}".to_owned())
        } else if target.starts_with("/api/v2/imdb?id=tt2560140") {
            (
                200,
                r#"[{"media":"TV","myanimelist":16498,"thetvdb-season":1}]"#.to_owned(),
            )
        } else if target.starts_with("/v2/skip-times/16498/1?") {
            (
                200,
                r#"{"found":true,"results":[{"interval":{"startTime":50.0,"endTime":140.0},"skipType":"op"}]}"#
                    .to_owned(),
            )
        } else {
            (404, "{}".to_owned())
        }
    });

    let client = crate::http::external(Duration::from_secs(3)).unwrap();
    let bases = SkipApiBases {
        intro_db: base.clone(),
        the_intro_db: base.clone(),
        ani_skip: base.clone(),
        arm: base,
    };

    let imdb_query = SkipLookupQuery::parse(
        "tt2560140",
        "series",
        Some("tt2560140:1:1"),
        Some(1),
        Some(1),
    );
    let fallback = fetch_segments_with_bases(&client, &bases, &imdb_query, 1440.0);
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].kind, SkipSegmentKind::Intro);
    assert_eq!(fallback[0].source, SkipSegmentSource::AniSkip);
    assert!((fallback[0].start_time - 50.0).abs() < 0.01);
    assert_eq!(hits.load(Ordering::SeqCst), 4);

    let mal_query = SkipLookupQuery::parse("mal:16498", "series", Some("mal:16498:1"), None, None);
    let first_mal = fetch_segments_with_bases(&client, &bases, &mal_query, 1440.0);
    let second_mal = fetch_segments_with_bases(&client, &bases, &mal_query, 1440.0);
    assert_eq!(first_mal.len(), 1);
    assert_eq!(second_mal, first_mal);
    assert_eq!(hits.load(Ordering::SeqCst), 5);
    handle.join().unwrap();
}

#[test]
fn transient_failures_do_not_poison_cache_while_confirmed_empty_caches() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_server = Arc::clone(&attempts);
    let (base, hits, handle) = spawn_mock_http_server(3, move |target| {
        if target.starts_with("/v2/skip-times/99001/1?") {
            let n = attempts_server.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                (503, r#"{"error":"upstream unavailable"}"#.to_owned())
            } else {
                (
                    200,
                    r#"{"found":true,"results":[{"interval":{"startTime":15.0,"endTime":105.0},"skipType":"op"}]}"#
                        .to_owned(),
                )
            }
        } else {
            (404, "{}".to_owned())
        }
    });

    let client = crate::http::external(Duration::from_secs(3)).unwrap();
    let bases = SkipApiBases {
        intro_db: base.clone(),
        the_intro_db: base.clone(),
        ani_skip: base.clone(),
        arm: base,
    };

    let transient_query =
        SkipLookupQuery::parse("mal:99001", "series", Some("mal:99001:1"), None, None);
    let first = fetch_segments_with_bases(&client, &bases, &transient_query, 1440.0);
    assert!(first.is_empty());
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let retried = fetch_segments_with_bases(&client, &bases, &transient_query, 1440.0);
    assert_eq!(retried.len(), 1);
    assert_eq!(retried[0].kind, SkipSegmentKind::Intro);
    assert_eq!(hits.load(Ordering::SeqCst), 2);

    let cached = fetch_segments_with_bases(&client, &bases, &transient_query, 1440.0);
    assert_eq!(cached, retried);
    assert_eq!(hits.load(Ordering::SeqCst), 2);

    let confirmed_empty_query =
        SkipLookupQuery::parse("mal:99002", "series", Some("mal:99002:1"), None, None);
    let empty_first = fetch_segments_with_bases(&client, &bases, &confirmed_empty_query, 1440.0);
    let empty_second = fetch_segments_with_bases(&client, &bases, &confirmed_empty_query, 1440.0);
    assert!(empty_first.is_empty());
    assert!(empty_second.is_empty());
    assert_eq!(hits.load(Ordering::SeqCst), 3);

    handle.join().unwrap();
}

#[test]
fn dual_imdb_and_mal_query_uses_known_mal_id_without_arm_lookup() {
    let arm_hits = Arc::new(AtomicUsize::new(0));
    let arm_hits_server = Arc::clone(&arm_hits);
    let (base, hits, handle) = spawn_mock_http_server(3, move |target| {
        if target.starts_with("/api/v2/") {
            arm_hits_server.fetch_add(1, Ordering::SeqCst);
            (500, "{}".to_owned())
        } else if target.starts_with("/segments?") || target.starts_with("/v2/media?") {
            (404, "{}".to_owned())
        } else if target.starts_with("/v2/skip-times/5114/2?") {
            (
                200,
                r#"{"found":true,"results":[{"interval":{"startTime":30.0,"endTime":120.0},"skipType":"op"}]}"#
                    .to_owned(),
            )
        } else {
            (404, "{}".to_owned())
        }
    });

    let client = crate::http::external(Duration::from_secs(3)).unwrap();
    let bases = SkipApiBases {
        intro_db: base.clone(),
        the_intro_db: base.clone(),
        ani_skip: base.clone(),
        arm: base,
    };
    let query = SkipLookupQuery {
        imdb_id: Some("tt1355642".into()),
        mal_id: Some(5114),
        season: Some(1),
        episode: Some(2),
        ..Default::default()
    };

    let segments = fetch_segments_with_bases(&client, &bases, &query, 1440.0);
    assert_eq!(segments.len(), 1);
    assert_eq!(segments[0].kind, SkipSegmentKind::Intro);
    assert_eq!(segments[0].source, SkipSegmentSource::AniSkip);
    assert!((segments[0].start_time - 30.0).abs() < 0.01);
    assert_eq!(arm_hits.load(Ordering::SeqCst), 0);
    assert_eq!(hits.load(Ordering::SeqCst), 3);
    handle.join().unwrap();
}

fn spawn_delayed_mock_server(
    expected_requests: usize,
    handler: impl Fn(&str) -> (Duration, u16, String) + Send + Sync + 'static,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);

    let handle = thread::spawn(move || {
        let mut workers = Vec::new();
        for _ in 0..expected_requests {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let handler = Arc::clone(&handler);
            workers.push(thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let target = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (delay, status, body) = handler(target);
                if !delay.is_zero() {
                    thread::sleep(delay);
                }
                let reason = if status == 200 { "OK" } else { "Not Found" };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }));
        }
        for w in workers {
            let _ = w.join();
        }
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn streaming_skip_segments_emits_fast_provider_without_waiting_for_straggler() {
    let (base, handle) = spawn_delayed_mock_server(2, |target| {
        if target.starts_with("/segments?") {
            (
                Duration::from_millis(10),
                200,
                r#"{"intro":{"start_sec":10,"end_sec":95}}"#.to_owned(),
            )
        } else if target.starts_with("/v2/media?") {
            (
                Duration::from_millis(700),
                200,
                r#"{"recap":[{"start_ms":0,"end_ms":9000}]}"#.to_owned(),
            )
        } else {
            (Duration::ZERO, 404, "{}".to_owned())
        }
    });

    let client = crate::http::external(Duration::from_secs(3)).unwrap();
    let bases = SkipApiBases {
        intro_db: base.clone(),
        the_intro_db: base.clone(),
        ani_skip: base.clone(),
        arm: base,
    };
    let query = SkipLookupQuery::parse(
        "tt7770001",
        "series",
        Some("tt7770001:1:1"),
        Some(1),
        Some(1),
    );

    let started = Instant::now();
    let mut updates: Vec<(Duration, Vec<SkipSegment>)> = Vec::new();
    let final_segments =
        fetch_segments_streaming_with_bases(&client, &bases, &query, 1440.0, |segments| {
            updates.push((started.elapsed(), segments));
        });

    assert_eq!(updates.len(), 2);
    assert!(
        updates[0].0 < Duration::from_millis(300),
        "first skip update waited for straggler: {:?}",
        updates[0].0
    );
    assert_eq!(updates[0].1.len(), 1);
    assert_eq!(updates[0].1[0].kind, SkipSegmentKind::Intro);
    assert_eq!(updates[0].1[0].source, SkipSegmentSource::IntroDb);

    assert_eq!(final_segments.len(), 2);
    assert_eq!(final_segments[0].kind, SkipSegmentKind::Recap);
    assert_eq!(final_segments[0].source, SkipSegmentSource::TheIntroDb);
    assert_eq!(final_segments[1].kind, SkipSegmentKind::Intro);
    assert_eq!(final_segments[1].source, SkipSegmentSource::IntroDb);
    handle.join().unwrap();
}

#[test]
fn streaming_skip_segments_starts_arm_aniskip_when_sibling_stalls() {
    let (base, handle) = spawn_delayed_mock_server(4, |target| {
        if target.starts_with("/segments?") {
            (Duration::from_millis(10), 404, "{}".to_owned())
        } else if target.starts_with("/v2/media?") {
            (Duration::from_millis(800), 404, "{}".to_owned())
        } else if target.starts_with("/api/v2/imdb?id=tt7770002") {
            (
                Duration::from_millis(10),
                200,
                r#"[{"media":"TV","myanimelist":42424,"thetvdb-season":1}]"#.to_owned(),
            )
        } else if target.starts_with("/v2/skip-times/42424/1?") {
            (
                Duration::from_millis(10),
                200,
                r#"{"found":true,"results":[{"interval":{"startTime":25.0,"endTime":115.0},"skipType":"op"}]}"#
                    .to_owned(),
            )
        } else {
            (Duration::ZERO, 404, "{}".to_owned())
        }
    });

    let client = crate::http::external(Duration::from_secs(3)).unwrap();
    let bases = SkipApiBases {
        intro_db: base.clone(),
        the_intro_db: base.clone(),
        ani_skip: base.clone(),
        arm: base,
    };
    let query = SkipLookupQuery::parse(
        "tt7770002",
        "series",
        Some("tt7770002:1:1"),
        Some(1),
        Some(1),
    );

    let started = Instant::now();
    let mut first_delivery: Option<(Duration, Vec<SkipSegment>)> = None;
    let final_segments =
        fetch_segments_streaming_with_bases(&client, &bases, &query, 1440.0, |segments| {
            if first_delivery.is_none() {
                first_delivery = Some((started.elapsed(), segments));
            }
        });

    let (elapsed, segments) = first_delivery.expect("expected AniSkip fallback update");
    assert!(
        elapsed < Duration::from_millis(500),
        "fallback waited for stalled sibling: {elapsed:?}"
    );
    assert_eq!(segments.len(), 1);
    assert_eq!(segments[0].source, SkipSegmentSource::AniSkip);
    assert_eq!(final_segments, segments);
    handle.join().unwrap();
}
