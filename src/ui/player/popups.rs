use super::{format_speed_label, track_label};
use crate::{
    PlayerMenu, Session,
    i18n::{TextKey, tr},
    player::{Control, Track},
    store::{
        AudioLeveler, PLAYBACK_SPEED_PRESETS, SUB_BG_COLORS, SUB_OFFSET_MAX, SUB_OFFSET_STEP,
        SUB_SIZE_MAX, SUB_SIZE_MIN, SUB_SIZE_STEP, SUB_TEXT_COLORS, parse_css_hex_rgba,
    },
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

pub(super) fn popup_choice_pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    cx: &Context<Session>,
    on_click: impl Fn(&mut Session) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(32.))
        .rounded_full()
        .bg(if active { c(ACCENT) } else { ca(SURFACE) })
        .border_1()
        .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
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
        .child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            on_click(s);
            cx.notify();
        }))
}

pub(super) fn popup_action_pill(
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

enum PopupOptionKind {
    Selectable {
        selected: bool,
    },
    Action {
        icon: &'static [u8],
        badge: Option<&'static str>,
    },
}

fn popup_option_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: PopupOptionKind,
    cx: &Context<Session>,
    on_click: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let base = div()
        .id(id)
        .h(sp(38.))
        .px(sp(12.))
        .rounded(sp(8.))
        .flex()
        .items_center()
        .gap(sp(8.))
        .text_sm()
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            on_click(s, cx);
            cx.notify();
        }));

    match kind {
        PopupOptionKind::Selectable { selected } => base
            .justify_between()
            .bg(if selected {
                ca(SURFACE)
            } else {
                ca(TRANSPARENT)
            })
            .font_weight(FontWeight::MEDIUM)
            .text_color(if selected {
                ca(FG_PRIMARY)
            } else {
                ca(FG_SECONDARY)
            })
            .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when(selected, |d| {
                d.child(div().size(sp(8.)).rounded_full().bg(c(ACTION)))
            }),
        PopupOptionKind::Action { icon, badge } => base
            .bg(ca(SURFACE))
            .text_color(ca(FG_PRIMARY))
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(icons::icon(icon, 16., cha(FG_SECONDARY)))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when_some(badge, |d, badge_label| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .px(sp(6.))
                        .py(sp(2.))
                        .rounded(sp(4.))
                        .bg(ca(ACCENT_SOFT))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(ACCENT))
                        .child(badge_label),
                )
            }),
    }
}

fn stepper_btn(
    id: &'static str,
    label: &'static str,
    cx: &Context<Session>,
    action: impl Fn(&mut Session) + 'static,
) -> Stateful<Div> {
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
}

fn sub_stepper_group(
    title: &'static str,
    minus_btn: Stateful<Div>,
    value_text: String,
    plus_btn: Stateful<Div>,
) -> Div {
    column().gap(sp(4.)).child(muted(title)).child(
        row()
            .justify_between()
            .gap(sp(4.))
            .child(minus_btn)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(value_text),
            )
            .child(plus_btn),
    )
}

