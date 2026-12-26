use super::*;
use crate::{
    addon::{Meta, Video},
    profiles::{ProfileAvatarColor, ProfileId},
};
use std::path::PathBuf;

#[test]
fn release_notifications_toggle_resets_notified_and_survives_profile_switch() {
    let mut data = Data::default();
    assert!(!data.release_notifications_enabled("movie", "tt0133093"));
    assert!(!data.release_notified("movie", "tt0133093"));

    assert!(data.toggle_release_notifications("movie", "tt0133093"));
    assert!(data.release_notifications_enabled("movie", "tt0133093"));
    assert!(!data.release_notified("movie", "tt0133093"));

    data.notified_releases
        .insert(library_key("movie", "tt0133093"));
    assert!(data.release_notified("movie", "tt0133093"));

    assert!(!data.toggle_release_notifications("movie", "tt0133093"));
    assert!(!data.release_notifications_enabled("movie", "tt0133093"));
    assert!(!data.release_notified("movie", "tt0133093"));

    assert!(data.toggle_release_notifications("movie", "tt0133093"));
    data.notified_releases
        .insert(library_key("movie", "tt0133093"));
    assert!(data.release_notified("movie", "tt0133093"));

    let second_id = data
        .create_profile("Guest", ProfileAvatarColor::Ocean, false)
        .unwrap()
        .id;
    assert!(data.switch_profile(&second_id).unwrap());
    assert!(!data.release_notifications_enabled("movie", "tt0133093"));
    assert!(!data.release_notified("movie", "tt0133093"));

    assert!(data.toggle_release_notifications("movie", "tt9999999"));
    assert!(data.release_notifications_enabled("movie", "tt9999999"));

    let main_id = ProfileId::main();
    assert!(data.switch_profile(&main_id).unwrap());
    assert!(data.release_notifications_enabled("movie", "tt0133093"));
    assert!(data.release_notified("movie", "tt0133093"));
    assert!(!data.release_notifications_enabled("movie", "tt9999999"));

    let root = tempfile::tempdir().unwrap();
    data.write(root.path()).unwrap();
    let reloaded = Data::read(root.path()).unwrap();
    assert!(reloaded.release_notifications_enabled("movie", "tt0133093"));
    assert!(reloaded.release_notified("movie", "tt0133093"));
    assert!(!reloaded.release_notifications_enabled("movie", "tt9999999"));
}

#[test]
fn release_notification_states_track_monotonic_tombstones_profile_switch_and_legacy_json() {
    let mut data = Data::default();
    data.upsert_saved_meta(Meta {
        id: "tt2026001".into(),
        kind: "movie".into(),
        name: "Upcoming Film".into(),
        poster: Some("https://img.example/upcoming.jpg".into()),
        ..Default::default()
    });

    assert!(data.toggle_release_notifications_at("movie", "tt2026001", 10_000));
    let key = library_key("movie", "tt2026001");
    assert_eq!(
        data.release_notification_states.get(&key),
        Some(&ReleaseNotificationState {
            kind: "movie".into(),
            meta_id: "tt2026001".into(),
            updated_at_ms: 10_000,
            removed: false,
        })
    );

    data.notified_releases.insert(key.clone());
    assert!(!data.toggle_release_notifications_at("movie", "tt2026001", 10_000));
    assert!(!data.release_notifications_enabled("movie", "tt2026001"));
    assert!(!data.release_notified("movie", "tt2026001"));
    assert!(data.saved_meta("movie", "tt2026001").is_none());
    assert_eq!(
        data.release_notification_states.get(&key),
        Some(&ReleaseNotificationState {
            kind: "movie".into(),
            meta_id: "tt2026001".into(),
            updated_at_ms: 10_001,
            removed: true,
        })
    );

    assert!(data.toggle_release_notifications_at("movie", "tt2026001", 9_000));
    assert!(data.release_notifications_enabled("movie", "tt2026001"));
    assert_eq!(
        data.release_notification_states.get(&key),
        Some(&ReleaseNotificationState {
            kind: "movie".into(),
            meta_id: "tt2026001".into(),
            updated_at_ms: 10_002,
            removed: false,
        })
    );

    assert!(!data.toggle_release_notifications_at("movie", "tt2026001", 20_000));
    let second_id = data
        .create_profile("Guest", ProfileAvatarColor::Ocean, false)
        .unwrap()
        .id;
    assert!(data.switch_profile(&second_id).unwrap());
    assert!(data.release_notification_states.is_empty());

    let main_id = ProfileId::main();
    assert!(data.switch_profile(&main_id).unwrap());
    assert_eq!(
        data.release_notification_states.get(&key),
        Some(&ReleaseNotificationState {
            kind: "movie".into(),
            meta_id: "tt2026001".into(),
            updated_at_ms: 20_000,
            removed: true,
        })
    );

    let mut legacy_value = serde_json::to_value(Data::default()).unwrap();
    let obj = legacy_value.as_object_mut().unwrap();
    obj.remove("release_notification_states");
    obj.insert(
        "release_notifications".into(),
        serde_json::json!(["movie:tt_legacy_sub"]),
    );
    let decoded: Data = serde_json::from_value(legacy_value).unwrap();
    assert!(decoded.release_notifications_enabled("movie", "tt_legacy_sub"));
    assert!(decoded.release_notification_states.is_empty());
}

