use super::*;
use crate::{
    addon::{Meta, Stream, StreamSource, Video},
    profiles::{ProfileAvatarColor, ProfileId},
};
use std::collections::BTreeMap;
use url::Url;

fn entry(id: &str, position: f64) -> Entry {
    Entry {
        meta: Meta {
            kind: "series".into(),
            ..Meta::default()
        },
        video_id: id.into(),
        position,
        duration: 90.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    }
}

#[test]
fn saved_stream_persists_and_matches_rotated_tokens_and_torrents() {
    let mut data = Data::default();
    let saved = SavedStream {
        source: StreamSource::Direct(
            Url::parse("https://aio.example/resolve/old-token-123").unwrap(),
        ),
        name: "[TB] 4K HDR".into(),
        description: "Movie.2025.2160p.mkv".into(),
        label: "[TB] 4K HDR\nMovie.2025.2160p.mkv".into(),
        binge_group: Some("aio|tb".into()),
        headers: BTreeMap::new(),
        provider_url: Some(Url::parse("https://aio.example/manifest.json").unwrap()),
    };
    let mut e = entry("tt1", 42.0);
    e.last_stream = Some(saved.clone());
    data.record(e);
    data.record(entry("tt1", 90.0));
    assert_eq!(data.history[0].last_stream.as_ref(), Some(&saved));

    let fresh_a = Stream {
        binge_group: None,
        name: "[TB] 1080p".into(),
        description: "Movie.2025.1080p.mkv".into(),
        label: "[TB] 1080p\nMovie.2025.1080p.mkv".into(),
        source: StreamSource::Direct(
            Url::parse("https://aio.example/resolve/other-token").unwrap(),
        ),
        informational: false,
        headers: BTreeMap::new(),
        subtitles: vec![],
    };
    let fresh_b = Stream {
        binge_group: Some("aio|tb".into()),
        name: "[TB] 4K HDR".into(),
        description: "Movie.2025.2160p.mkv".into(),
        label: "[TB] 4K HDR\nMovie.2025.2160p.mkv".into(),
        source: StreamSource::Direct(
            Url::parse("https://aio.example/resolve/brand-new-token-999").unwrap(),
        ),
        informational: false,
        headers: BTreeMap::new(),
        subtitles: vec![],
    };
    let list = vec![(0, &fresh_a), (0, &fresh_b)];
    assert_eq!(saved.find_match_index(&list, &[]), Some(1));

    let hash = "0123456789abcdef0123456789abcdef01234567";
    let legacy_tor_json = serde_json::json!({
        "url": format!("http://127.0.0.1:11470/{hash}/2"),
        "name": "P2P",
    });
    let saved_tor: SavedStream = serde_json::from_value(legacy_tor_json).unwrap();
    assert_eq!(
        saved_tor.source,
        StreamSource::Torrent {
            info_hash: hash.to_owned(),
            file_idx: Some(2),
            trackers: vec![],
            file_filters: vec![],
        }
    );
    let fresh_tor = Stream {
        binge_group: None,
        name: "Different label".into(),
        description: String::new(),
        label: String::new(),
        source: StreamSource::Torrent {
            info_hash: hash.to_owned(),
            file_idx: Some(2),
            trackers: vec![],
            file_filters: vec![],
        },
        informational: false,
        headers: BTreeMap::new(),
        subtitles: vec![],
    };
    assert_eq!(saved_tor.find_match_index(&[(0, &fresh_tor)], &[]), Some(0));
}

#[test]
fn updates_keep_other_episodes_and_move_latest_first() {
    let mut data = Data::default();
    data.record(entry("tt1:1:1", 5.0));
    data.record(entry("tt1:1:2", 9.0));
    data.record(entry("tt1:1:1", 15.0));
    assert_eq!(data.history.len(), 2);
    assert_eq!(data.history[0].position, 15.0);
    assert_eq!(data.history[1].video_id, "tt1:1:2");
}

#[test]
fn history_lookup_helpers_distinguish_kind_and_video_id() {
    let mut data = Data::default();
    let mut movie_entry = entry("tt42", 120.0);
    movie_entry.meta.kind = "movie".into();
    movie_entry.watched = true;

    let mut series_entry = entry("tt42", 30.0);
    series_entry.meta.kind = "series".into();
    series_entry.watched = false;

    data.record(movie_entry);
    data.record(series_entry);

    assert_eq!(
        data.history_entry("movie", "tt42").map(|e| e.position),
        Some(120.0)
    );
    assert_eq!(
        data.history_entry("series", "tt42").map(|e| e.position),
        Some(30.0)
    );
    assert!(data.history_entry("anime", "tt42").is_none());

    assert!(data.is_video_watched("movie", "tt42"));
    assert!(!data.is_video_watched("series", "tt42"));
    assert!(!data.is_video_watched("anime", "tt42"));
}

