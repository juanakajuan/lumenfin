use super::popups::popup_action_pill;
use crate::{
    FrameMetrics, Session,
    player::{PlaybackState, PlayerStats},
    store::Entry,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

pub(super) fn telemetry_status(
    stats: &PlayerStats,
    metrics: &FrameMetrics,
    state: &PlaybackState,
) -> (&'static str, Rgba, Rgba) {
    if state.paused {
        return ("PAUSED", ca(FG_SECONDARY), ca(SURFACE_HOVER));
    }
    if metrics.measuring() {
        return ("MEASURING", ca(FG_SECONDARY), ca(SURFACE_HOVER));
    }
    let target = stats.container_fps * state.speed;
    if metrics.recent_drops.total() >= 15
        || metrics.recent_late_frames >= 3
        || (target > 1. && metrics.presented_fps < target * 0.7)
    {
        ("STUTTERING", c(DANGER), ca(DANGER_SOFT))
    } else if metrics.recent_drops.total() > 0
        || (target > 1. && metrics.presented_fps < target * 0.9)
    {
        ("DROPPING", c(WARNING), ca(WARNING_SOFT))
    } else if metrics.recent_late_frames > 0 {
        ("JITTERY", c(WARNING), ca(WARNING_SOFT))
    } else {
        ("SMOOTH", c(ACTION), ca(ACTION_SOFT))
    }
}

fn fps_color(presented_fps: f64, container_fps: f64, measuring: bool) -> RgbToken {
    if container_fps <= 1.0 || measuring || presented_fps >= container_fps * 0.9 {
        ACTION
    } else if presented_fps >= container_fps * 0.7 {
        WARNING
    } else {
        DANGER
    }
}

pub(super) fn drop_color(drops: u64) -> RgbToken {
    match drops {
        0 => ACTION,
        1..=14 => WARNING,
        _ => DANGER,
    }
}

fn drop_alert_bg(drops: u64) -> Option<RgbaToken> {
    match drops {
        0 => None,
        1..=14 => Some(WARNING_SOFT),
        _ => Some(DANGER_SOFT),
    }
}

fn build_debug_report(
    entry: &Entry,
    stream_label: Option<&str>,
    stats: &PlayerStats,
    metrics: &FrameMetrics,
    state: &PlaybackState,
) -> String {
    let (status, _, _) = telemetry_status(stats, metrics, state);
    let total_drops = metrics.total_drops(stats);
    let resolution = if stats.width > 0 && stats.height > 0 {
        format!("{}x{}", stats.width, stats.height)
    } else {
        "—".into()
    };
    let codec = if stats.codec.is_empty() {
        "—"
    } else {
        &stats.codec
    };
    let hwdec = if stats.hwdec.is_empty() {
        "software"
    } else {
        &stats.hwdec
    };
    let pixfmt = if stats.pixel_format.is_empty() {
        "—"
    } else {
        &stats.pixel_format
    };
    let renderer = if stats.render_mode.is_empty() {
        "embedded (pipe)"
    } else {
        &stats.render_mode
    };
    let frame_copy = if stats.pipe_copy_us > 0 {
        format!("{:.2} ms", stats.pipe_copy_us as f64 / 1000.0)
    } else {
        "—".into()
    };
    format!(
        "Lumenfin Playback Debug Report\n\
         Title: {} ({})\n\
         Stream: {}\n\
         Status: {} (total drops: {})\n\
         Position: {} / {}\n\
         UI draw FPS: {:.1} fps\n\
         Source / VF FPS: {:.2} / {:.2} fps\n\
         Drops in last second (UI / Pipe, mpv VO, Decoder): {}, {}, {}\n\
         UI / Pipe Drops: {} (UI replaced: {}, pipe skipped: {})\n\
         mpv VO Drops: {}\n\
         Decoder Drops: {}\n\
         Late Frames (1s / total): {} / {}\n\
         Frame Interval: avg {:.1} ms · max {:.1} ms\n\
         Frame Copy: {}\n\
         A/V Sync: {:+.1} ms\n\
         UI frames drawn: {}\n\
         Renderer frames at last sample: {}\n\
         Resolution: {}\n\
         Codec: {}\n\
         HW Decode: {}\n\
         Pixel Format: {}\n\
         Renderer: {}\n\
         Cache Buffer: {:.1} s\n\
         Video / Audio Bitrate: {:.0} / {:.0} kbps\n\
         Speed / Volume: {:.2}x · {:.0}%{}",
        entry.meta.name,
        entry.video_id,
        stream_label.unwrap_or("—"),
        status,
        total_drops,
        clock(entry.position),
        clock(entry.duration),
        metrics.presented_fps,
        stats.container_fps,
        stats.vf_fps,
        metrics.recent_drops.ui_pipe,
        metrics.recent_drops.vo,
        metrics.recent_drops.decoder,
        metrics.drop_counts(stats).ui_pipe,
        metrics.superseded,
        stats.pipe_drops,
        stats.mpv_vo_drops,
        stats.mpv_decoder_drops,
        metrics.recent_late_frames,
        metrics.late_frames,
        metrics.frame_ms_avg,
        metrics.frame_ms_max,
        frame_copy,
        stats.avsync_ms,
        metrics.presented_frames,
        stats.pipe_received,
        resolution,
        codec,
        hwdec,
        pixfmt,
        renderer,
        stats.cache_secs,
        stats.video_bitrate_kbps,
        stats.audio_bitrate_kbps,
        state.speed,
        state.volume,
        if state.muted { " (muted)" } else { "" },
    )
}

fn drop_tile(label: &'static str, recent: u64, total: u64) -> Div {
    stat_tile(
        label,
        format!("{recent}/s · {total} total"),
        ch(drop_color(recent)),
        drop_alert_bg(recent),
    )
}

fn stat_tile(
    label: &'static str,
    value: impl Into<SharedString>,
    value_color: impl Into<Hsla>,
    alert_bg: Option<RgbaToken>,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .px(sp(9.))
        .py(sp(7.))
        .rounded(sp(8.))
        .bg(ca(alert_bg.unwrap_or(SURFACE)))
        .border_1()
        .border_color(ca(if alert_bg.is_some() {
            BORDER_MEDIUM
        } else {
            BORDER_SUBTLE
        }))
        .flex()
        .flex_col()
        .gap(sp(2.))
        .child(
            div()
                .text_xs()
                .text_color(ca(FG_TERTIARY))
                .truncate()
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(value_color.into())
                .truncate()
                .child(value.into()),
        )
}

fn kv_row(
    label: &'static str,
    value: impl Into<SharedString>,
    value_color: impl Into<Hsla>,
) -> Div {
    row()
        .justify_between()
        .gap(sp(10.))
        .child(
            div()
                .text_xs()
                .text_color(ca(FG_TERTIARY))
                .whitespace_nowrap()
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(value_color.into())
                .truncate()
                .child(value.into()),
        )
}

impl Session {
    pub(super) fn render_player_debug_overlay(&self, cx: &Context<Self>) -> Stateful<Div> {
        let stats = &self.player_stats;
        let metrics = &self.frame_metrics;
        let state = &self.playback_state;
        let (status_label, status_color, status_bg) = telemetry_status(stats, metrics, state);

        let ui_fps_hex = fps_color(
            metrics.presented_fps,
            stats.container_fps * state.speed,
            metrics.measuring(),
        );
        let interval_color = if metrics.frame_ms_max > 80.0 {
            ch(DANGER)
        } else if metrics.frame_ms_max > 50.0 {
            ch(WARNING)
        } else {
            cha(FG_PRIMARY)
        };
        let avsync_abs = stats.avsync_ms.abs();
        let avsync_color = if avsync_abs > 100.0 {
            ch(DANGER)
        } else if avsync_abs > 40.0 {
            ch(WARNING)
        } else {
            cha(FG_PRIMARY)
        };

        let resolution = if stats.width > 0 && stats.height > 0 {
            format!("{}×{}", stats.width, stats.height)
        } else {
            "—".into()
        };
        let codec = if stats.codec.is_empty() {
            "—".to_owned()
        } else {
            stats.codec.clone()
        };
        let hwdec_str = if stats.hwdec.is_empty() {
            "software"
        } else {
            &stats.hwdec
        };
        let is_sw_decode = hwdec_str.eq_ignore_ascii_case("software");
        let pixfmt = if stats.pixel_format.is_empty() {
            "—".to_owned()
        } else {
            stats.pixel_format.clone()
        };
        let renderer = if stats.render_mode.is_empty() {
            "embedded (pipe)".to_owned()
        } else {
            stats.render_mode.clone()
        };
        let frame_copy_label = if stats.pipe_copy_us > 0 {
            format!("{:.2} ms", stats.pipe_copy_us as f64 / 1000.0)
        } else {
            "—".to_owned()
        };
        let ui_drops = metrics.drop_counts(stats).ui_pipe;
        let recent = metrics.recent_drops;

        div()
            .id("player-debug-overlay")
            .absolute()
            .top(sp(76.))
            .bottom(sp(116.))
            .left(sp(20.))
            .w(sp(404.))
            .max_w(relative(0.92))
            .overflow_y_scroll()
            .p(sp(12.))
            .rounded(sp(14.))
            .bg(ca(OVERLAY_PANEL))
            .border_1()
            .border_color(ca(BORDER_MEDIUM))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(sp(8.))
            .on_hover(cx.listener(|s, hovered, _, cx| {
                s.player_hud_hovered = *hovered;
                if *hovered {
                    s.wake_player_overlay();
                } else {
                    s.arm_player_overlay_timer(cx);
                }
            }))
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.wake_player_overlay();
                cx.notify();
            }))
            .child(
                row()
                    .justify_between()
                    .gap(sp(8.))
                    .child(
                        column()
                            .gap(sp(4.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .truncate()
                                    .child("Playback Debug & Frame Telemetry"),
                            )
                            .child(
                                row().gap(sp(6.)).child(
                                    row()
                                        .gap(sp(5.))
                                        .px(sp(8.))
                                        .py(sp(2.))
                                        .rounded_full()
                                        .bg(status_bg)
                                        .child(div().size(sp(7.)).rounded_full().bg(status_color))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(status_color)
                                                .child(status_label),
                                        ),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .id("debug-close")
                            .size(sp(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::CLOSE, 15., cha(FG_SECONDARY)))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.set_player_stats_open(false);
                                s.player_hud_hovered = false;
                                s.wake_player_overlay();
                                s.arm_player_overlay_timer(cx);
                                cx.notify();
                            }))
                            .tip_with_shortcut("Close Debug Telemetry", "D"),
                    ),
            )
            .child(
                column()
                    .gap(sp(6.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("FRAME SMOOTHNESS & DROPS"),
                    )
                    .child(
                        row()
                            .gap(sp(6.))
                            .child(stat_tile(
                                "UI draw FPS",
                                format!("{:.1} fps", metrics.presented_fps),
                                ch(ui_fps_hex),
                                None,
                            ))
                            .child(stat_tile(
                                "Source / VF FPS",
                                format!("{:.2} / {:.2} fps", stats.container_fps, stats.vf_fps),
                                cha(FG_PRIMARY),
                                None,
                            )),
                    )
                    .child(
                        row()
                            .gap(sp(6.))
                            .child(drop_tile("UI / Pipe", recent.ui_pipe, ui_drops))
                            .child(drop_tile("mpv VO", recent.vo, stats.mpv_vo_drops))
                            .child(drop_tile(
                                "Decoder",
                                recent.decoder,
                                stats.mpv_decoder_drops,
                            )),
                    )
                    .child(
                        row()
                            .gap(sp(6.))
                            .child(stat_tile(
                                "Frame Time (avg / max)",
                                format!(
                                    "{:.1} / {:.1} ms",
                                    metrics.frame_ms_avg, metrics.frame_ms_max
                                ),
                                interval_color,
                                None,
                            ))
                            .child(stat_tile(
                                "A/V Sync",
                                format!("{:+.1} ms", stats.avsync_ms),
                                avsync_color,
                                None,
                            )),
                    )
                    .child(
                        div()
                            .px(sp(10.))
                            .py(sp(6.))
                            .rounded(sp(8.))
                            .bg(ca(SURFACE))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .child(kv_row(
                                "Total drawn / Late (1s · total) / Drops (1s)",
                                format!(
                                    "{} / {} ({}) / {}",
                                    metrics.presented_frames,
                                    metrics.recent_late_frames,
                                    metrics.late_frames,
                                    recent.total()
                                ),
                                cha(FG_PRIMARY),
                            )),
                    ),
            )
            .child(
                column()
                    .gap(sp(6.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("VIDEO PIPELINE"),
                    )
                    .child(
                        column()
                            .gap(sp(5.))
                            .p(sp(10.))
                            .rounded(sp(8.))
                            .bg(ca(SURFACE))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .child(kv_row("Resolution", resolution, cha(FG_PRIMARY)))
                            .child(kv_row("Codec", codec, cha(FG_PRIMARY)))
                            .child(kv_row(
                                "HW Decode",
                                hwdec_str.to_owned(),
                                if is_sw_decode {
                                    ch(WARNING)
                                } else {
                                    ch(ACTION)
                                },
                            ))
                            .child(kv_row("Pixel Format", pixfmt, cha(FG_PRIMARY)))
                            .child(kv_row("Frame Copy", frame_copy_label, cha(FG_PRIMARY)))
                            .child(kv_row("Renderer", renderer, cha(FG_SECONDARY))),
                    ),
            )
            .child(
                column()
                    .gap(sp(6.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("STREAM & BUFFER"),
                    )
                    .child(
                        column()
                            .gap(sp(5.))
                            .p(sp(10.))
                            .rounded(sp(8.))
                            .bg(ca(SURFACE))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .child(kv_row(
                                "Cache Buffer",
                                format!("{:.1} s", stats.cache_secs),
                                cha(FG_PRIMARY),
                            ))
                            .child(kv_row(
                                "Video / Audio Bitrate",
                                format!(
                                    "{:.0} / {:.0} kbps",
                                    stats.video_bitrate_kbps, stats.audio_bitrate_kbps
                                ),
                                cha(FG_PRIMARY),
                            ))
                            .child(kv_row(
                                "Speed / Volume",
                                format!(
                                    "{:.2}x · {:.0}%{}",
                                    state.speed,
                                    state.volume,
                                    if state.muted { " (muted)" } else { "" }
                                ),
                                cha(FG_PRIMARY),
                            ))
                            .when(self.engine_stats.active_torrents > 0, |el| {
                                let pct = self
                                    .engine_stats
                                    .active_progress_pct
                                    .map(|p| format!(" · {p:.1}%"))
                                    .unwrap_or_default();
                                el.child(kv_row(
                                    "P2P Engine",
                                    format!(
                                        "{} peers ({} seeds) · {:.2} MB/s{pct}",
                                        self.engine_stats.peers_live,
                                        self.engine_stats.peers_seeders,
                                        self.engine_stats.download_mbps,
                                    ),
                                    ch(ACTION),
                                ))
                            }),
                    ),
            )
            .child(
                popup_action_pill(
                    "debug-copy-report",
                    icons::COPY,
                    "Copy Debug Report",
                    cx,
                    |s, cx| {
                        s.wake_player_overlay();
                        if let Some(entry) = s.playing.as_ref() {
                            let report_text = build_debug_report(
                                entry,
                                s.playing_stream_label.as_deref(),
                                &s.player_stats,
                                &s.frame_metrics,
                                &s.playback_state,
                            );
                            cx.write_to_clipboard(ClipboardItem::new_string(report_text));
                            s.show_toast("Debug report copied to clipboard.");
                        }
                    },
                )
                .tip("Copy playback telemetry report to clipboard"),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::telemetry_status;
    use crate::{
        FrameMetrics,
        player::{PlaybackState, PlayerStats, Track},
        store::PLAYBACK_SPEED_PRESETS,
        ui::player::{format_speed_label, track_label, volume_scroll_steps},
    };
    use gpui::{ScrollDelta, point, px};

    #[test]
    fn playback_status_uses_recent_drops_and_playback_speed() {
        let mut metrics = FrameMetrics::default();
        let stats = PlayerStats {
            container_fps: 60.,
            mpv_vo_drops: 30,
            ..Default::default()
        };
        let mut state = PlaybackState {
            speed: 0.5,
            ..Default::default()
        };
        let start = std::time::Instant::now();
        for i in 0..=60 {
            metrics.record_frame_at(
                start + std::time::Duration::from_secs_f64(f64::from(i) / 30.),
                crate::DropCounts {
                    vo: if i < 10 { 0 } else { 30 },
                    ..Default::default()
                },
            );
            if i == 20 {
                assert_eq!(telemetry_status(&stats, &metrics, &state).0, "STUTTERING");
            }
        }
        assert_eq!(telemetry_status(&stats, &metrics, &state).0, "SMOOTH");
        state.speed = 1.;
        assert_eq!(telemetry_status(&stats, &metrics, &state).0, "STUTTERING");
        state.paused = true;
        assert_eq!(telemetry_status(&stats, &metrics, &state).0, "PAUSED");
    }

    #[test]
    fn playback_status_flags_jittery_and_stuttering_on_late_frames() {
        let mut metrics = FrameMetrics {
            presented_frames: 60,
            presented_fps: 24.0,
            frame_ms_avg: 41.7,
            frame_ms_max: 70.0,
            recent_late_frames: 1,
            late_frames: 1,
            ..Default::default()
        };
        let stats = PlayerStats {
            container_fps: 24.0,
            ..Default::default()
        };
        let state = PlaybackState::default();
        metrics.sync_from_native(
            wayland_video::NativeFrameTelemetry {
                presented_frames: 60,
                presented_fps: 24.0,
                frame_ms_avg: 41.7,
                frame_ms_max: 70.0,
                late_frames_recent: 1,
                late_frames_total: 1,
                first_frame_ready: true,
            },
            &stats,
            false,
        );
        assert_eq!(telemetry_status(&stats, &metrics, &state).0, "JITTERY");

        metrics.sync_from_native(
            wayland_video::NativeFrameTelemetry {
                presented_frames: 60,
                presented_fps: 24.0,
                frame_ms_avg: 41.7,
                frame_ms_max: 90.0,
                late_frames_recent: 3,
                late_frames_total: 3,
                first_frame_ready: true,
            },
            &stats,
            false,
        );
        assert_eq!(telemetry_status(&stats, &metrics, &state).0, "STUTTERING");
    }

    #[test]
    fn volume_scroll_steps_handles_lines() {
        let mut accum = 12.0;
        assert_eq!(
            volume_scroll_steps(ScrollDelta::Lines(point(0.0, 1.0)), &mut accum),
            1
        );
        assert_eq!(accum, 0.0);
        assert_eq!(
            volume_scroll_steps(ScrollDelta::Lines(point(0.0, -1.0)), &mut accum),
            -1
        );
        assert_eq!(
            volume_scroll_steps(ScrollDelta::Lines(point(0.0, 0.0)), &mut accum),
            0
        );
        assert_eq!(
            volume_scroll_steps(ScrollDelta::Lines(point(3.0, 0.0)), &mut accum),
            0
        );
    }

    #[test]
    fn volume_scroll_steps_accumulates_pixels_and_resets_on_reversal() {
        let mut accum = 0.0;
        assert_eq!(
            volume_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(3.9))), &mut accum),
            0
        );
        assert_eq!(
            volume_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(10.0))), &mut accum),
            0
        );
        assert_eq!(
            volume_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(10.1))), &mut accum),
            1
        );
        assert!((accum - 0.0).abs() < 1e-4);

        assert_eq!(
            volume_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(30.0))), &mut accum),
            1
        );
        assert!((accum - 6.0).abs() < 1e-4);

        assert_eq!(
            volume_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(-10.0))), &mut accum),
            0
        );
        assert!((accum - (-10.0)).abs() < 1e-4);
        assert_eq!(
            volume_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(-14.0))), &mut accum),
            -1
        );
        assert!((accum - 0.0).abs() < 1e-4);

        assert_eq!(
            volume_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(50.0))), &mut accum),
            2
        );
        assert!((accum - 2.0).abs() < 1e-4);

        assert_eq!(
            volume_scroll_steps(ScrollDelta::Pixels(point(px(0.0), px(0.0))), &mut accum),
            0
        );
    }

    #[test]
    fn track_label_formats_languages_and_titles_consistently() {
        let mk = |id, title: &str, lang: &str| Track {
            id,
            kind: "audio".into(),
            title: title.into(),
            lang: lang.into(),
            selected: false,
        };
        assert_eq!(track_label(&mk(3, "", "")), "Track 3");
        assert_eq!(track_label(&mk(1, "", "eng")), "English");
        assert_eq!(track_label(&mk(1, "", "fre")), "French");
        assert_eq!(track_label(&mk(1, "", "ger")), "German");
        assert_eq!(track_label(&mk(1, "", "jpn")), "Japanese");
        assert_eq!(track_label(&mk(1, "", "pt-BR")), "Portuguese (BR)");
        assert_eq!(track_label(&mk(1, "eng", "eng")), "English");
        assert_eq!(track_label(&mk(1, "English 5.1", "eng")), "English 5.1");
        assert_eq!(
            track_label(&mk(1, "Surround 5.1 (eng)", "eng")),
            "Surround 5.1 (eng)"
        );
        assert_eq!(
            track_label(&mk(1, "Commentary", "en")),
            "Commentary (English)"
        );
        assert_eq!(track_label(&mk(1, "SDH", "spa")), "SDH (Spanish)");
        assert_eq!(track_label(&mk(1, "Director's Cut", "")), "Director's Cut");
    }

    #[test]
    fn speed_preset_labels_match_store_presets() {
        let labels: Vec<String> = PLAYBACK_SPEED_PRESETS
            .iter()
            .copied()
            .map(format_speed_label)
            .collect();
        assert_eq!(
            labels,
            vec![
                "0.5x", "0.75x", "1x", "1.25x", "1.5x", "1.75x", "2x", "2.5x"
            ]
        );
    }
}
