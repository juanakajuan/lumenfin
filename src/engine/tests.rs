use super::{
    http::{
        ByteRange, CancelSignal, MAX_HTTP_HEADER_BYTES, parse_range_header, serve_torrent_response,
    },
    torrent::{PreparedTorrentFile, evict_untracked_entries, select_target_file},
    *,
};
use crate::store::TorrentProfile;
use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session as RqSession,
    SessionOptions, create_torrent, spawn_utils::BlockingSpawner,
};
use std::{
    collections::HashSet,
    fs,
    net::{Ipv4Addr, SocketAddr},
    thread,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::watch,
};
use url::Url;

#[test]
fn builds_torrent_and_magnet_engine_urls() {
    let base = Url::parse("http://127.0.0.1:41234/").unwrap();
    let hash = "0123456789abcdef0123456789abcdef01234567";
    let built = torrent_url(
        &base,
        hash,
        Some(2),
        &["tracker:udp://example.com:80".into()],
        &["S01E02".into()],
    );
    assert_eq!(
        built.as_str(),
        format!(
            "http://127.0.0.1:41234/torrent/{hash}/2?tr=tracker%3Audp%3A%2F%2Fexample.com%3A80&f=S01E02"
        )
    );

    let magnet_hex = format!("magnet:?xt=urn:btih:{hash}&tr=udp://tracker.test:1337/announce");
    let resolved = magnet_to_engine_url(&magnet_hex, &base).unwrap();
    assert_eq!(resolved.path(), format!("/torrent/{hash}/-1"));

    let magnet_b32 = "magnet:?xt=urn:btih:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let resolved_b32 = magnet_to_engine_url(magnet_b32, &base).unwrap();
    assert_eq!(
        resolved_b32.path(),
        "/torrent/0000000000000000000000000000000000000000/-1"
    );
}

#[test]
fn parses_http_ranges_correctly() {
    assert_eq!(parse_range_header(None, 1000), ByteRange::Full);
    assert_eq!(
        parse_range_header(Some("bytes=0-99"), 1000),
        ByteRange::Partial {
            start: 0,
            end_inclusive: 99
        }
    );
    assert_eq!(
        parse_range_header(Some("bytes=500-"), 1000),
        ByteRange::Partial {
            start: 500,
            end_inclusive: 999
        }
    );
    assert_eq!(
        parse_range_header(Some("bytes=-200"), 1000),
        ByteRange::Partial {
            start: 800,
            end_inclusive: 999
        }
    );
    assert_eq!(
        parse_range_header(Some("bytes=1000-1050"), 1000),
        ByteRange::Unsatisfiable
    );
}

#[test]
fn selects_best_video_file_and_respects_filters() {
    let files = vec![
        (0, "README.txt".into(), 2048),
        (1, "Show.S01E01.sample.mkv".into(), 50_000),
        (2, "Show.S01E01.1080p.mkv".into(), 400_000),
        (3, "Show.S01E02.1080p.mkv".into(), 500_000),
    ];
    assert_eq!(select_target_file(&files, None, &[]).unwrap().0, 3);
    assert_eq!(select_target_file(&files, Some(1), &[]).unwrap().0, 1);
    assert_eq!(
        select_target_file(&files, None, &["S01E01.*1080p".into()])
            .unwrap()
            .0,
        2
    );
}

