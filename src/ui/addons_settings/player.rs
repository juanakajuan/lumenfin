use super::widgets::{
    EnumPillRow, LANGUAGES, StepperConfig, language_label, settings_enum_pill_row, settings_group,
    settings_option_pill, settings_readout_pill, settings_row, settings_stacked_row,
    settings_stepper,
};
use crate::{
    Session,
    store::{
        AudioLeveler, NEXT_VIDEO_COUNTDOWN_OPTIONS, PLAYBACK_SPEED_PRESETS, PlayerPrefs,
        SUB_BG_OPACITY_MAX, SUB_BG_OPACITY_STEP, SUB_OFFSET_MAX, SUB_OFFSET_MIN, SUB_OFFSET_STEP,
        SUB_OUTLINE_COLORS, SUB_SIZE_MAX, SUB_SIZE_MIN, SUB_SIZE_STEP, SUB_TEXT_COLORS,
        SubtitleBackgroundColor, SubtitleFontFamily, SubtitleOutlineThickness, SubtitleStylePreset,
        parse_css_hex_rgba,
    },
    ui::{components::*, theme::*},
};
use gpui::{prelude::*, *};

const SEEK_OPTIONS: [i64; 5] = [5, 10, 15, 20, 30];

pub(super) fn format_speed(speed: f64) -> String {
    let rounded = (speed * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 0.005 {
        format!("{}x", rounded.round() as i64)
    } else if ((rounded * 10.0) - (rounded * 10.0).round()).abs() < 0.05 {
        format!("{rounded:.1}x")
    } else {
        format!("{rounded:.2}x")
    }
}

fn build_color_swatches(
    id_prefix: &'static str,
    kind: &'static str,
    presets: &[(&'static str, &'static str)],
    selected: &str,
    apply: fn(&mut Session, &str),
    cx: &Context<Session>,
) -> Div {
    let mut swatches = div().w_full().flex().flex_wrap().gap(sp(8.));
    for (idx, &(hex, label)) in presets.iter().enumerate() {
        let active = selected.eq_ignore_ascii_case(hex);
        let fill = parse_css_hex_rgba(hex).unwrap_or(0x00000000);
        let transparent = (fill & 0xFF) == 0;
        swatches = swatches.child(
            div()
                .id((id_prefix, idx))
                .h(sp(32.))
                .px(sp(10.))
                .rounded_full()
                .bg(if active {
                    ca(SURFACE_HOVER)
                } else {
                    c(CARD_BG)
                })
                .border_1()
                .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                .flex()
                .items_center()
                .gap(sp(6.))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(if active { FG_PRIMARY } else { FG_SECONDARY }))
                .whitespace_nowrap()
                .flex_shrink_0()
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                .child(
                    div()
                        .size(sp(14.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(if transparent {
                            ca(TRANSPARENT)
                        } else {
                            ca(fill)
                        })
                        .border_1()
                        .border_color(ca(if transparent {
                            FG_TERTIARY
                        } else {
                            BORDER_MEDIUM
                        })),
                )
                .child(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    apply(s, hex);
                    cx.notify();
                }))
                .tip(format!("{kind}: {label}")),
        );
    }
    swatches
}

fn build_background_pills(selected: SubtitleBackgroundColor, cx: &Context<Session>) -> Div {
    let mut pills = div().w_full().flex().flex_wrap().gap(sp(6.));
    for (idx, bg) in SubtitleBackgroundColor::ALL.into_iter().enumerate() {
        let active = selected == bg;
        let fill = parse_css_hex_rgba(&bg.css_swatch()).unwrap_or(0);
        let transparent = (fill & 0xFF) == 0;
        pills = pills.child(
            div()
                .id(("set-sub-bg", idx))
                .h(sp(32.))
                .px(sp(11.))
                .rounded_full()
                .bg(if active {
                    ca(SURFACE_HOVER)
                } else {
                    c(CARD_BG)
                })
                .border_1()
                .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                .flex()
                .items_center()
                .gap(sp(6.))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(if active { FG_PRIMARY } else { FG_SECONDARY }))
                .whitespace_nowrap()
                .flex_shrink_0()
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                .child(
                    div()
                        .size(sp(13.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(if transparent {
                            ca(TRANSPARENT)
                        } else {
                            ca(fill)
                        })
                        .border_1()
                        .border_color(ca(if transparent {
                            FG_TERTIARY
                        } else {
                            BORDER_MEDIUM
                        })),
                )
                .child(bg.label())
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.set_sub_background_color(bg);
                    cx.notify();
                }))
                .tip(format!("Subtitle background: {}", bg.label())),
        );
    }
    pills
}

