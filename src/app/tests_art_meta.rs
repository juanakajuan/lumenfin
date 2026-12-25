use super::{
    ART_NOT_FOUND_RETRY_COOLDOWN, ART_RETRY_COOLDOWN, ArtCache, ArtEntry, ArtFetchResult, ArtKey,
    ArtTier, METAHUB_CACHE_BUST_BUCKET_SECS, METAHUB_STALE_404_MIN_AGE_SECS,
    downscale_render_image, encode_render_image_as_png, enrich_stored_meta,
    entry_needs_continue_watching_meta_hydration, entry_needs_watched_meta_hydration,
    is_richer_meta_for_entry, metahub_stale_404_retry_url, scaled_dimensions,
    should_hydrate_playing_meta,
};
use crate::{
    addon::Meta,
    store::{self, Data, Entry},
};

#[test]
fn should_hydrate_playing_meta_checks_slim_episodic_and_local_metadata() {
    use crate::addon::Video;
    use std::path::PathBuf;

    let slim_series = Meta {
        id: "tt123".into(),
        kind: "series".into(),
        name: "Series".into(),
        ..Default::default()
    };
    assert!(should_hydrate_playing_meta(&slim_series, "tt123:1:1"));

    let slim_anime = Meta {
        id: "kitsu:1".into(),
        kind: "anime".into(),
        name: "Anime".into(),
        ..Default::default()
    };
    assert!(should_hydrate_playing_meta(&slim_anime, "kitsu:1"));

    let populated_series = Meta {
        videos: vec![Video {
            id: "tt123:1:1".into(),
            season: 1,
            episode: 1,
            ..Default::default()
        }],
        ..slim_series.clone()
    };
    assert!(!should_hydrate_playing_meta(&populated_series, "tt123:1:1"));

    let movie = Meta {
        id: "tt999".into(),
        kind: "movie".into(),
        name: "Movie".into(),
        ..Default::default()
    };
    assert!(!should_hydrate_playing_meta(&movie, "tt999"));
    assert!(should_hydrate_playing_meta(&movie, "tt999:1:2"));

    let local_series = Meta {
        local: Some(PathBuf::from("/tmp/show.mkv")),
        ..slim_series
    };
    assert!(!should_hydrate_playing_meta(&local_series, "tt123:1:1"));
}

#[test]
fn metahub_stale_404_retry_url_handles_cache_headers_and_hosts() {
    use reqwest::StatusCode;

    let ep_url = "https://episodes.metahub.space/tt1234567/1/2/w780.jpg";
    let img_url = "https://images.metahub.space/background/medium/tt1234567/img";
    let now = METAHUB_CACHE_BUST_BUCKET_SECS * 10 + 42;

    assert_eq!(
        metahub_stale_404_retry_url(
            ep_url,
            StatusCode::NOT_FOUND,
            Some("HIT"),
            Some(METAHUB_STALE_404_MIN_AGE_SECS),
            now,
        ),
        Some(format!("{ep_url}?r=10"))
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            img_url,
            StatusCode::NOT_FOUND,
            Some(" hit "),
            Some(METAHUB_STALE_404_MIN_AGE_SECS + 500),
            METAHUB_CACHE_BUST_BUCKET_SECS - 1,
        ),
        Some(format!("{img_url}?r=0"))
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            img_url,
            StatusCode::NOT_FOUND,
            Some("HIT"),
            Some(METAHUB_STALE_404_MIN_AGE_SECS),
            METAHUB_CACHE_BUST_BUCKET_SECS,
        ),
        Some(format!("{img_url}?r=1"))
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            ep_url,
            StatusCode::NOT_FOUND,
            Some("HIT"),
            Some(METAHUB_STALE_404_MIN_AGE_SECS - 1),
            now,
        ),
        None
    );
    assert_eq!(
        metahub_stale_404_retry_url(ep_url, StatusCode::NOT_FOUND, Some("HIT"), None, now),
        None
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            ep_url,
            StatusCode::NOT_FOUND,
            Some("MISS"),
            Some(METAHUB_STALE_404_MIN_AGE_SECS),
            now,
        ),
        None
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            ep_url,
            StatusCode::NOT_FOUND,
            None,
            Some(METAHUB_STALE_404_MIN_AGE_SECS),
            now,
        ),
        None
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            ep_url,
            StatusCode::OK,
            Some("HIT"),
            Some(METAHUB_STALE_404_MIN_AGE_SECS),
            now,
        ),
        None
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            "https://episodes.metahub.space/tt1234567/1/2/w780.jpg?r=9",
            StatusCode::NOT_FOUND,
            Some("HIT"),
            Some(METAHUB_STALE_404_MIN_AGE_SECS),
            now,
        ),
        None
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            "http://episodes.metahub.space/tt1234567/1/2/w780.jpg",
            StatusCode::NOT_FOUND,
            Some("HIT"),
            Some(METAHUB_STALE_404_MIN_AGE_SECS),
            now,
        ),
        None
    );
    assert_eq!(
        metahub_stale_404_retry_url(
            "https://cdn.example.com/tt1234567/1/2/w780.jpg",
            StatusCode::NOT_FOUND,
            Some("HIT"),
            Some(METAHUB_STALE_404_MIN_AGE_SECS),
            now,
        ),
        None
    );
}