#[test]
fn times_watched_increments_on_rewatch_and_deserializes_legacy_entries() {
    let legacy = r#"{
        "meta":{"id":"tt0133093","kind":"movie","name":"The Matrix","poster":null,"background":null,"description":null,"year":null,"rating":null,"genres":[],"videos":[],"runtime":null,"cast":[],"trailer":null},
        "video_id":"tt0133093",
        "position":120.0,
        "duration":120.0,
        "watched":true
    }"#;
    let parsed: Entry = serde_json::from_str(legacy).unwrap();
    assert_eq!(parsed.times_watched, 0);
    assert!(parsed.watched);

    let mut data = Data::default();
    let make_movie = |position: f64, watched: bool| Entry {
        meta: Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Meta::default()
        },
        video_id: "tt0133093".into(),
        position,
        duration: 7200.0,
        watched,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    };

    data.record(make_movie(100.0, false));
    assert_eq!(data.history[0].times_watched, 0);

    data.record(make_movie(7200.0, true));
    assert!(data.history[0].watched);
    assert_eq!(data.history[0].times_watched, 1);

    data.record(make_movie(7200.0, true));
    assert_eq!(data.history[0].times_watched, 1);

    data.record(make_movie(600.0, false));
    assert!(!data.history[0].watched);
    assert_eq!(data.history[0].times_watched, 1);

    data.record(make_movie(7200.0, true));
    assert!(data.history[0].watched);
    assert_eq!(data.history[0].times_watched, 2);
}

#[test]
fn record_stamps_updated_at_and_never_auto_marks_watched_by_percentage() {
    let mut data = Data::default();
    let mut near_end = entry("tt99:1:1", 1770.0);
    near_end.duration = 1800.0;
    near_end.watched = false;
    near_end.updated_at = 0;

    data.record(near_end);
    let saved = &data.history[0];
    assert!(saved.updated_at > 0);
    assert!(!saved.watched);
    assert_eq!(saved.position, 1770.0);
    assert_eq!(saved.duration, 1800.0);

    let mut explicit = entry("tt99:1:2", 500.0);
    explicit.updated_at = 1_700_000_000_000;
    data.record(explicit);
    assert_eq!(data.history[0].updated_at, 1_700_000_000_000);

    let legacy = r#"{"addons":[],"library":[],"history":[],"language":"eng","autoplay":false}"#;
    let parsed: Data = serde_json::from_str(legacy).unwrap();
    assert!(parsed.sync_account.is_none());
    assert!(parsed.library_updated_at.is_empty());
    assert!(parsed.library_removed.is_empty());
    assert!(parsed.spotlight_autoplay);
}

#[test]
fn episode_watch_state_helpers_report_status_progress_and_remaining_minutes() {
    let unwatched = EpisodeWatchState::Unwatched;
    assert!(!unwatched.is_watched());
    assert_eq!(unwatched.progress(), None);
    assert_eq!(unwatched.percent(), None);
    assert_eq!(unwatched.remaining_mins(), None);

    let watched = EpisodeWatchState::Watched;
    assert!(watched.is_watched());
    assert_eq!(watched.progress(), None);
    assert_eq!(watched.percent(), None);
    assert_eq!(watched.remaining_mins(), None);

    let in_progress = EpisodeWatchState::InProgress {
        progress: 0.45,
        position: 1350.0,
        duration: 3000.0,
    };
    assert!(!in_progress.is_watched());
    assert_eq!(in_progress.progress(), Some(0.45));
    assert_eq!(in_progress.percent(), Some(45));
    assert_eq!(in_progress.remaining_mins(), Some(28));

    let near_end = EpisodeWatchState::InProgress {
        progress: 0.998,
        position: 1796.4,
        duration: 1800.0,
    };
    assert!(!near_end.is_watched());
    assert_eq!(near_end.percent(), Some(99));
    assert_eq!(near_end.remaining_mins(), Some(1));
}

