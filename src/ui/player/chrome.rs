use super::{
    control_icon_btn,
    debug::{drop_color, telemetry_status},
    volume_scroll_steps,
};
use crate::{
    PlayerMenu, Session,
    i18n::{TextKey, tr},
    player::Control,
    store::Entry,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn hud_hover_handler(cx: &Context<Session>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    cx.listener(|s, hovered: &bool, _, cx| {
        s.player_hud_hovered = *hovered;
        if *hovered {
            s.wake_player_overlay();
        } else {
            s.arm_player_overlay_timer(cx);
        }
    })
}

fn menu_toggle_btn(
    id: &'static str,
    svg_bytes: &'static [u8],
    active: bool,
    target: PlayerMenu,
    cx: &Context<Session>,
) -> Stateful<Div> {
    control_icon_btn(id, svg_bytes, 20., active, cx, move |s| {
        s.player_menu = if s.player_menu == target {
            PlayerMenu::None
        } else {
            target
        };
        if s.player_menu == PlayerMenu::Cast {
            s.discover_cast_devices();
        }
    })
}

impl Session {
    pub(super) fn render_skip_segment_overlay(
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

    pub(super) fn render_next_episode_overlay(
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
                .on_hover(hud_hover_handler(cx))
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

    pub(super) fn render_player_top_bar(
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
            .on_hover(hud_hover_handler(cx))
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

    pub(super) fn render_player_bottom_bar(
        &self,
        entry: &Entry,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let seek_row = self.render_player_scrub_bar(entry, cx);
        let left_controls = self.render_player_left_controls(entry, cx);
        let right_controls = self.render_player_right_controls(cx);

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
            .on_hover(hud_hover_handler(cx))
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

    fn render_player_scrub_bar(&self, entry: &Entry, cx: &Context<Self>) -> Div {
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
                    .border_color(ca(NOTICE_BORDER));
                if is_active {
                    seg_bar = seg_bar.shadow(vec![BoxShadow {
                        color: cha(NOTICE_GLOW),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(6.),
                        spread_radius: px(0.),
                        inset: false,
                    }]);
                }
                track_clip = track_clip.child(seg_bar);
            }
        }

        div()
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
            )
    }

    fn render_player_left_controls(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        let state = &self.playback_state;
        let has_next = entry.meta.next_video(&entry.video_id).is_some();
        let seek_secs = self.data.seek_seconds.max(1);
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

        left_controls.child(self.render_player_volume_controls(vol_bar_left, cx))
    }

    fn render_player_volume_controls(
        &self,
        vol_bar_left: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let state = &self.playback_state;
        let vol = if state.muted { 0.0 } else { state.volume };
        let vol_frac = (vol / 100.0).clamp(0.0, 1.0) as f32;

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
            )
    }

    fn render_player_right_controls(&self, cx: &Context<Self>) -> Div {
        let menu = self.player_menu;
        row()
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
                menu_toggle_btn(
                    "ctrl-speed",
                    icons::SPEED,
                    menu == PlayerMenu::Speed,
                    PlayerMenu::Speed,
                    cx,
                )
                .tip_with_shortcut("Playback Speed", "R"),
            )
            .child(
                menu_toggle_btn(
                    "ctrl-cast",
                    icons::CAST,
                    menu == PlayerMenu::Cast,
                    PlayerMenu::Cast,
                    cx,
                )
                .tip("Cast to Device"),
            )
            .child(
                menu_toggle_btn(
                    "ctrl-subtitles",
                    icons::SUBTITLES,
                    menu == PlayerMenu::Subtitles,
                    PlayerMenu::Subtitles,
                    cx,
                )
                .tip_with_shortcut("Subtitles", "S"),
            )
            .child(
                menu_toggle_btn(
                    "ctrl-audio",
                    icons::AUDIO_TRACKS,
                    menu == PlayerMenu::Audio,
                    PlayerMenu::Audio,
                    cx,
                )
                .tip_with_shortcut("Audio Tracks", "A"),
            )
            .child(
                menu_toggle_btn(
                    "ctrl-options",
                    icons::MORE_HORIZONTAL,
                    menu == PlayerMenu::Options,
                    PlayerMenu::Options,
                    cx,
                )
                .tip("More Options"),
            )
    }
}