#[test]
fn art_chain_resolution_advances_through_fallbacks_and_retries_primary() {
    use gpui::RenderImage;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let make_img = || {
        Arc::new(RenderImage::new([image::Frame::new(
            image::RgbaImage::new(1, 1),
        )]))
    };

    let empty = String::new();
    let ep = "https://episodes.metahub.space/tt1/1/1/w780.jpg".to_owned();
    let bg = "https://images.metahub.space/background/medium/tt1/img".to_owned();
    let poster = "https://images.metahub.space/poster/medium/tt1/img".to_owned();
    let chain = [
        None,
        Some(&empty),
        Some(&ep),
        Some(&ep),
        Some(&bg),
        Some(&poster),
    ];

    let mut art = ArtCache::new();
    let tier = ArtTier::Thumb;
    assert_eq!(art.next_url_in_chain(&chain, tier), Some(ep.as_str()));
    assert_eq!(art.loaded_url_in_chain(&chain, tier), None);

    art.insert_for_test(ArtKey::new(ep.clone(), tier), ArtEntry::Pending);
    assert_eq!(art.next_url_in_chain(&chain, tier), None);
    assert_eq!(art.loaded_url_in_chain(&chain, tier), None);

    art.insert_for_test(
        ArtKey::new(bg.clone(), tier),
        ArtEntry::Loaded {
            image: make_img(),
            bytes: 4,
        },
    );
    assert_eq!(art.next_url_in_chain(&chain, tier), None);
    assert_eq!(art.loaded_url_in_chain(&chain, tier), Some(bg.as_str()));

    let mut art = ArtCache::new();
    art.insert_for_test(
        ArtKey::new(ep.clone(), tier),
        ArtEntry::Failed {
            at: Instant::now(),
            retry_after: ART_NOT_FOUND_RETRY_COOLDOWN,
        },
    );
    assert_eq!(art.next_url_in_chain(&chain, tier), Some(bg.as_str()));
    assert_eq!(art.loaded_url_in_chain(&chain, tier), None);

    art.insert_for_test(
        ArtKey::new(bg.clone(), tier),
        ArtEntry::Failed {
            at: Instant::now(),
            retry_after: ART_RETRY_COOLDOWN,
        },
    );
    assert_eq!(art.next_url_in_chain(&chain, tier), Some(poster.as_str()));

    art.insert_for_test(
        ArtKey::new(poster.clone(), tier),
        ArtEntry::Loaded {
            image: make_img(),
            bytes: 4,
        },
    );
    assert_eq!(art.next_url_in_chain(&chain, tier), None);
    assert_eq!(art.loaded_url_in_chain(&chain, tier), Some(poster.as_str()));

    art.insert_for_test(
        ArtKey::new(ep.clone(), tier),
        ArtEntry::Failed {
            at: Instant::now() - Duration::from_secs(60),
            retry_after: ART_RETRY_COOLDOWN,
        },
    );
    assert_eq!(art.next_url_in_chain(&chain, tier), Some(ep.as_str()));
    assert_eq!(art.loaded_url_in_chain(&chain, tier), Some(poster.as_str()));

    art.insert_for_test(
        ArtKey::new(ep.clone(), tier),
        ArtEntry::Loaded {
            image: make_img(),
            bytes: 4,
        },
    );
    assert_eq!(art.next_url_in_chain(&chain, tier), None);
    assert_eq!(art.loaded_url_in_chain(&chain, tier), Some(ep.as_str()));
}

