use crate::{
    FrameMetrics, PIP_CONTROL_BAR_HEIGHT_PX, PIP_MARGIN_PX, PIP_TOP_MARGIN_PX, PIP_VIDEO_HEIGHT_PX,
    PIP_VIDEO_WIDTH_PX, PendingEpisodeTransition, PipCorner, PlayerMenu, Session,
    addon::Meta,
    i18n::{TextKey, tr},
    player::{Control, PlaybackState, PlayerStats, Track},
    server,
    store::{
        AudioLeveler, Entry, EpisodeWatchState, PLAYBACK_SPEED_PRESETS, SUB_BG_COLORS,
        SUB_OFFSET_MAX, SUB_OFFSET_STEP, SUB_SIZE_MAX, SUB_SIZE_MIN, SUB_SIZE_STEP,
        SUB_TEXT_COLORS, parse_css_hex_rgba,
    },
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};
use std::{collections::BTreeSet, sync::Arc, time::Duration};

const PLAYER_LOADING_PULSE_DURATION: Duration = Duration::from_millis(1800);

fn telemetry_status(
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

fn drop_color(drops: u64) -> RgbToken {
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

fn language_name(code: &str) -> Option<&'static str> {
    match code {
        "en" | "eng" => Some("English"),
        "es" | "spa" => Some("Spanish"),
        "fr" | "fra" | "fre" => Some("French"),
        "de" | "deu" | "ger" => Some("German"),
        "ja" | "jpn" => Some("Japanese"),
        "pt" | "por" => Some("Portuguese"),
        "it" | "ita" => Some("Italian"),
        "ko" | "kor" => Some("Korean"),
        "zh" | "zho" | "chi" => Some("Chinese"),
        "ru" | "rus" => Some("Russian"),
        "ar" | "ara" => Some("Arabic"),
        "hi" | "hin" => Some("Hindi"),
        "nl" | "nld" | "dut" => Some("Dutch"),
        "pl" | "pol" => Some("Polish"),
        "tr" | "tur" => Some("Turkish"),
        "sv" | "swe" => Some("Swedish"),
        _ => None,
    }
}

fn format_language(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut parts = trimmed.split(['-', '_']);
    let base = parts.next().unwrap_or("").to_ascii_lowercase();
    let region = parts.next().map(str::trim).filter(|r| !r.is_empty());
    if let Some(name) = language_name(&base) {
        return match region {
            Some(r) => format!("{name} ({})", r.to_ascii_uppercase()),
            None => name.to_owned(),
        };
    }
    if trimmed.len() <= 3 && trimmed.chars().all(|c| c.is_ascii_alphabetic()) {
        trimmed.to_ascii_uppercase()
    } else {
        let mut chars = trimmed.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
            None => String::new(),
        }
    }
}

fn title_mentions_language(title: &str, raw_lang: &str, display_lang: &str) -> bool {
    let title_lower = title.to_ascii_lowercase();
    let display_base = display_lang
        .split('(')
        .next()
        .unwrap_or(display_lang)
        .trim()
        .to_ascii_lowercase();
    if display_base.len() >= 4 && title_lower.contains(&display_base) {
        return true;
    }
    let raw_lower = raw_lang.trim().to_ascii_lowercase();
    let raw_base = raw_lower.split(['-', '_']).next().unwrap_or("");
    title_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| !tok.is_empty() && (tok == raw_lower || tok == raw_base))
}

fn track_label(track: &Track) -> String {
    let title = track.title.trim();
    let lang = track.lang.trim();
    match (title, lang) {
        ("", "") => format!("Track {}", track.id),
        (title, "") => title.to_owned(),
        ("", lang) => format_language(lang),
        (title, lang) => {
            let lang_display = format_language(lang);
            if title.eq_ignore_ascii_case(lang) || title.eq_ignore_ascii_case(&lang_display) {
                lang_display
            } else if title_mentions_language(title, lang, &lang_display) {
                title.to_owned()
            } else {
                format!("{title} ({lang_display})")
            }
        }
    }
}

fn format_speed_label(speed: f64) -> String {
    if (speed - speed.round()).abs() < 0.001 {
        format!("{speed:.0}x")
    } else if ((speed * 10.0) - (speed * 10.0).round()).abs() < 0.001 {
        format!("{speed:.1}x")
    } else {
        format!("{speed:.2}x")
    }
}

const VOLUME_SCROLL_PIXEL_STEP: f32 = 24.0;
const VOLUME_SCROLL_MAX_STEPS: f32 = 26.0;

fn volume_scroll_steps(delta: ScrollDelta, accum: &mut f32) -> i32 {
    match delta {
        ScrollDelta::Lines(p) => {
            *accum = 0.0;
            if p.y > 0.0 {
                1
            } else if p.y < 0.0 {
                -1
            } else {
                0
            }
        }
        ScrollDelta::Pixels(p) => {
            let y = f32::from(p.y);
            if !y.is_finite() || y == 0.0 {
                return 0;
            }
            if (*accum > 0.0 && y < 0.0) || (*accum < 0.0 && y > 0.0) {
                *accum = 0.0;
            }
            *accum += y;
            let raw_steps = (*accum / VOLUME_SCROLL_PIXEL_STEP).trunc();
            if raw_steps == 0.0 {
                return 0;
            }
            let clamped = raw_steps.clamp(-VOLUME_SCROLL_MAX_STEPS, VOLUME_SCROLL_MAX_STEPS) as i32;
            *accum = if raw_steps.abs() > VOLUME_SCROLL_MAX_STEPS {
                0.0
            } else {
                *accum - raw_steps * VOLUME_SCROLL_PIXEL_STEP
            };
            clamped
        }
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

fn control_icon_btn(
    id: impl Into<ElementId>,
    svg_bytes: &'static [u8],
    size_px: f32,
    active: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(sp(42.))
        .rounded(sp(10.))
        .bg(if active {
            ca(ACCENT_SOFT)
        } else {
            ca(TRANSPARENT)
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s.bg(ca(ACCENT_BORDER))
            } else {
                s.bg(ca(SURFACE_HOVER))
            }
        })
        .child(icons::icon(
            svg_bytes,
            size_px,
            if active { ch(ACCENT) } else { cha(FG_PRIMARY) },
        ))
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.wake_player_overlay();
            action(s);
            cx.notify();
        }))
}

fn popup_action_pill(
    id: impl Into<ElementId>,
    icon_bytes: &'static [u8],
    label: &'static str,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .h(sp(36.))
        .px(sp(12.))
        .rounded_full()
        .bg(ca(SURFACE_HOVER))
        .border_1()
        .border_color(ca(BORDER_MEDIUM))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_STRONG)))
        .child(icons::icon(icon_bytes, 14., cha(FG_PRIMARY)))
        .child(label)
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            action(s, cx);
            cx.notify();
        }))
}

