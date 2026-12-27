use super::widgets::{
    EnumRow, SelectOption, StepperConfig, language_options, settings_group, settings_page,
    settings_row, settings_row_with_dimmed, settings_stacked_row, settings_stepper,
    settings_swatch_chip,
};
use crate::{
    Session, SettingsMenu,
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

fn color_swatches(
    id_prefix: &'static str,
    presets: &[(&'static str, &'static str)],
    selected: &str,
    apply: fn(&mut Session, &str),
    cx: &Context<Session>,
) -> Div {
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .gap(sp(8.))
        .children(presets.iter().enumerate().map(|(idx, &(hex, label))| {
            settings_swatch_chip(
                (id_prefix, idx),
                label,
                ca(parse_css_hex_rgba(hex).unwrap_or(0)),
                selected.eq_ignore_ascii_case(hex),
                cx,
                move |s, _| apply(s, hex),
            )
        }))
}

fn background_swatches(selected: SubtitleBackgroundColor, cx: &Context<Session>) -> Div {
    div().w_full().flex().flex_wrap().gap(sp(8.)).children(
        SubtitleBackgroundColor::ALL
            .into_iter()
            .enumerate()
            .map(|(idx, background)| {
                settings_swatch_chip(
                    ("set-sub-bg", idx),
                    background.label(),
                    ca(parse_css_hex_rgba(&background.css_swatch()).unwrap_or(0)),
                    selected == background,
                    cx,
                    move |s, _| s.set_sub_background_color(background),
                )
            }),
    )
}

impl Session {
    pub(super) fn render_settings_player(&self, cx: &Context<Self>) -> Div {
        let prefs = self.data.player_prefs.sanitized();
        settings_page(
            "Player",
            [
                self.render_player_subtitles_card(&prefs, cx),
                self.render_player_audio_card(&prefs, cx),
                self.render_player_controls_card(&prefs, cx),
                self.render_player_autoplay_card(&prefs, cx),
                self.render_player_advanced_card(cx),
            ],
        )
    }

    fn render_player_subtitles_card(&self, prefs: &PlayerPrefs, cx: &Context<Self>) -> Div {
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

        let subs_preview = div().w_full().py(sp(14.)).child(
            div()
                .relative()
                .w_full()
                .min_h(sp(132.))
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

        let default_lang_row = settings_row(
            "Default Language",
            Some("Preferred language for subtitles and audio"),
            self.settings_select(
                SettingsMenu::DefaultLanguage,
                language_options("Default", &self.data.language, |s, code| {
                    s.data.language = code.to_owned();
                    s.save();
                }),
                cx,
            ),
        );
        let secondary_sub_row = settings_row(
            "Secondary Language",
            Some("Used when subtitles in the default language are unavailable"),
            self.settings_select(
                SettingsMenu::SecondarySubtitles,
                language_options(
                    "None",
                    &prefs.secondary_sub_language,
                    Session::set_secondary_sub_language,
                ),
                cx,
            ),
        );

        let preset_options = SubtitleStylePreset::ALL
            .into_iter()
            .map(|preset| {
                SelectOption::new(
                    preset.label(),
                    prefs.subtitle_preset_active(preset),
                    move |s, _| s.apply_subtitle_preset(preset),
                )
            })
            .collect();
        let preset_row = settings_row(
            "Style Preset",
            Some("Sets the font, colors, outline and background together"),
            row()
                .gap(sp(8.))
                .when(prefs.subtitle_style_customized(), |d| {
                    d.child(
                        quiet_btn("set-sub-reset", "Reset", None, cx, |s, _| {
                            s.reset_subtitle_style();
                        })
                        .tip("Reset subtitle style to Classic defaults"),
                    )
                })
                .child(self.settings_select(SettingsMenu::SubtitlePreset, preset_options, cx)),
        );

        let current_size = prefs.sub_size_pct;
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

        let font_options = SubtitleFontFamily::ALL
            .into_iter()
            .map(|font| {
                SelectOption::new(font.label(), prefs.sub_font == font, move |s, _| {
                    s.set_sub_font(font);
                })
            })
            .collect();
        let outline_options = SubtitleOutlineThickness::ALL
            .into_iter()
            .map(|thickness| {
                SelectOption::new(
                    thickness.label(),
                    prefs.sub_outline_thickness == thickness,
                    move |s, _| s.set_sub_outline_thickness(thickness),
                )
            })
            .collect();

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
            color_swatches(
                "set-sub-color",
                &SUB_TEXT_COLORS,
                &prefs.sub_color,
                Session::set_sub_color,
                cx,
            ),
        );

        let background_row = settings_stacked_row(
            "Background",
            None,
            background_swatches(prefs.subtitle_background_color(), cx),
        );

        let outline_color_row = settings_stacked_row(
            "Outline",
            None,
            color_swatches(
                "set-sub-outline",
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
                settings_row("Subtitle Size", None, size_stepper).into_any_element(),
                settings_row(
                    "Vertical Position",
                    Some("Distance from the bottom edge of the video"),
                    offset_stepper,
                )
                .into_any_element(),
                settings_row(
                    "Font",
                    None,
                    self.settings_select(SettingsMenu::SubtitleFont, font_options, cx),
                )
                .into_any_element(),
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
                settings_row(
                    "Outline Thickness",
                    None,
                    self.settings_select(SettingsMenu::OutlineThickness, outline_options, cx),
                )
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
                settings_row("Background Opacity", None, bg_opacity_stepper).into_any_element(),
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

    fn render_player_audio_card(&self, prefs: &PlayerPrefs, cx: &Context<Self>) -> Div {
        settings_group(
            "Audio",
            vec![
                settings_row(
                    "Secondary Audio Track",
                    Some("Used when audio in the default language is unavailable"),
                    self.settings_select(
                        SettingsMenu::SecondaryAudio,
                        language_options(
                            "None",
                            &prefs.secondary_audio_language,
                            Session::set_secondary_audio_language,
                        ),
                        cx,
                    ),
                )
                .into_any_element(),
                self.settings_enum_row(
                    EnumRow {
                        menu: SettingsMenu::VolumeLeveling,
                        title: "Volume Leveling",
                        subtitle: prefs.audio_leveler.description(),
                        options: &AudioLeveler::ALL,
                        selected: prefs.audio_leveler,
                        label: AudioLeveler::label,
                        description: AudioLeveler::description,
                        on_select: Session::set_audio_leveler,
                    },
                    cx,
                )
                .into_any_element(),
            ],
        )
    }

    fn render_player_controls_card(&self, prefs: &PlayerPrefs, cx: &Context<Self>) -> Div {
        let seek_options = SEEK_OPTIONS
            .into_iter()
            .map(|secs| {
                SelectOption::new(
                    format!("{secs} seconds"),
                    self.data.seek_seconds == secs,
                    move |s, _| {
                        s.data.seek_seconds = secs;
                        s.save();
                    },
                )
            })
            .collect();
        let seek_row = settings_row(
            "Skip Interval",
            Some("How far the arrow keys and skip buttons jump"),
            self.settings_select(SettingsMenu::SkipInterval, seek_options, cx),
        );
        let speed_options = PLAYBACK_SPEED_PRESETS
            .iter()
            .map(|&speed| {
                SelectOption::new(
                    format_speed(speed),
                    (prefs.playback_speed - speed).abs() < 0.01,
                    move |s, _| s.set_playback_speed(speed),
                )
            })
            .collect();
        let speed_row = settings_row(
            "Default Playback Speed",
            None,
            self.settings_select(SettingsMenu::PlaybackSpeed, speed_options, cx),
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
                    "Show Debug Overlay by Default",
                    Some("Frame rate and dropped frames. Press D to toggle during playback."),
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
        let countdown_options = NEXT_VIDEO_COUNTDOWN_OPTIONS
            .into_iter()
            .map(|secs| {
                let label = if secs == 0 {
                    "Off".to_owned()
                } else {
                    format!("{secs} seconds")
                };
                SelectOption::new(
                    label,
                    prefs.next_video_countdown_secs == secs,
                    move |s, _| s.set_next_video_countdown_secs(secs),
                )
            })
            .collect();
        let countdown_row = settings_row_with_dimmed(
            "Next Video Popup Duration",
            Some(if autoplay_disabled {
                "Takes effect when Auto-Play Next Episode is on"
            } else {
                "How early Up Next appears before the credits end"
            }),
            autoplay_disabled,
            self.settings_select(SettingsMenu::NextVideoPopup, countdown_options, cx),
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
                        "Play video in a standalone mpv window instead of inside Lumenfin. Stop playback before switching.",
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