#[test]
fn art_downscale_and_png_encoding_cap_dimensions_and_preserve_channels() {
    use gpui::RenderImage;
    use std::sync::Arc;

    assert_eq!(
        scaled_dimensions(1000, 1500, ArtTier::Poster.max_dimensions()),
        Some((360, 540))
    );
    assert_eq!(
        scaled_dimensions(2000, 3000, ArtTier::Poster.max_dimensions()),
        Some((360, 540))
    );
    assert_eq!(
        scaled_dimensions(3840, 2160, ArtTier::Backdrop.max_dimensions()),
        Some((1408, 792))
    );
    assert_eq!(
        scaled_dimensions(300, 450, ArtTier::Poster.max_dimensions()),
        None
    );

    let bgra_pixel = image::Rgba([0x11, 0x22, 0x33, 0xff]);
    let big = Arc::new(RenderImage::new([image::Frame::new(
        image::RgbaImage::from_pixel(1000, 1500, bgra_pixel),
    )]));
    let (downscaled, bytes, was_resized) = downscale_render_image(big, ArtTier::Poster).unwrap();
    assert!(was_resized);
    assert_eq!(downscaled.size(0).width.0, 360);
    assert_eq!(downscaled.size(0).height.0, 540);
    assert_eq!(bytes, 360 * 540 * 4);
    assert_eq!(
        &downscaled.as_bytes(0).unwrap()[..4],
        &[0x11, 0x22, 0x33, 0xff]
    );

    let png_bytes = encode_render_image_as_png(&downscaled).unwrap();
    let decoded_rgba = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png)
        .unwrap()
        .to_rgba8();
    assert_eq!(decoded_rgba.dimensions(), (360, 540));
    assert_eq!(decoded_rgba.get_pixel(0, 0).0, [0x33, 0x22, 0x11, 0xff]);
}

#[test]
fn art_cache_evicts_lru_by_byte_budget_and_pins_current_frame() {
    use gpui::RenderImage;
    use std::sync::Arc;

    let make_img = || {
        Arc::new(RenderImage::new([image::Frame::new(
            image::RgbaImage::new(1, 1),
        )]))
    };

    let mut cache = ArtCache::with_limits(200, 10, 64);
    let mut stale = Vec::new();

    cache.begin_frame();
    for i in 0..2 {
        let key = ArtKey::new(format!("https://img.test/{i}.jpg"), ArtTier::Poster);
        cache.receive(
            key,
            ArtFetchResult::Loaded {
                image: make_img(),
                bytes: 100,
            },
            &mut stale,
        );
    }
    assert_eq!(cache.loaded_bytes(), 200);
    assert!(stale.is_empty());

    cache.begin_frame();
    assert!(
        cache
            .loaded("https://img.test/0.jpg", ArtTier::Poster)
            .is_some()
    );
    cache.receive(
        ArtKey::new("https://img.test/2.jpg", ArtTier::Poster),
        ArtFetchResult::Loaded {
            image: make_img(),
            bytes: 100,
        },
        &mut stale,
    );
    assert_eq!(cache.loaded_bytes(), 200);
    assert_eq!(stale.len(), 1);
    assert!(
        cache
            .loaded("https://img.test/0.jpg", ArtTier::Poster)
            .is_some()
    );
    assert!(
        cache
            .loaded("https://img.test/1.jpg", ArtTier::Poster)
            .is_none()
    );
    assert!(
        cache
            .loaded("https://img.test/2.jpg", ArtTier::Poster)
            .is_some()
    );

    cache.begin_frame();
    assert!(
        cache
            .loaded("https://img.test/0.jpg", ArtTier::Poster)
            .is_some()
    );
    assert!(
        cache
            .loaded("https://img.test/2.jpg", ArtTier::Poster)
            .is_some()
    );
    cache.receive(
        ArtKey::new("https://img.test/3.jpg", ArtTier::Poster),
        ArtFetchResult::Loaded {
            image: make_img(),
            bytes: 100,
        },
        &mut stale,
    );
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.loaded_bytes(), 300);
}

