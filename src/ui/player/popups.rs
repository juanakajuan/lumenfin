use super::{format_speed_label, track_label};
use crate::{
    PlayerMenu, Session,
    i18n::{TextKey, tr},
    player::{Control, Track},
    store::{
        AudioLeveler, PLAYBACK_SPEED_PRESETS, SUB_BG_OPACITY_MAX, SUB_BG_OPACITY_STEP,
        SUB_DELAY_MAX, SUB_DELAY_MIN, SUB_DELAY_STEP, SUB_OFFSET_MAX, SUB_OFFSET_STEP,
        SUB_OUTLINE_COLORS, SUB_SIZE_MAX, SUB_SIZE_MIN, SUB_SIZE_STEP, SUB_TEXT_COLORS,
        SubtitleBackgroundColor, SubtitleFontFamily, SubtitleOutlineThickness, SubtitleStylePreset,
        parse_css_hex_rgba,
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

    fn popup_scroll_shell(
        &self,
        width: f32,
        height: f32,
        content: impl IntoElement,
    ) -> Stateful<Div> {
        let popup_handle = self
            .smooth_scroll
            .area(format!("player-popup-{:?}", self.player_menu));
        let scrollbar_handle = popup_handle.clone();
        let scrollbar = canvas(
            |_, _, _| (),
            move |bounds, _, window, _cx| {
                let max_y = f32::from(scrollbar_handle.max_offset().y);
                let viewport = f32::from(scrollbar_handle.bounds().size.height);
                let track_h = f32::from(bounds.size.height);
                if max_y <= 0.5 || viewport <= 0.0 || track_h <= 0.0 {
                    return;
                }
                let content_h = viewport + max_y;
                let thumb_h =
                    (track_h * viewport / content_h).clamp(24.0_f32.min(track_h), track_h);
                let offset_y = (-f32::from(scrollbar_handle.offset().y)).clamp(0.0, max_y);
                let thumb_y = f32::from(bounds.top()) + (track_h - thumb_h) * (offset_y / max_y);
                window.paint_quad(quad(
                    bounds,
                    px(2.),
                    ca(BORDER_MEDIUM),
                    px(0.),
                    gpui::transparent_black(),
                    Default::default(),
                ));
                window.paint_quad(quad(
                    Bounds::new(
                        point(bounds.left(), px(thumb_y)),
                        size(bounds.size.width, px(thumb_h)),
                    ),
                    px(2.),
                    ca(FG_SECONDARY),
                    px(0.),
                    gpui::transparent_black(),
                    Default::default(),
                ));
            },
        )
        .absolute()
        .right(sp(6.))
        .top(sp(10.))
        .bottom(sp(10.))
        .w(sp(4.));

        div()
            .id("player-popup")
            .absolute()
            .right(sp(28.))
            .bottom(sp(108.))
            .w(sp(width))
            .max_w(relative(0.92))
            .h(sp(height))
            .max_h(relative(0.62))
            .rounded(sp(16.))
            .bg(glass_modal_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .occlude()
            .overflow_hidden()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("player-popup-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&popup_handle)
                            .p(sp(14.))
                            .pr(sp(22.))
                            .flex()
                            .flex_col()
                            .gap(sp(10.))
                            .child(content),
                    )
                    .child(scrollbar),
            )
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
            .child(list)
            .child(
                popup_action_pill(
                    "sub-download",
                    icons::DOWNLOAD,
                    tr(TextKey::PlayerDownloadSubtitles),
                    cx,
                    |s, _| s.download_current_subtitles(),
                )
                .tip("Save active subtitles to Downloads/Lumenfin"),
            );

        let right_col = self.render_subtitle_appearance_col(cx);

        self.popup_scroll_shell(
            560.,
            430.,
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
        let bg_opacity_pct = prefs.subtitle_background_opacity_pct();

        let sync_status = if sub_delay.abs() < 0.005 {
            "Subtitles are in sync"
        } else if sub_delay > 0.0 {
            "Subtitles appear later than audio"
        } else {
            "Subtitles appear earlier than audio"
        };
        let sync_buttons = row()
            .gap(sp(4.))
            .child(
                stepper_btn("sub-delay-minus-1", "−1s", cx, |s| {
                    s.set_sub_delay(s.playback_state.sub_delay - 1.0);
                })
                .flex_1()
                .tip("Decrease subtitle delay by 1s"),
            )
            .child(
                stepper_btn("sub-delay-minus", "−.25s", cx, |s| {
                    s.set_sub_delay(s.playback_state.sub_delay - SUB_DELAY_STEP);
                })
                .flex_1()
                .tip_with_shortcut("Decrease subtitle delay by 0.25s", "G"),
            )
            .child(
                stepper_btn("sub-delay-reset", "Reset", cx, |s| {
                    s.set_sub_delay(0.0);
                })
                .flex_1()
                .tip("Reset subtitle delay to sync"),
            )
            .child(
                stepper_btn("sub-delay-plus", "+.25s", cx, |s| {
                    s.set_sub_delay(s.playback_state.sub_delay + SUB_DELAY_STEP);
                })
                .flex_1()
                .tip_with_shortcut("Increase subtitle delay by 0.25s", "H"),
            )
            .child(
                stepper_btn("sub-delay-plus-1", "+1s", cx, |s| {
                    s.set_sub_delay(s.playback_state.sub_delay + 1.0);
                })
                .flex_1()
                .tip("Increase subtitle delay by 1s"),
            );
        let sync_block = column()
            .gap(sp(4.))
            .child(
                row().justify_between().child(muted("Sync")).child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if sub_delay.abs() < 0.005 {
                            ca(FG_PRIMARY)
                        } else {
                            c(ACCENT)
                        })
                        .child(format!("{sub_delay:+.2}s")),
                ),
            )
            .child(sync_buttons)
            .child(muted(format!(
                "{sync_status} · {}s to {}s",
                SUB_DELAY_MIN, SUB_DELAY_MAX
            )));

        let mut preset_pills = row().w_full().gap(sp(4.));
        for (idx, preset) in SubtitleStylePreset::ALL.into_iter().enumerate() {
            preset_pills = preset_pills.child(
                popup_choice_pill(
                    ("pop-sub-preset", idx),
                    preset.label(),
                    prefs.subtitle_preset_active(preset),
                    cx,
                    move |s| s.apply_subtitle_preset(preset),
                )
                .flex_1()
                .px(sp(6.))
                .tip(format!("Apply {} subtitle preset", preset.label())),
            );
        }

        let mut font_pills = row().w_full().gap(sp(4.));
        for (idx, font) in SubtitleFontFamily::ALL.into_iter().enumerate() {
            font_pills = font_pills.child(
                popup_choice_pill(
                    ("pop-sub-font", idx),
                    font.label(),
                    prefs.sub_font == font,
                    cx,
                    move |s| s.set_sub_font(font),
                )
                .flex_1()
                .px(sp(4.))
                .tip(format!("Subtitle font: {}", font.label())),
            );
        }

        let mut outline_pills = row().w_full().gap(sp(4.));
        for (idx, thickness) in SubtitleOutlineThickness::ALL.into_iter().enumerate() {
            outline_pills = outline_pills.child(
                popup_choice_pill(
                    ("pop-sub-outline", idx),
                    thickness.label(),
                    prefs.sub_outline_thickness == thickness,
                    cx,
                    move |s| s.set_sub_outline_thickness(thickness),
                )
                .flex_1()
                .px(sp(4.))
                .tip(format!("Subtitle outline thickness: {}", thickness.label())),
            );
        }

        let mut outline_color_pills = row().w_full().gap(sp(4.));
        for (idx, &(hex, label)) in SUB_OUTLINE_COLORS.iter().enumerate() {
            let active = prefs.sub_outline_color.eq_ignore_ascii_case(hex);
            outline_color_pills = outline_color_pills.child(
                popup_choice_pill(
                    ("pop-sub-outline-color", idx),
                    label,
                    active,
                    cx,
                    move |s| s.set_sub_outline_color(hex),
                )
                .flex_1()
                .px(sp(4.))
                .tip(format!("Subtitle outline color: {label}")),
            );
        }

        let mut bg_pills = row().w_full().gap(sp(4.));
        for (idx, bg) in SubtitleBackgroundColor::ALL.into_iter().enumerate() {
            bg_pills = bg_pills.child(
                popup_choice_pill(
                    ("pop-sub-bg", idx),
                    bg.label(),
                    prefs.subtitle_background_color() == bg,
                    cx,
                    move |s| s.set_sub_background_color(bg),
                )
                .flex_1()
                .px(sp(2.))
                .tip(format!("Subtitle background: {}", bg.label())),
            );
        }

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

        let drop_shadow = prefs.sub_drop_shadow;
        let drop_shadow_row = row()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .child("Drop Shadow"),
            )
            .child(
                toggle_switch("pop-sub-drop-shadow", drop_shadow, cx, move |s, _| {
                    s.set_sub_drop_shadow(!drop_shadow);
                })
                .tip(if drop_shadow {
                    "Disable subtitle drop shadow"
                } else {
                    "Enable subtitle drop shadow"
                }),
            );

        let ass_styling = prefs.ass_styling;
        let ass_row = row()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .child("ASS Styling"),
            )
            .child(
                toggle_switch("pop-sub-ass", ass_styling, cx, move |s, _| {
                    s.set_ass_styling(!ass_styling);
                })
                .tip(if ass_styling {
                    "Disable embedded ASS subtitle styling"
                } else {
                    "Enable embedded ASS subtitle styling"
                }),
            );

        let style_header = row()
            .w_full()
            .justify_between()
            .child(muted("Presets"))
            .when(prefs.subtitle_style_customized(), |d| {
                d.child(
                    stepper_btn("pop-sub-reset-style", "Reset", cx, |s| {
                        s.reset_subtitle_style();
                    })
                    .h(sp(24.))
                    .px(sp(8.))
                    .tip("Reset subtitle style to Classic defaults"),
                )
            });

        column()
            .w(sp(270.))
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
            .child(sync_block)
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
            .child(style_header)
            .child(preset_pills)
            .child(column().gap(sp(5.)).child(muted("Font")).child(font_pills))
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
            .child(
                column()
                    .gap(sp(5.))
                    .child(muted("Text Color"))
                    .child(text_swatches),
            )
            .child(
                column()
                    .gap(sp(5.))
                    .child(muted("Outline"))
                    .child(outline_pills)
                    .child(outline_color_pills),
            )
            .child(drop_shadow_row)
            .child(
                column()
                    .gap(sp(5.))
                    .child(muted("Background"))
                    .child(bg_pills),
            )
            .child(sub_stepper_group(
                "Background Opacity",
                stepper_btn("sub-bg-opacity-minus", "−", cx, move |s| {
                    let next = bg_opacity_pct.saturating_sub(SUB_BG_OPACITY_STEP);
                    s.set_sub_background_opacity_pct(next);
                })
                .tip("Decrease subtitle background opacity"),
                if bg_opacity_pct == 0 {
                    "Off".into()
                } else {
                    format!("{bg_opacity_pct}%")
                },
                stepper_btn("sub-bg-opacity-plus", "+", cx, move |s| {
                    let next = bg_opacity_pct
                        .saturating_add(SUB_BG_OPACITY_STEP)
                        .min(SUB_BG_OPACITY_MAX);
                    s.set_sub_background_opacity_pct(next);
                })
                .tip("Increase subtitle background opacity"),
            ))
            .child(ass_row)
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
