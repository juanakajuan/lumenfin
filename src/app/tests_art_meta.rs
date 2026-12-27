use super::{
    ART_CACHE_MAX_BYTES, ART_NOT_FOUND_RETRY_COOLDOWN, ART_RETRY_COOLDOWN, ArtBucket, ArtCache,
    ArtDiskCache, ArtEntry, ArtFetchResult, ArtKey, ArtQueue, CalendarCache,
    METAHUB_CACHE_BUST_BUCKET_SECS, METAHUB_STALE_404_MIN_AGE_SECS, WatchStatsCache,
    art_host_key, decode_and_downscale_bytes, enrich_stored_meta, enrich_stored_metas_batch,
    entry_needs_continue_watching_meta_hydration, entry_needs_watched_meta_hydration,
    fit_dimensions, is_richer_meta_for_entry, loaded_art_url_in_chain,
    metahub_stale_404_retry_url, next_art_url_in_chain, render_image_bytes,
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
    use std::cell::Cell;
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
    let bucket = ArtBucket::LandscapeThumb;

    let mut art = ArtCache::with_default_budget();
    assert_eq!(
        next_art_url_in_chain(&art, &chain, bucket, 1),
        Some(ep.as_str())
    );
    assert_eq!(loaded_art_url_in_chain(&art, &chain, bucket), None);

    art.insert_entry_for_test(
        ArtKey::new(ep.clone(), bucket),
        ArtEntry::Pending {
            generation: 1,
            last_used: Cell::new(1),
        },
    );
    assert_eq!(next_art_url_in_chain(&art, &chain, bucket, 1), None);
    assert_eq!(loaded_art_url_in_chain(&art, &chain, bucket), None);
    assert_eq!(
        next_art_url_in_chain(&art, &chain, bucket, 2),
        Some(ep.as_str())
    );

    art.insert_entry_for_test(
        ArtKey::new(bg.clone(), bucket),
        ArtEntry::Loaded {
            image: make_img(),
            bytes: 4,
            last_used: Cell::new(2),
        },
    );
    assert_eq!(next_art_url_in_chain(&art, &chain, bucket, 1), None);
    assert_eq!(
        loaded_art_url_in_chain(&art, &chain, bucket),
        Some(bg.as_str())
    );

    art.remove_for_test(&ArtKey::new(bg.clone(), bucket));
    art.insert_entry_for_test(
        ArtKey::new(ep.clone(), bucket),
        ArtEntry::Failed {
            at: Instant::now(),
            retry_after: ART_NOT_FOUND_RETRY_COOLDOWN,
            last_used: Cell::new(3),
        },
    );
    assert_eq!(
        next_art_url_in_chain(&art, &chain, bucket, 1),
        Some(bg.as_str())
    );
    assert_eq!(loaded_art_url_in_chain(&art, &chain, bucket), None);

    art.insert_entry_for_test(
        ArtKey::new(bg.clone(), bucket),
        ArtEntry::Failed {
            at: Instant::now(),
            retry_after: ART_RETRY_COOLDOWN,
            last_used: Cell::new(4),
        },
    );
    assert_eq!(
        next_art_url_in_chain(&art, &chain, bucket, 1),
        Some(poster.as_str())
    );

    art.insert_entry_for_test(
        ArtKey::new(poster.clone(), bucket),
        ArtEntry::Loaded {
            image: make_img(),
            bytes: 4,
            last_used: Cell::new(5),
        },
    );
    assert_eq!(next_art_url_in_chain(&art, &chain, bucket, 1), None);
    assert_eq!(
        loaded_art_url_in_chain(&art, &chain, bucket),
        Some(poster.as_str())
    );

    art.insert_entry_for_test(
        ArtKey::new(ep.clone(), bucket),
        ArtEntry::Failed {
            at: Instant::now() - Duration::from_secs(60),
            retry_after: ART_RETRY_COOLDOWN,
            last_used: Cell::new(6),
        },
    );
    assert_eq!(
        next_art_url_in_chain(&art, &chain, bucket, 1),
        Some(ep.as_str())
    );
    assert_eq!(
        loaded_art_url_in_chain(&art, &chain, bucket),
        Some(poster.as_str())
    );

    art.insert_entry_for_test(
        ArtKey::new(ep.clone(), bucket),
        ArtEntry::Loaded {
            image: make_img(),
            bytes: 4,
            last_used: Cell::new(7),
        },
    );
    assert_eq!(next_art_url_in_chain(&art, &chain, bucket, 1), None);
    assert_eq!(
        loaded_art_url_in_chain(&art, &chain, bucket),
        Some(ep.as_str())
    );
}

