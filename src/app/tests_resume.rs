use super::{
    AutoWatchState, ContinueWatchingDismissScope, ContinueWatchingResumePlan,
    ContinueWatchingTarget, apply_playback_watch_completion, dismiss_continue_watching_history,
    is_advancing_to_next_episode, is_in_player_view, pick_fallback_stream,
    resolve_continue_watching_resume,
};
use crate::{
    addon::{Addon, Meta, Stream, Video},
    store::{Data, Entry},
    sync,
};

#[test]
fn in_player_view_stays_active_during_pending_episode_transition() {
    assert!(is_in_player_view(false, true, false));
    assert!(is_in_player_view(false, false, true));
    assert!(is_in_player_view(false, true, true));
    assert!(!is_in_player_view(false, false, false));
    assert!(!is_in_player_view(true, true, false));
    assert!(!is_in_player_view(true, false, true));
}

#[test]
fn pick_fallback_stream_prefers_provider_and_skips_external() {
    let make_stream = |label: &str, external: bool| {
        let parsed = url::Url::parse("https://example.com/video.mp4").unwrap();
        let source = if external {
            crate::addon::StreamSource::External(parsed)
        } else {
            crate::addon::StreamSource::Direct(parsed)
        };
        Stream {
            binge_group: None,
            name: label.into(),
            description: String::new(),
            label: label.into(),
            source,
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        }
    };

    let sources = vec![
        (0, make_stream("ext-0", true)),
        (0, make_stream("ok-0", false)),
        (1, make_stream("ext-1", true)),
        (1, make_stream("ok-1", false)),
    ];

    let preferred = pick_fallback_stream(&sources, Some(1)).unwrap();
    assert_eq!(preferred.0, 1);
    assert_eq!(preferred.1.label, "ok-1");

    let fallback_any = pick_fallback_stream(&sources, Some(2)).unwrap();
    assert_eq!(fallback_any.0, 0);
    assert_eq!(fallback_any.1.label, "ok-0");

    let no_pref = pick_fallback_stream(&sources, None).unwrap();
    assert_eq!(no_pref.0, 0);
    assert_eq!(no_pref.1.label, "ok-0");

    let only_external = vec![(0, make_stream("ext-only", true))];
    assert!(pick_fallback_stream(&only_external, Some(0)).is_none());
    assert!(pick_fallback_stream(&[], None).is_none());
}

