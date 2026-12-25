use super::{
    Addon, Meta, Stream, StreamSource,
    client::{fetch, manifest},
    directory,
};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
};
use url::Url;

#[test]
fn configured_url_preserves_path_and_query() {
    let url =
        manifest("stremio://nightly.example/stremio/user/a%2Fb%3D/manifest.json?k=cv%3D").unwrap();
    let addon = Addon {
        name: "Nightly".into(),
        url,
        version: None,
        description: None,
        logo: None,
        types: vec![],
        configurable: false,
        catalogs: vec![],
        resources: vec![],
    };
    assert_eq!(
        addon
            .endpoint("stream", "series", "tt0903747:2:5", &[])
            .unwrap()
            .as_str(),
        "https://nightly.example/stremio/user/a%2Fb%3D/stream/series/tt0903747:2:5.json?k=cv%3D"
    );
    assert_eq!(
        addon
            .endpoint(
                "catalog",
                "movie",
                "a/b",
                &[("search", "A & B + C/D"), ("skip", "40")]
            )
            .unwrap()
            .path(),
        "/stremio/user/a%2Fb%3D/catalog/movie/a%2Fb/search=A%20%26%20B%20%2B%20C%2FD&skip=40.json"
    );
    assert!(manifest("file:///manifest.json").is_err());
    assert!(manifest("https://nightly.example/configure").is_err());
}

#[test]
fn recognizes_provider_in_nightly_path_and_matches_binge_group() {
    let stream = Stream::parse(&json!({"name":"1080p","url":"https://nightly.example/play/torbox/token","behaviorHints":{"bingeGroup":"demo"}})).unwrap();
    assert!(stream.is_torbox());
    assert!(!stream.label.contains("token"));
    assert!(stream.can_continue("demo"));
    assert!(!stream.can_continue("other"));
    assert!(
        !Stream::parse(&json!({"url":"https://nightly.example/play/file?search=torbox"}))
            .unwrap()
            .is_torbox()
    );
}

#[test]
fn sorts_out_of_order_episodes_without_rebuilding_video_ids() {
    let m = Meta::parse(
        &json!({"id":"series","name":"Demo","behaviorHints":{"defaultVideoId":"six"},"videos":[
            {"id":"seven","episode":7,"season":1},
            {"id":"next","episode":1,"season":2},
            {"id":"six","episode":6,"season":1}
        ]}),
        "series",
    )
    .unwrap();
    assert_eq!(m.video_id(), "six");
    assert_eq!(
        m.videos.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
        ["six", "seven", "next"]
    );
}

#[test]
fn builds_torrent_source() {
    let hash = "0123456789abcdef0123456789abcdef01234567";
    let stream = Stream::parse(
        &json!({"infoHash":hash,"sources":["tracker:http://test/"],"fileMustInclude":["A B"]}),
    )
    .unwrap();
    assert_eq!(
        stream.source,
        StreamSource::Torrent {
            info_hash: hash.to_owned(),
            file_idx: None,
            trackers: vec!["tracker:http://test/".into()],
            file_filters: vec!["A B".into()],
        }
    );
    assert!(Stream::parse(&json!({"infoHash":"invalid"})).is_none());
    assert_eq!(
        Stream::parse(&json!({"infoHash":hash,"fileIdx":2}))
            .unwrap()
            .source,
        StreamSource::Torrent {
            info_hash: hash.to_owned(),
            file_idx: Some(2),
            trackers: vec![],
            file_filters: vec![],
        }
    );
}

#[test]
fn rejects_unsafe_media_and_headers() {
    assert!(Stream::parse(&json!({"url":"file:///etc/passwd"})).is_none());
    assert!(Stream::parse(&json!({"url":"https://example.org/a","behaviorHints":{"proxyHeaders":{"request":{"X":"secret\r\nCookie:token"}}}})).is_none());
}

