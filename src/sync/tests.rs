use super::{client::FAILURE, *};
use crate::{
    addon::{Meta, Video},
    store::{Data, Entry, LIST_FOLLOWING, LIST_WATCH_LATER, SavedStream, StarRating, library_key},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};
use url::Url;

fn spawn_mock_server(
    expected_method: &'static str,
    expected_target: &'static str,
    status_line: &'static str,
    response_body: &'static str,
) -> (String, thread::JoinHandle<(String, String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(conn.try_clone().unwrap());
        let mut request_line = String::new();
        reader.read_line(&mut request_line).unwrap();
        let mut content_length = 0usize;
        let mut auth_header = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                break;
            }
            if let Some((name, val)) = trimmed.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    content_length = val.trim().parse().unwrap_or(0);
                } else if name.eq_ignore_ascii_case("authorization") {
                    auth_header = val.trim().to_owned();
                }
            }
        }
        let mut body_bytes = vec![0u8; content_length];
        if content_length > 0 {
            reader.read_exact(&mut body_bytes).unwrap();
        }
        let body = String::from_utf8(body_bytes).unwrap();
        let req_parts: Vec<&str> = request_line.split_whitespace().collect();
        assert_eq!(req_parts[0], expected_method);
        assert_eq!(req_parts[1], expected_target);

        write!(
            conn,
            "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
            response_body.len()
        )
        .unwrap();
        (request_line, auth_header, body)
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn normalize_server_url_enforces_scheme_and_strips_trailing_slash() {
    assert_eq!(
        normalize_server_url(DEFAULT_SYNC_URL).unwrap(),
        DEFAULT_SYNC_URL
    );
    assert_eq!(
        normalize_server_url("https://sync.lumenfin.app///").unwrap(),
        "https://sync.lumenfin.app"
    );
    assert_eq!(
        normalize_server_url("  http://127.0.0.1:8787/ ").unwrap(),
        "http://127.0.0.1:8787"
    );
    assert_eq!(
        normalize_server_url("http://localhost:8787").unwrap(),
        "http://localhost:8787"
    );
    assert!(normalize_server_url("").is_err());
    assert!(normalize_server_url("http://sync.lumenfin.app").is_err());
    assert!(normalize_server_url("ftp://sync.lumenfin.app").is_err());
    assert!(normalize_server_url("https://user:pass@sync.lumenfin.app").is_err());
}