#[test]
fn episode_watch_states_isolates_kind_and_prefers_watched_over_duplicates() {
    let mut data = Data::default();

    let mut series_watched = entry("tt500:1:1", 1800.0);
    series_watched.meta.kind = "series".into();
    series_watched.duration = 1800.0;
    series_watched.watched = true;

    let mut series_in_progress = entry("tt500:1:2", 900.0);
    series_in_progress.meta.kind = "series".into();
    series_in_progress.duration = 1800.0;
    series_in_progress.watched = false;

    let mut movie_same_id = entry("tt500:1:2", 1800.0);
    movie_same_id.meta.kind = "movie".into();
    movie_same_id.duration = 1800.0;
    movie_same_id.watched = true;

    let mut series_dup_unwatched = entry("tt500:1:1", 300.0);
    series_dup_unwatched.meta.kind = "series".into();
    series_dup_unwatched.duration = 1800.0;
    series_dup_unwatched.watched = false;

    data.history = vec![
        series_dup_unwatched,
        series_watched,
        series_in_progress,
        movie_same_id,
    ];

    let series_states = data.episode_watch_states("series");
    assert_eq!(
        series_states.get("tt500:1:1"),
        Some(&EpisodeWatchState::Watched)
    );
    assert_eq!(
        series_states.get("tt500:1:2"),
        Some(&EpisodeWatchState::InProgress {
            progress: 0.5,
            position: 900.0,
            duration: 1800.0,
        })
    );
    assert_eq!(
        data.episode_watch_state("series", "tt500:1:1"),
        EpisodeWatchState::Watched
    );
    assert_eq!(
        data.episode_watch_state("movie", "tt500:1:2"),
        EpisodeWatchState::Watched
    );
    assert_eq!(
        data.episode_watch_state("anime", "tt500:1:1"),
        EpisodeWatchState::Unwatched
    );
}

#[test]
fn season_watch_summary_handles_released_upcoming_and_undated_episodes() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
    let make_ep = |id: &str, season: u32, episode: u32, released: Option<&str>| Video {
        id: id.into(),
        title: format!("Episode {episode}"),
        season,
        episode,
        released: released.map(str::to_owned),
        thumbnail: None,
        description: None,
        ..Default::default()
    };
    let meta = Meta {
        id: "tt700".into(),
        kind: "series".into(),
        name: "Summary Show".into(),
        videos: vec![
            make_ep("tt700:1:1", 1, 1, Some("2026-06-01T00:00:00.000Z")),
            make_ep("tt700:1:2", 1, 2, Some("2026-06-15T00:00:00.000Z")),
            make_ep("tt700:1:3", 1, 3, Some("2026-07-01T00:00:00.000Z")),
            make_ep("tt700:0:1", 0, 1, None),
            make_ep("tt700:0:2", 0, 2, None),
        ],
        ..Meta::default()
    };

    let mut data = Data::default();
    assert_eq!(
        data.season_watch_summary(&meta, 1, today),
        SeasonWatchSummary {
            watched: 0,
            total: 2
        }
    );
    assert!(!data.season_watch_summary(&meta, 1, today).all_watched());
    assert_eq!(
        data.season_watch_summary(&meta, 0, today),
        SeasonWatchSummary {
            watched: 0,
            total: 2
        }
    );
    assert_eq!(
        data.season_watch_summary(&meta, 9, today),
        SeasonWatchSummary {
            watched: 0,
            total: 0
        }
    );
    assert!(!data.season_watch_summary(&meta, 9, today).all_watched());

    data.set_videos_watched(&meta, &["tt700:1:1".into()], true, 1_700_000_000_000);
    assert_eq!(
        data.season_watch_summary(&meta, 1, today),
        SeasonWatchSummary {
            watched: 1,
            total: 2
        }
    );

    data.set_videos_watched(&meta, &["tt700:1:2".into()], true, 1_700_000_001_000);
    let done = data.season_watch_summary(&meta, 1, today);
    assert_eq!(
        done,
        SeasonWatchSummary {
            watched: 2,
            total: 2
        }
    );
    assert!(done.all_watched());
}

