use super::{
    ActivePlaybackTeardown, DropCounts, FrameMetrics, PLAYBACK_CHECKPOINT_INTERVAL_SECS,
    PLAYER_OVERLAY_IDLE_TIMEOUT, PendingEpisodeTransition, PipCorner, PlaybackProgressSaveCheck,
    PlayerMenu, PlayerOverlayIdle, apply_playback_state, compute_pip_video_geometry_from_dims,
    should_pause_for_window_visibility, should_save_playback_progress,
};
use crate::{
    addon::{Meta, Subtitle},
    player, skip_segments,
    store::{self, Data},
};
use gpui::WindowVisibility;
use std::time::{Duration, Instant};

#[test]
fn timeout_is_three_seconds() {
    assert_eq!(PLAYER_OVERLAY_IDLE_TIMEOUT, Duration::from_secs(3));
}

#[test]
fn wake_reveals_overlay_and_arms_timer_once() {
    let mut idle = PlayerOverlayIdle::default();
    assert!(!idle.is_hidden());
    assert_eq!(idle.take_timer_to_arm(false), None);

    idle.wake();
    assert!(!idle.is_hidden());
    let seq = idle.take_timer_to_arm(false);
    assert!(seq.is_some());
    assert_eq!(idle.take_timer_to_arm(false), None);

    let seq = seq.unwrap();
    assert!(idle.try_hide(seq, true, false, false));
    assert!(idle.is_hidden());
    assert_eq!(idle.take_timer_to_arm(false), None);

    idle.wake();
    assert!(!idle.is_hidden());
    let next_seq = idle.take_timer_to_arm(false);
    assert!(next_seq.is_some());
    assert_ne!(next_seq, Some(seq));
}

#[test]
fn try_hide_requires_matching_seq_embedded_playback_and_closed_menu() {
    let mut idle = PlayerOverlayIdle::default();
    idle.wake();
    let seq = idle.take_timer_to_arm(false).unwrap();

    assert!(!idle.try_hide(seq, false, false, false));
    assert!(!idle.is_hidden());

    assert!(!idle.try_hide(seq, true, true, false));
    assert!(!idle.is_hidden());

    assert!(!idle.try_hide(seq.wrapping_add(1), true, false, false));
    assert!(!idle.is_hidden());

    assert!(idle.try_hide(seq, true, false, false));
    assert!(idle.is_hidden());

    assert!(!idle.try_hide(seq, true, false, false));
    assert!(idle.is_hidden());
}

#[test]
fn stale_timer_does_not_hide_after_mouse_move() {
    let mut idle = PlayerOverlayIdle::default();
    idle.wake();
    let first_seq = idle.take_timer_to_arm(false).unwrap();

    assert!(idle.on_mouse_move((120.0, 200.0)));
    let second_seq = idle.take_timer_to_arm(false).unwrap();
    assert_ne!(first_seq, second_seq);

    assert!(!idle.try_hide(first_seq, true, false, false));
    assert!(!idle.is_hidden());

    assert!(idle.try_hide(second_seq, true, false, false));
    assert!(idle.is_hidden());
}

#[test]
fn mouse_move_ignores_subpixel_jitter_and_wakes_on_real_motion() {
    let mut idle = PlayerOverlayIdle::default();
    assert!(idle.on_mouse_move((300.0, 400.0)));
    let seq = idle.take_timer_to_arm(false).unwrap();
    assert!(idle.try_hide(seq, true, false, false));
    assert!(idle.is_hidden());

    assert!(!idle.on_mouse_move((300.0, 400.0)));
    assert!(idle.is_hidden());

    assert!(!idle.on_mouse_move((300.6, 400.7)));
    assert!(idle.is_hidden());

    assert!(idle.on_mouse_move((301.0, 400.0)));
    assert!(!idle.is_hidden());
    assert!(idle.take_timer_to_arm(false).is_some());
}