#[test]
fn smart_migration_routes_legacy_library_to_lists_and_local_files_and_is_idempotent() {
    let mut data = Data {
        active: std::sync::Arc::new(ProfilePayload {
            library_migrated_v2: false,
            ..Default::default()
        }),
        ..Data::default()
    };
    let local_video = Meta {
        id: "file:///videos/home.mkv".into(),
        kind: "local".into(),
        name: "home.mkv".into(),
        local: Some(PathBuf::from("/videos/home.mkv")),
        ..Default::default()
    };
    let started_series = Meta {
        id: "tt_s_started".into(),
        kind: "series".into(),
        name: "Started Show".into(),
        ..Default::default()
    };
    let notified_series = Meta {
        id: "tt_s_notified".into(),
        kind: "series".into(),
        name: "Notified Show".into(),
        ..Default::default()
    };
    let unwatched_series = Meta {
        id: "tt_s_unwatched".into(),
        kind: "series".into(),
        name: "Queued Show".into(),
        ..Default::default()
    };
    let watched_movie = Meta {
        id: "tt_m_watched".into(),
        kind: "movie".into(),
        name: "Loved Movie".into(),
        ..Default::default()
    };
    let unwatched_movie = Meta {
        id: "tt_m_unwatched".into(),
        kind: "movie".into(),
        name: "Queued Movie".into(),
        ..Default::default()
    };

    data.library = vec![
        local_video.clone(),
        local_video,
        started_series.clone(),
        notified_series,
        unwatched_series,
        watched_movie.clone(),
        unwatched_movie,
    ];
    data.library_updated_at
        .insert(library_key("series", "tt_s_started"), 5_000);
    data.library_updated_at
        .insert(library_key("movie", "tt_m_watched"), 7_000);
    data.library_removed
        .insert(library_key("movie", "tt_old_removed"), 3_000);
    data.episode_notifications
        .insert(library_key("series", "tt_s_notified"));

    data.record(Entry {
        meta: started_series,
        video_id: "tt_s_started:1:1".into(),
        position: 420.0,
        duration: 1800.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 4_000,
    });
    data.record(Entry {
        meta: watched_movie,
        video_id: "tt_m_watched".into(),
        position: 7200.0,
        duration: 7200.0,
        watched: true,
        times_watched: 1,
        watch_periods: None,
        last_stream: None,
        updated_at: 6_000,
    });

    assert!(std::sync::Arc::make_mut(&mut data.active).migrate_legacy_library(9_000));
    assert!(data.library_migrated_v2);
    assert!(data.library.is_empty());
    assert!(data.library_updated_at.is_empty());
    assert!(data.library_removed.is_empty());

    assert_eq!(data.local_files.len(), 1);
    assert_eq!(data.local_files[0].id, "file:///videos/home.mkv");

    assert!(data.is_following("series", "tt_s_started"));
    assert!(data.is_following("series", "tt_s_notified"));
    assert!(data.is_in_watch_later("series", "tt_s_unwatched"));
    assert!(data.is_in_favorites("movie", "tt_m_watched"));
    assert!(data.is_in_watch_later("movie", "tt_m_unwatched"));

    assert_eq!(
        data.list_items
            .get(&list_item_key(LIST_FOLLOWING, "series", "tt_s_started"))
            .map(|m| m.added_at_ms),
        Some(5_000)
    );
    assert_eq!(
        data.list_items
            .get(&list_item_key(LIST_FAVORITES, "movie", "tt_m_watched"))
            .map(|m| m.added_at_ms),
        Some(7_000)
    );
    assert_eq!(
        data.list_items
            .get(&list_item_key(LIST_WATCH_LATER, "movie", "tt_m_unwatched"))
            .map(|m| m.added_at_ms),
        Some(9_000)
    );
    assert!(!std::sync::Arc::make_mut(&mut data.active).migrate_legacy_library(10_000));

    let guest_id = data
        .create_profile("Guest", ProfileAvatarColor::Amber, false)
        .unwrap()
        .id;
    let guest_slot = data
        .profiles
        .iter_mut()
        .find(|p| p.meta.id == guest_id)
        .unwrap();
    let guest_payload = std::sync::Arc::make_mut(guest_slot.payload.as_mut().unwrap());
    guest_payload.library_migrated_v2 = false;
    guest_payload.library.push(Meta {
        id: "tt_guest".into(),
        kind: "movie".into(),
        name: "Guest Film".into(),
        ..Default::default()
    });
    guest_payload.library.push(Meta {
        id: "local_guest".into(),
        kind: "local".into(),
        name: "Guest Local".into(),
        ..Default::default()
    });
    guest_payload
        .library_removed
        .insert("movie:old".into(), 1_000);
    let dir = tempfile::tempdir().unwrap();
    data.write(dir.path()).unwrap();
    let mut data = Data::read(dir.path()).unwrap();
    data.switch_profile(&guest_id).unwrap();
    let payload = crate::sync::build_push_payload(&data);
    assert!(payload.library.is_empty());
    assert_eq!(payload.list_items.len(), 1);
    assert_eq!(payload.list_items[0].meta_id, "tt_guest");
    assert_eq!(payload.list_items[0].list_id, LIST_WATCH_LATER);
    assert!(data.library_removed.is_empty());
    assert_eq!(data.local_files.len(), 1);
    assert!(data.library_migrated_v2);
    assert!(data.library.is_empty());
    assert!(data.is_in_watch_later("movie", "tt_guest"));
}