#[test]
fn resolve_continue_watching_resume_handles_saved_local_fallback_and_unwatched_priority() {
    use crate::store::SavedStream;
    use std::time::{SystemTime, UNIX_EPOCH};

    let provider_url = url::Url::parse("https://addon.example/manifest.json").unwrap();
    let addon = Addon {
        name: "Provider".into(),
        version: None,
        description: None,
        logo: None,
        url: provider_url.clone(),
        catalogs: vec![],
        resources: vec![],
        types: vec![],
        configurable: false,
    };
    let stream_url = url::Url::parse("https://cdn.example/video.mkv").unwrap();
    let saved_with_binge = SavedStream {
        source: crate::addon::StreamSource::Direct(stream_url.clone()),
        name: "1080p".into(),
        description: "WEB-DL".into(),
        label: "1080p WEB-DL".into(),
        binge_group: Some("binge-1".into()),
        headers: Default::default(),
        provider_url: Some(provider_url.clone()),
    };

    let series_meta = Meta {
        id: "tt100".into(),
        kind: "series".into(),
        name: "Show".into(),
        ..Default::default()
    };
    let target = ContinueWatchingTarget {
        kind: "series".into(),
        id: "tt100".into(),
        video_id: "tt100:1:2".into(),
    };

    assert!(matches!(
        resolve_continue_watching_resume(&[], std::slice::from_ref(&addon), &target),
        ContinueWatchingResumePlan::MissingEntry
    ));

    let watched_entry = Entry {
        meta: series_meta.clone(),
        video_id: "tt100:1:2".into(),
        position: 2400.0,
        duration: 2400.0,
        watched: true,
        times_watched: 1,
        watch_periods: None,
        last_stream: None,
        updated_at: 100,
    };
    let unwatched_entry = Entry {
        meta: series_meta.clone(),
        video_id: "tt100:1:2".into(),
        position: 420.0,
        duration: 2400.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: Some(saved_with_binge.clone()),
        updated_at: 200,
    };
    match resolve_continue_watching_resume(
        &[watched_entry, unwatched_entry],
        std::slice::from_ref(&addon),
        &target,
    ) {
        ContinueWatchingResumePlan::StartSavedStream {
            video_id,
            stream,
            provider_url: got_provider,
            autoplay_group,
            ..
        } => {
            assert_eq!(video_id, "tt100:1:2");
            assert_eq!(stream.direct_url(), Some(&stream_url));
            assert_eq!(got_provider, Some(provider_url.clone()));
            assert_eq!(autoplay_group, Some((0, "binge-1".into())));
        }
        other => panic!("expected StartSavedStream, got {other:?}"),
    }

    let entry_unmatched_addon = Entry {
        meta: series_meta.clone(),
        video_id: "tt100:1:2".into(),
        position: 100.0,
        duration: 2400.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: Some(saved_with_binge.clone()),
        updated_at: 200,
    };
    match resolve_continue_watching_resume(&[entry_unmatched_addon], &[], &target) {
        ContinueWatchingResumePlan::StartSavedStream { autoplay_group, .. } => {
            assert_eq!(autoplay_group, None);
        }
        other => panic!("expected StartSavedStream, got {other:?}"),
    }

    let no_stream_entry = Entry {
        meta: series_meta.clone(),
        video_id: "tt100:1:2".into(),
        position: 100.0,
        duration: 2400.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 200,
    };
    match resolve_continue_watching_resume(&[no_stream_entry], &[addon], &target) {
        ContinueWatchingResumePlan::FallbackToDetails { meta, video_id } => {
            assert_eq!(meta.id, "tt100");
            assert_eq!(video_id, "tt100:1:2");
        }
        other => panic!("expected FallbackToDetails, got {other:?}"),
    }

    let missing_path = std::env::temp_dir().join(format!(
        "lumenfin_missing_cw_test_{}.mkv",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let local_target = ContinueWatchingTarget {
        kind: "local".into(),
        id: "local-1".into(),
        video_id: "local-1".into(),
    };
    let missing_local = Entry {
        meta: Meta {
            id: "local-1".into(),
            kind: "local".into(),
            name: "Local Clip".into(),
            local: Some(missing_path.clone()),
            ..Default::default()
        },
        video_id: "local-1".into(),
        position: 30.0,
        duration: 300.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 300,
    };
    assert!(matches!(
        resolve_continue_watching_resume(&[missing_local], &[], &local_target),
        ContinueWatchingResumePlan::MissingLocalFile
    ));

    let existing_path = std::env::temp_dir().join(format!(
        "lumenfin_existing_cw_test_{}_{}.mkv",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&existing_path, b"test").unwrap();

    let existing_local_no_saved = Entry {
        meta: Meta {
            id: "local-1".into(),
            kind: "local".into(),
            name: "Local Clip".into(),
            local: Some(existing_path.clone()),
            ..Default::default()
        },
        video_id: "local-1".into(),
        position: 30.0,
        duration: 300.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 300,
    };
    match resolve_continue_watching_resume(&[existing_local_no_saved], &[], &local_target) {
        ContinueWatchingResumePlan::StartLocalFile {
            video_id, stream, ..
        } => {
            assert_eq!(video_id, "local-1");
            assert_eq!(stream.name, "Local file");
            assert_eq!(stream.label, "Local Clip");
            assert_eq!(
                stream.direct_url(),
                Some(&url::Url::from_file_path(&existing_path).unwrap())
            );
        }
        other => panic!("expected StartLocalFile, got {other:?}"),
    }

    let existing_local_with_saved = Entry {
        meta: Meta {
            id: "local-1".into(),
            kind: "local".into(),
            name: "Local Clip".into(),
            local: Some(existing_path.clone()),
            ..Default::default()
        },
        video_id: "local-1".into(),
        position: 30.0,
        duration: 300.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: Some(saved_with_binge),
        updated_at: 300,
    };
    match resolve_continue_watching_resume(&[existing_local_with_saved], &[], &local_target) {
        ContinueWatchingResumePlan::StartSavedStream {
            stream,
            autoplay_group,
            ..
        } => {
            assert_eq!(stream.direct_url(), Some(&stream_url));
            assert_eq!(autoplay_group, None);
        }
        other => panic!("expected StartSavedStream for local file, got {other:?}"),
    }

    let _ = std::fs::remove_file(&existing_path);
}

#[test]
fn apply_playback_watch_completion_marks_once_without_double_incrementing() {
    let mut data = Data::default();
    let meta = Meta {
        id: "tt0944947".into(),
        kind: "series".into(),
        name: "Game of Thrones".into(),
        ..Default::default()
    };
    let mut entry = Entry {
        meta,
        video_id: "tt0944947:1:1".into(),
        position: 1200.0,
        duration: 2640.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    };
    let mut auto_watch = AutoWatchState::Armed;

    assert!(!apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        false,
        false
    ));
    assert!(!entry.watched);
    assert_eq!(auto_watch, AutoWatchState::Armed);

    entry.position = 2400.0;
    assert!(apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        false,
        false
    ));
    assert!(entry.watched);
    assert_eq!(auto_watch, AutoWatchState::Marked);
    data.record(entry.clone());
    entry.times_watched = data.history[0].times_watched;
    assert_eq!(entry.times_watched, 1);

    entry.position = 2500.0;
    assert!(!apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        false,
        false
    ));
    data.record(entry.clone());
    entry.times_watched = data.history[0].times_watched;
    assert_eq!(entry.times_watched, 1);

    entry.position = entry.duration;
    assert!(!apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        false,
        true
    ));
    data.record(entry);
    assert_eq!(data.history[0].times_watched, 1);
    assert!(data.history[0].watched);

    let mut replay = data.history[0].clone();
    replay.watched = false;
    auto_watch = AutoWatchState::Armed;
    assert!(apply_playback_watch_completion(
        &mut replay,
        &mut auto_watch,
        false,
        true
    ));
    data.record(replay);
    assert_eq!(data.history[0].times_watched, 2);
}