#[test]
fn seed_mouse_pos_blocks_synthetic_same_coordinate_move_after_hide() {
    let mut idle = PlayerOverlayIdle::default();
    idle.reset();
    idle.wake();
    idle.seed_mouse_pos((500.0, 350.0));
    let seq = idle.take_timer_to_arm(false).unwrap();
    assert!(idle.try_hide(seq, true, false, false));
    assert!(idle.is_hidden());

    assert!(!idle.on_mouse_move((500.0, 350.0)));
    assert!(idle.is_hidden());

    assert!(idle.on_mouse_move((501.5, 350.0)));
    assert!(!idle.is_hidden());
}

#[test]
fn open_menu_defers_hiding_and_rearms_when_closed() {
    let mut idle = PlayerOverlayIdle::default();
    idle.wake();
    assert_eq!(idle.take_timer_to_arm(true), None);

    let seq = idle.take_timer_to_arm(false).unwrap();
    assert!(!idle.try_hide(seq, true, false, true));
    assert!(!idle.is_hidden());

    assert_eq!(idle.take_timer_to_arm(true), None);
    let rearmed = idle.take_timer_to_arm(false);
    assert_eq!(rearmed, Some(seq));
    assert_eq!(idle.take_timer_to_arm(false), None);

    assert!(idle.try_hide(seq, true, false, false));
    assert!(idle.is_hidden());
}

#[test]
fn reset_clears_hidden_state_and_invalidates_prior_timers() {
    let mut idle = PlayerOverlayIdle::default();
    assert!(idle.on_mouse_move((50.0, 60.0)));
    let seq = idle.take_timer_to_arm(false).unwrap();
    assert!(idle.try_hide(seq, true, false, false));
    assert!(idle.is_hidden());

    idle.reset();
    assert!(!idle.is_hidden());
    assert_eq!(idle.take_timer_to_arm(false), None);
    assert!(!idle.try_hide(seq, true, false, false));
    assert!(!idle.is_hidden());

    assert!(idle.on_mouse_move((50.0, 60.0)));
    let next_seq = idle.take_timer_to_arm(false).unwrap();
    assert_ne!(next_seq, seq);
}

#[test]
fn playback_state_updates_persisted_volume_only_on_change() {
    let mut data = Data::default();
    let mut playback_state = player::PlaybackState {
        volume: data.player_prefs.volume,
        ..Default::default()
    };

    assert!(!apply_playback_state(
        &mut data,
        &mut playback_state,
        player::PlaybackState {
            paused: true,
            volume: 100.005,
            ..Default::default()
        },
    ));
    assert!(playback_state.paused);
    assert_eq!(data.player_prefs.volume, store::VOLUME_DEFAULT);

    assert!(apply_playback_state(
        &mut data,
        &mut playback_state,
        player::PlaybackState {
            volume: 62.0,
            ..Default::default()
        },
    ));
    assert_eq!(data.player_prefs.volume, 62.0);
    assert_eq!(playback_state.volume, 62.0);

    assert!(!apply_playback_state(
        &mut data,
        &mut playback_state,
        player::PlaybackState {
            volume: 62.0,
            muted: true,
            ..Default::default()
        },
    ));
    assert!(playback_state.muted);
    assert_eq!(data.player_prefs.volume, 62.0);

    assert!(apply_playback_state(
        &mut data,
        &mut playback_state,
        player::PlaybackState {
            volume: 180.0,
            ..Default::default()
        },
    ));
    assert_eq!(data.player_prefs.volume, store::VOLUME_MAX);
}

#[test]
fn overlay_stays_visible_while_paused_loading_or_hovered_then_rearms() {
    let mut idle = PlayerOverlayIdle::default();
    idle.wake();
    assert_eq!(idle.take_timer_to_arm(true), None);

    let seq = idle.take_timer_to_arm(false).unwrap();
    assert!(!idle.try_hide(seq, true, false, true));
    assert!(!idle.is_hidden());

    idle.defer_hide();
    let rearmed = idle.take_timer_to_arm(false).unwrap();
    assert_eq!(rearmed, seq);
    assert!(idle.try_hide(rearmed, true, false, false));
    assert!(idle.is_hidden());
}