#[test]
fn custom_list_crud_validation_cascade_and_saved_meta_pruning() {
    let mut data = Data::default();

    assert!(data.create_custom_list("   ", 1_000).is_err());
    assert!(
        data.create_custom_list(&"x".repeat(CUSTOM_LIST_NAME_MAX_CHARS + 1), 1_000)
            .is_err()
    );
    assert!(data.create_custom_list("Bad\nName", 1_000).is_err());
    assert!(data.create_custom_list("Watch Later", 1_000).is_err());
    assert!(data.create_custom_list("following", 1_000).is_err());
    assert!(data.create_custom_list("FAVORITES", 1_000).is_err());
    assert!(data.create_custom_list("watched", 1_000).is_err());
    assert!(data.create_custom_list("Watched", 1_000).is_err());
    assert!(data.create_custom_list("Local Files", 1_000).is_err());

    let weekend = data.create_custom_list("  Weekend Picks  ", 1_000).unwrap();
    assert!(weekend.id.starts_with("list_"));
    assert_eq!(weekend.name, "Weekend Picks");
    assert_eq!(weekend.position, 0);
    assert!(data.create_custom_list("weekend picks", 1_100).is_err());

    let classics = data.create_custom_list("Classics", 1_200).unwrap();
    assert_eq!(classics.position, 1);
    assert!(
        data.rename_custom_list(&classics.id, "WEEKEND PICKS", 1_300)
            .is_err()
    );
    assert!(
        data.rename_custom_list(&classics.id, "Favorites", 1_300)
            .is_err()
    );
    assert!(
        data.rename_custom_list(&classics.id, "watched", 1_300)
            .is_err()
    );
    assert!(
        data.rename_custom_list(&classics.id, "Watched", 1_300)
            .is_err()
    );
    data.rename_custom_list(&classics.id, "All-Time Classics", 1_400)
        .unwrap();
    assert_eq!(
        data.custom_list_by_id(&classics.id).unwrap().name,
        "All-Time Classics"
    );

    let local = Meta {
        id: "file:///tmp/a.mkv".into(),
        kind: "local".into(),
        name: "a.mkv".into(),
        local: Some(PathBuf::from("/tmp/a.mkv")),
        ..Default::default()
    };
    assert!(!data.add_to_list(&weekend.id, local, 1_500));

    let rich = Meta {
        id: "tt_rich".into(),
        kind: "movie".into(),
        name: "Rich Movie".into(),
        poster: Some("https://img.example/poster.jpg".into()),
        background: Some("https://img.example/bg.jpg".into()),
        description: Some("Full synopsis".into()),
        ..Default::default()
    };
    let slim = Meta {
        id: "tt_rich".into(),
        kind: "movie".into(),
        name: "Rich Movie".into(),
        ..Default::default()
    };
    let exclusive = Meta {
        id: "tt_only_weekend".into(),
        kind: "movie".into(),
        name: "Only Weekend".into(),
        ..Default::default()
    };
    assert!(data.add_to_list(&weekend.id, rich, 1_600));
    assert!(data.add_to_list(LIST_FAVORITES, slim, 1_700));
    assert!(data.add_to_list(&weekend.id, exclusive, 1_800));
    let saved = data.saved_meta("movie", "tt_rich").unwrap();
    assert_eq!(saved.description.as_deref(), Some("Full synopsis"));
    assert_eq!(
        saved.background.as_deref(),
        Some("https://img.example/bg.jpg")
    );
    assert_eq!(
        data.lists_containing("movie", "tt_rich"),
        vec![LIST_FAVORITES.to_owned(), weekend.id.clone()]
    );

    assert!(!data.delete_custom_list(LIST_WATCH_LATER, 2_000));
    assert!(data.delete_custom_list(&weekend.id, 2_000));
    assert!(data.custom_list_by_id(&weekend.id).is_none());
    assert!(!data.is_in_list(&weekend.id, "movie", "tt_only_weekend"));
    assert!(data.saved_meta("movie", "tt_only_weekend").is_none());
    assert!(data.saved_meta("movie", "tt_rich").is_some());
    assert!(data.is_in_favorites("movie", "tt_rich"));
    assert!(
        data.list_items
            .get(&list_item_key(&weekend.id, "movie", "tt_only_weekend"))
            .is_some_and(|m| m.removed && m.updated_at_ms == 2_000)
    );

    assert!(data.toggle_release_notifications("movie", "tt_rich"));
    assert!(data.remove_from_list(LIST_FAVORITES, "movie", "tt_rich", 2_100));
    assert!(data.saved_meta("movie", "tt_rich").is_some());
    assert_eq!(data.release_notification_metas().len(), 1);
}