#[test]
fn set_videos_watched_preserves_last_stream_and_emits_sync_records() {
    let mut data = Data::default();
    let meta = Meta {
        id: "tt800".into(),
        kind: "series".into(),
        name: "Sync Show".into(),
        ..Meta::default()
    };
    let saved_stream = SavedStream {
        source: StreamSource::Direct(Url::parse("https://cdn.example/s01e01.mkv").unwrap()),
        name: "1080p".into(),
        description: "Direct".into(),
        label: "1080p Direct".into(),
        binge_group: None,
        headers: BTreeMap::new(),
        provider_url: None,
    };
    data.record(Entry {
        meta: meta.clone(),
        video_id: "tt800:1:1".into(),
        position: 600.0,
        duration: 1800.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: Some(saved_stream.clone()),
        updated_at: 1_000,
    });

    let mark_records = data.set_videos_watched(
        &meta,
        &["tt800:1:1".into(), "tt800:1:2".into()],
        true,
        2_000,
    );
    assert_eq!(mark_records.len(), 2);
    assert!(
        mark_records
            .iter()
            .all(|r| r.watched && r.updated_at_ms == 2_000)
    );
    assert!(data.is_video_watched("series", "tt800:1:1"));
    assert!(data.is_video_watched("series", "tt800:1:2"));
    assert_eq!(
        data.history_entry("series", "tt800:1:1")
            .and_then(|e| e.last_stream.as_ref()),
        Some(&saved_stream)
    );

    let repeat_records = data.set_videos_watched(&meta, &["tt800:1:1".into()], true, 2_500);
    assert!(repeat_records.is_empty());

    let unmark_records = data.set_videos_watched(
        &meta,
        &["tt800:1:1".into(), "tt800:1:2".into()],
        false,
        3_000,
    );
    assert_eq!(unmark_records.len(), 2);
    assert!(
        unmark_records
            .iter()
            .all(|r| !r.watched && r.updated_at_ms == 3_000)
    );
    assert!(!data.is_video_watched("series", "tt800:1:1"));
    assert!(!data.is_video_watched("series", "tt800:1:2"));

    let ep1 = data.history_entry("series", "tt800:1:1").unwrap();
    assert_eq!(ep1.last_stream.as_ref(), Some(&saved_stream));
    assert_eq!(ep1.position, 0.0);
    assert_eq!(ep1.updated_at, 3_000);
    assert!(data.history_entry("series", "tt800:1:2").is_none());
}

#[test]
fn watch_completion_policy_episode_thresholds() {
    assert!(!WatchCompletionPolicy::should_mark_watched(
        2300.0, 2640.0, true, false
    ));
    assert!(WatchCompletionPolicy::should_mark_watched(
        2380.0, 2640.0, true, false
    ));
    assert!(WatchCompletionPolicy::should_mark_watched(
        1188.0, 1320.0, true, false
    ));
    assert!(!WatchCompletionPolicy::should_mark_watched(
        1180.0, 1320.0, true, false
    ));
    assert!(!WatchCompletionPolicy::should_mark_watched(
        3240.0, 3600.0, true, false
    ));
    assert!(WatchCompletionPolicy::should_mark_watched(
        3320.0, 3600.0, true, false
    ));
    assert!(!WatchCompletionPolicy::should_mark_watched(
        42.0, 45.0, true, false
    ));
    assert!(WatchCompletionPolicy::should_mark_watched(
        42.0, 45.0, true, true
    ));
    assert!(!WatchCompletionPolicy::should_mark_watched(
        0.0, 1320.0, true, false
    ));
    assert!(!WatchCompletionPolicy::should_mark_watched(
        f64::NAN,
        1320.0,
        true,
        false
    ));
    assert!(!WatchCompletionPolicy::should_mark_watched(
        1200.0,
        f64::INFINITY,
        true,
        false
    ));
}

#[test]
fn watch_completion_policy_movie_thresholds() {
    assert!(!WatchCompletionPolicy::should_mark_watched(
        6480.0, 7200.0, false, false
    ));
    assert!(WatchCompletionPolicy::should_mark_watched(
        6720.0, 7200.0, false, false
    ));
    assert!(WatchCompletionPolicy::should_mark_watched(
        4344.0, 4800.0, false, false
    ));
    assert!(WatchCompletionPolicy::should_mark_watched(
        10055.0, 10800.0, false, false
    ));
    assert!(!WatchCompletionPolicy::should_mark_watched(
        54.0, 55.0, false, false
    ));
    assert!(WatchCompletionPolicy::should_mark_watched(
        54.0, 55.0, false, true
    ));
}

#[test]
fn watch_completion_policy_next_episode_advance_thresholds() {
    assert!(!WatchCompletionPolicy::should_mark_watched_when_advancing_next(1000.0, 2640.0, false));
    assert!(WatchCompletionPolicy::should_mark_watched_when_advancing_next(2260.0, 2640.0, false));
    assert!(!WatchCompletionPolicy::should_mark_watched_when_advancing_next(40.0, 45.0, false));
    assert!(WatchCompletionPolicy::should_mark_watched_when_advancing_next(40.0, 45.0, true));
}