impl Session {
    fn update_video_surface(&mut self, window: &Window, cx: &Context<Self>) {
        use num_traits::ToPrimitive;
        let size = window.viewport_size();
        let physical = |v: Pixels| {
            (f32::from(v) * window.scale_factor())
                .round()
                .to_u32()
                .filter(|n| *n > 0)
        };
        if let (Some(w), Some(h)) = (physical(size.width), physical(size.height))
            && self.video_viewport != Some((w, h))
        {
            self.send_control(Control::VideoViewport(w, h));
            self.video_viewport = Some((w, h));
        }
        self.frame_metrics.draw_pending_with_speed(
            &self.player_stats,
            self.playback_state.paused,
            self.playback_state.speed,
        );
        if self.is_native_video_active() {
            return;
        }
        let Some(frames) = self.video_rx.take() else {
            return;
        };
        let generation = self.playback_generation;
        cx.spawn(async move |this, cx| {
            while let Ok(buffer) = frames.recv().await {
                let active = this.update(cx, |s, cx| {
                    if s.playing.is_none() || s.playback_generation != generation {
                        return false;
                    }
                    let frame = Arc::new(RenderImage::new([image::Frame::new(buffer)]));
                    if let Some(old) = s.frame.replace(frame) {
                        cx.drop_image(old, None);
                    }
                    s.frame_metrics.queue_frame();
                    cx.notify();
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn render_player(&mut self, window: &mut Window, cx: &Context<Self>) -> Stateful<Div> {
        if self.playing.is_none() {
            if let Some(pending) = self.pending_episode.clone() {
                return self.render_pending_episode_stage(&pending, cx);
            }
            return div().id("player-empty").size_full().bg(c(PURE_BLACK));
        }

        self.update_video_surface(window, cx);
        let mouse = window.mouse_position();
        self.player_overlay
            .seed_mouse_pos((f32::from(mouse.x), f32::from(mouse.y)));
        self.arm_player_overlay_timer(cx);

        let mut missing_art = Vec::new();
        if let Some(entry) = self.playing.as_ref() {
            if !self.native_video_ready && self.frame.is_none() {
                if let Some(url) = self.next_art_to_request(&[
                    entry.meta.background.as_ref(),
                    entry.meta.poster.as_ref(),
                ]) {
                    missing_art.push(url.to_owned());
                }
                if let Some(url) = entry.meta.logo.as_ref()
                    && self.needs_art(url)
                {
                    missing_art.push(url.clone());
                }
            }
            if self.player_menu == PlayerMenu::SideDrawer {
                let current_season = entry
                    .meta
                    .videos
                    .iter()
                    .find(|v| v.id == entry.video_id)
                    .map(|v| v.season)
                    .unwrap_or(self.screen.season);
                let selected_season = if entry
                    .meta
                    .videos
                    .iter()
                    .any(|v| v.season == self.screen.season)
                {
                    self.screen.season
                } else {
                    current_season
                };
                for v in entry
                    .meta
                    .videos
                    .iter()
                    .filter(|v| v.season == selected_season)
                {
                    if let Some(url) = self.next_art_to_request(&[
                        v.thumbnail.as_ref(),
                        entry.meta.background.as_ref(),
                        entry.meta.poster.as_ref(),
                    ]) {
                        missing_art.push(url.to_owned());
                    }
                }
            }
        }
        for url in missing_art {
            self.request_art(&url);
        }

        let Some(entry) = self.playing.as_ref() else {
            return div().id("player-empty").size_full().bg(c(PURE_BLACK));
        };
        let overlay_hidden = self.player_overlay.is_hidden();
        let overlay_visible = !overlay_hidden || self.player_menu != PlayerMenu::None;

        let video_layer = self.render_player_video_surface(entry, cx);
        let top_bar = overlay_visible.then(|| self.render_player_top_bar(entry, window, cx));
        let debug_overlay = self
            .player_stats_open
            .then(|| self.render_player_debug_overlay(cx));

        let has_videos = !entry.meta.videos.is_empty();
        let side_tab = (!overlay_hidden && has_videos && self.player_menu == PlayerMenu::None)
            .then(|| self.render_player_side_tab(cx));
        let side_drawer = (self.player_menu == PlayerMenu::SideDrawer)
            .then(|| self.render_player_side_drawer(entry, cx));

        let bottom_bar = overlay_visible.then(|| self.render_player_bottom_bar(entry, cx));
        let popup_menu = self.render_player_popup_menu(cx);
        let next_episode_card = (self.player_menu == PlayerMenu::None)
            .then(|| self.render_next_episode_overlay(entry, cx))
            .flatten();
        let skip_segment_pill = (self.player_menu == PlayerMenu::None
            && next_episode_card.is_none())
        .then(|| self.render_skip_segment_overlay(entry, overlay_visible, cx))
        .flatten();

        let toast = self
            .toast
            .as_ref()
            .filter(|t| !t.is_empty())
            .cloned()
            .map(|msg| {
                div()
                    .id("player-toast-wrap")
                    .absolute()
                    .bottom(sp(116.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(toast_banner_pill("player-toast", msg, cx, |s, _| {
                        s.dismiss_toast();
                    }))
            });

        let mouse_exit_entity = cx.entity().downgrade();
        let mouse_exit_watcher = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let entity = mouse_exit_entity.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = entity.update(cx, |s, cx| {
                            s.hide_player_overlay_on_focus_loss(cx);
                        });
                    }
                });
            },
        )
        .size_0();

        let stage = div()
            .id("player-stage")
            .size_full()
            .relative()
            .overflow_hidden()
            .on_mouse_move(cx.listener(|s, ev: &MouseMoveEvent, _, cx| {
                s.on_player_mouse_move(ev.position, cx);
            }))
            .child(mouse_exit_watcher)
            .child(video_layer)
            .children(top_bar)
            .children(side_tab)
            .children(bottom_bar)
            .children(debug_overlay)
            .children(side_drawer)
            .children(skip_segment_pill)
            .children(next_episode_card)
            .children(popup_menu)
            .children(toast);
        if self.native_video_ready {
            stage
        } else {
            stage.bg(c(PURE_BLACK))
        }
    }

    fn render_skip_segment_overlay(
        &self,
        entry: &Entry,
        overlay_visible: bool,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let segment = self.active_skip_segment(entry)?;
        let title = segment.kind.button_title();
        let bottom_offset = if overlay_visible { sp(112.) } else { sp(24.) };

        Some(
            div()
                .id("player-skip-segment-btn")
                .absolute()
                .right(sp(24.))
                .bottom(bottom_offset)
                .h(sp(44.))
                .px(sp(18.))
                .rounded_full()
                .bg(glass_panel_bg())
                .border_1()
                .border_color(ca(BORDER_GLASS))
                .shadow(glass_shadow())
                .flex()
                .items_center()
                .gap(sp(8.))
                .cursor_pointer()
                .hover(|s| s.border_color(ca(BORDER_ACTIVE)))
                .on_hover(cx.listener(|s, hovered, _, cx| {
                    if !s.player_overlay.is_hidden() {
                        s.player_hud_hovered = *hovered;
                        if *hovered {
                            s.wake_player_overlay();
                        } else {
                            s.arm_player_overlay_timer(cx);
                        }
                    } else if !*hovered && s.player_hud_hovered {
                        s.player_hud_hovered = false;
                        s.arm_player_overlay_timer(cx);
                    }
                }))
                .on_click(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.player_hud_hovered = false;
                    s.skip_active_segment();
                    if !s.player_overlay.is_hidden() {
                        s.arm_player_overlay_timer(cx);
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_PRIMARY))
                        .whitespace_nowrap()
                        .child(title),
                )
                .child(icons::icon(icons::NEXT, 15., cha(FG_PRIMARY)))
                .tip_with_shortcut(title, "Enter"),
        )
    }

    fn render_next_episode_overlay(
        &self,
        entry: &Entry,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (next_video, secs_left) = self.next_episode_countdown(entry)?;
        let ep_code = format!("S{:02}E{:02}", next_video.season, next_video.episode);
        let ep_line = if next_video.title.trim().is_empty() {
            ep_code
        } else {
            format!("{ep_code} — {}", next_video.title)
        };

        let badge_text = if self.will_autoplay_next() {
            format!("Playing in {secs_left}s")
        } else {
            "Up Next".to_owned()
        };

        Some(
            div()
                .id("player-next-episode-card")
                .absolute()
                .right(sp(24.))
                .bottom(sp(112.))
                .w(sp(340.))
                .max_w(relative(0.92))
                .p(sp(16.))
                .rounded(sp(16.))
                .bg(ca(OVERLAY_PANEL))
                .border_1()
                .border_color(ca(BORDER_MEDIUM))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(sp(10.))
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
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(ca(FG_TERTIARY))
                                .child("UP NEXT"),
                        )
                        .child(
                            div()
                                .px(sp(9.))
                                .py(sp(3.))
                                .rounded_full()
                                .bg(ca(ACCENT_SOFT))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(badge_text),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .line_clamp(2)
                        .child(ep_line),
                )
                .child(
                    row()
                        .gap(sp(8.))
                        .child(
                            div()
                                .id("next-ep-play-now")
                                .flex_1()
                                .h(sp(36.))
                                .rounded_full()
                                .bg(c(ACTION))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(sp(6.))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(ca(FG_PRIMARY))
                                .cursor_pointer()
                                .hover(|s| s.bg(c(ACTION_HOVER)))
                                .child(icons::icon(icons::PLAY, 14., cha(FG_PRIMARY)))
                                .child("Play Now")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.play_next_episode();
                                    cx.notify();
                                }))
                                .tip("Play next episode now"),
                        )
                        .child(
                            div()
                                .id("next-ep-cancel")
                                .h(sp(36.))
                                .px(sp(16.))
                                .rounded_full()
                                .bg(ca(SURFACE))
                                .border_1()
                                .border_color(ca(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_SECONDARY))
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                                .child("Cancel")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.player_hud_hovered = false;
                                    s.wake_player_overlay();
                                    s.dismiss_next_episode_overlay();
                                    s.arm_player_overlay_timer(cx);
                                    cx.notify();
                                }))
                                .tip("Dismiss Up Next notification"),
                        ),
                ),
        )
    }

    pub(crate) fn format_player_title(meta: &Meta, video_id: &str) -> String {
        meta.videos
            .iter()
            .find(|v| v.id == video_id)
            .map(|v| {
                let ep_title = v.title.trim();
                if ep_title.is_empty() {
                    format!("{} · S{:02}E{:02}", meta.name, v.season, v.episode)
                } else {
                    format!(
                        "{} · S{:02}E{:02} · {ep_title}",
                        meta.name, v.season, v.episode
                    )
                }
            })
            .unwrap_or_else(|| meta.name.clone())
    }

    fn render_player_loading_backdrop_loaded(&self, meta: &Meta) -> Div {
        let backdrop =
            self.art_cover_chain_loaded(&[meta.background.as_ref(), meta.poster.as_ref()]);
        let logo_image = meta
            .logo
            .as_deref()
            .and_then(|url| self.loaded_art(url).cloned());
        let logo_view = if let Some(image) = logo_image {
            div()
                .w(sp(340.))
                .h(sp(120.))
                .flex()
                .items_center()
                .justify_center()
                .child(contained_logo(image, Some(sp(340.)), sp(120.)))
        } else {
            div()
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icons::BRAND, 72., ch(ACCENT)))
        };
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(div().absolute().inset_0().opacity(0.35).child(backdrop))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .max_w(sp(560.))
                    .px(sp(24.))
                    .child(logo_view)
                    .with_animation(
                        "player-loading-logo-pulse",
                        Animation::new(PLAYER_LOADING_PULSE_DURATION)
                            .repeat()
                            .with_easing(bounce(ease_in_out)),
                        |el, delta| el.opacity(1.0 - 0.62 * delta),
                    ),
            )
    }

    fn render_player_loading_backdrop(&mut self, meta: &Meta) -> Div {
        self.request_art_chain(&[meta.background.as_ref(), meta.poster.as_ref()]);
        if let Some(url) = meta.logo.as_ref() {
            self.request_art(url);
        }
        self.render_player_loading_backdrop_loaded(meta)
    }

    fn render_pending_episode_stage(
        &mut self,
        pending: &PendingEpisodeTransition,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let title_text = Self::format_player_title(&pending.meta, &pending.video_id);
        let loading_surface = self.render_player_loading_backdrop(&pending.meta);

        let top_bar = div()
            .id("player-top-bar")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .px(sp(24.))
            .py(sp(18.))
            .bg(scrim_top())
            .flex()
            .items_center()
            .child(
                div()
                    .id("player-back")
                    .size(sp(42.))
                    .rounded(sp(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(icons::CHEVRON_BACK, 22., cha(FG_PRIMARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.cancel_pending_episode();
                        cx.notify();
                    }))
                    .tip_with_shortcut("Cancel", "Esc"),
            )
            .child(
                div().flex_1().min_w_0().px(sp(14.)).child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(FG_PRIMARY))
                        .truncate()
                        .child(title_text),
                ),
            );

        div()
            .id("player-stage")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(c(PURE_BLACK))
            .child(loading_surface)
            .child(top_bar)
    }

    fn render_player_video_surface(&self, entry: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let content = if self.native_video_ready {
            div().size_full()
        } else if let Some(frame) = self.frame.clone() {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(img(frame).size_full().object_fit(ObjectFit::Contain))
        } else {
            self.render_player_loading_backdrop_loaded(&entry.meta)
        };

        div()
            .id("picture")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(content)
            .on_click(cx.listener(|s, ev: &ClickEvent, window, cx| {
                if s.player_menu != PlayerMenu::None {
                    s.player_menu = PlayerMenu::None;
                    s.wake_player_overlay();
                    s.arm_player_overlay_timer(cx);
                } else if s.player_overlay.is_hidden() {
                    s.wake_player_overlay();
                    s.arm_player_overlay_timer(cx);
                } else {
                    s.wake_player_overlay();
                    s.send_control(Control::Pause);
                    if ev.click_count() == 2 {
                        window.toggle_fullscreen();
                    }
                    s.arm_player_overlay_timer(cx);
                }
                cx.notify();
            }))
    }

    fn render_player_top_bar(
        &self,
        entry: &Entry,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let title_text = Self::format_player_title(&entry.meta, &entry.video_id);

        let stats_pill = self.player_stats_open.then(|| {
            let stats = &self.player_stats;
            let metrics = &self.frame_metrics;
            let recent_drops = metrics.recent_drops.total();
            let (_, status_color, _) = telemetry_status(stats, metrics, &self.playback_state);
            let drop_hex = drop_color(recent_drops);
            div()
                .id("player-fps-pill")
                .h(sp(34.))
                .px(sp(12.))
                .rounded_full()
                .bg(ca(OVERLAY_PANEL))
                .border_1()
                .border_color(status_color)
                .flex()
                .items_center()
                .gap(sp(6.))
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                .child(div().size(sp(7.)).rounded_full().bg(status_color))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .whitespace_nowrap()
                        .child(format!("{:.0} fps", metrics.presented_fps)),
                )
                .when(recent_drops > 0, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(drop_hex))
                            .whitespace_nowrap()
                            .child(format!("· {recent_drops} drops/s")),
                    )
                })
                .when(recent_drops == 0 && metrics.recent_late_frames > 0, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ch(WARNING))
                            .whitespace_nowrap()
                            .child(format!("· {} late/s", metrics.recent_late_frames)),
                    )
                })
                .on_click(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.wake_player_overlay();
                    s.set_player_stats_open(false);
                    cx.notify();
                }))
                .tip_with_shortcut("Hide Debug Telemetry", "D")
        });

        let clock_pill = self.data.show_player_clock.then(|| {
            let now = chrono::Local::now().format("%H:%M").to_string();
            div()
                .h(sp(34.))
                .px(sp(12.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_PRIMARY))
                .child(now)
        });

        let fullscreen = window.is_fullscreen();

        div()
            .id("player-top-bar")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(sp(82.))
            .bg(player_scrim_top())
            .px(sp(20.))
            .pt(sp(14.))
            .flex()
            .items_center()
            .justify_between()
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
                s.player_menu = PlayerMenu::None;
                s.wake_player_overlay();
                cx.notify();
            }))
            .child(
                div()
                    .id("player-back")
                    .size(sp(42.))
                    .rounded(sp(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(icons::CHEVRON_BACK, 22., cha(FG_PRIMARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.stop_playback();
                        cx.notify();
                    }))
                    .tip_with_shortcut("Exit Player", "Esc"),
            )
            .child(
                div().flex_1().min_w_0().px(sp(14.)).child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(FG_PRIMARY))
                        .truncate()
                        .child(title_text),
                ),
            )
            .child(
                row()
                    .gap(sp(10.))
                    .children(stats_pill)
                    .children(clock_pill)
                    .child(
                        div()
                            .id("player-fullscreen")
                            .size(sp(42.))
                            .rounded(sp(10.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(
                                if fullscreen {
                                    icons::MINIMIZE
                                } else {
                                    icons::MAXIMIZE
                                },
                                20.,
                                cha(FG_PRIMARY),
                            ))
                            .on_click(cx.listener(|s, _, w, cx| {
                                cx.stop_propagation();
                                s.wake_player_overlay();
                                w.toggle_fullscreen();
                                cx.notify();
                            }))
                            .tip_with_shortcut(
                                if fullscreen {
                                    "Exit Fullscreen"
                                } else {
                                    "Enter Fullscreen"
                                },
                                "F",
                            ),
                    ),
            )
    }

    fn render_player_debug_overlay(&self, cx: &Context<Self>) -> Stateful<Div> {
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

    fn render_player_side_tab(&self, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("player-side-tab")
            .absolute()
            .right(sp(0.))
            .top(relative(0.44))
            .w(sp(34.))
            .h(sp(84.))
            .rounded_l(sp(42.))
            .bg(ca(OVERLAY_PANEL))
            .border_1()
            .border_r_0()
            .border_color(ca(BORDER_MEDIUM))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_STRONG)))
            .on_hover(cx.listener(|s, hovered, _, cx| {
                s.player_hud_hovered = *hovered;
                if *hovered {
                    s.wake_player_overlay();
                } else {
                    s.arm_player_overlay_timer(cx);
                }
            }))
            .child(icons::icon(icons::CHEVRON_BACK, 18., cha(FG_PRIMARY)))
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.player_hud_hovered = false;
                s.wake_player_overlay();
                s.player_menu = PlayerMenu::SideDrawer;
                cx.notify();
            }))
            .tip_with_shortcut("Open Episode Drawer", "I")
    }

    fn render_player_side_drawer(&self, entry: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let seasons: Vec<u32> = entry
            .meta
            .videos
            .iter()
            .map(|v| v.season)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let current_ep_season = entry
            .meta
            .videos
            .iter()
            .find(|v| v.id == entry.video_id)
            .map(|v| v.season);

        let selected_season = if seasons.contains(&self.screen.season) {
            self.screen.season
        } else {
            current_ep_season
                .or_else(|| seasons.first().copied())
                .unwrap_or(1)
        };

        let season_summary = self.data.season_watch_summary(
            &entry.meta,
            selected_season,
            chrono::Utc::now().date_naive(),
        );

        let mut meta_parts = Vec::new();
        if let Some(year) = &entry.meta.year {
            meta_parts.push(year.clone());
        }
        if let Some(runtime) = &entry.meta.runtime {
            meta_parts.push(runtime.clone());
        }
        if let Some(rating) = &entry.meta.rating {
            meta_parts.push(format!("★ {rating}"));
        }
        if season_summary.total > 0 {
            meta_parts.push(format!(
                "{}/{} watched",
                season_summary.watched, season_summary.total
            ));
        }
        let release_info = meta_parts.join("  ·  ");

        let mut season_pills = div()
            .id("drawer-seasons")
            .max_h(sp(104.))
            .overflow_y_scroll()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(sp(6.));
        for (idx, season) in seasons.iter().copied().enumerate() {
            let active = season == selected_season;
            let label = if season == 0 {
                "Specials".to_owned()
            } else {
                format!("Season {season}")
            };
            season_pills = season_pills.child(
                div()
                    .id(("drawer-season", idx))
                    .h(sp(32.))
                    .px(sp(12.))
                    .rounded_full()
                    .bg(if active { c(ACCENT) } else { ca(SURFACE) })
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .whitespace_nowrap()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.bg(c(ACCENT_HOVER)).border_color(c(ACCENT_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                        }
                    })
                    .child(label.clone())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.screen.season = season;
                        cx.notify();
                    }))
                    .tip(format!("Switch to {label}")),
            );
        }

        let mut ep_list = div()
            .id("drawer-episodes")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(sp(6.));

        let watch_states = self.data.episode_watch_states(&entry.meta.kind);

        for (idx, video) in entry
            .meta
            .videos
            .iter()
            .filter(|v| v.season == selected_season)
            .enumerate()
        {
            let is_current = video.id == entry.video_id;
            let watch_state = watch_states
                .get(video.id.as_str())
                .copied()
                .unwrap_or(EpisodeWatchState::Unwatched);
            let watched = watch_state.is_watched();
            let progress = watch_state.progress();
            let thumb = crate::ui::board::art_cover_rounded_chain_loaded(
                self,
                &[
                    video.thumbnail.as_ref(),
                    entry.meta.background.as_ref(),
                    entry.meta.poster.as_ref(),
                ],
                8.,
                Some((icons::TV, 18.)),
            );
            let ep_id = video.id.clone();
            let ep_id_watch = video.id.clone();
            let ep_season = video.season;
            let ep_tip = if is_current {
                format!("Currently playing E{:02}", video.episode)
            } else if video.title.trim().is_empty() {
                format!("Switch to E{:02}", video.episode)
            } else {
                format!("Switch to E{:02} — {}", video.episode, video.title.trim())
            };

            let watch_btn = div()
                .id(("drawer-ep-watch", idx))
                .size(sp(26.))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .when(watched, |d| {
                    d.bg(c(ACTION))
                        .border_color(c(ACTION))
                        .hover(|s| s.bg(c(ACTION_HOVER)).border_color(c(ACTION_HOVER)))
                })
                .when(!watched, |d| {
                    d.bg(ca(SURFACE))
                        .border_color(ca(BORDER_MEDIUM))
                        .hover(|s| s.bg(ca(ACTION_SOFT)).border_color(c(ACTION)))
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icons::icon(
                    icons::CHECK,
                    12.,
                    if watched {
                        cha(FG_PRIMARY)
                    } else {
                        cha(FG_SECONDARY)
                    },
                ))
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.wake_player_overlay();
                    if let Some(meta) = s.playing.as_ref().map(|e| e.meta.clone()) {
                        s.toggle_watched(meta, ep_id_watch.clone());
                    }
                    cx.notify();
                }))
                .tip(if watched {
                    "Mark episode as unwatched"
                } else {
                    "Mark episode as watched"
                });

            ep_list = ep_list.child(
                div()
                    .id(("drawer-ep", idx))
                    .p(sp(8.))
                    .rounded(sp(10.))
                    .bg(if is_current {
                        ca(ACCENT_SOFT)
                    } else {
                        ca(SURFACE)
                    })
                    .border_1()
                    .border_color(if is_current {
                        c(ACCENT)
                    } else if watched {
                        ca(ACTION_BORDER)
                    } else {
                        ca(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .gap(sp(10.))
                    .cursor_pointer()
                    .hover(move |s| {
                        if is_current {
                            s.bg(ca(ACCENT_SOFT)).border_color(c(ACCENT_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER))
                        }
                    })
                    .child(
                        div()
                            .relative()
                            .w(sp(88.))
                            .h(sp(50.))
                            .flex_shrink_0()
                            .rounded(sp(8.))
                            .overflow_hidden()
                            .bg(c(CARD_BG))
                            .child(thumb)
                            .when(is_current, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .rounded(sp(8.))
                                        .bg(ca(THUMB_SCRIM))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icons::icon(icons::PLAY, 16., ch(ACCENT_HOVER))),
                                )
                            })
                            .when(watched && !is_current, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(sp(4.))
                                        .right(sp(4.))
                                        .size(sp(18.))
                                        .rounded_full()
                                        .bg(c(ACTION))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icons::icon(icons::CHECK, 10., cha(FG_PRIMARY))),
                                )
                            })
                            .when_some(progress, |d, pct| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(sp(4.))
                                        .right(sp(4.))
                                        .bottom(sp(4.))
                                        .h(sp(3.))
                                        .rounded_full()
                                        .bg(ca(PROGRESS_TRACK))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(pct.clamp(0.03, 1.0)))
                                                .bg(c(ACCENT)),
                                        ),
                                )
                            }),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(2.))
                            .child(
                                row()
                                    .gap(sp(6.))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(if is_current {
                                                ch(ACCENT_HOVER)
                                            } else {
                                                cha(FG_TERTIARY)
                                            })
                                            .child(format!("E{:02}", video.episode)),
                                    )
                                    .when(watched, |d| d.child(watched_badge()))
                                    .when_some(watch_state.percent(), |d, pct| {
                                        d.child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(ca(FG_SECONDARY))
                                                .child(format!("{pct}%")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if watched && !is_current {
                                        ca(FG_SECONDARY)
                                    } else {
                                        ca(FG_PRIMARY)
                                    })
                                    .truncate()
                                    .child(video.title.clone()),
                            )
                            .when_some(video.released.as_deref(), |d, rel| {
                                let short = rel.split('T').next().unwrap_or(rel).to_owned();
                                d.child(muted(short))
                            }),
                    )
                    .child(watch_btn)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if is_current {
                            s.player_menu = PlayerMenu::None;
                        } else if let Some(meta) =
                            s.playing.as_ref().map(|e| Arc::new(e.meta.clone()))
                        {
                            s.switch_to_episode(meta, ep_id.clone(), ep_season);
                        }
                        cx.notify();
                    }))
                    .tip(ep_tip),
            );
        }

        div()
            .id("player-side-drawer")
            .absolute()
            .w(sp(390.))
            .max_w(relative(0.92))
            .top(sp(76.))
            .bottom(sp(116.))
            .right(sp(20.))
            .rounded(sp(20.))
            .bg(ca(OVERLAY_PANEL))
            .border_1()
            .border_color(ca(BORDER_MEDIUM))
            .shadow_lg()
            .occlude()
            .p(sp(18.))
            .flex()
            .flex_col()
            .gap(sp(12.))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .justify_between()
                    .items_start()
                    .gap(sp(10.))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(4.))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .truncate()
                                    .child(entry.meta.name.clone()),
                            )
                            .when(!release_info.is_empty(), |d| d.child(muted(release_info))),
                    )
                    .child(
                        div()
                            .id("side-drawer-close")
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
                                s.wake_player_overlay();
                                s.player_menu = PlayerMenu::None;
                                cx.notify();
                            }))
                            .tip_with_shortcut("Close Episode Drawer", "Esc"),
                    ),
            )
            .when(!seasons.is_empty(), |d| d.child(season_pills))
            .child(ep_list)
    }

    fn render_player_bottom_bar(&self, entry: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let state = &self.playback_state;
        let played = if entry.duration > 0. {
            (entry.position / entry.duration).clamp(0., 1.) as f32
        } else {
            0.
        };

        let right_time = if self.player_time_remaining {
            let rem = (entry.duration - entry.position).max(0.);
            format!("-{}", clock(rem))
        } else {
            clock(entry.duration)
        };

        let skip_segments = self.effective_skip_segments(entry);
        let active_segment_at_playhead = skip_segments
            .iter()
            .find(|seg| seg.contains(entry.position, 0.0));
        let seek_tip: SharedString = match active_segment_at_playhead {
            Some(seg) => format!("Click to seek · {}", seg.kind.short_label()).into(),
            None => "Click to seek".into(),
        };

        let mut track_clip = div()
            .relative()
            .size_full()
            .rounded_full()
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative(played))
                    .rounded_full()
                    .bg(c(ACCENT)),
            );

        if entry.duration.is_finite() && entry.duration > 0.0 {
            for segment in &skip_segments {
                let start_frac = (segment.start_time / entry.duration).clamp(0.0, 1.0) as f32;
                let end_frac =
                    (segment.end_time / entry.duration).clamp(f64::from(start_frac), 1.0) as f32;
                let width_frac = (end_frac - start_frac).max(0.0);
                let is_active = segment.contains(entry.position, 0.0);
                let mut seg_bar = div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(start_frac))
                    .w(relative(width_frac))
                    .min_w(sp(4.))
                    .rounded_full()
                    .bg(c(NOTICE))
                    .border_1()
                    .border_color(ca(0x00000047));
                if is_active {
                    seg_bar = seg_bar.shadow(vec![BoxShadow {
                        color: cha(0xf6c700a6),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(6.),
                        spread_radius: px(0.),
                        inset: false,
                    }]);
                }
                track_clip = track_clip.child(seg_bar);
            }
        }

        let seek_row = div()
            .h(sp(32.))
            .flex()
            .items_center()
            .gap(sp(14.))
            .child(
                div()
                    .w(sp(68.))
                    .flex_shrink_0()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .whitespace_nowrap()
                    .child(clock(entry.position)),
            )
            .child(
                div()
                    .id("seek")
                    .flex_1()
                    .py(sp(10.))
                    .cursor_pointer()
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(sp(6.))
                            .rounded_full()
                            .bg(ca(ACCENT_SOFT))
                            .child(track_clip)
                            .child(
                                div()
                                    .absolute()
                                    .top(sp(-4.))
                                    .left(relative(played))
                                    .ml(sp(-7.))
                                    .size(sp(14.))
                                    .rounded_full()
                                    .bg(c(ACCENT_HOVER))
                                    .border_2()
                                    .border_color(ca(FG_PRIMARY))
                                    .shadow_sm(),
                            ),
                    )
                    .on_click(cx.listener(|s, ev: &ClickEvent, w, cx| {
                        cx.stop_propagation();
                        s.wake_player_overlay();
                        if !s.playing.as_ref().is_some_and(|e| e.duration > 0.0) {
                            cx.notify();
                            return;
                        }
                        let scale = w.rem_size() / px(16.0);
                        let inset = px(106.0 * scale);
                        let track_w = w.viewport_size().width - px(218.0 * scale);
                        if track_w > px(1.) {
                            let pos = ((ev.position().x - inset) / track_w).clamp(0., 1.);
                            let pct = (pos * 100.0).clamp(0.0, 99.8);
                            s.send_control(Control::Seek(pct));
                        }
                        cx.notify();
                    }))
                    .tip(seek_tip),
            )
            .child(
                div()
                    .id("time-toggle")
                    .w(sp(74.))
                    .flex_shrink_0()
                    .text_right()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_SECONDARY))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(|s| s.text_color(ca(FG_PRIMARY)))
                    .child(right_time)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.wake_player_overlay();
                        s.player_time_remaining = !s.player_time_remaining;
                        cx.notify();
                    }))
                    .tip(if self.player_time_remaining {
                        "Show total duration"
                    } else {
                        "Show time remaining"
                    }),
            );

        let has_next = entry
            .meta
            .videos
            .windows(2)
            .any(|w| w[0].id == entry.video_id);
        let seek_secs = self.data.seek_seconds.max(1);
        let vol = if state.muted { 0.0 } else { state.volume };
        let vol_frac = (vol / 100.0).clamp(0.0, 1.0) as f32;
        let vol_bar_left = 24.0 + 48.0 + 54.0 + 54.0 + if has_next { 48.0 } else { 0.0 } + 48.0;

        let skip_btn = |id: &'static str, label: String, delta: f64| {
            div()
                .id(id)
                .w(sp(48.))
                .h(sp(42.))
                .rounded(sp(10.))
                .bg(ca(TRANSPARENT))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                .child(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.wake_player_overlay();
                    s.send_control(Control::SeekRelative(delta));
                    cx.notify();
                }))
        };

        let mut left_controls = row()
            .gap(sp(6.))
            .child(
                control_icon_btn(
                    "ctrl-play-pause",
                    if state.paused {
                        icons::PLAY
                    } else {
                        icons::PAUSE
                    },
                    22.,
                    false,
                    cx,
                    |s| s.send_control(Control::Pause),
                )
                .tip_with_shortcut(if state.paused { "Play" } else { "Pause" }, "Space"),
            )
            .child(
                skip_btn(
                    "ctrl-seek-back",
                    format!("-{seek_secs}s"),
                    -(seek_secs as f64),
                )
                .tip_with_shortcut(format!("Seek Back {seek_secs}s"), "←"),
            )
            .child(
                skip_btn(
                    "ctrl-seek-forward",
                    format!("+{seek_secs}s"),
                    seek_secs as f64,
                )
                .tip_with_shortcut(format!("Seek Forward {seek_secs}s"), "→"),
            );

        if has_next {
            left_controls = left_controls.child(
                control_icon_btn("ctrl-next-ep", icons::NEXT, 20., false, cx, |s| {
                    s.play_next_episode()
                })
                .tip("Play Next Episode"),
            );
        }

        left_controls = left_controls.child(
            row()
                .id("vol-controls")
                .gap(sp(6.))
                .items_center()
                .on_scroll(cx.listener(|s, ev: &ScrollEvent, _, cx| {
                    cx.stop_propagation();
                    let steps = volume_scroll_steps(ev.delta, &mut s.player_volume_scroll_accum);
                    if steps > 0 {
                        if s.playback_state.muted {
                            s.playback_state.muted = false;
                            s.send_control(Control::SetMute(false));
                        }
                        for _ in 0..steps {
                            s.send_control(Control::Louder);
                        }
                    } else if steps < 0 {
                        if s.playback_state.muted {
                            return;
                        }
                        for _ in 0..(-steps) {
                            s.send_control(Control::Quieter);
                        }
                    } else {
                        return;
                    }
                    s.wake_player_overlay();
                    cx.notify();
                }))
                .child(
                    control_icon_btn(
                        "ctrl-mute",
                        if state.muted || state.volume <= 0.0 {
                            icons::VOLUME_MUTE
                        } else {
                            icons::VOLUME_HIGH
                        },
                        20.,
                        false,
                        cx,
                        |s| s.send_control(Control::ToggleMute),
                    )
                    .tip_with_shortcut(
                        if state.muted || state.volume <= 0.0 {
                            "Unmute"
                        } else {
                            "Mute"
                        },
                        "M",
                    ),
                )
                .child(
                    div()
                        .id("vol-bar")
                        .w(sp(100.))
                        .py(sp(10.))
                        .cursor_pointer()
                        .child(
                            div()
                                .w_full()
                                .h(sp(5.))
                                .rounded_full()
                                .bg(ca(SURFACE_STRONG))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(vol_frac))
                                        .rounded_full()
                                        .bg(ca(FG_PRIMARY)),
                                ),
                        )
                        .on_click(cx.listener(move |s, ev: &ClickEvent, w, cx| {
                            cx.stop_propagation();
                            s.wake_player_overlay();
                            let scale = w.rem_size() / px(16.0);
                            let ratio = ((ev.position().x - px(vol_bar_left * scale))
                                / px(100.0 * scale))
                            .clamp(0., 1.);
                            let target = (f64::from(ratio) * 100.).round();
                            if target > 0.0 && s.playback_state.muted {
                                s.playback_state.muted = false;
                                s.send_control(Control::SetMute(false));
                            }
                            s.send_control(Control::SetVolume(target));
                            cx.notify();
                        }))
                        .tip_with_shortcut(format!("Volume: {vol:.0}% (click or scroll)"), "↑ / ↓"),
                )
                .child(
                    div()
                        .w(sp(42.))
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(FG_TERTIARY))
                        .whitespace_nowrap()
                        .child(format!("{vol:.0}%")),
                ),
        );

        let menu = self.player_menu;
        let right_controls = row()
            .gap(sp(4.))
            .child(
                control_icon_btn("ctrl-pip", icons::PIP, 20., self.player_pip, cx, |s| {
                    s.toggle_pip();
                })
                .tip_with_shortcut(tr(TextKey::PlayerPip), "P"),
            )
            .child(
                control_icon_btn(
                    "ctrl-stats",
                    icons::NETWORK_STATS,
                    20.,
                    self.player_stats_open,
                    cx,
                    |s| s.set_player_stats_open(!s.player_stats_open),
                )
                .tip_with_shortcut(
                    if self.player_stats_open {
                        "Hide Debug Telemetry"
                    } else {
                        "Show Debug Telemetry"
                    },
                    "D",
                ),
            )
            .child(
                control_icon_btn(
                    "ctrl-speed",
                    icons::SPEED,
                    20.,
                    menu == PlayerMenu::Speed,
                    cx,
                    |s| {
                        s.player_menu = if s.player_menu == PlayerMenu::Speed {
                            PlayerMenu::None
                        } else {
                            PlayerMenu::Speed
                        };
                    },
                )
                .tip_with_shortcut("Playback Speed", "R"),
            )
            .child(
                control_icon_btn(
                    "ctrl-cast",
                    icons::CAST,
                    20.,
                    menu == PlayerMenu::Cast,
                    cx,
                    |s| {
                        if s.player_menu == PlayerMenu::Cast {
                            s.player_menu = PlayerMenu::None;
                        } else {
                            s.player_menu = PlayerMenu::Cast;
                            s.discover_cast_devices();
                        }
                    },
                )
                .tip("Cast to Device"),
            )
            .child(
                control_icon_btn(
                    "ctrl-subtitles",
                    icons::SUBTITLES,
                    20.,
                    menu == PlayerMenu::Subtitles,
                    cx,
                    |s| {
                        s.player_menu = if s.player_menu == PlayerMenu::Subtitles {
                            PlayerMenu::None
                        } else {
                            PlayerMenu::Subtitles
                        };
                    },
                )
                .tip_with_shortcut("Subtitles", "S"),
            )
            .child(
                control_icon_btn(
                    "ctrl-audio",
                    icons::AUDIO_TRACKS,
                    20.,
                    menu == PlayerMenu::Audio,
                    cx,
                    |s| {
                        s.player_menu = if s.player_menu == PlayerMenu::Audio {
                            PlayerMenu::None
                        } else {
                            PlayerMenu::Audio
                        };
                    },
                )
                .tip_with_shortcut("Audio Tracks", "A"),
            )
            .child(
                control_icon_btn(
                    "ctrl-options",
                    icons::MORE_HORIZONTAL,
                    20.,
                    menu == PlayerMenu::Options,
                    cx,
                    |s| {
                        s.player_menu = if s.player_menu == PlayerMenu::Options {
                            PlayerMenu::None
                        } else {
                            PlayerMenu::Options
                        };
                    },
                )
                .tip("More Options"),
            );

        div()
            .id("player-bottom-bar")
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .bg(player_scrim_bottom())
            .px(sp(24.))
            .pt(sp(28.))
            .pb(sp(14.))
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
                s.player_menu = PlayerMenu::None;
                s.wake_player_overlay();
                cx.notify();
            }))
            .child(seek_row)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(left_controls)
                    .child(right_controls),
            )
    }

    fn render_player_popup_menu(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        match self.player_menu {
            PlayerMenu::None | PlayerMenu::SideDrawer => None,
            PlayerMenu::Audio => Some(self.render_audio_popup(cx)),
            PlayerMenu::Subtitles => Some(self.render_subtitles_popup(cx)),
            PlayerMenu::Speed => Some(self.render_speed_popup(cx)),
            PlayerMenu::Cast => Some(self.render_cast_popup(cx)),
            PlayerMenu::Options => Some(self.render_options_popup(cx)),
        }
    }

    fn popup_shell(&self, width: f32) -> Stateful<Div> {
        div()
            .id("player-popup")
            .absolute()
            .right(sp(28.))
            .bottom(sp(108.))
            .w(sp(width))
            .max_w(relative(0.92))
            .max_h(relative(0.72))
            .overflow_y_scroll()
            .p(sp(14.))
            .rounded(sp(16.))
            .bg(glass_modal_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .occlude()
            .flex()
            .flex_col()
            .gap(sp(10.))
            .on_click(|_, _, cx| cx.stop_propagation())
    }

    fn render_audio_popup(&self, cx: &Context<Self>) -> Stateful<Div> {
        let tracks: Vec<&Track> = self
            .playback_state
            .tracks
            .iter()
            .filter(|t| t.kind == "audio")
            .collect();

        let body = if tracks.is_empty() {
            div().child(
                popup_action_pill(
                    "audio-cycle-fallback",
                    icons::AUDIO_TRACKS,
                    "Cycle Audio Track",
                    cx,
                    |s, _| s.send_control(Control::Audio),
                )
                .tip("Cycle to next audio track"),
            )
        } else {
            let mut list = div()
                .id("audio-track-list")
                .max_h(sp(260.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(sp(4.));
            for (idx, track) in tracks.into_iter().enumerate() {
                let id = track.id;
                let selected = track.selected;
                let label = track_label(track);
                let tip = if selected {
                    format!("Active audio: {label}")
                } else {
                    format!("Select audio: {label}")
                };
                list = list.child(
                    div()
                        .id(("audio-track", idx))
                        .h(sp(38.))
                        .px(sp(12.))
                        .rounded(sp(8.))
                        .bg(if selected {
                            ca(SURFACE)
                        } else {
                            ca(TRANSPARENT)
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(sp(8.))
                        .text_sm()
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if selected {
                            ca(FG_PRIMARY)
                        } else {
                            ca(FG_SECONDARY)
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .when(selected, |d| {
                            d.child(div().size(sp(8.)).rounded_full().bg(c(ACTION)))
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.send_control(Control::SelectAudio(id));
                            cx.notify();
                        }))
                        .tip(tip),
                );
            }
            div().child(list)
        };

        let current_leveler = self.data.player_prefs.audio_leveler;
        let mut leveler_pills = row().gap(sp(6.));
        for (idx, leveler) in AudioLeveler::ALL.into_iter().enumerate() {
            let active = current_leveler == leveler;
            leveler_pills = leveler_pills.child(
                div()
                    .id(("audio-leveler", idx))
                    .flex_1()
                    .h(sp(32.))
                    .px(sp(8.))
                    .rounded_full()
                    .bg(if active { c(ACCENT) } else { ca(SURFACE) })
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.bg(c(ACCENT_HOVER)).border_color(c(ACCENT_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                        }
                    })
                    .child(leveler.label())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.set_audio_leveler(leveler);
                        cx.notify();
                    }))
                    .tip(format!(
                        "Volume leveling: {} — {}",
                        leveler.label(),
                        leveler.description()
                    )),
            );
        }

        self.popup_shell(280.)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child("AUDIO TRACKS"),
            )
            .child(body)
            .child(
                column()
                    .pt(sp(10.))
                    .border_t_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .gap(sp(6.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("VOLUME LEVELING"),
                    )
                    .child(leveler_pills)
                    .child(muted(current_leveler.description())),
            )
    }

    fn render_subtitles_popup(&self, cx: &Context<Self>) -> Stateful<Div> {
        let sub_tracks: Vec<&Track> = self
            .playback_state
            .tracks
            .iter()
            .filter(|t| t.kind == "sub")
            .collect();
        let any_selected = sub_tracks.iter().any(|t| t.selected);

        let mut list = div()
            .id("sub-track-list")
            .max_h(sp(260.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(sp(4.))
            .child(
                div()
                    .id("sub-off")
                    .h(sp(38.))
                    .px(sp(12.))
                    .rounded(sp(8.))
                    .bg(if !any_selected {
                        ca(SURFACE)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(8.))
                    .text_sm()
                    .font_weight(if !any_selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if !any_selected {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                    .child("Off")
                    .when(!any_selected, |d| {
                        d.child(div().size(sp(8.)).rounded_full().bg(c(ACTION)))
                    })
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.send_control(Control::SelectSub(None));
                        cx.notify();
                    }))
                    .tip("Disable subtitles"),
            );

        for (idx, track) in sub_tracks.into_iter().enumerate() {
            let id = track.id;
            let selected = track.selected;
            let label = track_label(track);
            let tip = if selected {
                format!("Active subtitle: {label}")
            } else {
                format!("Select subtitle: {label}")
            };
            list = list.child(
                div()
                    .id(("sub-track", idx))
                    .h(sp(38.))
                    .px(sp(12.))
                    .rounded(sp(8.))
                    .bg(if selected {
                        ca(SURFACE)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(8.))
                    .text_sm()
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if selected {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .when(selected, |d| {
                        d.child(div().size(sp(8.)).rounded_full().bg(c(ACTION)))
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.send_control(Control::SelectSub(Some(id)));
                        cx.notify();
                    }))
                    .tip(tip),
            );
        }

        let left_col = column()
            .flex_1()
            .min_w_0()
            .gap(sp(8.))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child("SUBTITLES"),
            )
            .child(list);

        let sub_delay = self.playback_state.sub_delay;
        let prefs = self.data.player_prefs.sanitized();
        let sub_size_pct = prefs.sub_size_pct;
        let sub_offset_pct = prefs.sub_offset_pct;
        let sub_bold = prefs.sub_bold;

        let stepper_btn =
            |id: &'static str, label: &'static str, action: Box<dyn Fn(&mut Session) + 'static>| {
                div()
                    .id(id)
                    .h(sp(32.))
                    .min_w(sp(32.))
                    .px(sp(10.))
                    .rounded(sp(8.))
                    .bg(ca(SURFACE_HOVER))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(label)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        action(s);
                        cx.notify();
                    }))
            };

        let mut text_swatches = row().flex_wrap().gap(sp(6.));
        for (idx, &(hex, label)) in SUB_TEXT_COLORS.iter().enumerate() {
            let active = prefs.sub_color.eq_ignore_ascii_case(hex);
            let fill = parse_css_hex_rgba(hex).unwrap_or(0xFFFFFFFF);
            text_swatches = text_swatches.child(
                div()
                    .id(("pop-sub-color", idx))
                    .size(sp(24.))
                    .rounded_full()
                    .bg(ca(fill))
                    .border_2()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_MEDIUM) })
                    .cursor_pointer()
                    .hover(move |s| {
                        s.border_color(if active {
                            c(ACCENT_HOVER)
                        } else {
                            ca(BORDER_ACTIVE)
                        })
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.set_sub_color(hex);
                        cx.notify();
                    }))
                    .tip(format!("Subtitle text color: {label}")),
            );
        }

        let mut bg_swatches = row().flex_wrap().gap(sp(6.));
        for (idx, &(hex, label)) in SUB_BG_COLORS.iter().enumerate() {
            let active = prefs.sub_bg_color.eq_ignore_ascii_case(hex);
            let fill = parse_css_hex_rgba(hex).unwrap_or(0x000000B3);
            let transparent = (fill & 0xFF) == 0;
            bg_swatches = bg_swatches.child(
                div()
                    .id(("pop-sub-bg", idx))
                    .h(sp(32.))
                    .px(sp(10.))
                    .rounded_full()
                    .bg(if active {
                        ca(SURFACE_HOVER)
                    } else {
                        ca(SURFACE)
                    })
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                    .flex()
                    .items_center()
                    .gap(sp(5.))
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.bg(ca(SURFACE_STRONG)).border_color(c(ACCENT_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                        }
                    })
                    .child(
                        div()
                            .size(sp(11.))
                            .rounded_full()
                            .bg(if transparent {
                                ca(TRANSPARENT)
                            } else {
                                ca(fill)
                            })
                            .border_1()
                            .border_color(if transparent {
                                ca(FG_TERTIARY)
                            } else {
                                ca(BORDER_MEDIUM)
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if active {
                                ca(FG_PRIMARY)
                            } else {
                                ca(FG_SECONDARY)
                            })
                            .whitespace_nowrap()
                            .child(label),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.set_sub_bg_color(hex);
                        cx.notify();
                    }))
                    .tip(format!("Subtitle background: {label}")),
            );
        }

        let right_col = column()
            .w(sp(230.))
            .flex_shrink_0()
            .pl(sp(14.))
            .border_l_1()
            .border_color(ca(BORDER_SUBTLE))
            .gap(sp(10.))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child("SUBTITLE APPEARANCE"),
            )
            .child(
                column().gap(sp(4.)).child(muted("Delay")).child(
                    row()
                        .justify_between()
                        .gap(sp(4.))
                        .child(
                            stepper_btn(
                                "sub-delay-minus",
                                "−0.25s",
                                Box::new(|s| s.send_control(Control::AddSubDelay(-0.25))),
                            )
                            .tip_with_shortcut("Decrease subtitle delay by 0.25s", "G"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .justify_center()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(format!("{sub_delay:+.2}s")),
                        )
                        .child(
                            stepper_btn(
                                "sub-delay-plus",
                                "+0.25s",
                                Box::new(|s| s.send_control(Control::AddSubDelay(0.25))),
                            )
                            .tip_with_shortcut("Increase subtitle delay by 0.25s", "H"),
                        ),
                ),
            )
            .child(
                column().gap(sp(4.)).child(muted("Size")).child(
                    row()
                        .justify_between()
                        .gap(sp(4.))
                        .child(
                            stepper_btn(
                                "sub-size-minus",
                                "−",
                                Box::new(move |s| {
                                    let next = sub_size_pct
                                        .saturating_sub(SUB_SIZE_STEP)
                                        .max(SUB_SIZE_MIN);
                                    s.set_sub_size_pct(next);
                                }),
                            )
                            .tip_with_shortcut("Decrease subtitle size", "-"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .justify_center()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(format!("{sub_size_pct}%")),
                        )
                        .child(
                            stepper_btn(
                                "sub-size-plus",
                                "+",
                                Box::new(move |s| {
                                    let next = sub_size_pct
                                        .saturating_add(SUB_SIZE_STEP)
                                        .min(SUB_SIZE_MAX);
                                    s.set_sub_size_pct(next);
                                }),
                            )
                            .tip_with_shortcut("Increase subtitle size", "="),
                        ),
                ),
            )
            .child(
                column()
                    .gap(sp(4.))
                    .child(muted("Vertical Position"))
                    .child(
                        row()
                            .justify_between()
                            .gap(sp(4.))
                            .child(
                                stepper_btn(
                                    "sub-pos-minus",
                                    "−",
                                    Box::new(move |s| {
                                        let next = sub_offset_pct.saturating_sub(SUB_OFFSET_STEP);
                                        s.set_sub_offset_pct(next);
                                    }),
                                )
                                .tip("Move subtitles lower"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .justify_center()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(format!("{sub_offset_pct}%")),
                            )
                            .child(
                                stepper_btn(
                                    "sub-pos-plus",
                                    "+",
                                    Box::new(move |s| {
                                        let next = sub_offset_pct
                                            .saturating_add(SUB_OFFSET_STEP)
                                            .min(SUB_OFFSET_MAX);
                                        s.set_sub_offset_pct(next);
                                    }),
                                )
                                .tip("Move subtitles higher"),
                            ),
                    ),
            )
            .child(
                column()
                    .gap(sp(5.))
                    .child(muted("Text Color"))
                    .child(text_swatches),
            )
            .child(
                column()
                    .gap(sp(5.))
                    .child(muted("Background"))
                    .child(bg_swatches),
            )
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_PRIMARY))
                            .child("Bold"),
                    )
                    .child(
                        toggle_switch("pop-sub-bold", sub_bold, cx, move |s, _| {
                            s.set_sub_bold(!sub_bold);
                        })
                        .tip(if sub_bold {
                            "Disable bold subtitles"
                        } else {
                            "Enable bold subtitles"
                        }),
                    ),
            );

        self.popup_shell(480.).child(
            div()
                .flex()
                .items_start()
                .gap(sp(14.))
                .child(left_col)
                .child(right_col),
        )
    }

    fn render_speed_popup(&self, cx: &Context<Self>) -> Stateful<Div> {
        let current = self.playback_state.speed;

        let mut grid = row().flex_wrap().justify_center().gap(sp(8.));
        for (idx, &val) in PLAYBACK_SPEED_PRESETS.iter().enumerate() {
            let active = (current - val).abs() < 0.01;
            let label = format_speed_label(val);
            grid = grid.child(
                div()
                    .id(("speed-preset", idx))
                    .w(sp(64.))
                    .h(sp(32.))
                    .rounded_full()
                    .bg(if active { c(ACCENT) } else { ca(SURFACE) })
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.bg(c(ACCENT_HOVER)).border_color(c(ACCENT_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                        }
                    })
                    .child(label.clone())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.set_playback_speed(val);
                        cx.notify();
                    }))
                    .tip_with_shortcut(format!("Set playback speed to {label}"), "[ / ]"),
            );
        }

        self.popup_shell(320.)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child("PLAYBACK SPEED"),
            )
            .child(
                div()
                    .w_full()
                    .py(sp(6.))
                    .flex()
                    .justify_center()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(format!("{current:.2}x")),
            )
            .child(grid)
    }

    fn render_cast_popup(&self, cx: &Context<Self>) -> Stateful<Div> {
        let mut list = div()
            .id("cast-device-list")
            .max_h(sp(240.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(sp(4.));
        if self.screen.devices.is_empty() {
            list = list.child(
                div()
                    .py(sp(8.))
                    .child(muted("No DLNA cast devices found on your LAN.")),
            );
        } else {
            for (idx, device) in self.screen.devices.iter().enumerate() {
                let dev = device.clone();
                let name = dev.name.clone();
                let protocol = dev.protocol_label();
                let cast_tip = format!("Cast stream to {name} ({protocol})");
                let is_dlna = matches!(dev.kind, server::DeviceKind::Dlna { .. });
                list = list.child(
                    div()
                        .id(("cast-device", idx))
                        .h(sp(38.))
                        .px(sp(12.))
                        .rounded(sp(8.))
                        .bg(ca(SURFACE))
                        .flex()
                        .items_center()
                        .gap(sp(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::TV, 16., cha(FG_SECONDARY)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .text_color(ca(FG_PRIMARY))
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px(sp(6.))
                                .py(sp(2.))
                                .rounded(sp(4.))
                                .bg(if is_dlna {
                                    ca(ACCENT_SOFT)
                                } else {
                                    ca(SURFACE_HOVER)
                                })
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_dlna { c(ACCENT) } else { ca(FG_SECONDARY) })
                                .child(protocol),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            let Some(raw) = s.playing_stream_url.as_deref() else {
                                s.show_toast("No stream URL available to cast.");
                                cx.notify();
                                return;
                            };
                            let Ok(url) = url::Url::parse(raw) else {
                                s.show_toast("Stream URL cannot be cast.");
                                cx.notify();
                                return;
                            };
                            if !matches!(url.scheme(), "http" | "https") {
                                s.show_toast("Stream URL cannot be cast.");
                                cx.notify();
                                return;
                            }
                            let target = dev.clone();
                            s.show_toast(format!("Casting to {}…", target.name));
                            s.player_menu = PlayerMenu::None;
                            s.wake_player_overlay();
                            s.cast_to_device(target, url);
                            cx.notify();
                        }))
                        .tip(cast_tip),
                );
            }
        }

        self.popup_shell(280.)
            .child(
                column()
                    .gap(sp(2.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("CAST TO DEVICE"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_TERTIARY))
                            .child("Discovers LAN DLNA TVs and relays local streams."),
                    ),
            )
            .child(list)
            .child(
                popup_action_pill(
                    "cast-refresh",
                    icons::REFRESH,
                    "Refresh Devices",
                    cx,
                    |s, _| s.discover_cast_devices(),
                )
                .tip("Scan LAN for DLNA cast devices"),
            )
    }

    fn render_options_popup(&self, cx: &Context<Self>) -> Stateful<Div> {
        let stream_url = self.playing_stream_url.clone();

        self.popup_shell(250.)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child("MORE OPTIONS"),
            )
            .child(
                column()
                    .gap(sp(6.))
                    .child(
                        div()
                            .id("opt-copy-stream")
                            .h(sp(38.))
                            .px(sp(12.))
                            .rounded(sp(8.))
                            .bg(ca(SURFACE))
                            .flex()
                            .items_center()
                            .gap(sp(8.))
                            .text_sm()
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::LINK, 16., cha(FG_SECONDARY)))
                            .child("Copy Stream Link")
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(url) = &stream_url {
                                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                    s.show_toast("Stream link copied to clipboard.");
                                } else {
                                    s.show_toast("No stream link available.");
                                }
                                s.player_menu = PlayerMenu::None;
                                s.wake_player_overlay();
                                cx.notify();
                            }))
                            .tip("Copy direct stream URL to clipboard"),
                    )
                    .child(
                        div()
                            .id("opt-dl-video")
                            .h(sp(38.))
                            .px(sp(12.))
                            .rounded(sp(8.))
                            .bg(ca(SURFACE))
                            .flex()
                            .items_center()
                            .gap(sp(8.))
                            .text_sm()
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::DOWNLOAD, 16., cha(FG_SECONDARY)))
                            .child(tr(TextKey::PlayerDownloadVideo))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.download_current_video();
                                s.player_menu = PlayerMenu::None;
                                s.wake_player_overlay();
                                cx.notify();
                            }))
                            .tip("Save current video stream to Downloads/Lumenfin"),
                    )
                    .child(
                        div()
                            .id("opt-dl-subs")
                            .h(sp(38.))
                            .px(sp(12.))
                            .rounded(sp(8.))
                            .bg(ca(SURFACE))
                            .flex()
                            .items_center()
                            .gap(sp(8.))
                            .text_sm()
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::SUBTITLES, 16., cha(FG_SECONDARY)))
                            .child(tr(TextKey::PlayerDownloadSubtitles))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.download_current_subtitles();
                                s.player_menu = PlayerMenu::None;
                                s.wake_player_overlay();
                                cx.notify();
                            }))
                            .tip("Save active subtitles to Downloads/Lumenfin"),
                    )
                    .child(
                        div()
                            .id("opt-ext-mpv")
                            .h(sp(38.))
                            .px(sp(12.))
                            .rounded(sp(8.))
                            .bg(ca(SURFACE))
                            .flex()
                            .items_center()
                            .gap(sp(8.))
                            .text_sm()
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::EXTERNAL_LINK, 16., cha(FG_SECONDARY)))
                            .child("Switch to External mpv")
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.stop_playback();
                                s.data.external_player = true;
                                s.save();
                                s.show_toast(
                                    "Switched to External mpv. Select a stream to play externally.",
                                );
                                cx.notify();
                            }))
                            .tip("Stop embedded player and switch to standalone mpv"),
                    ),
            )
    }

    pub fn render_pip_overlay(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if !self.is_in_pip() {
            return None;
        }
        let entry = self.playing.as_ref()?;
        let title = Self::format_player_title(&entry.meta, &entry.video_id);
        let paused = self.playback_state.paused;
        let muted = self.playback_state.muted || self.playback_state.volume <= 0.01;
        let pct = if entry.duration > 0.0 {
            (entry.position / entry.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        let video_area = div()
            .id("pip-video-surface")
            .w(sp(PIP_VIDEO_WIDTH_PX))
            .h(sp(PIP_VIDEO_HEIGHT_PX))
            .relative()
            .overflow_hidden()
            .bg(if self.native_video_ready {
                ca(TRANSPARENT)
            } else {
                c(PURE_BLACK)
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.send_control(Control::Pause);
                cx.notify();
            }))
            .tip("Click to play/pause")
            .child(if self.native_video_ready {
                div().size_full().into_any_element()
            } else if let Some(frame) = &self.frame {
                img(frame.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(ca(FG_SECONDARY))
                    .child("Loading video…")
                    .into_any_element()
            });

        let progress_bar = div()
            .w_full()
            .h(sp(3.))
            .bg(ca(PROGRESS_TRACK))
            .child(div().h_full().w(relative(pct)).bg(c(ACCENT)));

        let pip_btn =
            |id: &'static str, ic: &'static [u8], tip: &'static str, action: fn(&mut Session)| {
                div()
                    .id(id)
                    .size(sp(28.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(ic, 15., cha(FG_PRIMARY)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        action(s);
                        cx.notify();
                    }))
                    .tip(tip)
            };

        let controls = div()
            .w_full()
            .h(sp(PIP_CONTROL_BAR_HEIGHT_PX))
            .px(sp(10.))
            .bg(glass_modal_bg())
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .truncate()
                            .child(title),
                    )
                    .child(div().text_xs().text_color(ca(FG_TERTIARY)).child(format!(
                        "{} / {}",
                        clock(entry.position),
                        clock(entry.duration)
                    ))),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap(sp(2.))
                    .child(pip_btn(
                        "pip-play-pause",
                        if paused { icons::PLAY } else { icons::PAUSE },
                        if paused { "Resume" } else { "Pause" },
                        |s| s.send_control(Control::Pause),
                    ))
                    .child(pip_btn(
                        "pip-mute",
                        if muted {
                            icons::VOLUME_MUTE
                        } else {
                            icons::VOLUME_HIGH
                        },
                        if muted { "Unmute" } else { "Mute" },
                        |s| s.send_control(Control::ToggleMute),
                    ))
                    .child(pip_btn("pip-corner", icons::PIP, "Move PiP corner", |s| {
                        s.cycle_pip_corner()
                    }))
                    .child(pip_btn(
                        "pip-expand",
                        icons::MAXIMIZE,
                        "Return to full player (P)",
                        |s| s.toggle_pip(),
                    ))
                    .child(pip_btn("pip-close", icons::CLOSE, "Stop playback", |s| {
                        s.stop_playback()
                    })),
            );

        let mut card = div()
            .id("pip-mini-player")
            .absolute()
            .w(sp(PIP_VIDEO_WIDTH_PX))
            .rounded(sp(14.))
            .overflow_hidden()
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .flex()
            .flex_col()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(video_area)
            .child(progress_bar)
            .child(controls);

        card = match self.player_pip_corner {
            PipCorner::BottomRight => card.bottom(sp(PIP_MARGIN_PX)).right(sp(PIP_MARGIN_PX)),
            PipCorner::BottomLeft => card.bottom(sp(PIP_MARGIN_PX)).left(sp(PIP_MARGIN_PX)),
            PipCorner::TopRight => card.top(sp(PIP_TOP_MARGIN_PX)).right(sp(PIP_MARGIN_PX)),
            PipCorner::TopLeft => card.top(sp(PIP_TOP_MARGIN_PX)).left(sp(PIP_MARGIN_PX)),
        };

        Some(card)
    }
}