fn encode_test_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    use image::{
        ExtendedColorType, ImageEncoder,
        codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder},
    };
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        pixels.extend_from_slice(&rgba);
    }
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, PngFilterType::NoFilter)
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .unwrap();
    out
}

#[test]
fn fit_dimensions_downscales_preserving_aspect_and_never_upscales() {
    assert_eq!(fit_dimensions(1000, 1500, 360, 540), (360, 540));
    assert_eq!(fit_dimensions(3840, 2160, 360, 540), (360, 203));
    assert_eq!(fit_dimensions(3840, 2160, 520, 340), (520, 293));
    assert_eq!(fit_dimensions(3840, 2160, 1920, 1080), (1920, 1080));
    assert_eq!(fit_dimensions(200, 300, 360, 540), (200, 300));
    assert_eq!(fit_dimensions(10000, 10, 360, 540), (360, 1));
    assert_eq!(fit_dimensions(0, 100, 360, 540), (0, 100));
}

#[test]
fn decode_and_downscale_reduces_4k_and_preserves_bgra_colors_through_disk_roundtrip() {
    use gpui::SvgRenderer;
    use std::sync::Arc;

    let svg = SvgRenderer::new(Arc::new(()));
    let raw_png = encode_test_png(1000, 1500, [0x12, 0x34, 0x56, 0xFF]);
    let (img, disk_bytes) =
        decode_and_downscale_bytes(raw_png, ArtBucket::Poster, &svg).expect("decode poster");
    let size = img.size(0);
    assert_eq!((i32::from(size.width), i32::from(size.height)), (360, 540));
    assert_eq!(render_image_bytes(&img), 360 * 540 * 4);
    let px = &img.as_bytes(0).unwrap()[0..4];
    assert_eq!(px, &[0x56, 0x34, 0x12, 0xFF]);

    let tmp = tempfile::tempdir().unwrap();
    let disk = ArtDiskCache::new(tmp.path().to_path_buf(), 8 * 1024 * 1024);
    let key = ArtKey::new("https://cdn.example.test/poster.png", ArtBucket::Poster);
    let encoded = disk_bytes.expect("encoded disk bytes");
    assert!(disk.store_bytes(&key, &encoded));

    let reloaded = disk
        .load_decoded(&key, &svg)
        .expect("reload from disk cache");
    let reloaded_size = reloaded.size(0);
    assert_eq!(
        (
            i32::from(reloaded_size.width),
            i32::from(reloaded_size.height)
        ),
        (360, 540)
    );
    let reloaded_px = &reloaded.as_bytes(0).unwrap()[0..4];
    assert_eq!(reloaded_px, &[0x56, 0x34, 0x12, 0xFF]);
}

#[test]
fn art_cache_byte_budget_lru_protects_recently_used_visible_entries() {
    use gpui::RenderImage;
    use std::sync::Arc;

    let make_sized = |w: u32, h: u32| {
        Arc::new(RenderImage::new([image::Frame::new(
            image::RgbaImage::new(w, h),
        )]))
    };

    let mut cache = ArtCache::new(100 * 100 * 4 * 2, 10);
    let mut stale = Vec::new();
    let k1 = ArtKey::new("https://cdn.example.test/1.png", ArtBucket::Poster);
    let k2 = ArtKey::new("https://cdn.example.test/2.png", ArtBucket::Poster);
    let k3 = ArtKey::new("https://cdn.example.test/3.png", ArtBucket::Poster);

    cache.insert_result(k1.clone(), ArtFetchResult::Loaded(make_sized(100, 100)), &mut stale);
    cache.insert_result(k2.clone(), ArtFetchResult::Loaded(make_sized(100, 100)), &mut stale);
    assert!(stale.is_empty());
    assert_eq!(cache.loaded_bytes(), 100 * 100 * 4 * 2);

    assert!(cache.get_loaded(&k1.url, ArtBucket::Poster).is_some());

    cache.insert_result(k3.clone(), ArtFetchResult::Loaded(make_sized(100, 100)), &mut stale);
    assert_eq!(stale.len(), 1);
    assert!(cache.loaded_bytes() <= 100 * 100 * 4 * 2);
    assert!(cache.get_loaded(&k1.url, ArtBucket::Poster).is_some());
    assert!(cache.get_loaded(&k3.url, ArtBucket::Poster).is_some());
    assert!(cache.get_loaded(&k2.url, ArtBucket::Poster).is_none());

    cache.clear(&mut stale);
    assert_eq!(cache.loaded_bytes(), 0);
    assert!(cache.is_empty());
    assert_eq!(stale.len(), 3);
}