#[test]
fn read_promotes_legacy_completed_history_entries_across_profiles_preserving_updated_at() {
    let mut data = Data::default();

    let movie_meta = Meta {
        id: "tt0133093".into(),
        kind: "movie".into(),
        name: "The Matrix".into(),
        ..Meta::default()
    };
    let series_meta = Meta {
        id: "tt0944947".into(),
        kind: "series".into(),
        name: "Game of Thrones".into(),
        ..Meta::default()
    };

    data.record(Entry {
        meta: movie_meta.clone(),
        video_id: "tt0133093".into(),
        position: 6750.0,
        duration: 7200.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 1_700_000_001_000,
    });
    data.record(Entry {
        meta: series_meta.clone(),
        video_id: "tt0944947:1:1".into(),
        position: 1200.0,
        duration: 3000.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 1_700_000_002_000,
    });

    let guest_id = data
        .create_profile("Guest", ProfileAvatarColor::Ocean, false)
        .unwrap()
        .id;
    assert!(data.switch_profile(&guest_id).unwrap());

    data.record(Entry {
        meta: series_meta,
        video_id: "tt0944947:1:2".into(),
        position: 2450.0,
        duration: 2640.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 1_700_000_003_000,
    });
    data.record(Entry {
        meta: movie_meta,
        video_id: "tt0133093".into(),
        position: 3600.0,
        duration: 7200.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 1_700_000_004_000,
    });

    let root = tempfile::tempdir().unwrap();
    data.write(root.path()).unwrap();

    let mut reloaded = Data::read(root.path()).unwrap();
    let guest_ep = reloaded.history_entry("series", "tt0944947:1:2").unwrap();
    assert!(guest_ep.watched);
    assert_eq!(guest_ep.times_watched, 1);
    assert_eq!(guest_ep.updated_at, 1_700_000_003_000);

    let guest_movie = reloaded.history_entry("movie", "tt0133093").unwrap();
    assert!(!guest_movie.watched);
    assert_eq!(guest_movie.times_watched, 0);
    assert_eq!(guest_movie.updated_at, 1_700_000_004_000);

    let main_id = ProfileId::main();
    assert!(reloaded.switch_profile(&main_id).unwrap());

    let main_movie = reloaded.history_entry("movie", "tt0133093").unwrap();
    assert!(main_movie.watched);
    assert_eq!(main_movie.times_watched, 1);
    assert_eq!(main_movie.updated_at, 1_700_000_001_000);

    let main_ep = reloaded.history_entry("series", "tt0944947:1:1").unwrap();
    assert!(!main_ep.watched);
    assert_eq!(main_ep.times_watched, 0);
    assert_eq!(main_ep.updated_at, 1_700_000_002_000);
}