#[test]
fn hide_immediately_hides_active_overlay_and_invalidates_pending_timer() {
    let mut idle = PlayerOverlayIdle::default();
    assert!(idle.on_mouse_move((200.0, 200.0)));
    let pending_seq = idle.take_timer_to_arm(false).unwrap();

    assert!(idle.hide_immediately(true, false, false));
    assert!(idle.is_hidden());
    assert!(!idle.hide_immediately(true, false, false));
    assert_eq!(idle.take_timer_to_arm(false), None);
    assert!(!idle.try_hide(pending_seq, true, false, false));

    assert!(idle.on_mouse_move((220.0, 200.0)));
    assert!(!idle.is_hidden());
    let next_seq = idle.take_timer_to_arm(false).unwrap();
    assert_ne!(next_seq, pending_seq);
    assert!(!idle.try_hide(pending_seq, true, false, false));
    assert!(idle.try_hide(next_seq, true, false, false));
    assert!(idle.is_hidden());
}

#[test]
fn hide_immediately_respects_playback_mode_and_keep_visible() {
    let mut idle = PlayerOverlayIdle::default();
    idle.wake();
    let seq = idle.take_timer_to_arm(false).unwrap();

    assert!(!idle.hide_immediately(false, false, false));
    assert!(!idle.is_hidden());

    assert!(!idle.hide_immediately(true, true, false));
    assert!(!idle.is_hidden());

    assert!(!idle.hide_immediately(true, false, true));
    assert!(!idle.is_hidden());
    assert_eq!(idle.take_timer_to_arm(false), Some(seq));

    assert!(idle.hide_immediately(true, false, false));
    assert!(idle.is_hidden());
}

#[test]
fn frame_metrics_count_new_draws_and_expire_old_drops() {
    let mut metrics = FrameMetrics::default();
    let stats = player::PlayerStats::default();
    metrics.queue_frame();
    metrics.queue_frame();
    metrics.draw_pending(&stats, false);
    metrics.draw_pending(&stats, false);
    assert_eq!(metrics.presented_frames, 1);
    assert_eq!(metrics.total_drops(&stats), 1);
    let start = metrics.window_times.back().unwrap().0;
    let drops = DropCounts {
        ui_pipe: 16,
        ..DropCounts::default()
    };
    for i in 1..=80 {
        metrics.record_frame_at(start + Duration::from_secs_f64(f64::from(i) / 60.), drops);
        if i == 10 {
            assert_eq!(metrics.recent_drops.ui_pipe, 15);
        }
    }
    assert_eq!(metrics.recent_drops.total(), 0);
    assert!((metrics.presented_fps - 60.).abs() < 0.01);
    metrics.queue_frame();
    metrics.draw_pending(&stats, true);
    assert_eq!(metrics.presented_fps, 0.);
    assert_eq!(metrics.frame_ms_max, 0.);
}

#[test]
fn drop_counts_expire_independently_when_one_counter_resets() {
    let mut metrics = FrameMetrics::default();
    let start = Instant::now();
    let mut counts = DropCounts {
        ui_pipe: 1265,
        vo: 30,
        decoder: 0,
    };
    metrics.record_frame_at(start, counts);
    counts.vo = 0;
    counts.decoder = 2;
    metrics.record_frame_at(start + Duration::from_millis(400), counts);
    assert_eq!(metrics.recent_drops.decoder, 2);
    assert_eq!(metrics.recent_drops.total(), 2);
    counts.ui_pipe += 1;
    metrics.record_frame_at(start + Duration::from_millis(800), counts);
    metrics.record_frame_at(start + Duration::from_millis(1200), counts);
    assert_eq!(metrics.recent_drops.ui_pipe, 1);
    assert_eq!(metrics.recent_drops.total(), 1);
    metrics.clear_gap();
    assert_eq!(metrics.recent_drops, DropCounts::default());
}