#[cfg(test)]
mod tests {
    use super::{format_speed_label, track_label, volume_scroll_steps};
    use crate::{player::Track, store::PLAYBACK_SPEED_PRESETS};
    use gpui::{ScrollDelta, point, px};

    #[test]
    fn playback_status_uses_recent_drops_and_playback_speed() {
        let mut metrics = super::FrameMetrics::default();
        let stats = super::PlayerStats {
            container_fps: 60.,
            mpv_vo_drops: 30,
            ..Default::default()
        };
        let mut state = super::PlaybackState {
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
                assert_eq!(
                    super::telemetry_status(&stats, &metrics, &state).0,
                    "STUTTERING"
                );
            }
        }
        assert_eq!(
            super::telemetry_status(&stats, &metrics, &state).0,
            "SMOOTH"
        );
        state.speed = 1.;
        assert_eq!(
            super::telemetry_status(&stats, &metrics, &state).0,
            "STUTTERING"
        );
        state.paused = true;
        assert_eq!(
            super::telemetry_status(&stats, &metrics, &state).0,
            "PAUSED"
        );
    }

    #[test]
    fn playback_status_flags_jittery_and_stuttering_on_late_frames() {
        let mut metrics = super::FrameMetrics {
            presented_frames: 60,
            presented_fps: 24.0,
            frame_ms_avg: 41.7,
            frame_ms_max: 70.0,
            recent_late_frames: 1,
            late_frames: 1,
            ..Default::default()
        };
        let stats = super::PlayerStats {
            container_fps: 24.0,
            ..Default::default()
        };
        let state = super::PlaybackState::default();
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
        assert_eq!(
            super::telemetry_status(&stats, &metrics, &state).0,
            "JITTERY"
        );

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
        assert_eq!(
            super::telemetry_status(&stats, &metrics, &state).0,
            "STUTTERING"
        );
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