#[test]
fn existing_custom_list_named_watched_remains_readable_listed_and_deletable() {
    let mut data = Data::default();
    let legacy = CustomList {
        id: "list_legacy_watched".into(),
        name: "Watched".into(),
        position: 0,
        updated_at_ms: 1_000,
        removed: false,
    };
    data.custom_lists.push(legacy.clone());

    assert_eq!(
        data.custom_list_by_id(&legacy.id).map(|l| l.name.as_str()),
        Some("Watched")
    );
    assert_eq!(
        data.active_custom_lists()
            .into_iter()
            .map(|l| l.id.as_str())
            .collect::<Vec<_>>(),
        vec!["list_legacy_watched"]
    );
    assert!(data.create_custom_list("watched", 1_100).is_err());
    assert!(data.create_custom_list("Watched", 1_100).is_err());
    assert!(data.delete_custom_list(&legacy.id, 1_200));
    assert!(data.custom_list_by_id(&legacy.id).is_none());
    assert!(data.active_custom_lists().is_empty());
}

#[test]
fn watch_later_auto_transitions_handle_movies_series_and_unlisted_titles() {
    let mut data = Data::default();
    let movie = Meta {
        id: "tt_m1".into(),
        kind: "movie".into(),
        name: "Movie One".into(),
        ..Default::default()
    };
    let series_rich = Meta {
        id: "tt_s1".into(),
        kind: "series".into(),
        name: "Series One".into(),
        description: Some("Rich description".into()),
        ..Default::default()
    };
    let series_slim = Meta {
        id: "tt_s1".into(),
        kind: "series".into(),
        name: "Series One".into(),
        ..Default::default()
    };
    let unlisted_series = Meta {
        id: "tt_s2".into(),
        kind: "series".into(),
        name: "Unlisted Show".into(),
        ..Default::default()
    };

    data.add_to_list(LIST_WATCH_LATER, movie.clone(), 1_000);
    data.add_to_list(LIST_WATCH_LATER, series_rich, 1_100);

    assert_eq!(
        data.apply_watch_later_auto_transition(&movie, true, false, 2_000),
        WatchLaterTransition::None
    );
    assert!(data.is_in_watch_later("movie", "tt_m1"));

    assert_eq!(
        data.apply_watch_later_auto_transition(&movie, true, true, 2_100),
        WatchLaterTransition::RemovedCompletedMovie
    );
    assert!(!data.is_in_watch_later("movie", "tt_m1"));
    assert!(data.saved_meta("movie", "tt_m1").is_none());

    assert_eq!(
        data.apply_watch_later_auto_transition(&series_slim, true, false, 2_200),
        WatchLaterTransition::MovedSeriesToFollowing
    );
    assert!(!data.is_in_watch_later("series", "tt_s1"));
    assert!(data.is_following("series", "tt_s1"));
    assert_eq!(
        data.saved_meta("series", "tt_s1")
            .and_then(|m| m.description.as_deref()),
        Some("Rich description")
    );

    assert_eq!(
        data.apply_watch_later_auto_transition(&unlisted_series, true, true, 2_300),
        WatchLaterTransition::None
    );
    assert!(!data.is_following("series", "tt_s2"));
}