#[test]
fn apply_playback_watch_completion_respects_suppressed_state() {
    let meta = Meta {
        id: "tt0133093".into(),
        kind: "movie".into(),
        name: "The Matrix".into(),
        ..Default::default()
    };
    let mut entry = Entry {
        meta,
        video_id: "tt0133093".into(),
        position: 6900.0,
        duration: 7200.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    };
    let mut auto_watch = AutoWatchState::Suppressed;

    assert!(!apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        false,
        false
    ));
    assert!(!entry.watched);
    assert_eq!(auto_watch, AutoWatchState::Suppressed);

    assert!(!apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        true,
        false
    ));
    assert!(!entry.watched);
    assert_eq!(auto_watch, AutoWatchState::Suppressed);

    assert!(!apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        false,
        true
    ));
    assert!(!entry.watched);
    assert_eq!(auto_watch, AutoWatchState::Suppressed);
}

#[test]
fn apply_playback_watch_completion_marks_watched_on_next_episode_advance() {
    let meta = Meta {
        id: "tt0944947".into(),
        kind: "series".into(),
        name: "Game of Thrones".into(),
        ..Default::default()
    };
    let mut entry = Entry {
        meta,
        video_id: "tt0944947:1:1".into(),
        position: 2260.0,
        duration: 2640.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    };
    let mut auto_watch = AutoWatchState::Armed;

    assert!(!apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        false,
        false
    ));
    assert!(!entry.watched);

    assert!(apply_playback_watch_completion(
        &mut entry,
        &mut auto_watch,
        true,
        false
    ));
    assert!(entry.watched);
    assert_eq!(auto_watch, AutoWatchState::Marked);
}