fn secondary_language_pills(
    id_prefix: &'static str,
    kind_label: &'static str,
    selected: &str,
    apply: fn(&mut Session, &str),
    cx: &Context<Session>,
) -> Div {
    let mut pills = div().w_full().flex().flex_wrap().gap(sp(6.));
    for (idx, (code, label)) in LANGUAGES.into_iter().enumerate() {
        let display = if code.is_empty() { "None" } else { label };
        let tip = if code.is_empty() {
            format!("Disable secondary {kind_label} language")
        } else {
            format!("Set secondary {kind_label} language to {display}")
        };
        pills = pills.child(
            settings_option_pill(
                (id_prefix, idx),
                display,
                selected == code,
                false,
                cx,
                move |s, _| apply(s, code),
            )
            .tip(tip),
        );
    }
    pills
}

impl Session {
    pub(super) fn render_settings_player(&self, cx: &Context<Self>) -> Div {
        let current_lang = self.data.language.clone();
        let current_lang_label = language_label(&current_lang);
        let prefs = self.data.player_prefs.sanitized();

        column()
            .w_full()
            .gap(sp(22.))
            .child(heading("Player"))
            .child(self.render_player_subtitles_card(&current_lang, &prefs, cx))
            .child(self.render_player_audio_card(current_lang_label, &prefs, cx))
            .child(self.render_player_controls_card(&prefs, cx))
            .child(self.render_player_autoplay_card(&prefs, cx))
            .child(self.render_player_advanced_card(cx))
    }