#[test]
fn calendar_series_combines_following_and_continue_watching_without_duplicates() {
    let mut data = Data::default();
    let make_vid = |id: &str| Video {
        id: id.into(),
        title: "Ep".into(),
        season: 1,
        episode: 1,
        ..Default::default()
    };

    let following_slim = Meta {
        id: "tt_shared".into(),
        kind: "series".into(),
        name: "Shared Show (Saved)".into(),
        videos: vec![make_vid("tt_shared:1:1")],
        ..Default::default()
    };
    let following_history_richer = Meta {
        id: "tt_shared".into(),
        kind: "series".into(),
        name: "Shared Show (History)".into(),
        videos: vec![make_vid("tt_shared:1:1"), make_vid("tt_shared:1:2")],
        ..Default::default()
    };
    let following_only = Meta {
        id: "tt_following".into(),
        kind: "series".into(),
        name: "Following Only".into(),
        ..Default::default()
    };
    let cw_only = Meta {
        id: "tt_cw".into(),
        kind: "series".into(),
        name: "Continue Watching Only".into(),
        videos: vec![make_vid("tt_cw:1:1")],
        ..Default::default()
    };
    let wl_only = Meta {
        id: "tt_wl".into(),
        kind: "series".into(),
        name: "Watch Later Only".into(),
        ..Default::default()
    };
    let fav_watched = Meta {
        id: "tt_fav".into(),
        kind: "series".into(),
        name: "Favorites Watched".into(),
        ..Default::default()
    };

    data.add_to_list(LIST_FOLLOWING, following_slim, 1_000);
    data.add_to_list(LIST_FOLLOWING, following_only, 1_100);
    data.add_to_list(LIST_WATCH_LATER, wl_only, 1_200);
    data.add_to_list(LIST_FAVORITES, fav_watched.clone(), 1_300);

    data.record(Entry {
        meta: following_history_richer,
        video_id: "tt_shared:1:1".into(),
        position: 100.0,
        duration: 1800.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 2_000,
    });
    data.record(Entry {
        meta: cw_only,
        video_id: "tt_cw:1:1".into(),
        position: 300.0,
        duration: 1800.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 2_100,
    });
    data.record(Entry {
        meta: fav_watched,
        video_id: "tt_fav:1:1".into(),
        position: 1800.0,
        duration: 1800.0,
        watched: true,
        times_watched: 1,
        watch_periods: None,
        last_stream: None,
        updated_at: 2_200,
    });

    let series = data.calendar_series();
    let ids: Vec<&str> = series.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids.len(), 3);
    assert!(ids.contains(&"tt_shared"));
    assert!(ids.contains(&"tt_following"));
    assert!(ids.contains(&"tt_cw"));
    assert!(!ids.contains(&"tt_wl"));
    assert!(!ids.contains(&"tt_fav"));

    let shared = series.iter().find(|m| m.id == "tt_shared").unwrap();
    assert_eq!(shared.videos.len(), 2);
}