#[test]
fn art_disk_cache_handles_hit_miss_corruption_buckets_and_lru_cap() {
    use gpui::SvgRenderer;
    use std::fs;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    let svg = SvgRenderer::new(Arc::new(()));
    let tmp = tempfile::tempdir().unwrap();
    let png = encode_test_png(32, 32, [0xAA, 0xBB, 0xCC, 0xFF]);
    let cap = (png.len() as u64) * 2 + 16;
    let disk = ArtDiskCache::new(tmp.path().to_path_buf(), cap);

    let k1 = ArtKey::new("https://cdn.example.test/a.png", ArtBucket::Poster);
    let k1_hero = ArtKey::new("https://cdn.example.test/a.png", ArtBucket::Hero);
    let k2 = ArtKey::new("https://cdn.example.test/b.png", ArtBucket::Poster);
    let k3 = ArtKey::new("https://cdn.example.test/c.png", ArtBucket::Poster);

    assert!(disk.load_decoded(&k1, &svg).is_none());
    assert_ne!(disk.key_path(&k1), disk.key_path(&k1_hero));

    assert!(disk.store_bytes(&k1, &png));
    assert!(disk.store_bytes(&k2, &png));
    assert!(disk.load_decoded(&k1, &svg).is_some());
    assert!(!fs::read_dir(tmp.path())
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with(".tmp-")));

    let corrupt_path = disk.key_path(&k1_hero);
    fs::write(&corrupt_path, b"not-a-valid-image").unwrap();
    assert!(disk.load_decoded(&k1_hero, &svg).is_none());
    assert!(!corrupt_path.exists());

    let old_time = SystemTime::now() - Duration::from_secs(120);
    fs::OpenOptions::new()
        .write(true)
        .open(disk.key_path(&k2))
        .unwrap()
        .set_modified(old_time)
        .unwrap();
    let newer_time = SystemTime::now() - Duration::from_secs(30);
    fs::OpenOptions::new()
        .write(true)
        .open(disk.key_path(&k1))
        .unwrap()
        .set_modified(newer_time)
        .unwrap();

    assert!(disk.store_bytes(&k3, &png));
    disk.prune_if_needed();
    assert!(!disk.key_path(&k2).exists());
    assert!(disk.key_path(&k3).exists());

    let invalid_file = tmp.path().join("not-a-dir");
    fs::write(&invalid_file, b"x").unwrap();
    let broken_disk = ArtDiskCache::new(invalid_file, cap);
    assert!(!broken_disk.store_bytes(&k1, &png));
    assert!(broken_disk.load_decoded(&k1, &svg).is_none());
}

#[test]
fn art_queue_enforces_per_host_cap_distinct_ports_and_generation_cancel() {
    let queue = ArtQueue::new(64);
    assert_ne!(
        art_host_key("http://127.0.0.1:10001/a.png"),
        art_host_key("http://127.0.0.1:10002/a.png")
    );

    for i in 0..8 {
        assert!(queue.enqueue(
            ArtKey::new(format!("http://127.0.0.1:10001/hung-{i}.png"), ArtBucket::Poster),
            0,
        ));
    }
    for i in 0..5 {
        assert!(queue.enqueue(
            ArtKey::new(format!("http://127.0.0.1:10002/ok-{i}.png"), ArtBucket::Poster),
            0,
        ));
    }

    let mut popped_hung = 0usize;
    let mut popped_ok = 0usize;
    for _ in 0..8 {
        let req = queue.try_pop_now().expect("pop worker slot");
        if req.host == "127.0.0.1:10001" {
            popped_hung += 1;
        } else if req.host == "127.0.0.1:10002" {
            popped_ok += 1;
        }
    }
    assert_eq!(popped_hung, 4);
    assert_eq!(popped_ok, 4);

    assert!(queue.try_pop_now().is_none());

    queue.finish_request("127.0.0.1:10002", true);
    let next_ok = queue.try_pop_now().expect("healthy host advances");
    assert_eq!(next_ok.host, "127.0.0.1:10002");

    queue.set_generation(1);
    assert!(queue.try_pop_now().is_none());
    assert!(!queue.enqueue(
        ArtKey::new("http://127.0.0.1:10002/stale.png", ArtBucket::Poster),
        0,
    ));
    assert!(queue.enqueue(
        ArtKey::new("http://127.0.0.1:10002/fresh.png", ArtBucket::Poster),
        1,
    ));
    let fresh = queue.try_pop_now().expect("fresh generation request");
    assert_eq!(fresh.generation, 1);
}