    fn render_player_subtitles_card(
        &self,
        current_lang: &str,
        prefs: &PlayerPrefs,
        cx: &Context<Self>,
    ) -> Div {
        let preview_text_rgba = parse_css_hex_rgba(&prefs.sub_color).unwrap_or(0xFFFFFFFF);
        let preview_bg_rgba = parse_css_hex_rgba(&prefs.sub_bg_color).unwrap_or(0);
        let preview_outline_rgba =
            parse_css_hex_rgba(&prefs.sub_outline_color).unwrap_or(0x000000FF);
        let has_outline = prefs.subtitle_outline_enabled();
        let outline_px = prefs.sub_outline_thickness.ui_stroke_px();
        let preview_font_px = (15.0 * f32::from(prefs.sub_size_pct) / 100.0).clamp(8.0, 28.0);
        let preview_bottom_pad = 10.0 + f32::from(prefs.sub_offset_pct) * 1.3;

        let preview_text = div()
            .max_w(relative(0.92))
            .px(sp(14.))
            .py(sp(6.))
            .rounded(sp(6.))
            .when(prefs.has_subtitle_background(), |d| {
                d.bg(ca(preview_bg_rgba))
            })
            .when(has_outline, |d| {
                d.border(px(outline_px))
                    .border_color(ca(preview_outline_rgba))
            })
            .text_center()
            .font_family(prefs.sub_font.ui_font())
            .text_size(sp(preview_font_px))
            .font_weight(if prefs.sub_bold {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(ca(preview_text_rgba))
            .child("Subtitle preview");

        let subs_preview = div().w_full().p(sp(16.)).child(
            div()
                .relative()
                .w_full()
                .min_h(sp(184.))
                .rounded(sp(12.))
                .bg(c(BG_PRIMARY))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .overflow_hidden()
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .pt(sp(16.))
                .pb(sp(preview_bottom_pad))
                .child(preview_text),
        );

        let mut lang_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, (code, label)) in LANGUAGES.into_iter().enumerate() {
            lang_pills = lang_pills.child(
                settings_option_pill(
                    ("set-lang", idx),
                    label,
                    current_lang == code,
                    false,
                    cx,
                    move |s, _| {
                        s.data.language = code.to_owned();
                        s.save();
                    },
                )
                .tip(format!("Set default subtitle & audio language to {label}")),
            );
        }

        let default_lang_row = settings_stacked_row(
            "Default Language",
            Some("Preferred subtitle and audio track language"),
            false,
            None,
            lang_pills,
        );

        let secondary_sub_row = settings_stacked_row(
            "Secondary Language",
            Some("Fallback subtitle language when primary is unavailable"),
            false,
            None,
            secondary_language_pills(
                "set-sec-sub-lang",
                "subtitle",
                &prefs.secondary_sub_language,
                Session::set_secondary_sub_language,
                cx,
            ),
        );

        let mut preset_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, preset) in SubtitleStylePreset::ALL.into_iter().enumerate() {
            preset_pills = preset_pills.child(
                settings_option_pill(
                    ("set-sub-preset", idx),
                    preset.label(),
                    prefs.subtitle_preset_active(preset),
                    false,
                    cx,
                    move |s, _| s.apply_subtitle_preset(preset),
                )
                .tip(format!("Apply {} subtitle preset", preset.label())),
            );
        }
        let reset_button = prefs.subtitle_style_customized().then(|| {
            settings_option_pill("set-sub-reset", "Reset", false, false, cx, |s, _| {
                s.reset_subtitle_style();
            })
            .tip("Reset subtitle style to Classic defaults")
            .into_any_element()
        });
        let preset_row = settings_stacked_row(
            "Presets",
            Some("One-tap subtitle looks, including yellow Cinema"),
            false,
            reset_button,
            preset_pills,
        );

        let current_size = prefs.sub_size_pct;
        let mut size_preset_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, pct) in [75u16, 100, 125, 150].into_iter().enumerate() {
            size_preset_pills = size_preset_pills.child(
                settings_option_pill(
                    ("set-sub-size-preset", idx),
                    format!("{pct}%"),
                    current_size == pct,
                    false,
                    cx,
                    move |s, _| s.set_sub_size_pct(pct),
                )
                .tip(format!("Set subtitle size to {pct}%")),
            );
        }
        let size_stepper = settings_stepper(
            StepperConfig {
                dec_id: "set-sub-size-dec".into(),
                inc_id: "set-sub-size-inc".into(),
                dec_tip: "Decrease subtitle size".into(),
                inc_tip: "Increase subtitle size".into(),
                value: format!("{current_size}%").into(),
                at_min: current_size <= SUB_SIZE_MIN,
                at_max: current_size >= SUB_SIZE_MAX,
                on_dec: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .sub_size_pct
                        .saturating_sub(SUB_SIZE_STEP)
                        .max(SUB_SIZE_MIN);
                    s.set_sub_size_pct(next);
                }),
                on_inc: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .sub_size_pct
                        .saturating_add(SUB_SIZE_STEP)
                        .min(SUB_SIZE_MAX);
                    s.set_sub_size_pct(next);
                }),
            },
            cx,
        );

        let sub_size_row = settings_stacked_row(
            "Subtitle Size",
            None,
            false,
            Some(size_stepper.into_any_element()),
            size_preset_pills,
        );

        let current_offset = prefs.sub_offset_pct;
        let offset_stepper = settings_stepper(
            StepperConfig {
                dec_id: "set-sub-offset-dec".into(),
                inc_id: "set-sub-offset-inc".into(),
                dec_tip: "Move subtitles lower".into(),
                inc_tip: "Move subtitles higher".into(),
                value: format!("{current_offset}%").into(),
                at_min: current_offset == SUB_OFFSET_MIN,
                at_max: current_offset >= SUB_OFFSET_MAX,
                on_dec: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .sub_offset_pct
                        .saturating_sub(SUB_OFFSET_STEP);
                    s.set_sub_offset_pct(next);
                }),
                on_inc: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .sub_offset_pct
                        .saturating_add(SUB_OFFSET_STEP)
                        .min(SUB_OFFSET_MAX);
                    s.set_sub_offset_pct(next);
                }),
            },
            cx,
        );

        let mut font_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, font) in SubtitleFontFamily::ALL.into_iter().enumerate() {
            font_pills = font_pills.child(
                settings_option_pill(
                    ("set-sub-font", idx),
                    font.label(),
                    prefs.sub_font == font,
                    false,
                    cx,
                    move |s, _| s.set_sub_font(font),
                )
                .tip(format!("Subtitle font: {}", font.label())),
            );
        }

        let mut outline_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, thickness) in SubtitleOutlineThickness::ALL.into_iter().enumerate() {
            outline_pills = outline_pills.child(
                settings_option_pill(
                    ("set-sub-outline-thickness", idx),
                    thickness.label(),
                    prefs.sub_outline_thickness == thickness,
                    false,
                    cx,
                    move |s, _| s.set_sub_outline_thickness(thickness),
                )
                .tip(format!("Subtitle outline thickness: {}", thickness.label())),
            );
        }

        let current_bg_opacity = prefs.subtitle_background_opacity_pct();
        let bg_opacity_stepper = settings_stepper(
            StepperConfig {
                dec_id: "set-sub-bg-opacity-dec".into(),
                inc_id: "set-sub-bg-opacity-inc".into(),
                dec_tip: "Decrease subtitle background opacity".into(),
                inc_tip: "Increase subtitle background opacity".into(),
                value: if current_bg_opacity == 0 {
                    "Off".into()
                } else {
                    format!("{current_bg_opacity}%").into()
                },
                at_min: current_bg_opacity == 0,
                at_max: current_bg_opacity >= SUB_BG_OPACITY_MAX,
                on_dec: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .subtitle_background_opacity_pct()
                        .saturating_sub(SUB_BG_OPACITY_STEP);
                    s.set_sub_background_opacity_pct(next);
                }),
                on_inc: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .subtitle_background_opacity_pct()
                        .saturating_add(SUB_BG_OPACITY_STEP)
                        .min(SUB_BG_OPACITY_MAX);
                    s.set_sub_background_opacity_pct(next);
                }),
            },
            cx,
        );

        let text_color_row = settings_stacked_row(
            "Text Color",
            None,
            false,
            None,
            build_color_swatches(
                "set-sub-color",
                "Subtitle text color",
                &SUB_TEXT_COLORS,
                &prefs.sub_color,
                Session::set_sub_color,
                cx,
            ),
        );

        let background_row = settings_stacked_row(
            "Background",
            None,
            false,
            None,
            build_background_pills(prefs.subtitle_background_color(), cx),
        );

        let outline_color_row = settings_stacked_row(
            "Outline",
            None,
            false,
            None,
            build_color_swatches(
                "set-sub-outline",
                "Subtitle outline",
                &SUB_OUTLINE_COLORS,
                &prefs.sub_outline_color,
                Session::set_sub_outline_color,
                cx,
            ),
        );

        settings_group(
            "Subtitles",
            vec![
                subs_preview.into_any_element(),
                default_lang_row.into_any_element(),
                secondary_sub_row.into_any_element(),
                preset_row.into_any_element(),
                sub_size_row.into_any_element(),
                settings_row(
                    "Vertical Position",
                    Some("Distance from the bottom edge of the video (0%–30%)"),
                    offset_stepper,
                )
                .into_any_element(),
                settings_stacked_row("Font", None, false, None, font_pills).into_any_element(),
                settings_row(
                    "Bold",
                    None,
                    toggle_switch("set-sub-bold", prefs.sub_bold, cx, |s, _| {
                        let next = !s.data.player_prefs.sub_bold;
                        s.set_sub_bold(next);
                    })
                    .tip(if prefs.sub_bold {
                        "Disable bold subtitles"
                    } else {
                        "Enable bold subtitles"
                    }),
                )
                .into_any_element(),
                text_color_row.into_any_element(),
                settings_stacked_row("Outline Thickness", None, false, None, outline_pills)
                    .into_any_element(),
                outline_color_row.into_any_element(),
                settings_row(
                    "Drop Shadow",
                    None,
                    toggle_switch("set-sub-drop-shadow", prefs.sub_drop_shadow, cx, |s, _| {
                        let next = !s.data.player_prefs.sub_drop_shadow;
                        s.set_sub_drop_shadow(next);
                    })
                    .tip(if prefs.sub_drop_shadow {
                        "Disable subtitle drop shadow"
                    } else {
                        "Enable subtitle drop shadow"
                    }),
                )
                .into_any_element(),
                background_row.into_any_element(),
                settings_row(
                    "Background Opacity",
                    Some("Backdrop opacity (0%–85%)"),
                    bg_opacity_stepper,
                )
                .into_any_element(),
                settings_row(
                    "ASS Subtitles Styling",
                    Some("Preserve embedded Advanced SubStation Alpha styling"),
                    toggle_switch("set-ass-styling", prefs.ass_styling, cx, |s, _| {
                        let next = !s.data.player_prefs.ass_styling;
                        s.set_ass_styling(next);
                    })
                    .tip(if prefs.ass_styling {
                        "Disable embedded ASS subtitle styling"
                    } else {
                        "Enable embedded ASS subtitle styling"
                    }),
                )
                .into_any_element(),
            ],
        )
    }

    fn render_player_audio_card(
        &self,
        current_lang_label: &str,
        prefs: &PlayerPrefs,
        cx: &Context<Self>,
    ) -> Div {
        let secondary_audio_row = settings_stacked_row(
            "Secondary Audio Track",
            Some("Fallback audio language when default is unavailable"),
            false,
            None,
            secondary_language_pills(
                "set-sec-audio-lang",
                "audio",
                &prefs.secondary_audio_language,
                Session::set_secondary_audio_language,
                cx,
            ),
        );

        let leveler_row = settings_enum_pill_row(
            EnumPillRow {
                id_prefix: "set-audio-leveler",
                title: "Volume Leveling",
                subtitle: prefs.audio_leveler.description(),
                tip_prefix: "Volume leveling",
                options: &AudioLeveler::ALL,
                selected: prefs.audio_leveler,
                label: AudioLeveler::label,
                description: AudioLeveler::description,
                on_select: Session::set_audio_leveler,
            },
            cx,
        );

        settings_group(
            "Audio",
            vec![
                settings_row(
                    "Default Audio Language",
                    Some("Synced with Default Language above"),
                    settings_readout_pill(current_lang_label, false),
                )
                .into_any_element(),
                secondary_audio_row.into_any_element(),
                leveler_row.into_any_element(),
            ],
        )
    }

    fn render_player_controls_card(&self, prefs: &PlayerPrefs, cx: &Context<Self>) -> Div {
        let mut seek_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, secs) in SEEK_OPTIONS.into_iter().enumerate() {
            seek_pills = seek_pills.child(
                settings_option_pill(
                    ("set-seek", idx),
                    format!("{secs}s"),
                    self.data.seek_seconds == secs,
                    false,
                    cx,
                    move |s, _| {
                        s.data.seek_seconds = secs;
                        s.save();
                    },
                )
                .tip(format!("Set seek step to {secs} seconds")),
            );
        }
        let seek_row = settings_stacked_row(
            "Skip interval",
            Some("Seconds jumped when pressing Left/Right arrows or skip buttons"),
            false,
            None,
            seek_pills,
        );

        let mut speed_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, &val) in PLAYBACK_SPEED_PRESETS.iter().enumerate() {
            let active = (prefs.playback_speed - val).abs() < 0.01;
            let label = format_speed(val);
            speed_pills = speed_pills.child(
                settings_option_pill(
                    ("set-speed", idx),
                    label.clone(),
                    active,
                    false,
                    cx,
                    move |s, _| s.set_playback_speed(val),
                )
                .tip(format!("Set default playback speed to {label}")),
            );
        }
        let speed_row = settings_stacked_row(
            "Default Playback Speed",
            None,
            false,
            Some(
                settings_readout_pill(format_speed(prefs.playback_speed), true).into_any_element(),
            ),
            speed_pills,
        );

        settings_group(
            "Controls",
            vec![
                seek_row.into_any_element(),
                speed_row.into_any_element(),
                settings_row(
                    "Show Clock in Player",
                    None,
                    toggle_switch(
                        "set-player-clock",
                        self.data.show_player_clock,
                        cx,
                        |s, _| {
                            s.data.show_player_clock = !s.data.show_player_clock;
                            s.save();
                        },
                    )
                    .tip(if self.data.show_player_clock {
                        "Hide clock in player overlay"
                    } else {
                        "Show clock in player overlay"
                    }),
                )
                .into_any_element(),
                settings_row(
                    "Show Debug & Frame-Drop Overlay by Default",
                    Some("Press D anytime during playback"),
                    toggle_switch(
                        "set-player-stats",
                        self.data.show_player_stats,
                        cx,
                        |s, _| {
                            s.data.show_player_stats = !s.data.show_player_stats;
                            let show = s.data.show_player_stats;
                            s.set_player_stats_open(show);
                            s.save();
                        },
                    )
                    .tip(if self.data.show_player_stats {
                        "Disable debug overlay by default"
                    } else {
                        "Enable debug overlay by default"
                    }),
                )
                .into_any_element(),
                settings_row(
                    "Skip Intro & Recap",
                    Some("Highlight intros and recaps on the timeline and show a skip button"),
                    toggle_switch(
                        "set-skip-segments",
                        self.data.skip_segments_enabled,
                        cx,
                        |s, _| {
                            let next = !s.data.skip_segments_enabled;
                            s.set_skip_segments_enabled(next);
                        },
                    )
                    .tip(if self.data.skip_segments_enabled {
                        "Disable Skip Intro & Recap highlights and button"
                    } else {
                        "Enable Skip Intro & Recap highlights and button"
                    }),
                )
                .into_any_element(),
            ],
        )
    }

    fn render_player_autoplay_card(&self, prefs: &PlayerPrefs, cx: &Context<Self>) -> Div {
        let autoplay_disabled = !self.data.autoplay;
        let mut countdown_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, secs) in NEXT_VIDEO_COUNTDOWN_OPTIONS.into_iter().enumerate() {
            let label: SharedString = if secs == 0 {
                "Off".into()
            } else {
                format!("{secs}s").into()
            };
            let tip = if secs == 0 {
                "Disable Up Next countdown popup".to_owned()
            } else {
                format!("Show Up Next popup {secs}s before episode ends")
            };
            countdown_pills = countdown_pills.child(
                settings_option_pill(
                    ("set-next-countdown", idx),
                    label,
                    prefs.next_video_countdown_secs == secs,
                    autoplay_disabled,
                    cx,
                    move |s, _| s.set_next_video_countdown_secs(secs),
                )
                .tip(tip),
            );
        }
        let countdown_subtitle = if autoplay_disabled {
            "Requires Auto-Play Next Episode — pre-configure how early Up Next appears"
        } else {
            "How early the Up Next overlay appears before credits end"
        };
        let countdown_badge = autoplay_disabled.then(|| {
            status_badge("Auto-Play off", SURFACE, BORDER_SUBTLE, cha(FG_TERTIARY))
                .into_any_element()
        });
        let countdown_row = settings_stacked_row(
            "Next Video Popup Duration",
            Some(countdown_subtitle),
            autoplay_disabled,
            countdown_badge,
            countdown_pills,
        );

        settings_group(
            "Auto-Play",
            vec![
                settings_row(
                    "Auto-Play Next Episode",
                    None,
                    toggle_switch("set-autoplay", self.data.autoplay, cx, |s, _| {
                        s.data.autoplay = !s.data.autoplay;
                        s.save();
                    })
                    .tip(if self.data.autoplay {
                        "Disable auto-play next episode"
                    } else {
                        "Enable auto-play next episode"
                    }),
                )
                .into_any_element(),
                countdown_row.into_any_element(),
            ],
        )
    }

    fn render_player_advanced_card(&self, cx: &Context<Self>) -> Div {
        settings_group(
            "Advanced",
            vec![
                settings_row(
                    "Use Separate External mpv Window",
                    Some(
                        "Launch standalone mpv with native GPU video output instead of embedded lumenfin-video over shared memory; stop playback before switching",
                    ),
                    toggle_switch(
                        "set-external-player",
                        self.data.external_player,
                        cx,
                        |s, _| {
                            if s.playing.is_none() {
                                s.data.external_player = !s.data.external_player;
                                s.save();
                            } else {
                                s.show_toast("Stop current playback before switching player mode.");
                            }
                        },
                    )
                    .tip(if self.data.external_player {
                        "Switch to embedded video player"
                    } else {
                        "Switch to separate external mpv window"
                    }),
                )
                .into_any_element(),
            ],
        )
    }
}