#[test]
fn streams_local_torrent_over_http_with_range_seeking() {
    let seed_dir = tempfile::tempdir().unwrap();
    let payload: Vec<u8> = (0u32..32_768)
        .map(|i| ((i.wrapping_mul(31) ^ (i >> 3)) & 0xff) as u8)
        .collect();
    fs::write(seed_dir.path().join("README.txt"), b"ignore me").unwrap();
    fs::write(seed_dir.path().join("movie.mkv"), &payload).unwrap();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let (seeder, peer_addr, info_hash) = rt.block_on(async {
        let torrent = create_torrent(
            seed_dir.path(),
            CreateTorrentOptions {
                name: Some("test-movie"),
                piece_length: Some(4096),
                ..Default::default()
            },
            &BlockingSpawner::new(1),
        )
        .await
        .unwrap();
        let info_hash = torrent.info_hash().as_string();
        let seeder = RqSession::new_with_opts(
            seed_dir.path().into(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                persistence: None,
                listen: Some(ListenerOptions {
                    listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let handle = seeder
            .add_torrent(
                AddTorrent::from_bytes(torrent.as_bytes().unwrap()),
                Some(AddTorrentOptions {
                    paused: false,
                    output_folder: Some(seed_dir.path().to_string_lossy().into_owned()),
                    overwrite: true,
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        handle.wait_until_completed().await.unwrap();
        let peer_addr = seeder.listen_addr().unwrap();
        (seeder, peer_addr, info_hash)
    });

    let cache_dir = tempfile::tempdir().unwrap();
    let engine = StreamingEngine::start_with_dht(
        cache_dir.path().to_path_buf(),
        TorrentProfile::Default,
        Some(2),
        false,
    )
    .unwrap();

    let client = crate::http::lan_no_redirect(Some(Duration::from_secs(20))).unwrap();

    let health = client
        .get(format!("{}/health", engine.endpoint()))
        .send()
        .unwrap();
    assert_eq!(health.status(), 200);

    let mut stream_url = engine.url_for_torrent(&info_hash, None, &[], &[]);
    stream_url
        .query_pairs_mut()
        .append_pair("peer", &peer_addr.to_string());

    let head = client.head(stream_url.clone()).send().unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(head.headers().get("accept-ranges").unwrap(), "bytes");
    assert_eq!(
        head.headers().get("content-type").unwrap(),
        "video/x-matroska"
    );
    assert_eq!(
        head.headers().get("content-length").unwrap(),
        &payload.len().to_string()
    );

    let partial = client
        .get(stream_url.clone())
        .header("Range", "bytes=5000-12999")
        .send()
        .unwrap();
    assert_eq!(partial.status(), 206);
    assert_eq!(
        partial.headers().get("content-range").unwrap(),
        &format!("bytes 5000-12999/{}", payload.len())
    );
    let partial_bytes = partial.bytes().unwrap();
    assert_eq!(partial_bytes.as_ref(), &payload[5000..=12999]);

    let tail = client
        .get(stream_url.clone())
        .header("Range", "bytes=-1024")
        .send()
        .unwrap();
    assert_eq!(tail.status(), 206);
    assert_eq!(
        tail.bytes().unwrap().as_ref(),
        &payload[payload.len() - 1024..]
    );

    let full = client.get(stream_url).send().unwrap();
    assert_eq!(full.status(), 200);
    assert_eq!(full.bytes().unwrap().as_ref(), payload.as_slice());

    let stats = engine.stats();
    assert!(stats.online);
    assert_eq!(stats.active_torrents, 1);
    assert_eq!(stats.active_file.as_deref(), Some("movie.mkv"));

    engine.clear_cache().unwrap();
    assert_eq!(engine.stats().active_torrents, 0);

    engine.shutdown_fast();
    stop_session_without_sleep(&seeder);
    rt.shutdown_timeout(Duration::from_millis(50));
}

#[test]
fn rejects_oversized_headers_with_431_and_accepts_absolute_uri() {
    use std::io::{Read, Write};

    let cache_dir = tempfile::tempdir().unwrap();
    let engine = StreamingEngine::start_with_dht(
        cache_dir.path().to_path_buf(),
        TorrentProfile::Default,
        Some(1),
        false,
    )
    .unwrap();

    let send_raw = |raw: &str| -> String {
        let mut conn = std::net::TcpStream::connect(engine.bind_addr).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        conn.write_all(raw.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = conn.read_to_string(&mut resp);
        resp
    };

    let big_val = "x".repeat(MAX_HTTP_HEADER_BYTES + 256);
    let resp_431 = send_raw(&format!(
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Pad: {big_val}\r\n\r\n"
    ));
    assert!(
        resp_431.starts_with("HTTP/1.1 431 Request Header Fields Too Large\r\n"),
        "unexpected response: {resp_431}"
    );

    let resp_abs = send_raw(&format!(
        "GET {}/health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        engine.endpoint()
    ));
    assert!(
        resp_abs.starts_with("HTTP/1.1 200 OK\r\n"),
        "unexpected response: {resp_abs}"
    );

    let resp_bad_host =
        send_raw("GET http://evil.example/health HTTP/1.1\r\nHost: evil.example\r\n\r\n");
    assert!(
        resp_bad_host.starts_with("HTTP/1.1 400 Bad Request\r\n"),
        "unexpected response: {resp_bad_host}"
    );

    let resp_bad_path = send_raw("GET //evil.example/health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(
        resp_bad_path.starts_with("HTTP/1.1 400 Bad Request\r\n"),
        "unexpected response: {resp_bad_path}"
    );

    engine.shutdown_fast();
}

#[test]
fn returns_503_before_headers_when_stream_open_fails() {
    let seed_dir = tempfile::tempdir().unwrap();
    fs::write(seed_dir.path().join("clip.mkv"), b"0123456789abcdef").unwrap();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let torrent = create_torrent(
            seed_dir.path(),
            CreateTorrentOptions {
                name: Some("clip"),
                piece_length: Some(4096),
                ..Default::default()
            },
            &BlockingSpawner::new(1),
        )
        .await
        .unwrap();
        let session = RqSession::new_with_opts(
            seed_dir.path().into(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                persistence: None,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let handle = session
            .add_torrent(
                AddTorrent::from_bytes(torrent.as_bytes().unwrap()),
                Some(AddTorrentOptions {
                    paused: false,
                    output_folder: Some(seed_dir.path().to_string_lossy().into_owned()),
                    overwrite: true,
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        handle.wait_until_completed().await.unwrap();

        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let client_task = tokio::spawn(async move {
            let mut client = TcpStream::connect(addr).await.unwrap();
            let mut out = String::new();
            client.read_to_string(&mut out).await.unwrap();
            out
        });
        let (server_stream, _) = listener.accept().await.unwrap();
        let (read_half, mut write_half) = server_stream.into_split();
        let mut reader = BufReader::new(read_half);
        let (_tx, mut shutdown_rx) = watch::channel(false);
        let mut cancel = CancelSignal {
            reader: &mut reader,
            shutdown_rx: &mut shutdown_rx,
        };

        let res = serve_torrent_response(
            &mut write_half,
            &mut cancel,
            PreparedTorrentFile {
                handle,
                file_id: 999,
                file_name: "clip.mkv".to_owned(),
                file_len: 16,
            },
            "GET",
            Some("bytes=0-15"),
        )
        .await;
        drop(write_half);
        assert!(res.is_err());

        let raw_resp = client_task.await.unwrap();
        assert!(
            raw_resp.starts_with("HTTP/1.1 503 Service Unavailable\r\n"),
            "expected 503 before headers, got: {raw_resp}"
        );
        assert!(!raw_resp.contains("200 OK"));
        assert!(!raw_resp.contains("206 Partial Content"));
        stop_session_without_sleep(&session);
    });
    rt.shutdown_timeout(Duration::from_millis(50));
}

#[test]
fn evicts_oldest_untracked_cache_dirs_first() {
    use std::time::SystemTime;

    let dir = tempfile::tempdir().unwrap();
    let oldest = dir.path().join("1111111111111111111111111111111111111111");
    let newer = dir.path().join("2222222222222222222222222222222222222222");
    let active = dir.path().join("3333333333333333333333333333333333333333");
    let now = SystemTime::now();
    for (path, file, byte, age_secs) in [
        (&oldest, "a.bin", 1u8, 30u64),
        (&newer, "b.bin", 2u8, 10u64),
        (&active, "c.bin", 3u8, 0u64),
    ] {
        fs::create_dir_all(path).unwrap();
        let fpath = path.join(file);
        fs::write(&fpath, vec![byte; 4096]).unwrap();
        let ts = now - Duration::from_secs(age_secs);
        let _ = fs::File::open(&fpath).unwrap().set_modified(ts);
        let _ = fs::File::open(path).unwrap().set_modified(ts);
    }

    let mut protected = HashSet::new();
    protected.insert("3333333333333333333333333333333333333333".into());

    evict_untracked_entries(dir.path(), 8192, &protected);
    assert!(
        !oldest.exists(),
        "oldest untracked dir should be evicted first"
    );
    assert!(newer.exists(), "newer dir fits within remaining budget");
    assert!(active.exists(), "protected active dir must not be evicted");

    evict_untracked_entries(dir.path(), 0, &protected);
    assert!(
        !newer.exists(),
        "newer untracked dir should be evicted when budget is 0"
    );
    assert!(
        active.exists(),
        "protected active dir stays even when budget is 0"
    );
}

#[test]
fn client_disconnect_aborts_uninitialized_torrent_and_cleans_up_handle() {
    use std::io::Write;

    let cache_dir = tempfile::tempdir().unwrap();
    let engine = StreamingEngine::start_with_dht(
        cache_dir.path().to_path_buf(),
        TorrentProfile::Default,
        Some(1),
        false,
    )
    .unwrap();

    let blackhole_peer = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let peer_addr = blackhole_peer.local_addr().unwrap();
    let dead_hash = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef";
    let mut conn = std::net::TcpStream::connect(engine.bind_addr).unwrap();
    write!(
        conn,
        "GET /torrent/{dead_hash}/-1?peer={peer_addr} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
    )
    .unwrap();
    let register_deadline = Instant::now() + Duration::from_secs(3);
    let init_lock = loop {
        if let Some(lock) = engine
            .state
            .lock()
            .unwrap()
            .init_locks
            .get(dead_hash)
            .cloned()
            && lock.try_lock().is_err()
        {
            break lock;
        }
        assert!(
            Instant::now() < register_deadline,
            "handler did not acquire init_lock for {dead_hash}"
        );
        thread::sleep(Duration::from_millis(2));
    };
    drop(conn);

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if init_lock.try_lock().is_ok() && engine.stats().active_torrents == 0 {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    assert!(
        init_lock.try_lock().is_ok(),
        "disconnect did not abort in-flight torrent init"
    );
    assert_eq!(engine.stats().active_torrents, 0);

    drop(blackhole_peer);
    engine.shutdown_fast();
}