#[test]
fn details_watch_snapshot_matches_individual_queries_and_edge_cases() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
    let make_ep = |id: &str, season: u32, episode: u32, released: Option<&str>| Video {
        id: id.into(),
        title: format!("Ep {season}x{episode}"),
        season,
        episode,
        released: released.map(str::to_owned),
        ..Default::default()
    };
    let meta = Meta {
        id: "tt_snap".into(),
        kind: "series".into(),
        name: "Snapshot Show".into(),
        videos: vec![
            make_ep("tt_snap:1:1", 1, 1, Some("2026-05-01")),
            make_ep("tt_snap:1:2", 1, 2, Some("2026-06-15")),
            make_ep("tt_snap:1:3", 1, 3, Some("2026-07-01")),
            make_ep("tt_snap:2:1", 2, 1, None),
            make_ep("tt_snap:2:2", 2, 2, None),
        ],
        ..Default::default()
    };
    let mut data = Data::default();
    data.record(Entry {
        meta: meta.clone(),
        video_id: "tt_snap:1:1".into(),
        position: 0.0,
        duration: 1800.0,
        watched: true,
        times_watched: 2,
        watch_periods: None,
        last_stream: None,
        updated_at: 100,
    });
    data.record(Entry {
        meta: meta.clone(),
        video_id: "tt_snap:1:2".into(),
        position: 0.0,
        duration: 1800.0,
        watched: true,
        times_watched: 1,
        watch_periods: None,
        last_stream: None,
        updated_at: 200,
    });
    data.record(Entry {
        meta: meta.clone(),
        video_id: "tt_snap:2:1".into(),
        position: 300.0,
        duration: 0.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 300,
    });

    let snap = data.details_watch_snapshot(&meta, meta.video_id(), today);
    assert_eq!(
        snap.season_summaries.get(&1).copied().unwrap_or_default(),
        data.season_watch_summary(&meta, 1, today)
    );
    assert_eq!(
        snap.season_summaries.get(&2).copied().unwrap_or_default(),
        data.season_watch_summary(&meta, 2, today)
    );
    assert!(snap.season_summaries[&1].all_watched());
    assert!(!snap.season_summaries[&2].all_watched());
    assert!(!snap.is_series_watched);
    assert_eq!(snap.resumable_video.as_deref(), Some("tt_snap:2:1"));
    assert_eq!(snap.completions.get("tt_snap:1:1").copied(), Some(2));

    data.history.retain(|e| e.video_id != "tt_snap:2:1");
    let snap_done = data.details_watch_snapshot(&meta, meta.video_id(), today);
    assert!(snap_done.is_series_watched);
    assert!(snap_done.resumable_video.is_none());

    let slim_series = Meta {
        id: "tt_snap".into(),
        kind: "series".into(),
        name: "Snapshot Show".into(),
        videos: vec![],
        ..Default::default()
    };
    data.upsert_saved_meta(meta);
    let snap_saved = data.details_watch_snapshot(&slim_series, slim_series.video_id(), today);
    assert!(snap_saved.is_series_watched);
}

#[test]
fn set_videos_watched_batch_preserves_order_deduplicates_and_updates_streams() {
    let mut data = Data::default();
    let meta = Meta {
        id: "tt_batch".into(),
        kind: "series".into(),
        name: "Batch Show".into(),
        ..Default::default()
    };
    let saved_stream = SavedStream {
        source: StreamSource::Direct(Url::parse("https://cdn.example/ep2.mkv").unwrap()),
        name: "1080p".into(),
        description: "Direct".into(),
        label: "1080p".into(),
        binge_group: None,
        headers: BTreeMap::new(),
        provider_url: None,
    };
    data.record(Entry {
        meta: meta.clone(),
        video_id: "tt_batch:1:1".into(),
        position: 0.0,
        duration: 1800.0,
        watched: true,
        times_watched: 1,
        watch_periods: None,
        last_stream: None,
        updated_at: 1_000,
    });
    data.record(Entry {
        meta: meta.clone(),
        video_id: "tt_batch:1:2".into(),
        position: 400.0,
        duration: 1800.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: Some(saved_stream.clone()),
        updated_at: 2_000,
    });
    data.record(Entry {
        meta: Meta {
            id: "tt_other".into(),
            kind: "movie".into(),
            name: "Untouched".into(),
            ..Default::default()
        },
        video_id: "tt_other".into(),
        position: 500.0,
        duration: 5000.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 3_000,
    });

    let batch = vec![
        "tt_batch:1:1".to_owned(),
        "tt_batch:1:2".to_owned(),
        "tt_batch:1:3".to_owned(),
        "tt_batch:1:2".to_owned(),
    ];
    let recs = data.set_videos_watched(&meta, &batch, true, 5_000);
    let rec_ids: Vec<&str> = recs.iter().map(|r| r.video_id.as_str()).collect();
    assert_eq!(rec_ids, vec!["tt_batch:1:2", "tt_batch:1:3"]);
    let hist_ids: Vec<&str> = data.history.iter().map(|e| e.video_id.as_str()).collect();
    assert_eq!(
        hist_ids,
        vec!["tt_batch:1:3", "tt_batch:1:2", "tt_other", "tt_batch:1:1"]
    );
    assert_eq!(data.history[1].last_stream, Some(saved_stream.clone()));
    assert_eq!(data.history[1].duration, 1800.0);

    let off_recs = data.set_videos_watched(&meta, &batch[..3], false, 6_000);
    assert_eq!(off_recs.len(), 3);
    assert!(data.history_entry("series", "tt_batch:1:1").is_none());
    assert!(data.history_entry("series", "tt_batch:1:3").is_none());
    let kept = data.history_entry("series", "tt_batch:1:2").unwrap();
    assert!(!kept.watched);
    assert_eq!(kept.position, 0.0);
    assert_eq!(kept.last_stream, Some(saved_stream));
    assert!(data.history_entry("movie", "tt_other").is_some());
}