#[test]
fn is_advancing_to_next_episode_checks_adjacent_same_show_episodes() {
    let videos = vec![
        Video {
            id: "tt0944947:1:1".into(),
            season: 1,
            episode: 1,
            ..Default::default()
        },
        Video {
            id: "tt0944947:1:2".into(),
            season: 1,
            episode: 2,
            ..Default::default()
        },
        Video {
            id: "tt0944947:1:3".into(),
            season: 1,
            episode: 3,
            ..Default::default()
        },
    ];
    let show = Meta {
        id: "tt0944947".into(),
        kind: "series".into(),
        name: "Game of Thrones".into(),
        videos: videos.clone(),
        ..Default::default()
    };
    let other_show = Meta {
        id: "tt0903747".into(),
        kind: "series".into(),
        name: "Breaking Bad".into(),
        videos,
        ..Default::default()
    };
    let playing = Entry {
        meta: show.clone(),
        video_id: "tt0944947:1:1".into(),
        position: 2260.0,
        duration: 2640.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    };

    assert!(is_advancing_to_next_episode(
        &playing,
        &show,
        "tt0944947:1:2"
    ));
    assert!(!is_advancing_to_next_episode(
        &playing,
        &show,
        "tt0944947:1:3"
    ));
    assert!(!is_advancing_to_next_episode(
        &playing,
        &show,
        "tt0944947:1:1"
    ));
    assert!(!is_advancing_to_next_episode(
        &playing,
        &other_show,
        "tt0944947:1:2"
    ));
}

#[test]
fn dismiss_continue_watching_history_emits_sync_tombstones() {
    use std::path::PathBuf;

    let show = Meta {
        id: "tt0903747".into(),
        kind: "series".into(),
        name: "Breaking Bad".into(),
        ..Default::default()
    };
    let local_movie = Meta {
        id: "local-1".into(),
        kind: "local".into(),
        name: "Local Clip".into(),
        local: Some(PathBuf::from("/tmp/clip.mkv")),
        ..Default::default()
    };
    let mut history = vec![
        Entry {
            meta: show.clone(),
            video_id: "tt0903747:1:1".into(),
            position: 600.0,
            duration: 2800.0,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            last_stream: None,
            updated_at: 5_000,
        },
        Entry {
            meta: show.clone(),
            video_id: "tt0903747:1:2".into(),
            position: 2800.0,
            duration: 2800.0,
            watched: true,
            times_watched: 1,
            watch_periods: None,
            last_stream: None,
            updated_at: 6_000,
        },
        Entry {
            meta: local_movie,
            video_id: "local-1".into(),
            position: 120.0,
            duration: 900.0,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            last_stream: None,
            updated_at: 4_000,
        },
    ];

    let target = ContinueWatchingTarget {
        kind: "series".into(),
        id: "tt0903747".into(),
        video_id: "tt0903747:1:1".into(),
    };
    let tombstones = dismiss_continue_watching_history(
        &mut history,
        &target,
        ContinueWatchingDismissScope::Title,
        5_000,
    );

    assert_eq!(tombstones.len(), 1);
    assert!(tombstones[0].removed);
    assert_eq!(tombstones[0].kind, "series");
    assert_eq!(tombstones[0].meta_id, "tt0903747");
    assert_eq!(tombstones[0].video_id, "tt0903747:1:1");
    assert_eq!(tombstones[0].updated_at_ms, 5_001);
    assert_eq!(history.len(), 2);
    assert!(history.iter().any(|e| e.video_id == "tt0903747:1:2"));

    let mut peer = Data::default();
    peer.history.push(Entry {
        meta: show,
        video_id: "tt0903747:1:1".into(),
        position: 600.0,
        duration: 2800.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 5_000,
    });
    let summary = sync::merge_remote(
        &mut peer,
        tombstones,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    assert_eq!(summary.progress_removed, 1);
    assert!(peer.history.is_empty());

    let local_target = ContinueWatchingTarget {
        kind: "local".into(),
        id: "local-1".into(),
        video_id: "local-1".into(),
    };
    let local_tombstones = dismiss_continue_watching_history(
        &mut history,
        &local_target,
        ContinueWatchingDismissScope::Episode,
        9_000,
    );
    assert!(local_tombstones.is_empty());
    assert_eq!(history.len(), 1);
}