impl Session {
    pub(super) fn render_player_popup_menu(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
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
        let popup_handle = self
            .smooth_scroll
            .area(format!("player-popup-{:?}", self.player_menu));
        div()
            .id("player-popup")
            .absolute()
            .right(sp(28.))
            .bottom(sp(108.))
            .w(sp(width))
            .max_w(relative(0.92))
            .max_h(relative(0.72))
            .overflow_y_scroll()
            .track_scroll(&popup_handle)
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
            let audio_handle = self.smooth_scroll.area("audio-track-list");
            let mut list = div()
                .id("audio-track-list")
                .max_h(sp(260.))
                .overflow_y_scroll()
                .track_scroll(&audio_handle)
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
                    popup_option_row(
                        ("audio-track", idx),
                        label,
                        PopupOptionKind::Selectable { selected },
                        cx,
                        move |s, _| s.send_control(Control::SelectAudio(id)),
                    )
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
                popup_choice_pill(
                    ("audio-leveler", idx),
                    leveler.label(),
                    active,
                    cx,
                    move |s| s.set_audio_leveler(leveler),
                )
                .flex_1()
                .px(sp(8.))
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
                    .child("Audio tracks"),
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
                            .child("Volume leveling"),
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

        let sub_handle = self.smooth_scroll.area("sub-track-list");
        let mut list = div()
            .id("sub-track-list")
            .max_h(sp(260.))
            .overflow_y_scroll()
            .track_scroll(&sub_handle)
            .flex()
            .flex_col()
            .gap(sp(4.))
            .child(
                popup_option_row(
                    "sub-off",
                    "Off",
                    PopupOptionKind::Selectable {
                        selected: !any_selected,
                    },
                    cx,
                    |s, _| s.send_control(Control::SelectSub(None)),
                )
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
                popup_option_row(
                    ("sub-track", idx),
                    label,
                    PopupOptionKind::Selectable { selected },
                    cx,
                    move |s, _| s.send_control(Control::SelectSub(Some(id))),
                )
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
                    .child("Subtitles"),
            )
            .child(list);

        let right_col = self.render_subtitle_appearance_col(cx);

        self.popup_shell(480.).child(
            div()
                .flex()
                .items_start()
                .gap(sp(14.))
                .child(left_col)
                .child(right_col),
        )
    }