#[test]
fn exact_position_roundtrip_preserves_29m30s_and_unwatched_flag() {
    let entry = Entry {
        meta: Meta {
            id: "tt1234567".into(),
            kind: "series".into(),
            name: "Test Show".into(),
            poster: Some("https://img.example/poster.jpg".into()),
            ..Default::default()
        },
        video_id: "tt1234567:1:3".into(),
        position: 1770.0,
        duration: 1800.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 1_700_000_000_000,
    };

    let record = entry_to_record(&entry);
    assert_eq!(record.position_ms, 1_770_000);
    assert_eq!(record.duration_ms, 1_800_000);
    assert!(!record.watched);
    assert_eq!(record.updated_at_ms, 1_700_000_000_000);

    let mut data = Data::default();
    let summary = merge_remote(
        &mut data,
        vec![record],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    assert_eq!(summary.progress_updated, 1);
    assert_eq!(data.history.len(), 1);
    let merged = &data.history[0];
    assert_eq!(merged.video_id, "tt1234567:1:3");
    assert_eq!(merged.position, 1770.0);
    assert_eq!(merged.duration, 1800.0);
    assert!(!merged.watched);
    assert_eq!(merged.updated_at, 1_700_000_000_000);
}

#[test]
fn lww_merge_preserves_last_stream_and_rich_meta_and_blocks_older_remote() {
    let saved_stream = SavedStream {
        source: crate::addon::StreamSource::Direct(
            Url::parse("https://cdn.example/stream.mkv").unwrap(),
        ),
        name: "1080p".into(),
        description: "Show.S01E01.mkv".into(),
        label: "1080p\nShow.S01E01.mkv".into(),
        binge_group: Some("group-a".into()),
        headers: BTreeMap::new(),
        provider_url: None,
    };
    let mut data = Data::default();
    data.history.push(Entry {
        meta: Meta {
            id: "tt555".into(),
            kind: "series".into(),
            name: "Rich Show".into(),
            description: Some("Full synopsis".into()),
            background: Some("https://img.example/bg.jpg".into()),
            videos: vec![Video {
                id: "tt555:1:1".into(),
                title: "Pilot".into(),
                season: 1,
                episode: 1,
                ..Default::default()
            }],
            ..Default::default()
        },
        video_id: "tt555:1:1".into(),
        position: 600.0,
        duration: 1800.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: Some(saved_stream.clone()),
        updated_at: 2_000,
    });

    let older_remote = ProgressRecord {
        kind: "series".into(),
        meta_id: "tt555".into(),
        video_id: "tt555:1:1".into(),
        title: "Rich Show".into(),
        poster: None,
        position_ms: 100_000,
        duration_ms: 1_800_000,
        watched: true,
        times_watched: 1,
        watch_periods: None,
        updated_at_ms: 1_500,
        removed: false,
    };
    let summary = merge_remote(
        &mut data,
        vec![older_remote],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    assert_eq!(summary.progress_updated, 0);
    assert_eq!(data.history[0].position, 600.0);
    assert!(!data.history[0].watched);

    let newer_remote = ProgressRecord {
        kind: "series".into(),
        meta_id: "tt555".into(),
        video_id: "tt555:1:1".into(),
        title: "Rich Show".into(),
        poster: Some("https://img.example/poster.jpg".into()),
        position_ms: 1_770_000,
        duration_ms: 1_800_000,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        updated_at_ms: 3_000,
        removed: false,
    };
    let summary = merge_remote(
        &mut data,
        vec![newer_remote],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    assert_eq!(summary.progress_updated, 1);
    let updated = &data.history[0];
    assert_eq!(updated.position, 1770.0);
    assert!(!updated.watched);
    assert_eq!(updated.updated_at, 3_000);
    assert_eq!(updated.last_stream.as_ref(), Some(&saved_stream));
    assert_eq!(updated.meta.description.as_deref(), Some("Full synopsis"));
    assert_eq!(updated.meta.videos.len(), 1);
    assert_eq!(
        updated.meta.poster.as_deref(),
        Some("https://img.example/poster.jpg")
    );
}

#[test]
fn merge_sorts_history_descending_and_handles_tombstones() {
    let mut data = Data::default();
    let records = vec![
        ProgressRecord {
            kind: "movie".into(),
            meta_id: "tt1".into(),
            video_id: "tt1".into(),
            title: "Older".into(),
            poster: None,
            position_ms: 50_000,
            duration_ms: 100_000,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            updated_at_ms: 1_000,
            removed: false,
        },
        ProgressRecord {
            kind: "movie".into(),
            meta_id: "tt2".into(),
            video_id: "tt2".into(),
            title: "Newest".into(),
            poster: None,
            position_ms: 20_000,
            duration_ms: 100_000,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            updated_at_ms: 5_000,
            removed: false,
        },
    ];
    let list_items = vec![ListItemRecord {
        list_id: LIST_WATCH_LATER.into(),
        kind: "movie".into(),
        meta_id: "tt1".into(),
        title: "Older".into(),
        poster: Some("https://img.example/1.jpg".into()),
        removed: false,
        updated_at_ms: 1_000,
    }];
    let first = merge_remote(
        &mut data,
        records,
        vec![],
        vec![],
        list_items,
        vec![],
        vec![],
    );
    assert_eq!(first.progress_updated, 2);
    assert_eq!(first.list_items_added, 1);
    assert_eq!(data.history[0].video_id, "tt2");
    assert_eq!(data.history[1].video_id, "tt1");
    assert!(data.is_in_watch_later("movie", "tt1"));

    let remove_prog = vec![ProgressRecord {
        kind: "movie".into(),
        meta_id: "tt1".into(),
        video_id: "tt1".into(),
        title: String::new(),
        poster: None,
        position_ms: 0,
        duration_ms: 0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        updated_at_ms: 6_000,
        removed: true,
    }];
    let remove_item = vec![ListItemRecord {
        list_id: LIST_WATCH_LATER.into(),
        kind: "movie".into(),
        meta_id: "tt1".into(),
        title: String::new(),
        poster: None,
        removed: true,
        updated_at_ms: 6_000,
    }];
    let second = merge_remote(
        &mut data,
        remove_prog,
        vec![],
        vec![],
        remove_item,
        vec![],
        vec![],
    );
    assert_eq!(second.progress_removed, 1);
    assert_eq!(second.list_items_removed, 1);
    assert_eq!(data.history.len(), 1);
    assert_eq!(data.history[0].video_id, "tt2");
    assert!(!data.is_in_watch_later("movie", "tt1"));
    assert!(data.saved_meta("movie", "tt1").is_none());

    let payload = build_push_payload(&data);
    assert_eq!(payload.progress.len(), 1);
    assert_eq!(payload.progress[0].video_id, "tt2");
    assert!(payload.library.is_empty());
    assert_eq!(payload.list_items.len(), 1);
    assert!(payload.list_items[0].removed);
    assert_eq!(payload.list_items[0].updated_at_ms, 6_000);
}

#[test]
fn http_register_login_push_progress_pull_and_errors() {
    let (url, handle) = spawn_mock_server(
        "POST",
        "/v1/auth/register",
        "201 Created",
        r#"{"account":{"id":"acc_1","email":"user@example.com","created_at_ms":1000},"token":"tok_abc","expires_at_ms":999999}"#,
    );
    let account = register(&url, " User@Example.com ", "supersecret", "supersecret").unwrap();
    let (_, _, body) = handle.join().unwrap();
    assert!(body.contains(r#""email":"user@example.com""#));
    assert_eq!(account.account_id, "acc_1");
    assert_eq!(account.token, "tok_abc");

    let (url, handle) = spawn_mock_server(
        "POST",
        "/v1/auth/login",
        "200 OK",
        r#"{"account":{"id":"acc_1","email":"user@example.com","created_at_ms":1000},"token":"tok_login","expires_at_ms":999999}"#,
    );
    let logged_in = login(&url, "user@example.com", "supersecret").unwrap();
    handle.join().unwrap();
    assert_eq!(logged_in.token, "tok_login");

    let (url, handle) = spawn_mock_server(
        "PUT",
        "/v1/sync/progress",
        "200 OK",
        r#"{"cursor":42,"applied":true,"record":{"kind":"series","meta_id":"tt999","video_id":"tt999:2:5","title":"Show","poster":null,"position_ms":1770000,"duration_ms":1800000,"watched":false,"times_watched":0,"updated_at_ms":9000,"removed":false}}"#,
    );
    let acc = SyncAccount {
        server_url: url,
        ..logged_in
    };
    let rec = ProgressRecord {
        kind: "series".into(),
        meta_id: "tt999".into(),
        video_id: "tt999:2:5".into(),
        title: "Show".into(),
        poster: None,
        position_ms: 1_770_000,
        duration_ms: 1_800_000,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        updated_at_ms: 9_000,
        removed: false,
    };
    let put_res = push_progress(&acc, &rec).unwrap();
    let (_, auth, body) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_login");
    assert!(body.contains(r#""position_ms":1770000"#));
    assert!(put_res.applied);
    assert_eq!(put_res.cursor, 42);
    assert_eq!(put_res.record.as_ref(), Some(&rec));

    let (url, handle) = spawn_mock_server(
        "GET",
        "/v1/sync/pull?since=42",
        "200 OK",
        r#"{"cursor":43,"progress":[{"kind":"series","meta_id":"tt999","video_id":"tt999:2:5","title":"Show","poster":null,"position_ms":1770000,"duration_ms":1800000,"watched":false,"times_watched":0,"updated_at_ms":9000,"removed":false}],"library":[]}"#,
    );
    let pull_acc = SyncAccount {
        server_url: url,
        ..acc.clone()
    };
    let pulled = pull_since(&pull_acc, 42).unwrap();
    let (_, auth, _) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_login");
    assert_eq!(pulled.cursor, 43);
    assert_eq!(pulled.progress.len(), 1);
    assert_eq!(pulled.progress[0].position_ms, 1_770_000);
    assert!(!pulled.progress[0].watched);

    let (url, handle) = spawn_mock_server(
        "POST",
        "/v1/sync/push",
        "200 OK",
        r#"{"cursor":44,"applied_progress":1,"applied_library":1,"applied_lists":1,"applied_list_items":1,"applied_release_notifications":1}"#,
    );
    let batch_acc = SyncAccount {
        server_url: url,
        ..acc.clone()
    };
    let lib_rec = LibraryRecord {
        kind: "series".into(),
        meta_id: "tt999".into(),
        title: "Show".into(),
        poster: None,
        removed: false,
        updated_at_ms: 9_000,
    };
    let list_rec = ListRecord {
        id: "list_abc".into(),
        name: "Sci-Fi".into(),
        position: 0,
        removed: false,
        updated_at_ms: 9_000,
    };
    let item_rec = ListItemRecord {
        list_id: "list_abc".into(),
        kind: "series".into(),
        meta_id: "tt999".into(),
        title: "Show".into(),
        poster: None,
        removed: false,
        updated_at_ms: 9_000,
    };
    let release_rec = ReleaseNotificationRecord {
        kind: "movie".into(),
        meta_id: "tt_release".into(),
        title: "Upcoming".into(),
        poster: Some("https://img.example/upcoming.jpg".into()),
        removed: false,
        updated_at_ms: 9_100,
    };
    let batch_res = push_batch(
        &batch_acc,
        &PushPayload {
            progress: vec![rec],
            library: vec![lib_rec],
            lists: vec![list_rec],
            list_items: vec![item_rec],
            release_notifications: vec![release_rec],
            ..Default::default()
        },
    )
    .unwrap();
    let (_, auth, body) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_login");
    assert!(body.contains(r#""progress""#));
    assert!(body.contains(r#""library""#));
    assert!(body.contains(r#""lists""#));
    assert!(body.contains(r#""list_items""#));
    assert!(body.contains(r#""release_notifications""#));
    assert_eq!(batch_res.applied_progress, 1);
    assert_eq!(batch_res.applied_library, 1);
    assert_eq!(batch_res.applied_lists, 1);
    assert_eq!(batch_res.applied_list_items, 1);
    assert_eq!(batch_res.applied_release_notifications, 1);
    assert_eq!(batch_res.cursor, 44);

    let (url, handle) = spawn_mock_server("POST", "/v1/auth/logout", "200 OK", r#"{"ok":true}"#);
    let logout_acc = SyncAccount {
        server_url: url,
        ..acc
    };
    logout(&logout_acc).unwrap();
    let (_, auth, _) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_login");

    let (url, handle) = spawn_mock_server(
        "POST",
        "/v1/auth/login",
        "401 Unauthorized",
        r#"{"error":"Invalid\r\n  email or password"}"#,
    );
    let err = login(&url, "user@example.com", "wrongpass").unwrap_err();
    handle.join().unwrap();
    assert_eq!(err, "Invalid email or password");

    let (url, handle) = spawn_mock_server(
        "POST",
        "/v1/auth/login",
        "502 Bad Gateway",
        r#"{"error":"<html>502 Bad Gateway</html>"}"#,
    );
    let err = login(&url, "user@example.com", "wrongpass").unwrap_err();
    handle.join().unwrap();
    assert_eq!(err, FAILURE);
}

#[test]
fn http_account_management_endpoints_and_validation() {
    let base_account = |server_url: String| SyncAccount {
        server_url,
        account_id: "acc_1".into(),
        email: "user@example.com".into(),
        token: "tok_active".into(),
        cursor: 10,
        last_synced_at_ms: 1_000,
        ratings_backfilled: true,
    };

    let offline = base_account("http://127.0.0.1:9".into());
    assert!(change_password(&offline, "", "newpass123", "newpass123", true).is_err());
    assert!(change_password(&offline, "oldpass123", "short", "short", true).is_err());
    let too_long = "x".repeat(129);
    assert!(change_password(&offline, "oldpass123", &too_long, &too_long, true).is_err());
    assert!(change_password(&offline, "oldpass123", "newpass123", "otherpass", true).is_err());
    assert!(change_password(&offline, "samepass12", "samepass12", "samepass12", false).is_err());
    assert!(revoke_session(&offline, "short").is_err());
    assert!(revoke_session(&offline, "zzzzzzzzzzzzzzzzzzzzzzzz").is_err());
    assert!(revoke_session(&offline, "../123456789012345678901").is_err());
    assert!(delete_account(&offline, "").is_err());
    assert!(delete_account(&offline, &too_long).is_err());

    let (url, handle) = spawn_mock_server(
        "POST",
        "/v1/auth/password",
        "200 OK",
        r#"{"ok":true,"revoked_sessions":2}"#,
    );
    let res = change_password(
        &base_account(url),
        "oldpass123",
        "newpass456",
        "newpass456",
        true,
    )
    .unwrap();
    let (_, auth, body) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_active");
    assert!(body.contains(r#""current_password":"oldpass123""#));
    assert!(body.contains(r#""new_password":"newpass456""#));
    assert!(body.contains(r#""confirm_password":"newpass456""#));
    assert!(body.contains(r#""revoke_other_sessions":true"#));
    assert_eq!(
        res,
        ChangePasswordResponse {
            ok: true,
            revoked_sessions: 2,
        }
    );

    let (url, handle) = spawn_mock_server(
        "POST",
        "/v1/auth/password",
        "401 Unauthorized",
        r#"{"error":"Current password is incorrect"}"#,
    );
    let err = change_password(
        &base_account(url),
        "wrongpass1",
        "newpass456",
        "newpass456",
        false,
    )
    .unwrap_err();
    handle.join().unwrap();
    assert_eq!(err, "Current password is incorrect");

    let (url, handle) = spawn_mock_server(
        "GET",
        "/v1/auth/sessions",
        "200 OK",
        r#"{"sessions":[{"id":"0123456789abcdef01234567","created_at_ms":1000,"expires_at_ms":9000,"current":true},{"id":"fedcba9876543210fedcba98","created_at_ms":500,"expires_at_ms":8500,"current":false}]}"#,
    );
    let sessions = list_sessions(&base_account(url)).unwrap();
    let (_, auth, _) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_active");
    assert_eq!(sessions.len(), 2);
    assert!(sessions[0].current);
    assert_eq!(sessions[0].id, "0123456789abcdef01234567");
    assert!(!sessions[1].current);

    let (url, handle) = spawn_mock_server(
        "DELETE",
        "/v1/auth/sessions",
        "200 OK",
        r#"{"ok":true,"revoked_sessions":3}"#,
    );
    let revoked_all = revoke_other_sessions(&base_account(url)).unwrap();
    let (_, auth, _) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_active");
    assert_eq!(
        revoked_all,
        RevokeSessionsResponse {
            ok: true,
            revoked_sessions: 3,
        }
    );

    let (url, handle) = spawn_mock_server(
        "DELETE",
        "/v1/auth/sessions/0123456789abcdef01234567",
        "200 OK",
        r#"{"ok":true,"revoked_current":false}"#,
    );
    let revoked_one = revoke_session(&base_account(url), "0123456789ABCDEF01234567").unwrap();
    let (_, auth, _) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_active");
    assert_eq!(
        revoked_one,
        RevokeSessionResponse {
            ok: true,
            revoked_current: false,
        }
    );

    let (url, handle) = spawn_mock_server(
        "DELETE",
        "/v1/auth/sessions/fedcba9876543210fedcba98",
        "404 Not Found",
        r#"{"error":"Session not found"}"#,
    );
    let err = revoke_session(&base_account(url), "fedcba9876543210fedcba98").unwrap_err();
    handle.join().unwrap();
    assert_eq!(err, "Session not found");

    let (url, handle) = spawn_mock_server(
        "POST",
        "/v1/sync/history/clear",
        "200 OK",
        r#"{"ok":true,"cleared":14,"cursor":88}"#,
    );
    let cleared = clear_cloud_history(&base_account(url)).unwrap();
    let (_, auth, _) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_active");
    assert_eq!(
        cleared,
        ClearHistoryResponse {
            ok: true,
            cleared: 14,
            cursor: 88,
        }
    );

    let (url, handle) = spawn_mock_server(
        "GET",
        "/v1/account/export",
        "200 OK",
        r#"{"exported_at_ms":1700000005000,"account":{"id":"acc_1","email":"user@example.com","created_at_ms":1600000000000},"cursor":88,"active_sessions":2,"progress":[{"kind":"movie","meta_id":"tt1","video_id":"tt1","title":"Film","poster":null,"position_ms":1000,"duration_ms":2000,"watched":false,"times_watched":0,"updated_at_ms":5000,"removed":false}],"library":[{"kind":"movie","meta_id":"tt1","title":"Film","poster":null,"removed":false,"updated_at_ms":5000}]}"#,
    );
    let exported = export_cloud_account(&base_account(url)).unwrap();
    let (_, auth, _) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_active");
    assert_eq!(exported.exported_at_ms, 1_700_000_005_000);
    assert_eq!(exported.account.id, "acc_1");
    assert_eq!(exported.cursor, 88);
    assert_eq!(exported.active_sessions, 2);
    assert_eq!(exported.progress.len(), 1);
    assert_eq!(exported.library.len(), 1);

    let (url, handle) = spawn_mock_server("DELETE", "/v1/account", "200 OK", r#"{"ok":true}"#);
    delete_account(&base_account(url), "supersecret").unwrap();
    let (_, auth, body) = handle.join().unwrap();
    assert_eq!(auth, "Bearer tok_active");
    assert_eq!(body, r#"{"password":"supersecret"}"#);

    let (url, handle) = spawn_mock_server(
        "DELETE",
        "/v1/account",
        "401 Unauthorized",
        r#"{"error":"Invalid password"}"#,
    );
    let err = delete_account(&base_account(url), "wrongpass").unwrap_err();
    handle.join().unwrap();
    assert_eq!(err, "Invalid password");
}

#[test]
fn lists_and_list_items_lww_roundtrip_and_legacy_library_fallback() {
    let mut device_a = Data::default();
    let sci_fi = device_a.create_custom_list("Sci-Fi", 1_000).unwrap();
    let rich_movie = Meta {
        id: "tt_dune".into(),
        kind: "movie".into(),
        name: "Dune".into(),
        poster: Some("https://img.example/dune.jpg".into()),
        description: Some("Desert planet".into()),
        ..Default::default()
    };
    assert!(device_a.add_to_list(&sci_fi.id, rich_movie, 1_100));
    assert!(device_a.add_to_list(
        LIST_FOLLOWING,
        Meta {
            id: "tt_andor".into(),
            kind: "series".into(),
            name: "Andor".into(),
            ..Default::default()
        },
        1_200,
    ));
    device_a.add_local_file(Meta {
        id: "file:///tmp/local.mkv".into(),
        kind: "local".into(),
        name: "local.mkv".into(),
        local: Some(std::path::PathBuf::from("/tmp/local.mkv")),
        ..Default::default()
    });

    let payload_a = build_push_payload(&device_a);
    assert!(payload_a.library.is_empty());
    assert_eq!(payload_a.lists.len(), 1);
    assert_eq!(payload_a.lists[0].name, "Sci-Fi");
    assert_eq!(payload_a.list_items.len(), 2);

    let mut device_b = Data::default();
    device_b.upsert_saved_meta(Meta {
        id: "tt_dune".into(),
        kind: "movie".into(),
        name: "Dune".into(),
        poster: Some("https://img.example/local-hd.jpg".into()),
        description: Some("Local full description".into()),
        ..Default::default()
    });
    let pull_summary = merge_remote(
        &mut device_b,
        payload_a.progress,
        payload_a.library,
        payload_a.lists,
        payload_a.list_items,
        payload_a.release_notifications,
        vec![],
    );
    assert_eq!(pull_summary.lists_updated, 1);
    assert_eq!(pull_summary.list_items_added, 2);
    assert!(device_b.is_in_list(&sci_fi.id, "movie", "tt_dune"));
    assert!(device_b.is_following("series", "tt_andor"));
    assert_eq!(
        device_b
            .saved_meta("movie", "tt_dune")
            .and_then(|m| m.description.as_deref()),
        Some("Local full description")
    );
    assert_eq!(
        device_b
            .saved_meta("movie", "tt_dune")
            .and_then(|m| m.poster.as_deref()),
        Some("https://img.example/local-hd.jpg")
    );

    let stale = merge_remote(
        &mut device_b,
        vec![],
        vec![],
        vec![ListRecord {
            id: sci_fi.id.clone(),
            name: "Stale Name".into(),
            position: 0,
            removed: false,
            updated_at_ms: 900,
        }],
        vec![ListItemRecord {
            list_id: sci_fi.id.clone(),
            kind: "movie".into(),
            meta_id: "tt_dune".into(),
            title: String::new(),
            poster: None,
            removed: true,
            updated_at_ms: 1_000,
        }],
        vec![],
        vec![],
    );
    assert_eq!(stale.lists_updated, 0);
    assert_eq!(stale.list_items_removed, 0);
    assert_eq!(
        device_b.custom_list_by_id(&sci_fi.id).unwrap().name,
        "Sci-Fi"
    );
    assert!(device_b.is_in_list(&sci_fi.id, "movie", "tt_dune"));

    assert!(device_a.delete_custom_list(&sci_fi.id, 3_000));
    let payload_delete = build_push_payload(&device_a);
    let delete_summary = merge_remote(
        &mut device_b,
        vec![],
        vec![],
        payload_delete.lists,
        payload_delete.list_items,
        vec![],
        vec![],
    );
    assert_eq!(delete_summary.lists_updated, 1);
    assert!(device_b.custom_list_by_id(&sci_fi.id).is_none());
    assert!(!device_b.is_in_list(&sci_fi.id, "movie", "tt_dune"));
    assert!(device_b.saved_meta("movie", "tt_dune").is_none());

    let mut fresh = Data::default();
    let legacy_summary = merge_remote(
        &mut fresh,
        vec![ProgressRecord {
            kind: "series".into(),
            meta_id: "tt_legacy_show".into(),
            video_id: "tt_legacy_show:1:1".into(),
            title: "Legacy Show".into(),
            poster: None,
            position_ms: 300_000,
            duration_ms: 1_800_000,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            updated_at_ms: 2_000,
            removed: false,
        }],
        vec![
            LibraryRecord {
                kind: "series".into(),
                meta_id: "tt_legacy_show".into(),
                title: "Legacy Show".into(),
                poster: None,
                removed: false,
                updated_at_ms: 1_500,
            },
            LibraryRecord {
                kind: "movie".into(),
                meta_id: "tt_legacy_movie".into(),
                title: "Legacy Movie".into(),
                poster: Some("https://img.example/legacy.jpg".into()),
                removed: false,
                updated_at_ms: 1_600,
            },
            LibraryRecord {
                kind: "movie".into(),
                meta_id: "tt_removed_legacy".into(),
                title: String::new(),
                poster: None,
                removed: true,
                updated_at_ms: 1_700,
            },
        ],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    assert_eq!(legacy_summary.list_items_added, 2);
    assert!(fresh.is_following("series", "tt_legacy_show"));
    assert!(fresh.is_in_watch_later("movie", "tt_legacy_movie"));
    assert!(!fresh.is_in_watch_later("movie", "tt_removed_legacy"));

    let mut fresh_watched = Data::default();
    let summary_watched = merge_remote(
        &mut fresh_watched,
        vec![
            ProgressRecord {
                kind: "movie".into(),
                meta_id: "tt_done_movie".into(),
                video_id: "tt_done_movie".into(),
                title: "Done Movie".into(),
                poster: None,
                position_ms: 5_000,
                duration_ms: 5_000,
                watched: true,
                times_watched: 1,
                watch_periods: None,
                updated_at_ms: 2_000,
                removed: false,
            },
            ProgressRecord {
                kind: "anime".into(),
                meta_id: "kitsu:99".into(),
                video_id: "kitsu:99:1".into(),
                title: "Legacy Anime".into(),
                poster: None,
                position_ms: 60_000,
                duration_ms: 1_400_000,
                watched: false,
                times_watched: 0,
                watch_periods: None,
                updated_at_ms: 2_100,
                removed: false,
            },
        ],
        vec![
            LibraryRecord {
                kind: "movie".into(),
                meta_id: "tt_done_movie".into(),
                title: "Done Movie".into(),
                poster: None,
                removed: false,
                updated_at_ms: 2_200,
            },
            LibraryRecord {
                kind: "anime".into(),
                meta_id: "kitsu:99".into(),
                title: "Legacy Anime".into(),
                poster: None,
                removed: false,
                updated_at_ms: 2_300,
            },
        ],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    assert_eq!(summary_watched.list_items_added, 2);
    assert!(fresh_watched.is_in_favorites("movie", "tt_done_movie"));
    assert!(!fresh_watched.is_in_watch_later("movie", "tt_done_movie"));
    assert!(fresh_watched.is_following("anime", "kitsu:99"));
}

type ChunkSizes = (usize, usize, usize, usize, usize);

fn spawn_push_server(
    requests: usize,
    fail_last: bool,
) -> (SyncAccount, thread::JoinHandle<Vec<ChunkSizes>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut seen = Vec::new();
        for chunk_idx in 0..requests {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 16384];
            loop {
                let n = stream.read(&mut tmp).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(sep) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&buf[..sep]);
                    let content_len = headers
                        .lines()
                        .find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if buf.len() >= sep + 4 + content_len {
                        let body_slice = &buf[sep + 4..sep + 4 + content_len];
                        let parsed: Value = serde_json::from_slice(body_slice).unwrap();
                        let p = parsed["progress"].as_array().unwrap().len();
                        let lib = parsed["library"].as_array().unwrap().len();
                        let l = parsed["lists"].as_array().unwrap().len();
                        let li = parsed["list_items"].as_array().unwrap().len();
                        let rn = parsed["release_notifications"].as_array().unwrap().len();
                        seen.push((l, li, rn, lib, p));
                        let resp_body = serde_json::to_string(&json!({
                            "cursor": (chunk_idx + 1) * 10,
                            "applied_progress": p,
                            "applied_library": lib,
                            "applied_lists": l,
                            "applied_list_items": li,
                            "applied_release_notifications": rn,
                        }))
                        .unwrap();
                        let status = if fail_last && chunk_idx + 1 == requests {
                            "500 Internal Server Error"
                        } else {
                            "200 OK"
                        };
                        let resp = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp_body.len(),
                            resp_body
                        );
                        stream.write_all(resp.as_bytes()).unwrap();
                        break;
                    }
                }
            }
        }
        seen
    });
    let account = SyncAccount {
        server_url: format!("http://{addr}"),
        account_id: "acc_chunk".into(),
        email: "chunk@example.com".into(),
        token: "tok_chunk".into(),
        cursor: 1,
        last_synced_at_ms: 0,
        ratings_backfilled: true,
    };
    (account, handle)
}

fn progress_records(count: usize) -> Vec<ProgressRecord> {
    (0..count)
        .map(|i| ProgressRecord {
            kind: "series".into(),
            meta_id: "tt1".into(),
            video_id: format!("tt1:1:{}", i + 1),
            title: format!("Ep {}", i + 1),
            poster: None,
            position_ms: 1_000,
            duration_ms: 2_000,
            watched: true,
            times_watched: 1,
            watch_periods: None,
            updated_at_ms: 1_000 + i as i64,
            removed: false,
        })
        .collect()
}

#[test]
fn push_batch_splits_at_chunk_limit_and_stops_on_failure() {
    for (count, chunks) in [
        (0, vec![]),
        (1, vec![1]),
        (PUSH_BATCH_CHUNK_SIZE, vec![PUSH_BATCH_CHUNK_SIZE]),
        (
            PUSH_BATCH_CHUNK_SIZE + 1,
            vec![PUSH_BATCH_CHUNK_SIZE, 1],
        ),
    ] {
        let (account, handle) = spawn_push_server(chunks.len(), false);
        let payload = PushPayload {
            progress: progress_records(count),
            ..Default::default()
        };
        let resp = push_batch(&account, &payload).unwrap();
        let sizes: Vec<usize> = handle.join().unwrap().iter().map(|seen| seen.4).collect();
        assert_eq!(sizes, chunks, "{count} records");
        assert_eq!(resp.applied_progress, count);
    }

    let (account, handle) = spawn_push_server(2, true);
    let payload = PushPayload {
        progress: progress_records(PUSH_BATCH_CHUNK_SIZE * 2 + 5),
        ..Default::default()
    };
    let failure = push_batch_resumable(&account, &payload).unwrap_err();
    assert_eq!(failure.succeeded_chunks, 1);
    assert_eq!(failure.ack.progress.len(), PUSH_BATCH_CHUNK_SIZE);
    assert_eq!(failure.remaining.progress.len(), PUSH_BATCH_CHUNK_SIZE + 5);
    assert_eq!(handle.join().unwrap().len(), 2);
}

#[test]
fn push_batch_caps_chunk_byte_size_for_large_records() {
    let mut progress = progress_records(12);
    for rec in &mut progress {
        rec.title = "X".repeat(128 * 1024);
    }
    let (account, handle) = spawn_push_server(4, false);
    let resp = push_batch(
        &account,
        &PushPayload {
            progress,
            ..Default::default()
        },
    )
    .unwrap();
    let seen = handle.join().unwrap();
    assert_eq!(resp.applied_progress, 12);
    assert_eq!(seen.len(), 4);
    assert!(seen.iter().all(|chunk| chunk.4 == 3));
}

#[test]
fn push_batch_chunks_large_payloads_lists_first() {
    let (account, handle) = spawn_push_server(2, false);
    let progress = progress_records(PUSH_BATCH_CHUNK_SIZE + 5);
    let lists = vec![ListRecord {
        id: "list_a".into(),
        name: "Sci-Fi".into(),
        position: 0,
        removed: false,
        updated_at_ms: 5_000,
    }];
    let list_items: Vec<ListItemRecord> = (0..3)
        .map(|i| ListItemRecord {
            list_id: LIST_WATCH_LATER.into(),
            kind: "movie".into(),
            meta_id: format!("tt_wl_{i}"),
            title: format!("Movie {i}"),
            poster: None,
            removed: false,
            updated_at_ms: 6_000 + i as i64,
        })
        .collect();
    let release_notifications: Vec<ReleaseNotificationRecord> = (0..2)
        .map(|i| ReleaseNotificationRecord {
            kind: "movie".into(),
            meta_id: format!("tt_rel_{i}"),
            title: format!("Release {i}"),
            poster: None,
            removed: false,
            updated_at_ms: 7_000 + i as i64,
        })
        .collect();

    let resp = push_batch(
        &account,
        &PushPayload {
            progress,
            lists,
            list_items,
            release_notifications,
            ..Default::default()
        },
    )
    .unwrap();
    let seen = handle.join().unwrap();
    assert_eq!(resp.cursor, 20);
    assert_eq!(resp.applied_progress, PUSH_BATCH_CHUNK_SIZE + 5);
    assert_eq!(resp.applied_lists, 1);
    assert_eq!(resp.applied_list_items, 3);
    assert_eq!(resp.applied_release_notifications, 2);
    assert_eq!(
        seen,
        vec![
            (1, 3, 2, 0, PUSH_BATCH_CHUNK_SIZE - 6),
            (0, 0, 0, 0, 11)
        ]
    );
}

#[test]
fn single_pass_response_parser_surfaces_error_json_on_200_and_4xx() {
    let make_acc = |url: String| SyncAccount {
        server_url: url,
        account_id: "acc_err".into(),
        email: "err@example.com".into(),
        token: "tok_err".into(),
        cursor: 1,
        last_synced_at_ms: 0,
        ratings_backfilled: true,
    };

    let (url, h) = spawn_mock_server(
        "GET",
        "/v1/sync/pull?since=1",
        "200 OK",
        r#"{"error":"Rate limit exceeded"}"#,
    );
    assert_eq!(pull_since(&make_acc(url), 1).unwrap_err(), "Rate limit exceeded");
    h.join().unwrap();

    let (url, h) = spawn_mock_server(
        "GET",
        "/v1/sync/pull?since=1",
        "200 OK",
        r#"{"cursor":9,"error":{"message":"Quota\n exceeded"}}"#,
    );
    assert_eq!(pull_since(&make_acc(url), 1).unwrap_err(), "Quota exceeded");
    h.join().unwrap();

    let (url, h) = spawn_mock_server(
        "GET",
        "/v1/sync/pull?since=1",
        "200 OK",
        r#"{"progress":"invalid","error":"Malformed upstream"}"#,
    );
    assert_eq!(pull_since(&make_acc(url), 1).unwrap_err(), "Malformed upstream");
    h.join().unwrap();

    let (url, h) = spawn_mock_server(
        "GET",
        "/v1/sync/pull?since=1",
        "403 Forbidden",
        r#"{"error":{"message":"Account suspended"}}"#,
    );
    assert_eq!(pull_since(&make_acc(url), 1).unwrap_err(), "Account suspended");
    h.join().unwrap();

    let (url, h) = spawn_mock_server(
        "POST",
        "/v1/auth/logout",
        "200 OK",
        r#"{"error":"Session expired"}"#,
    );
    assert_eq!(logout(&make_acc(url)).unwrap_err(), "Session expired");
    h.join().unwrap();

    let (url, h) = spawn_mock_server(
        "GET",
        "/v1/sync/pull?since=1",
        "200 OK",
        r#"{"cursor":5,"progress":[{"kind":"movie","meta_id":"tt1","video_id":"tt1","title":"Ok","position_ms":1000,"duration_ms":2000,"watched":false,"updated_at_ms":10}]}"#,
    );
    let pulled = pull_since(&make_acc(url), 1).unwrap();
    h.join().unwrap();
    assert_eq!(pulled.cursor, 5);
    assert_eq!(pulled.progress.len(), 1);
    assert_eq!(pulled.progress[0].title, "Ok");
}

#[test]
fn merge_remote_large_pull_tombstones_and_orphan_pruning_match_reference() {
    let mut data = Data::default();
    let mut initial_progress: Vec<ProgressRecord> = (0..10_000)
        .map(|i| ProgressRecord {
            kind: "series".into(),
            meta_id: format!("tt{:06}", i / 10),
            video_id: format!("tt{:06}:1:{}", i / 10, (i % 10) + 1),
            title: format!("Show {}", i / 10),
            poster: Some(format!("https://img.example/p_{}.jpg", i / 10)),
            position_ms: (i as u64) * 1_000,
            duration_ms: 3_600_000,
            watched: i % 4 == 0,
            times_watched: u32::from(i % 4 == 0),
            watch_periods: None,
            updated_at_ms: 100_000 + (i as i64 % 5_000),
            removed: false,
        })
        .collect();
    initial_progress.push(ProgressRecord {
        kind: "series".into(),
        meta_id: "tt000000".into(),
        video_id: "tt000000:1:1".into(),
        title: "Show 0".into(),
        poster: None,
        position_ms: 999_000,
        duration_ms: 3_600_000,
        watched: true,
        times_watched: 2,
        watch_periods: None,
        updated_at_ms: 200_000,
        removed: false,
    });
    initial_progress.push(ProgressRecord {
        kind: "series".into(),
        meta_id: "tt000000".into(),
        video_id: "tt000000:1:2".into(),
        title: String::new(),
        poster: None,
        position_ms: 0,
        duration_ms: 0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        updated_at_ms: 200_001,
        removed: true,
    });
    initial_progress.push(ProgressRecord {
        kind: "series".into(),
        meta_id: "tt000000".into(),
        video_id: "tt000000:1:2".into(),
        title: "Resurrected".into(),
        poster: None,
        position_ms: 55_000,
        duration_ms: 3_600_000,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        updated_at_ms: 200_002,
        removed: false,
    });

    let summary = merge_remote(
        &mut data,
        initial_progress,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    assert_eq!(data.history.len(), 10_000);
    assert_eq!(summary.progress_updated, 10_002);
    assert_eq!(summary.progress_removed, 1);
    assert_eq!(data.history[0].video_id, "tt000000:1:2");
    assert_eq!(data.history[0].position, 55.0);
    assert_eq!(data.history[1].video_id, "tt000000:1:1");
    assert_eq!(data.history[1].position, 999.0);
    assert!(data.history.windows(2).all(|w| w[0].updated_at >= w[1].updated_at));

    let tombstones: Vec<ProgressRecord> = (0..10_000)
        .map(|i| ProgressRecord {
            kind: "series".into(),
            meta_id: format!("tt{:06}", i / 10),
            video_id: format!("tt{:06}:1:{}", i / 10, (i % 10) + 1),
            title: String::new(),
            poster: None,
            position_ms: 0,
            duration_ms: 0,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            updated_at_ms: 500_000 + i as i64,
            removed: true,
        })
        .collect();
    let clear_summary = merge_remote(
        &mut data,
        tombstones,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    assert_eq!(clear_summary.progress_removed, 10_000);
    assert!(data.history.is_empty());

    let mut list_data = Data::default();
    for i in 0..1_000 {
        list_data.add_to_list(
            LIST_WATCH_LATER,
            Meta {
                id: format!("tt_m_{i:04}"),
                kind: "movie".into(),
                name: format!("Movie {i}"),
                ..Default::default()
            },
            1_000 + i as i64,
        );
    }
    list_data.add_to_list(
        LIST_FOLLOWING,
        Meta {
            id: "tt_m_0000".into(),
            kind: "movie".into(),
            name: "Movie 0".into(),
            ..Default::default()
        },
        2_000,
    );
    list_data.rate_title(
        Meta {
            id: "tt_m_0001".into(),
            kind: "movie".into(),
            name: "Movie 1".into(),
            ..Default::default()
        },
        StarRating::try_from(5).unwrap(),
        2_000,
    );
    let removals: Vec<ListItemRecord> = (0..1_000)
        .map(|i| ListItemRecord {
            list_id: LIST_WATCH_LATER.into(),
            kind: "movie".into(),
            meta_id: format!("tt_m_{i:04}"),
            title: String::new(),
            poster: None,
            removed: true,
            updated_at_ms: 10_000 + i as i64,
        })
        .collect();
    let list_summary = merge_remote(
        &mut list_data,
        vec![],
        vec![],
        vec![],
        removals,
        vec![],
        vec![],
    );
    assert_eq!(list_summary.list_items_removed, 1_000);
    assert!(list_data.saved_meta("movie", "tt_m_0000").is_some());
    assert!(list_data.saved_meta("movie", "tt_m_0001").is_some());
    assert!(list_data.saved_meta("movie", "tt_m_0002").is_none());
    assert_eq!(list_data.saved_metas.len(), 2);
}

#[test]
fn release_notifications_payload_and_lww_merge_roundtrip() {
    let mut device_a = Data::default();
    device_a.upsert_saved_meta(Meta {
        id: "tt_active".into(),
        kind: "movie".into(),
        name: "Active Movie".into(),
        poster: Some("https://img.example/active.jpg".into()),
        ..Default::default()
    });
    assert!(device_a.toggle_release_notifications_at("movie", "tt_active", 2_000));

    assert!(device_a.toggle_release_notifications_at("movie", "tt_tombstone", 2_100));
    assert!(!device_a.toggle_release_notifications_at("movie", "tt_tombstone", 2_200));

    device_a.history.push(Entry {
        meta: Meta {
            id: "tt_legacy".into(),
            kind: "movie".into(),
            name: "Legacy From History".into(),
            poster: Some("https://img.example/legacy.jpg".into()),
            ..Default::default()
        },
        video_id: "tt_legacy".into(),
        position: 0.0,
        duration: 0.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 1_000,
    });
    device_a
        .release_notifications
        .insert(library_key("movie", "tt_legacy"));
    device_a
        .release_notifications
        .insert(library_key("local", "file:///tmp/skip.mkv"));

    let payload = build_push_payload(&device_a);
    assert!(!payload.is_empty());
    assert_eq!(payload.release_notifications.len(), 3);
    let active_rec = payload
        .release_notifications
        .iter()
        .find(|r| r.meta_id == "tt_active")
        .unwrap();
    assert_eq!(active_rec.title, "Active Movie");
    assert_eq!(
        active_rec.poster.as_deref(),
        Some("https://img.example/active.jpg")
    );
    assert!(!active_rec.removed);
    assert_eq!(active_rec.updated_at_ms, 2_000);

    let tombstone_rec = payload
        .release_notifications
        .iter()
        .find(|r| r.meta_id == "tt_tombstone")
        .unwrap();
    assert!(tombstone_rec.removed);
    assert!(tombstone_rec.title.is_empty());
    assert!(tombstone_rec.poster.is_none());
    assert_eq!(tombstone_rec.updated_at_ms, 2_200);

    let legacy_rec = payload
        .release_notifications
        .iter()
        .find(|r| r.meta_id == "tt_legacy")
        .unwrap();
    assert_eq!(legacy_rec.title, "Legacy From History");
    assert_eq!(
        legacy_rec.poster.as_deref(),
        Some("https://img.example/legacy.jpg")
    );
    assert!(!legacy_rec.removed);
    assert_eq!(legacy_rec.updated_at_ms, 0);

    let mut only_release = PushPayload::default();
    assert!(only_release.is_empty());
    only_release.release_notifications.push(active_rec.clone());
    assert!(!only_release.is_empty());

    let mut device_b = Data::default();
    device_b
        .release_notifications
        .insert(library_key("movie", "tt_legacy"));
    device_b
        .notified_releases
        .insert(library_key("movie", "tt_legacy"));

    let summary = merge_remote(
        &mut device_b,
        vec![],
        vec![],
        vec![],
        vec![],
        payload.release_notifications.clone(),
        vec![],
    );
    assert_eq!(summary.release_notifications_added, 1);
    assert_eq!(summary.release_notifications_removed, 0);
    assert!(device_b.release_notifications_enabled("movie", "tt_active"));
    assert!(!device_b.release_notifications_enabled("movie", "tt_tombstone"));
    assert!(device_b.release_notifications_enabled("movie", "tt_legacy"));
    assert!(device_b.release_notified("movie", "tt_legacy"));
    assert_eq!(
        device_b
            .release_notification_metas()
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["tt_active", "tt_legacy"]
    );

    let stale_disable = merge_remote(
        &mut device_b,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![ReleaseNotificationRecord {
            kind: "movie".into(),
            meta_id: "tt_active".into(),
            title: String::new(),
            poster: None,
            removed: true,
            updated_at_ms: 2_000,
        }],
        vec![],
    );
    assert_eq!(stale_disable.release_notifications_removed, 0);
    assert!(device_b.release_notifications_enabled("movie", "tt_active"));

    device_b
        .notified_releases
        .insert(library_key("movie", "tt_active"));
    let re_enable = merge_remote(
        &mut device_b,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![ReleaseNotificationRecord {
            kind: "movie".into(),
            meta_id: "tt_active".into(),
            title: "Active Movie".into(),
            poster: Some("https://img.example/active.jpg".into()),
            removed: false,
            updated_at_ms: 3_000,
        }],
        vec![],
    );
    assert_eq!(re_enable.release_notifications_added, 0);
    assert_eq!(re_enable.release_notifications_rearmed, 1);
    assert!(!device_b.release_notified("movie", "tt_active"));
    assert_eq!(
        device_b
            .release_notification_states
            .get(&library_key("movie", "tt_active"))
            .unwrap()
            .updated_at_ms,
        3_000
    );

    let disable = merge_remote(
        &mut device_b,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![ReleaseNotificationRecord {
            kind: "movie".into(),
            meta_id: "tt_active".into(),
            title: String::new(),
            poster: None,
            removed: true,
            updated_at_ms: 4_000,
        }],
        vec![],
    );
    assert_eq!(disable.release_notifications_removed, 1);
    assert!(!device_b.release_notifications_enabled("movie", "tt_active"));
    assert!(device_b.saved_meta("movie", "tt_active").is_none());
}

#[test]
fn ratings_sync_between_devices_with_the_newest_change_winning() {
    let stars = |value: u8| StarRating::try_from(value).unwrap();
    let send = |from: &Data, to: &mut Data| {
        let json = serde_json::to_string(&build_push_payload(from).ratings).unwrap();
        merge_remote(
            to,
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            serde_json::from_str(&json).unwrap(),
        )
        .ratings_updated
    };
    let movie = Meta {
        id: "tt1".into(),
        kind: "movie".into(),
        name: "Shared Movie".into(),
        poster: Some("https://img.example/tt1.jpg".into()),
        ..Default::default()
    };
    let mut a = Data::default();
    let mut b = Data::default();

    assert!(a.rate_title(movie.clone(), stars(3), 1_000));
    assert_eq!(send(&a, &mut b), 1);
    assert_eq!(b.rating("movie", "tt1"), Some(stars(3)));
    assert_eq!(b.rated_metas()[0].0.name, "Shared Movie");
    assert_eq!(b.rated_metas()[0].0.poster, movie.poster);
    assert_eq!(send(&a, &mut b), 0);

    assert!(b.rate_title(movie, stars(5), 2_000));
    assert_eq!(send(&a, &mut b), 0);
    assert_eq!(b.rating("movie", "tt1"), Some(stars(5)));
    assert_eq!(send(&b, &mut a), 1);
    assert_eq!(a.rating("movie", "tt1"), Some(stars(5)));

    assert!(a.clear_rating("movie", "tt1", 3_000));
    assert_eq!(send(&a, &mut b), 1);
    assert_eq!(b.rating("movie", "tt1"), None);
    assert!(b.saved_meta("movie", "tt1").is_none());
}