#[test]
fn art_queue_persistent_prefetch_survives_generation_bump() {
    let queue = ArtQueue::new(16);
    assert!(queue.enqueue(
        ArtKey::new("http://127.0.0.1:10001/normal.png", ArtBucket::Poster),
        0,
    ));
    assert!(queue.enqueue_prefetch(
        ArtKey::new("http://127.0.0.1:10001/prefetch.png", ArtBucket::Poster),
        0,
    ));

    queue.set_generation(1);
    let popped = queue.try_pop_now().expect("persistent request survives");
    assert_eq!(popped.key.url, "http://127.0.0.1:10001/prefetch.png");
    assert!(popped.persistent);
    assert!(queue.try_pop_now().is_none());
}

#[test]
fn virtual_grid_zero_thrash_invariant_keeps_visible_window_within_art_budget() {
    use crate::ui::{GridLayout, VirtualGridSlice};

    let layout_1080 = GridLayout::compute(1280.0 - 56.0, 162.0, 16.0, 2, 24, 110.0);
    let card_h = layout_1080.card_width * 1.464 + 8.0 + 38.0;
    let slice = VirtualGridSlice::compute(601, layout_1080.cols, card_h, 16.0, 0.0, 744.0, 2);
    let requested = slice.end_index - slice.start_index;
    let max_poster_bytes = 360 * 540 * 4;
    let budget_posters = ART_CACHE_MAX_BYTES / max_poster_bytes;
    assert!(requested > 0 && requested < 60);
    assert!(
        requested < budget_posters,
        "visible window ({requested}) must fit within poster cache budget ({budget_posters})"
    );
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
        active: std::sync::Arc::new(store::ProfilePayload {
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
        }),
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
    assert_eq!(data.history[0].meta, fresh.slim_for_history());
    assert!(data.history[0].meta.videos.is_empty());
    assert_eq!(data.resolve_entry_meta(&data.history[0]), &fresh);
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
    assert!(!entry_needs_continue_watching_meta_hydration(
        &watched_slim,
        None
    ));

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
    assert!(!entry_needs_continue_watching_meta_hydration(
        &local_entry,
        None
    ));

    let movie_no_bg = make_entry(
        Meta {
            id: "tt2".into(),
            kind: "movie".into(),
            ..Default::default()
        },
        "tt2",
        false,
    );
    assert!(entry_needs_continue_watching_meta_hydration(
        &movie_no_bg,
        None
    ));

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
        &movie_with_bg,
        None
    ));
    assert!(!entry_needs_continue_watching_meta_hydration(
        &movie_no_bg,
        Some(&movie_with_bg.meta)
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
        &series_missing_video,
        None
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
        &series_video_without_thumb,
        None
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
        &series_complete,
        None
    ));
    assert!(!entry_needs_continue_watching_meta_hydration(
        &series_missing_video,
        Some(&series_complete.meta)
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
        &episodic_by_video_id,
        None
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

#[test]
fn enrich_stored_metas_batch_updates_multiple_titles_in_one_pass() {
    let mut data = Data::default();
    let slim_a = Meta {
        id: "tt_a".into(),
        kind: "movie".into(),
        name: "A".into(),
        ..Default::default()
    };
    let slim_b = Meta {
        id: "tt_b".into(),
        kind: "series".into(),
        name: "B".into(),
        ..Default::default()
    };
    data.record(Entry {
        meta: slim_a,
        video_id: "tt_a".into(),
        position: 50.0,
        duration: 1000.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 100,
    });
    data.record(Entry {
        meta: slim_b,
        video_id: "tt_b:1:1".into(),
        position: 50.0,
        duration: 1000.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 200,
    });
    let rich_a = Meta {
        id: "tt_a".into(),
        kind: "movie".into(),
        name: "A".into(),
        background: Some("https://img.example/a-bg.jpg".into()),
        ..Default::default()
    };
    let rich_b = Meta {
        id: "tt_b".into(),
        kind: "series".into(),
        name: "B".into(),
        background: Some("https://img.example/b-bg.jpg".into()),
        ..Default::default()
    };
    assert!(enrich_stored_metas_batch(
        &mut data,
        &[rich_a.clone(), rich_b.clone()]
    ));
    assert_eq!(
        data.history_entry("movie", "tt_a")
            .and_then(|e| e.meta.background.as_deref()),
        Some("https://img.example/a-bg.jpg")
    );
    assert_eq!(
        data.history_entry("series", "tt_b:1:1")
            .and_then(|e| e.meta.background.as_deref()),
        Some("https://img.example/b-bg.jpg")
    );
    assert!(!enrich_stored_metas_batch(&mut data, &[rich_a, rich_b]));
}

#[test]
fn watch_stats_and_calendar_caches_hit_and_invalidate_on_mutations() {
    use crate::{addon::Video, profiles::ProfileAvatarColor};
    use chrono::{Local, NaiveDate, TimeZone};
    use std::sync::Arc;

    let mut data = Data::default();
    let show = Meta {
        id: "tt_cache".into(),
        kind: "series".into(),
        name: "Cached Show".into(),
        videos: vec![Video {
            id: "tt_cache:1:1".into(),
            title: "Pilot".into(),
            season: 1,
            episode: 1,
            released: Some("2026-06-15".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    data.add_to_list(store::LIST_FOLLOWING, show.clone(), 1_000);
    data.record(Entry {
        meta: show,
        video_id: "tt_cache:1:1".into(),
        position: 0.0,
        duration: 1800.0,
        watched: true,
        times_watched: 1,
        watch_periods: None,
        last_stream: None,
        updated_at: 2_000,
    });

    let now_day1 = Local
        .with_ymd_and_hms(2026, 6, 15, 12, 0, 0)
        .single()
        .unwrap();
    let now_day2 = Local
        .with_ymd_and_hms(2026, 6, 16, 12, 0, 0)
        .single()
        .unwrap();

    let mut ws_slot = None;
    let ws1 = WatchStatsCache::get_or_build(
        &mut ws_slot,
        &data,
        now_day1,
        store::WatchSort::MostRewatched,
    );
    let ws2 = WatchStatsCache::get_or_build(
        &mut ws_slot,
        &data,
        now_day1,
        store::WatchSort::MostRewatched,
    );
    assert!(Arc::ptr_eq(&ws1, &ws2));

    let ws_sort = WatchStatsCache::get_or_build(
        &mut ws_slot,
        &data,
        now_day1,
        store::WatchSort::MostTimeWatched,
    );
    assert!(!Arc::ptr_eq(&ws1, &ws_sort));

    let ws_day2 = WatchStatsCache::get_or_build(
        &mut ws_slot,
        &data,
        now_day2,
        store::WatchSort::MostTimeWatched,
    );
    assert!(!Arc::ptr_eq(&ws_sort, &ws_day2));

    let mut cal_slot = None;
    let d1 = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
    let d2 = NaiveDate::from_ymd_opt(2026, 6, 16).unwrap();
    let c1 = CalendarCache::get_or_build(&mut cal_slot, &data, 2026, 6, d1);
    let c2 = CalendarCache::get_or_build(&mut cal_slot, &data, 2026, 6, d1);
    assert!(Arc::ptr_eq(&c1, &c2));
    assert_eq!(c1.episodes_by_day[&15].len(), 1);

    let c_month = CalendarCache::get_or_build(&mut cal_slot, &data, 2026, 7, d1);
    assert!(!Arc::ptr_eq(&c1, &c_month));

    let c_back = CalendarCache::get_or_build(&mut cal_slot, &data, 2026, 6, d2);
    assert!(!Arc::ptr_eq(&c_month, &c_back));

    let guest = data
        .create_profile("Guest", ProfileAvatarColor::Ocean, false)
        .unwrap();
    data.switch_profile(&guest.id).unwrap();

    let ws_guest = WatchStatsCache::get_or_build(
        &mut ws_slot,
        &data,
        now_day2,
        store::WatchSort::MostTimeWatched,
    );
    assert!(!Arc::ptr_eq(&ws_day2, &ws_guest));
    assert!(ws_guest.titles.is_empty());

    let c_guest = CalendarCache::get_or_build(&mut cal_slot, &data, 2026, 6, d2);
    assert!(!Arc::ptr_eq(&c_back, &c_guest));
    assert!(!c_guest.has_library_series);
}

#[test]
fn visible_art_precedes_prefetch_even_when_background_slots_are_full() {
    let queue = ArtQueue::new(4);
    let key = |id| ArtKey::new(format!("https://example.org/{id}"), ArtBucket::Poster);
    for i in 0..3 {
        assert!(queue.enqueue_prefetch(key(i), 0));
    }
    assert!(!queue.enqueue_prefetch(key(3), 0));
    assert!(queue.enqueue(key(4), 0));
    assert_eq!(queue.try_pop_now().unwrap().key, key(4));
    queue.set_generation(1);
    assert!(queue.enqueue(key(2), 1));
    assert_eq!(queue.try_pop_now().unwrap().key, key(2));
}