    fn render_subtitle_appearance_col(&self, cx: &Context<Self>) -> Div {
        let sub_delay = self.playback_state.sub_delay;
        let prefs = self.data.player_prefs.sanitized();
        let sub_size_pct = prefs.sub_size_pct;
        let sub_offset_pct = prefs.sub_offset_pct;
        let sub_bold = prefs.sub_bold;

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
                            .font_weight(FontWeight::MEDIUM)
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

        column()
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
                    .child("Subtitle appearance"),
            )
            .child(sub_stepper_group(
                "Delay",
                stepper_btn("sub-delay-minus", "−0.25s", cx, |s| {
                    s.send_control(Control::AddSubDelay(-0.25))
                })
                .tip_with_shortcut("Decrease subtitle delay by 0.25s", "G"),
                format!("{sub_delay:+.2}s"),
                stepper_btn("sub-delay-plus", "+0.25s", cx, |s| {
                    s.send_control(Control::AddSubDelay(0.25))
                })
                .tip_with_shortcut("Increase subtitle delay by 0.25s", "H"),
            ))
            .child(sub_stepper_group(
                "Size",
                stepper_btn("sub-size-minus", "−", cx, move |s| {
                    let next = sub_size_pct.saturating_sub(SUB_SIZE_STEP).max(SUB_SIZE_MIN);
                    s.set_sub_size_pct(next);
                })
                .tip_with_shortcut("Decrease subtitle size", "-"),
                format!("{sub_size_pct}%"),
                stepper_btn("sub-size-plus", "+", cx, move |s| {
                    let next = sub_size_pct.saturating_add(SUB_SIZE_STEP).min(SUB_SIZE_MAX);
                    s.set_sub_size_pct(next);
                })
                .tip_with_shortcut("Increase subtitle size", "="),
            ))
            .child(sub_stepper_group(
                "Vertical Position",
                stepper_btn("sub-pos-minus", "−", cx, move |s| {
                    let next = sub_offset_pct.saturating_sub(SUB_OFFSET_STEP);
                    s.set_sub_offset_pct(next);
                })
                .tip("Move subtitles lower"),
                format!("{sub_offset_pct}%"),
                stepper_btn("sub-pos-plus", "+", cx, move |s| {
                    let next = sub_offset_pct
                        .saturating_add(SUB_OFFSET_STEP)
                        .min(SUB_OFFSET_MAX);
                    s.set_sub_offset_pct(next);
                })
                .tip("Move subtitles higher"),
            ))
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
            )
    }

    fn render_speed_popup(&self, cx: &Context<Self>) -> Stateful<Div> {
        let current = self.playback_state.speed;

        let mut grid = row().flex_wrap().justify_center().gap(sp(8.));
        for (idx, &val) in PLAYBACK_SPEED_PRESETS.iter().enumerate() {
            let active = (current - val).abs() < 0.01;
            let label = format_speed_label(val);
            grid = grid.child(
                popup_choice_pill(("speed-preset", idx), label.clone(), active, cx, move |s| {
                    s.set_playback_speed(val)
                })
                .w(sp(64.))
                .tip_with_shortcut(format!("Set playback speed to {label}"), "[ / ]"),
            );
        }

        self.popup_shell(320.)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child("Playback speed"),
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
        let cast_handle = self.smooth_scroll.area("cast-device-list");
        let mut list = div()
            .id("cast-device-list")
            .max_h(sp(240.))
            .overflow_y_scroll()
            .track_scroll(&cast_handle)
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
                list = list.child(
                    popup_option_row(
                        ("cast-device", idx),
                        name,
                        PopupOptionKind::Action {
                            icon: icons::TV,
                            badge: Some(protocol),
                        },
                        cx,
                        move |s, _| {
                            let Some(raw) = s.playing_stream_url.as_deref() else {
                                s.show_toast("No stream URL available to cast.");
                                return;
                            };
                            let Ok(url) = url::Url::parse(raw) else {
                                s.show_toast("Stream URL cannot be cast.");
                                return;
                            };
                            if !matches!(url.scheme(), "http" | "https") {
                                s.show_toast("Stream URL cannot be cast.");
                                return;
                            }
                            let target = dev.clone();
                            s.show_toast(format!("Casting to {}…", target.name));
                            s.player_menu = PlayerMenu::None;
                            s.wake_player_overlay();
                            s.cast_to_device(target, url);
                        },
                    )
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
                            .child("Cast to device"),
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
                    .child("More options"),
            )
            .child(
                column()
                    .gap(sp(6.))
                    .child(
                        popup_option_row(
                            "opt-copy-stream",
                            "Copy Stream Link",
                            PopupOptionKind::Action {
                                icon: icons::LINK,
                                badge: None,
                            },
                            cx,
                            move |s, cx| {
                                if let Some(url) = &stream_url {
                                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                    s.show_toast("Stream link copied to clipboard.");
                                } else {
                                    s.show_toast("No stream link available.");
                                }
                                s.player_menu = PlayerMenu::None;
                                s.wake_player_overlay();
                            },
                        )
                        .tip("Copy direct stream URL to clipboard"),
                    )
                    .child(
                        popup_option_row(
                            "opt-dl-video",
                            tr(TextKey::PlayerDownloadVideo),
                            PopupOptionKind::Action {
                                icon: icons::DOWNLOAD,
                                badge: None,
                            },
                            cx,
                            |s, _| {
                                s.download_current_video();
                                s.player_menu = PlayerMenu::None;
                                s.wake_player_overlay();
                            },
                        )
                        .tip("Save current video stream to Downloads/Lumenfin"),
                    )
                    .child(
                        popup_option_row(
                            "opt-dl-subs",
                            tr(TextKey::PlayerDownloadSubtitles),
                            PopupOptionKind::Action {
                                icon: icons::SUBTITLES,
                                badge: None,
                            },
                            cx,
                            |s, _| {
                                s.download_current_subtitles();
                                s.player_menu = PlayerMenu::None;
                                s.wake_player_overlay();
                            },
                        )
                        .tip("Save active subtitles to Downloads/Lumenfin"),
                    )
                    .child(
                        popup_option_row(
                            "opt-ext-mpv",
                            "Switch to External mpv",
                            PopupOptionKind::Action {
                                icon: icons::EXTERNAL_LINK,
                                badge: None,
                            },
                            cx,
                            |s, _| {
                                s.stop_playback();
                                s.data.external_player = true;
                                s.save();
                                s.show_toast(
                                    "Switched to External mpv. Select a stream to play externally.",
                                );
                            },
                        )
                        .tip("Stop embedded player and switch to standalone mpv"),
                    ),
            )
    }
}