#[test]
fn frame_metrics_ignores_pause_and_seek_gaps_over_500ms() {
    let mut metrics = FrameMetrics::default();
    let t0 = Instant::now();
    let drops = DropCounts::default();
    metrics.record_frame_at(t0, drops);
    metrics.record_frame_at(t0 + Duration::from_millis(16), drops);
    metrics.record_frame_at(t0 + Duration::from_millis(33), drops);
    assert!(metrics.frame_ms_max < 20.0);

    let t_resume = t0 + Duration::from_secs(4);
    metrics.record_frame_at(t_resume, drops);
    metrics.record_frame_at(t_resume + Duration::from_millis(16), drops);
    assert!(
        metrics.frame_ms_max < 25.0,
        "pause gap should not poison frame_ms_max: {}",
        metrics.frame_ms_max
    );
    assert!(metrics.frame_ms_avg < 25.0);
}

#[test]
fn should_pause_for_window_visibility_checks_all_preconditions() {
    let mut enabled = Data::default();
    enabled.player_prefs.pause_on_minimize = true;
    let playing = player::PlaybackState::default();
    let paused = player::PlaybackState {
        paused: true,
        ..Default::default()
    };

    assert!(should_pause_for_window_visibility(
        WindowVisibility::Hidden,
        &enabled,
        true,
        &playing,
    ));
    assert!(!should_pause_for_window_visibility(
        WindowVisibility::Visible,
        &enabled,
        true,
        &playing,
    ));

    let disabled = Data::default();
    assert!(!should_pause_for_window_visibility(
        WindowVisibility::Hidden,
        &disabled,
        true,
        &playing,
    ));
    assert!(!should_pause_for_window_visibility(
        WindowVisibility::Hidden,
        &enabled,
        false,
        &playing,
    ));

    let mut external = enabled.clone();
    external.external_player = true;
    assert!(!should_pause_for_window_visibility(
        WindowVisibility::Hidden,
        &external,
        true,
        &playing,
    ));
    assert!(!should_pause_for_window_visibility(
        WindowVisibility::Hidden,
        &enabled,
        true,
        &paused,
    ));
}

#[test]
fn frame_metrics_tracks_late_frames_and_syncs_native_telemetry() {
    let mut metrics = FrameMetrics::default();
    let t0 = Instant::now();
    let drops = DropCounts::default();
    metrics.record_frame_at_with_target(t0, drops, 24.0);
    metrics.record_frame_at_with_target(t0 + Duration::from_millis(42), drops, 24.0);
    assert_eq!(metrics.late_frames, 0);
    assert_eq!(metrics.recent_late_frames, 0);

    metrics.record_frame_at_with_target(t0 + Duration::from_millis(120), drops, 24.0);
    assert_eq!(metrics.late_frames, 1);
    assert_eq!(metrics.recent_late_frames, 1);

    let native = wayland_video::NativeFrameTelemetry {
        presented_frames: 120,
        presented_fps: 23.98,
        frame_ms_avg: 41.7,
        frame_ms_max: 42.1,
        late_frames_recent: 2,
        late_frames_total: 5,
        first_frame_ready: true,
    };
    let stats = player::PlayerStats {
        mpv_vo_drops: 1,
        ..Default::default()
    };
    metrics.sync_from_native(native, &stats, false);
    assert!(!metrics.measuring());
    assert_eq!(metrics.presented_frames, 120);
    assert!((metrics.presented_fps - 23.98).abs() < 0.001);
    assert_eq!(metrics.recent_late_frames, 2);
    assert_eq!(metrics.late_frames, 5);
}

#[test]
fn pip_geometry_positions_all_corners_above_parent() {
    let br =
        compute_pip_video_geometry_from_dims(1280.0, 820.0, 2.0, 0.0, 1.0, PipCorner::BottomRight);
    assert!(br.above);
    assert_eq!(br.logical_width, 384);
    assert_eq!(br.logical_height, 216);
    assert_eq!(br.physical_width, 768);
    assert_eq!(br.physical_height, 432);
    assert_eq!(br.x, 1280 - 20 - 384);
    assert_eq!(br.y, 820 - 20 - (216 + 44));

    let tl = compute_pip_video_geometry_from_dims(1280.0, 820.0, 1.0, 0.0, 1.0, PipCorner::TopLeft);
    assert!(tl.above);
    assert_eq!(tl.x, 20);
    assert_eq!(tl.y, 76);

    let mut corner = PipCorner::BottomRight;
    for _ in 0..4 {
        corner = corner.next();
    }
    assert_eq!(corner, PipCorner::BottomRight);
}