#[test]
fn configured_nightly_torbox_fixture() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let serve = std::thread::spawn(move || {
        for (path, body) in [
            (
                "manifest.json",
                json!({"id":"nightly","name":"AIOStreams Nightly","resources":[{"name":"stream","types":["movie","series"],"idPrefixes":["tt"]},"subtitles"],"types":["movie"],"idPrefixes":["kitsu:"]}),
            ),
            (
                "stream/series/tt0903747:2:5.json",
                json!({"streams":[{"name":"TorBox","description":"1080p","url":"https://nightly.example/play?id=1%2F2","behaviorHints":{"notWebReady":true,"proxyHeaders":{"request":{"Referer":"https://example.org/"}}},"subtitles":[{"lang":"eng","url":"https://example.org/english.vtt"}]}]}),
            ),
        ] {
            let (mut conn, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&conn).lines();
            assert_eq!(
                lines.next().unwrap().unwrap(),
                format!("GET /stremio/private/{path} HTTP/1.1")
            );
            for line in lines {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            let data = body.to_string();
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                data.len()
            )
            .unwrap();
        }
    });
    let addon = Addon::install(&format!("http://{address}/stremio/private/manifest.json")).unwrap();
    let id = "tt0903747:2:5";
    assert!(addon.supports("stream", "series", id));
    assert!(!addon.supports("stream", "movie", "kitsu:1"));
    assert!(addon.supports("subtitles", "movie", "kitsu:1"));
    let result = addon.streams("series", id).unwrap();
    serve.join().unwrap();
    let s = &result[0];
    assert!(!s.is_external());
    assert!(s.label.contains("TorBox"));
    assert_eq!(
        s.direct_url().map(Url::as_str),
        Some("https://nightly.example/play?id=1%2F2")
    );
    assert_eq!(s.headers["Referer"], "https://example.org/");
    assert_eq!(s.subtitles[0].lang, "eng");
}

#[test]
#[ignore = "Requires network access to public Cinemeta"]
fn live_cinemeta() {
    for community in [true, false] {
        assert!(!directory(community).unwrap().is_empty());
    }
    let addon = Addon::install("https://v3-cinemeta.strem.io/manifest.json").unwrap();
    let c = addon
        .catalogs
        .iter()
        .find(|c| c.kind == "movie" && c.id == "top")
        .unwrap();
    assert!(c.search);
    assert!(!addon.catalog(c, "", "", 0).unwrap().is_empty());
    assert!(
        addon
            .catalog(c, "The Matrix", "", 0)
            .unwrap()
            .iter()
            .any(|m| m.id == "tt0133093")
    );
    let meta = addon.meta("series", "tt0903747").unwrap();
    assert!(
        meta.videos
            .iter()
            .any(|v| v.id == "tt0903747:1:1" && v.episode == 1)
    );
}

#[test]
fn object_resources_inherit_missing_top_level_types_and_prefixes() {
    let manifest_url = Url::parse("https://addon.example/manifest.json").unwrap();
    let addon = Addon::parse_manifest(
        manifest_url,
        &json!({
            "id": "demo.inherit",
            "name": "Demo",
            "types": ["movie", "series"],
            "idPrefixes": ["tt", "kitsu:"],
            "resources": [
                {"name": "meta", "types": ["series"]},
                {"name": "stream", "idPrefixes": ["tt"]},
                {"name": "subtitles", "types": ["movie"], "idPrefixes": []},
                "catalog"
            ],
            "catalogs": []
        }),
    )
    .unwrap();

    assert!(addon.supports("meta", "series", "tt123"));
    assert!(addon.supports("meta", "series", "kitsu:99"));
    assert!(!addon.supports("meta", "movie", "tt123"));
    assert!(!addon.supports("meta", "series", "tmdb:1"));

    assert!(addon.supports("stream", "movie", "tt123"));
    assert!(addon.supports("stream", "series", "tt123"));
    assert!(!addon.supports("stream", "movie", "kitsu:99"));

    assert!(addon.supports("subtitles", "movie", "anything:1"));
    assert!(!addon.supports("subtitles", "series", "anything:1"));
}