#[test]
fn list_mutations_advance_updated_at_monotonically_under_clock_skew() {
    let mut data = Data::default();
    let movie = Meta {
        id: "tt_skew".into(),
        kind: "movie".into(),
        name: "Clock Skew".into(),
        ..Default::default()
    };
    assert!(data.add_to_list(LIST_WATCH_LATER, movie.clone(), 5_000));
    let key = list_item_key(LIST_WATCH_LATER, "movie", "tt_skew");
    assert_eq!(data.list_items[&key].updated_at_ms, 5_000);

    assert!(data.remove_from_list(LIST_WATCH_LATER, "movie", "tt_skew", 4_000));
    assert_eq!(data.list_items[&key].updated_at_ms, 5_001);

    assert!(data.add_to_list(LIST_WATCH_LATER, movie.clone(), 5_001));
    assert_eq!(data.list_items[&key].updated_at_ms, 5_002);

    let list = data.create_custom_list("Sci-Fi", 10_000).unwrap();
    assert!(data.add_to_list(&list.id, movie, 10_000));
    data.rename_custom_list(&list.id, "Sci-Fi Classics", 9_000)
        .unwrap();
    let renamed = data.custom_lists.iter().find(|l| l.id == list.id).unwrap();
    assert_eq!(renamed.updated_at_ms, 10_001);

    assert!(data.delete_custom_list(&list.id, 9_500));
    let deleted = data.custom_lists.iter().find(|l| l.id == list.id).unwrap();
    assert!(deleted.removed);
    assert_eq!(deleted.updated_at_ms, 10_002);
    let item_key = list_item_key(&list.id, "movie", "tt_skew");
    assert!(data.list_items[&item_key].removed);
    assert_eq!(data.list_items[&item_key].updated_at_ms, 10_001);
}

#[test]
fn anime_in_watch_later_moves_to_following_when_started_or_watched() {
    let mut data = Data::default();
    let anime = Meta {
        id: "kitsu:123".into(),
        kind: "anime".into(),
        name: "Sample Anime".into(),
        ..Default::default()
    };
    assert!(data.add_to_list(LIST_WATCH_LATER, anime.clone(), 1_000));
    let transition = data.apply_watch_later_auto_transition(&anime, true, true, 2_000);
    assert_eq!(transition, WatchLaterTransition::MovedSeriesToFollowing);
    assert!(!data.is_in_watch_later("anime", "kitsu:123"));
    assert!(data.is_following("anime", "kitsu:123"));
}