#[test]
fn active_playback_teardown_resets_pip_headers_subtitles_and_pending_episode() {
    use std::collections::BTreeMap;

    let (tx, _rx) = std::sync::mpsc::channel::<player::Control>();
    let mut controls = Some(tx);
    let mut playing_stream_url = Some("https://cdn.example/video.mkv".to_owned());
    let mut playing_stream_label = Some("1080p".to_owned());
    let mut playing_stream_headers = BTreeMap::from([("Authorization".into(), "Bearer x".into())]);
    let mut playing_subtitles = vec![Subtitle {
        url: url::Url::parse("https://cdn.example/en.vtt").unwrap(),
        lang: "eng".into(),
    }];
    let mut pending_episode = Some(PendingEpisodeTransition {
        meta: std::sync::Arc::new(Meta {
            id: "tt0903747".into(),
            kind: "series".into(),
            name: "Breaking Bad".into(),
            ..Default::default()
        }),
        video_id: "tt0903747:1:2".into(),
    });
    let mut last_playback_progress_at = Some(Instant::now());
    let mut player_pip = true;
    let mut native_video_ready = true;
    let mut player_menu = PlayerMenu::Subtitles;
    let mut player_hud_hovered = true;
    let mut player_volume_scroll_accum = 2.5f32;
    let mut player_overlay = PlayerOverlayIdle::default();
    let mut player_overlay_timer = None;
    let mut next_episode_dismissed_for = Some("tt0903747:1:1".to_owned());
    let mut skip_state = skip_segments::SkipSessionState::default();
    skip_state.set_remote_segments(vec![skip_segments::SkipSegment {
        kind: skip_segments::SkipSegmentKind::Intro,
        start_time: 10.0,
        end_time: 90.0,
        source: skip_segments::SkipSegmentSource::IntroDb,
    }]);

    let dismissed = ActivePlaybackTeardown {
        controls: &mut controls,
        playing_stream_url: &mut playing_stream_url,
        playing_stream_label: &mut playing_stream_label,
        playing_stream_headers: &mut playing_stream_headers,
        playing_subtitles: &mut playing_subtitles,
        pending_episode: &mut pending_episode,
        last_playback_progress_at: &mut last_playback_progress_at,
        player_pip: &mut player_pip,
        native_video_ready: &mut native_video_ready,
        player_menu: &mut player_menu,
        player_hud_hovered: &mut player_hud_hovered,
        player_volume_scroll_accum: &mut player_volume_scroll_accum,
        player_overlay: &mut player_overlay,
        player_overlay_timer: &mut player_overlay_timer,
        next_episode_dismissed_for: &mut next_episode_dismissed_for,
        skip_segments: &mut skip_state,
    }
    .reset();

    assert_eq!(dismissed.as_deref(), Some("tt0903747:1:1"));
    assert!(controls.is_none());
    assert!(playing_stream_url.is_none());
    assert!(playing_stream_label.is_none());
    assert!(playing_stream_headers.is_empty());
    assert!(playing_subtitles.is_empty());
    assert!(pending_episode.is_none());
    assert!(last_playback_progress_at.is_none());
    assert!(!player_pip);
    assert!(!native_video_ready);
    assert_eq!(player_menu, PlayerMenu::None);
    assert!(!player_hud_hovered);
    assert_eq!(player_volume_scroll_accum, 0.0);
    assert!(next_episode_dismissed_for.is_none());
    assert!(skip_state.effective_segments(true, &[], 1200.0).is_empty());
}

#[test]
fn finished_titles_prompt_for_a_rating_only_after_an_unrated_completed_playback() {
    let mut data = crate::store::Data::default();
    let meta = crate::addon::Meta {
        id: "tt_prompt".into(),
        kind: "movie".into(),
        name: "Prompt".into(),
        ..Default::default()
    };
    let prompts = |data: &crate::store::Data, state| {
        super::should_prompt_rating(data, &meta, "tt_prompt", state)
    };

    assert!(prompts(&data, super::AutoWatchState::Marked));
    assert!(!prompts(&data, super::AutoWatchState::Armed));
    assert!(!prompts(&data, super::AutoWatchState::Suppressed));

    let stars = crate::store::StarRating::try_from(4).unwrap();
    assert!(data.rate_title(meta.clone(), stars, 1_000));
    assert!(!prompts(&data, super::AutoWatchState::Marked));
}