#[test]
fn torrent_accepts_string_filters_filename_fallback_and_flexible_file_idx() {
    let hash = "0123456789abcdef0123456789abcdef01234567";

    let s_str = Stream::parse(&json!({
        "name": "4K",
        "infoHash": hash,
        "fileIdx": -1,
        "fileMustInclude": "S01E02.*1080p"
    }))
    .unwrap();
    assert_eq!(s_str.name, "P2P Torrent · 4K");
    assert_eq!(
        s_str.source,
        StreamSource::Torrent {
            info_hash: hash.to_owned(),
            file_idx: None,
            trackers: vec![],
            file_filters: vec!["S01E02.*1080p".into()],
        }
    );

    let s_num_str = Stream::parse(&json!({
        "infoHash": hash,
        "fileIdx": "7",
        "behaviorHints": {"filename": "Show.S01E07.mkv"}
    }))
    .unwrap();
    assert_eq!(
        s_num_str.source,
        StreamSource::Torrent {
            info_hash: hash.to_owned(),
            file_idx: Some(7),
            trackers: vec![],
            file_filters: vec!["Show.S01E07.mkv".into()],
        }
    );

    let s_neg_str = Stream::parse(&json!({
        "infoHash": hash,
        "fileIdx": "-1"
    }))
    .unwrap();
    assert_eq!(
        s_neg_str.source,
        StreamSource::Torrent {
            info_hash: hash.to_owned(),
            file_idx: None,
            trackers: vec![],
            file_filters: vec![],
        }
    );

    assert!(Stream::parse(&json!({"infoHash": hash, "fileIdx": -2})).is_none());
    assert!(Stream::parse(&json!({"infoHash": hash, "fileIdx": "abc"})).is_none());
    assert!(Stream::parse(&json!({"infoHash": hash, "fileIdx": 70000})).is_none());
}

#[test]
fn meta_sorts_videos_using_resolved_kind_or_numbered_episodes() {
    let m_resolved = Meta::parse(
        &json!({
            "id": "show1",
            "type": "series",
            "name": "Resolved Series",
            "videos": [
                {"id": "e2", "season": 1, "episode": 2},
                {"id": "e1", "season": 1, "episode": 1}
            ]
        }),
        "other",
    )
    .unwrap();
    assert_eq!(m_resolved.kind, "series");
    assert_eq!(
        m_resolved
            .videos
            .iter()
            .map(|v| v.id.as_str())
            .collect::<Vec<_>>(),
        ["e1", "e2"]
    );

    let m_anime = Meta::parse(
        &json!({
            "id": "anime1",
            "type": "anime",
            "name": "Anime",
            "videos": [
                {"id": "ep10", "season": 1, "episode": 10},
                {"id": "ep2", "season": 1, "episode": 2}
            ]
        }),
        "anime",
    )
    .unwrap();
    assert_eq!(
        m_anime
            .videos
            .iter()
            .map(|v| v.id.as_str())
            .collect::<Vec<_>>(),
        ["ep2", "ep10"]
    );
}