#[test]
fn list_prefix_range_isolates_prefix_colliding_list_ids() {
    let mut data = Data::default();
    for (id, name, pos) in [
        ("list_1", "One", 0),
        ("list_10", "Ten", 1),
        ("list_1a", "OneA", 2),
        ("list_1~", "OneTilde", 3),
        ("list_1}", "OneBrace", 4),
    ] {
        data.custom_lists.push(CustomList {
            id: id.into(),
            name: name.into(),
            position: pos,
            updated_at_ms: 1_000,
            removed: false,
        });
    }
    let make_movie = |id: &str| Meta {
        id: id.into(),
        kind: "movie".into(),
        name: id.into(),
        ..Default::default()
    };
    let make_series = |id: &str| Meta {
        id: id.into(),
        kind: "series".into(),
        name: id.into(),
        ..Default::default()
    };
    assert!(data.add_to_list("list_1", make_movie("tt1"), 1_000));
    assert!(data.add_to_list("list_10", make_movie("tt10a"), 1_001));
    assert!(data.add_to_list("list_10", make_series("tt10b"), 1_002));
    assert!(data.add_to_list("list_1a", make_movie("tt1a"), 1_003));
    assert!(data.add_to_list("list_1~", make_movie("tt1t"), 1_004));
    assert!(data.add_to_list("list_1}", make_movie("tt1b"), 1_005));

    assert_eq!(data.list_item_count("list_1"), 1);
    assert_eq!(data.list_item_count("list_10"), 2);
    assert_eq!(data.list_item_count("list_1a"), 1);
    assert_eq!(data.list_item_count("list_1~"), 1);
    assert_eq!(data.list_item_count("list_1}"), 1);

    assert!(data.list_has_kind("list_1", "movie"));
    assert!(!data.list_has_kind("list_1", "series"));
    assert!(data.list_has_kind("list_10", "series"));

    let list_1_ids: Vec<String> = data
        .list_metas("list_1")
        .into_iter()
        .map(|(m, _)| m.id)
        .collect();
    assert_eq!(list_1_ids, vec!["tt1"]);

    assert!(data.delete_custom_list("list_1", 2_000));
    assert_eq!(data.list_item_count("list_1"), 0);
    assert_eq!(data.list_item_count("list_10"), 2);
    assert_eq!(data.list_item_count("list_1a"), 1);
    assert_eq!(data.list_item_count("list_1~"), 1);
    assert_eq!(data.list_item_count("list_1}"), 1);
    assert!(data.saved_meta("movie", "tt1").is_none());
    assert!(data.saved_meta("movie", "tt10a").is_some());
    assert!(data.saved_meta("movie", "tt1a").is_some());
    assert!(data.saved_meta("movie", "tt1t").is_some());
    assert!(data.saved_meta("movie", "tt1b").is_some());
}

#[test]
fn delete_custom_list_prunes_only_truly_orphaned_saved_metas() {
    let mut data = Data::default();
    let list_a = data.create_custom_list("List A", 1_000).unwrap();
    let list_b = data.create_custom_list("List B", 1_001).unwrap();
    let make = |id: &str| Meta {
        id: id.into(),
        kind: "movie".into(),
        name: id.into(),
        ..Default::default()
    };
    let orphan = make("tt_orphan");
    let shared = make("tt_shared");
    let rated = make("tt_rated");
    let notified = make("tt_notified");

    data.add_to_list(&list_a.id, orphan, 1_100);
    data.add_to_list(&list_a.id, shared.clone(), 1_101);
    data.add_to_list(&list_b.id, shared, 1_102);
    data.add_to_list(&list_a.id, rated.clone(), 1_103);
    data.rate_title(rated, StarRating::try_from(5).unwrap(), 1_104);
    data.add_to_list(&list_a.id, notified, 1_105);
    data.toggle_release_notifications_at("movie", "tt_notified", 1_106);

    assert!(data.delete_custom_list(&list_a.id, 2_000));
    assert!(data.saved_meta("movie", "tt_orphan").is_none());
    assert!(data.saved_meta("movie", "tt_shared").is_some());
    assert!(data.saved_meta("movie", "tt_rated").is_some());
    assert!(data.saved_meta("movie", "tt_notified").is_some());
}