#[test]
fn playback_progress_saves_on_start_seek_completion_and_60s_checkpoints() {
    assert_eq!(PLAYBACK_CHECKPOINT_INTERVAL_SECS, 60.0);

    let stream = Some(store::SavedStream {
        source: crate::addon::StreamSource::Direct(
            url::Url::parse("https://cdn.example/video.mp4").unwrap(),
        ),
        name: "1080p".into(),
        description: String::new(),
        label: "1080p".into(),
        binge_group: None,
        headers: Default::default(),
        provider_url: None,
    });
    let saved = store::Entry {
        meta: Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Default::default()
        },
        video_id: "tt0133093".into(),
        position: 100.0,
        duration: 7200.0,
        watched: false,
        times_watched: 0,
        watch_periods: None,
        last_stream: stream.clone(),
        updated_at: 1_000,
    };

    assert!(should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: None,
        prev_pos: 0.0,
        new_pos: 1.0,
        new_dur: 7200.0,
        watched: false,
        became_watched: false,
        last_stream: &stream,
        elapsed_wall_secs: None,
        speed: 1.0,
        paused: false,
    }));

    assert!(!should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: Some(&saved),
        prev_pos: 105.0,
        new_pos: 105.5,
        new_dur: 7200.0,
        watched: false,
        became_watched: false,
        last_stream: &stream,
        elapsed_wall_secs: Some(0.5),
        speed: 1.0,
        paused: false,
    }));

    assert!(!should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: Some(&saved),
        prev_pos: 159.0,
        new_pos: 159.5,
        new_dur: 7200.0,
        watched: false,
        became_watched: false,
        last_stream: &stream,
        elapsed_wall_secs: Some(0.5),
        speed: 1.0,
        paused: false,
    }));

    assert!(should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: Some(&saved),
        prev_pos: 159.5,
        new_pos: 160.0,
        new_dur: 7200.0,
        watched: false,
        became_watched: false,
        last_stream: &stream,
        elapsed_wall_secs: Some(0.5),
        speed: 1.0,
        paused: false,
    }));

    assert!(should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: Some(&saved),
        prev_pos: 105.0,
        new_pos: 115.0,
        new_dur: 7200.0,
        watched: false,
        became_watched: false,
        last_stream: &stream,
        elapsed_wall_secs: Some(0.5),
        speed: 1.0,
        paused: false,
    }));

    assert!(should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: Some(&saved),
        prev_pos: 105.0,
        new_pos: 95.0,
        new_dur: 7200.0,
        watched: false,
        became_watched: false,
        last_stream: &stream,
        elapsed_wall_secs: Some(0.5),
        speed: 1.0,
        paused: false,
    }));

    assert!(should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: Some(&saved),
        prev_pos: 105.0,
        new_pos: 108.0,
        new_dur: 7200.0,
        watched: false,
        became_watched: false,
        last_stream: &stream,
        elapsed_wall_secs: Some(5.0),
        speed: 1.0,
        paused: true,
    }));

    assert!(should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: Some(&saved),
        prev_pos: 105.0,
        new_pos: 105.5,
        new_dur: 7200.0,
        watched: true,
        became_watched: true,
        last_stream: &stream,
        elapsed_wall_secs: Some(0.5),
        speed: 1.0,
        paused: false,
    }));

    assert!(!should_save_playback_progress(PlaybackProgressSaveCheck {
        existing: Some(&saved),
        prev_pos: 105.0,
        new_pos: 107.0,
        new_dur: 7200.0,
        watched: false,
        became_watched: false,
        last_stream: &stream,
        elapsed_wall_secs: Some(2.0),
        speed: 1.0,
        paused: false,
    }));
}