#[test]
fn redirect_policy_blocks_downgrades_ssrf_and_excess_hops() {
    use crate::http::redirect_allowed;
    let ext_https = Url::parse("https://addon.example/manifest.json").unwrap();
    let ext_https_2 = Url::parse("https://cdn.example/manifest.json").unwrap();
    let ext_http = Url::parse("http://cdn.example/manifest.json").unwrap();
    let local_http = Url::parse("http://127.0.0.1:8080/secret").unwrap();
    let local_https = Url::parse("https://localhost:8443/secret").unwrap();
    let local_v6 = Url::parse("https://[::1]/secret").unwrap();
    let unspec = Url::parse("https://0.0.0.0/secret").unwrap();

    assert!(redirect_allowed(std::slice::from_ref(&ext_https), &ext_https_2).is_ok());
    assert!(redirect_allowed(&vec![ext_https.clone(); 5], &ext_https_2).is_ok());
    assert!(redirect_allowed(&vec![ext_https.clone(); 6], &ext_https_2).is_err());

    assert!(redirect_allowed(std::slice::from_ref(&ext_https), &ext_http).is_err());
    assert!(redirect_allowed(std::slice::from_ref(&ext_https), &local_https).is_err());
    assert!(redirect_allowed(std::slice::from_ref(&ext_http), &local_http).is_err());
    assert!(redirect_allowed(std::slice::from_ref(&ext_https), &local_v6).is_err());
    assert!(redirect_allowed(std::slice::from_ref(&ext_https), &unspec).is_err());

    assert!(redirect_allowed(std::slice::from_ref(&local_http), &local_http).is_ok());

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let task = std::thread::spawn(move || {
        for hop in 0..6 {
            let (mut conn, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&conn);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            for l in reader.lines() {
                if l.unwrap().is_empty() {
                    break;
                }
            }
            let next = hop + 1;
            write!(
                conn,
                "HTTP/1.1 302 Found\r\nLocation: http://{addr}/hop/{next}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    let start_url = Url::parse(&format!("http://{addr}/hop/0")).unwrap();
    assert!(fetch(&start_url).is_err());
    task.join().unwrap();
}

#[test]
fn parses_extended_meta_and_video_details_fields() {
    let meta = Meta::parse(
        &json!({
            "id": "tmdb:12345",
            "imdb_id": "tt0903747",
            "type": "series",
            "name": "Example Show",
            "status": "Continuing",
            "contentRating": "TV-MA",
            "country": "US",
            "originalLanguage": "EN",
            "cast": ["Bryan Cranston", {"name": "Aaron Paul", "character": "Jesse Pinkman"}],
            "app_extras": {
                "cast": [
                    {
                        "name": "Bryan Cranston",
                        "character": "Walter White",
                        "photo": "https://img.example/bryan.jpg"
                    },
                    {
                        "name": "Anna Gunn",
                        "role": "Skyler White",
                        "image": "https://img.example/anna.jpg"
                    }
                ]
            },
            "trailerStreams": [
                {"title": "Official Trailer", "ytId": "abc123_XY"},
                {"title": "Duplicate Trailer", "ytId": "abc123_XY"}
            ],
            "trailers": [
                {"source": "abc123_XY", "type": "Trailer"},
                {"source": "teaser_99", "type": "Teaser", "title": "Season 2 Teaser"}
            ],
            "seasonPosters": {
                "1": "https://img.example/s1.jpg"
            },
            "videos": [
                {
                    "id": "tt0903747:1:1",
                    "title": "Pilot",
                    "season": 1,
                    "episode": 1,
                    "rating": "9.1",
                    "runtime": 58,
                    "seasonPoster": "https://img.example/s1-fallback.jpg"
                },
                {
                    "id": "tt0903747:2:1",
                    "title": "Seven Thirty-Seven",
                    "season": 2,
                    "episode": 1,
                    "imdbRating": 0,
                    "runtime": "47",
                    "seasonPoster": "https://img.example/s2.jpg"
                }
            ]
        }),
        "series",
    )
    .unwrap();

    assert_eq!(meta.status.as_deref(), Some("Continuing"));
    assert_eq!(meta.certification.as_deref(), Some("TV-MA"));
    assert_eq!(meta.country.as_deref(), Some("US"));
    assert_eq!(meta.language.as_deref(), Some("EN"));
    assert_eq!(meta.imdb_id.as_deref(), Some("tt0903747"));
    assert_eq!(meta.cast, vec!["Bryan Cranston", "Anna Gunn", "Aaron Paul"]);
    assert_eq!(meta.cast_members.len(), 3);
    assert_eq!(meta.cast_members[0].name, "Bryan Cranston");
    assert_eq!(meta.cast_members[0].role.as_deref(), Some("Walter White"));
    assert_eq!(
        meta.cast_members[0].photo.as_deref(),
        Some("https://img.example/bryan.jpg")
    );
    assert_eq!(meta.cast_members[1].name, "Anna Gunn");
    assert_eq!(meta.cast_members[1].role.as_deref(), Some("Skyler White"));
    assert_eq!(meta.cast_members[2].name, "Aaron Paul");
    assert_eq!(meta.cast_members[2].role.as_deref(), Some("Jesse Pinkman"));

    assert_eq!(meta.trailers.len(), 2);
    assert_eq!(meta.trailers[0].title, "Official Trailer");
    assert_eq!(meta.trailers[0].kind, "Trailer");
    assert_eq!(
        meta.trailers[0].url.as_str(),
        "https://www.youtube.com/watch?v=abc123_XY"
    );
    assert_eq!(
        meta.trailers[0].thumbnail.as_deref(),
        Some("https://img.youtube.com/vi/abc123_XY/mqdefault.jpg")
    );
    assert_eq!(meta.trailers[1].kind, "Teaser");
    assert_eq!(meta.trailers[1].title, "Season 2 Teaser");
    assert_eq!(
        meta.trailer.as_ref().map(Url::as_str),
        Some("https://www.youtube.com/watch?v=abc123_XY")
    );

    assert_eq!(
        meta.season_posters.get(&1).map(String::as_str),
        Some("https://img.example/s1.jpg")
    );
    assert_eq!(
        meta.season_posters.get(&2).map(String::as_str),
        Some("https://img.example/s2.jpg")
    );

    assert_eq!(meta.videos[0].rating.as_deref(), Some("9.1"));
    assert_eq!(meta.videos[0].runtime.as_deref(), Some("58m"));
    assert_eq!(meta.videos[1].rating, None);
    assert_eq!(meta.videos[1].runtime.as_deref(), Some("47m"));

    let serialized = serde_json::to_value(Meta::default()).unwrap();
    assert!(serialized.get("status").is_none());
    assert!(serialized.get("cast_members").is_none());
    assert!(serialized.get("trailers").is_none());
    assert!(serialized.get("season_posters").is_none());
}

#[test]
fn parse_cast_member_resolves_relative_tmdb_profile_paths_and_aliases() {
    let meta = Meta::parse(
        &json!({
            "id": "tt0372784",
            "type": "movie",
            "name": "Batman Begins",
            "credits_cast": [
                {
                    "name": "Christian Bale",
                    "character": "Bruce Wayne",
                    "profile_path": "/b7fTC9WFkgqGOv77mLQtmD4Htuy.jpg"
                },
                {
                    "name": "Michael Caine",
                    "role": "Alfred",
                    "profilePath": "/bVZRMlpjTAO2pJK6v90buFgVbSW.jpg"
                },
                {
                    "name": "Ken Watanabe",
                    "avatar": "https://img.example/ken.jpg"
                }
            ]
        }),
        "movie",
    )
    .unwrap();

    assert_eq!(meta.cast_members.len(), 3);
    assert_eq!(
        meta.cast_members[0].photo.as_deref(),
        Some("https://image.tmdb.org/t/p/w300/b7fTC9WFkgqGOv77mLQtmD4Htuy.jpg")
    );
    assert_eq!(
        meta.cast_members[1].photo.as_deref(),
        Some("https://image.tmdb.org/t/p/w300/bVZRMlpjTAO2pJK6v90buFgVbSW.jpg")
    );
    assert_eq!(
        meta.cast_members[2].photo.as_deref(),
        Some("https://img.example/ken.jpg")
    );
}

#[test]
fn parses_app_extras_certification_fallback() {
    let meta = Meta::parse(
        &json!({
            "id": "tt0114388",
            "type": "movie",
            "name": "Sense and Sensibility",
            "app_extras": {
                "certification": "PG"
            }
        }),
        "movie",
    )
    .unwrap();
    assert_eq!(meta.certification.as_deref(), Some("PG"));

    let top_level_wins = Meta::parse(
        &json!({
            "id": "tt0114388",
            "type": "movie",
            "name": "Sense and Sensibility",
            "certification": "PG-13",
            "app_extras": {
                "certification": "PG"
            }
        }),
        "movie",
    )
    .unwrap();
    assert_eq!(top_level_wins.certification.as_deref(), Some("PG-13"));
}

#[test]
fn addon_fetch_reuses_keep_alive_after_non_2xx_error_body() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::Duration;

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let accepts = Arc::new(AtomicUsize::new(0));
    let handled = Arc::new(AtomicUsize::new(0));
    let accepts_srv = Arc::clone(&accepts);
    let handled_srv = Arc::clone(&handled);

    let serve = std::thread::spawn(move || {
        while handled_srv.load(Ordering::Acquire) < 11 {
            let (mut conn, _) = server.accept().unwrap();
            accepts_srv.fetch_add(1, Ordering::AcqRel);
            let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
            let mut reader = BufReader::new(conn.try_clone().unwrap());
            loop {
                let mut req_line = String::new();
                match reader.read_line(&mut req_line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                loop {
                    let mut hdr = String::new();
                    match reader.read_line(&mut hdr) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if hdr == "\r\n" || hdr == "\n" => break,
                        Ok(_) => {}
                    }
                }
                let count = handled_srv.fetch_add(1, Ordering::AcqRel) + 1;
                if req_line.contains("manifest.json") {
                    let body = json!({
                        "id": "ka.test",
                        "name": "KeepAlive Test",
                        "resources": [{"name": "meta", "types": ["movie"], "idPrefixes": ["tt"]}],
                        "types": ["movie"],
                        "catalogs": []
                    })
                    .to_string();
                    write!(
                        conn,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                } else if req_line.contains("tt404") {
                    let body = r#"{"error":"not found"}"#;
                    write!(
                        conn,
                        "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                } else {
                    let body = json!({
                        "meta": {"id": "tt200", "type": "movie", "name": "Found Movie"}
                    })
                    .to_string();
                    write!(
                        conn,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                }
                let _ = conn.flush();
                if count >= 11 {
                    return;
                }
            }
        }
    });

    let addon = Addon::install(&format!("http://{addr}/manifest.json")).unwrap();
    for _ in 0..5 {
        assert!(addon.meta("movie", "tt404").is_err());
        assert!(!super::client::is_addon_deprioritized(&addon.url, "meta"));
        assert!(!super::client::is_addon_in_failure_cooldown(
            &addon.url, "meta"
        ));
        let meta = addon.meta("movie", "tt200").unwrap();
        assert_eq!(meta.name, "Found Movie");
    }
    serve.join().unwrap();
    assert_eq!(accepts.load(Ordering::Acquire), 1);
}

#[test]
fn hedged_meta_preserves_primary_when_fast_and_falls_back_when_stalled() {
    use super::client::fetch_meta_matching_with_hedge_delay;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::{Duration, Instant};

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let fast_primary_hits = Arc::new(AtomicUsize::new(0));
    let fast_secondary_hits = Arc::new(AtomicUsize::new(0));
    let slow_primary_hits = Arc::new(AtomicUsize::new(0));
    let healthy_secondary_hits = Arc::new(AtomicUsize::new(0));

    let fp = Arc::clone(&fast_primary_hits);
    let fs = Arc::clone(&fast_secondary_hits);
    let sp = Arc::clone(&slow_primary_hits);
    let hs = Arc::clone(&healthy_secondary_hits);

    std::thread::spawn(move || {
        while let Ok((mut conn, _)) = server.accept() {
            let fp = Arc::clone(&fp);
            let fs = Arc::clone(&fs);
            let sp = Arc::clone(&sp);
            let hs = Arc::clone(&hs);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                let mut req_line = String::new();
                if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
                    return;
                }
                for line in reader.lines() {
                    if line.unwrap_or_default().is_empty() {
                        break;
                    }
                }
                let (status, body) = if req_line.contains("/fast-p/meta/") {
                    fp.fetch_add(1, Ordering::AcqRel);
                    (
                        "200 OK",
                        json!({"meta": {"id": "tt1", "type": "movie", "name": "From Fast Primary"}})
                            .to_string(),
                    )
                } else if req_line.contains("/fast-s/meta/") {
                    fs.fetch_add(1, Ordering::AcqRel);
                    (
                        "200 OK",
                        json!({"meta": {"id": "tt1", "type": "movie", "name": "From Fast Secondary"}})
                            .to_string(),
                    )
                } else if req_line.contains("/slow-p/meta/") {
                    sp.fetch_add(1, Ordering::AcqRel);
                    std::thread::sleep(Duration::from_millis(350));
                    ("504 Gateway Timeout", r#"{"error":"timeout"}"#.to_owned())
                } else if req_line.contains("/healthy-s/meta/") {
                    hs.fetch_add(1, Ordering::AcqRel);
                    (
                        "200 OK",
                        json!({"meta": {"id": "tt2", "type": "movie", "name": "From Healthy Fallback"}})
                            .to_string(),
                    )
                } else {
                    ("404 Not Found", "{}".to_owned())
                };
                let _ = write!(
                    conn,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });

    let make_addon = |path: &str, name: &str| Addon {
        name: name.into(),
        url: Url::parse(&format!("http://{addr}/{path}/manifest.json")).unwrap(),
        version: None,
        description: None,
        logo: None,
        types: vec!["movie".into()],
        configurable: false,
        catalogs: vec![],
        resources: vec![super::Resource {
            name: "meta".into(),
            types: vec!["movie".into()],
            prefixes: vec!["tt".into()],
        }],
    };

    let fast_pair = vec![
        make_addon("fast-p", "Fast Primary"),
        make_addon("fast-s", "Fast Secondary"),
    ];
    let meta = fetch_meta_matching_with_hedge_delay(
        &fast_pair,
        "movie",
        "tt1",
        Duration::from_millis(120),
        |_| true,
    )
    .unwrap();
    assert_eq!(meta.name, "From Fast Primary");
    assert_eq!(fast_primary_hits.load(Ordering::Acquire), 1);
    assert_eq!(fast_secondary_hits.load(Ordering::Acquire), 0);

    let degraded_pair = vec![
        make_addon("slow-p", "Slow Primary"),
        make_addon("healthy-s", "Healthy Secondary"),
    ];
    let started = Instant::now();
    let first = fetch_meta_matching_with_hedge_delay(
        &degraded_pair,
        "movie",
        "tt2",
        Duration::from_millis(40),
        |_| true,
    )
    .unwrap();
    assert_eq!(first.name, "From Healthy Fallback");
    assert!(started.elapsed() < Duration::from_millis(250));
    assert!(super::client::is_addon_deprioritized(
        &degraded_pair[0].url,
        "meta"
    ));
    assert!(!super::client::is_addon_deprioritized(
        &degraded_pair[0].url,
        "catalog"
    ));

    let second = fetch_meta_matching_with_hedge_delay(
        &degraded_pair,
        "movie",
        "tt2",
        Duration::from_millis(40),
        |_| true,
    )
    .unwrap();
    assert_eq!(second.name, "From Healthy Fallback");
    assert_eq!(slow_primary_hits.load(Ordering::Acquire), 1);
    assert_eq!(healthy_secondary_hits.load(Ordering::Acquire), 2);
}