#[test]
fn enrich_stored_meta_updates_library_and_history_preserving_entry_state() {
    use crate::addon::Video;
    use crate::store::SavedStream;

    let slim = Meta {
        id: "tt777".into(),
        kind: "series".into(),
        name: "Show".into(),
        ..Default::default()
    };
    let other_kind = Meta {
        id: "tt777".into(),
        kind: "movie".into(),
        name: "Movie".into(),
        ..Default::default()
    };
    let fresh = Meta {
        id: "tt777".into(),
        kind: "series".into(),
        name: "Show".into(),
        background: Some("https://images.metahub.space/background/medium/tt777/img".into()),
        poster: Some("https://images.metahub.space/poster/medium/tt777/img".into()),
        videos: vec![Video {
            id: "tt777:1:3".into(),
            title: "Episode 3".into(),
            season: 1,
            episode: 3,
            thumbnail: Some("https://episodes.metahub.space/tt777/1/3/w780.jpg".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let saved_stream = SavedStream {
        source: crate::addon::StreamSource::Direct(
            url::Url::parse("https://cdn.example.com/ep3.mkv").unwrap(),
        ),
        name: "1080p".into(),
        description: String::new(),
        label: "Show S01E03".into(),
        binge_group: Some("group-1".into()),
        headers: Default::default(),
        provider_url: None,
    };

    let mut data = Data {
        active: store::ProfilePayload {
            history: vec![
                Entry {
                    meta: slim.clone(),
                    video_id: "tt777:1:3".into(),
                    position: 412.5,
                    duration: 2800.0,
                    watched: false,
                    times_watched: 2,
                    watch_periods: None,
                    last_stream: Some(saved_stream.clone()),
                    updated_at: 1_700_000_123,
                },
                Entry {
                    meta: other_kind.clone(),
                    video_id: "tt777".into(),
                    position: 100.0,
                    duration: 5000.0,
                    watched: false,
                    times_watched: 0,
                    watch_periods: None,
                    last_stream: None,
                    updated_at: 1_700_000_000,
                },
            ],
            ..Default::default()
        },
        ..Default::default()
    };
    data.add_to_list(crate::store::LIST_FOLLOWING, slim, 1_700_000_000);
    data.add_to_list(
        crate::store::LIST_WATCH_LATER,
        other_kind.clone(),
        1_700_000_001,
    );

    assert!(enrich_stored_meta(&mut data, &fresh));
    assert_eq!(data.saved_meta("series", "tt777"), Some(&fresh));
    assert_eq!(data.saved_meta("movie", "tt777"), Some(&other_kind));
    assert!(data.history[0].meta == fresh);
    assert_eq!(data.history[0].video_id, "tt777:1:3");
    assert_eq!(data.history[0].position, 412.5);
    assert_eq!(data.history[0].duration, 2800.0);
    assert!(!data.history[0].watched);
    assert_eq!(data.history[0].times_watched, 2);
    assert_eq!(data.history[0].last_stream, Some(saved_stream));
    assert_eq!(data.history[0].updated_at, 1_700_000_123);
    assert!(data.history[1].meta == other_kind);
    assert!(!enrich_stored_meta(&mut data, &fresh));
}

#[test]
fn entry_needs_watched_meta_hydration_covers_all_cases() {
    use std::path::PathBuf;

    let make_entry = |meta: Meta, watched: bool| Entry {
        video_id: meta.id.clone(),
        meta,
        position: 0.0,
        duration: 1800.0,
        watched,
        times_watched: 1,
        watch_periods: None,
        last_stream: None,
        updated_at: 100,
    };

    let local_entry = make_entry(
        Meta {
            id: "local-1".into(),
            kind: "local".into(),
            local: Some(PathBuf::from("/tmp/movie.mkv")),
            ..Default::default()
        },
        true,
    );
    assert!(!entry_needs_watched_meta_hydration(&local_entry, false));

    let unwatched_slim = make_entry(
        Meta {
            id: "tt1".into(),
            kind: "movie".into(),
            ..Default::default()
        },
        false,
    );
    assert!(!entry_needs_watched_meta_hydration(&unwatched_slim, false));

    let missing_poster = make_entry(
        Meta {
            id: "tt2".into(),
            kind: "movie".into(),
            name: "Movie".into(),
            ..Default::default()
        },
        true,
    );
    assert!(entry_needs_watched_meta_hydration(&missing_poster, false));

    let empty_name = make_entry(
        Meta {
            id: "tt3".into(),
            kind: "movie".into(),
            name: "   ".into(),
            poster: Some("https://img.example/p.jpg".into()),
            ..Default::default()
        },
        true,
    );
    assert!(entry_needs_watched_meta_hydration(&empty_name, false));

    let slim_series = make_entry(
        Meta {
            id: "tt4".into(),
            kind: "series".into(),
            name: "Show".into(),
            poster: Some("https://img.example/s.jpg".into()),
            ..Default::default()
        },
        true,
    );
    assert!(entry_needs_watched_meta_hydration(&slim_series, false));
    assert!(!entry_needs_watched_meta_hydration(&slim_series, true));

    let complete_movie = make_entry(
        Meta {
            id: "tt5".into(),
            kind: "movie".into(),
            name: "Complete".into(),
            poster: Some("https://img.example/c.jpg".into()),
            ..Default::default()
        },
        true,
    );
    assert!(!entry_needs_watched_meta_hydration(&complete_movie, false));
}

#[test]
fn entry_needs_continue_watching_meta_hydration_covers_all_cases() {
    use crate::addon::Video;
    use std::path::PathBuf;

    let make_entry = |meta: Meta, video_id: &str, watched: bool| Entry {
        meta,
        video_id: video_id.into(),
        position: 60.0,
        duration: 1800.0,
        watched,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 100,
    };

    let watched_slim = make_entry(
        Meta {
            id: "tt1".into(),
            kind: "series".into(),
            ..Default::default()
        },
        "tt1:1:1",
        true,
    );
    assert!(!entry_needs_continue_watching_meta_hydration(&watched_slim));

    let local_entry = make_entry(
        Meta {
            id: "local-1".into(),
            kind: "local".into(),
            local: Some(PathBuf::from("/tmp/ep.mkv")),
            ..Default::default()
        },
        "local-1",
        false,
    );
    assert!(!entry_needs_continue_watching_meta_hydration(&local_entry));

    let movie_no_bg = make_entry(
        Meta {
            id: "tt2".into(),
            kind: "movie".into(),
            ..Default::default()
        },
        "tt2",
        false,
    );
    assert!(entry_needs_continue_watching_meta_hydration(&movie_no_bg));

    let movie_with_bg = make_entry(
        Meta {
            id: "tt2".into(),
            kind: "movie".into(),
            background: Some("https://images.metahub.space/background/medium/tt2/img".into()),
            ..Default::default()
        },
        "tt2",
        false,
    );
    assert!(!entry_needs_continue_watching_meta_hydration(
        &movie_with_bg
    ));

    let series_missing_video = make_entry(
        Meta {
            id: "tt3".into(),
            kind: "series".into(),
            background: Some("https://images.metahub.space/background/medium/tt3/img".into()),
            ..Default::default()
        },
        "tt3:1:2",
        false,
    );
    assert!(entry_needs_continue_watching_meta_hydration(
        &series_missing_video
    ));

    let series_video_without_thumb = make_entry(
        Meta {
            id: "tt3".into(),
            kind: "series".into(),
            background: Some("https://images.metahub.space/background/medium/tt3/img".into()),
            videos: vec![Video {
                id: "tt3:1:2".into(),
                season: 1,
                episode: 2,
                thumbnail: None,
                ..Default::default()
            }],
            ..Default::default()
        },
        "tt3:1:2",
        false,
    );
    assert!(entry_needs_continue_watching_meta_hydration(
        &series_video_without_thumb
    ));

    let series_complete = make_entry(
        Meta {
            id: "tt3".into(),
            kind: "series".into(),
            background: Some("https://images.metahub.space/background/medium/tt3/img".into()),
            videos: vec![Video {
                id: "tt3:1:2".into(),
                season: 1,
                episode: 2,
                thumbnail: Some("https://episodes.metahub.space/tt3/1/2/w780.jpg".into()),
                ..Default::default()
            }],
            ..Default::default()
        },
        "tt3:1:2",
        false,
    );
    assert!(!entry_needs_continue_watching_meta_hydration(
        &series_complete
    ));

    let episodic_by_video_id = make_entry(
        Meta {
            id: "tt4".into(),
            kind: "movie".into(),
            background: Some("https://images.metahub.space/background/medium/tt4/img".into()),
            ..Default::default()
        },
        "tt4:1:1",
        false,
    );
    assert!(entry_needs_continue_watching_meta_hydration(
        &episodic_by_video_id
    ));

    assert!(is_richer_meta_for_entry(
        &series_complete.meta,
        &series_video_without_thumb
    ));
    assert!(!is_richer_meta_for_entry(
        &series_missing_video.meta,
        &series_video_without_thumb
    ));
}
