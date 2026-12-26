use super::widgets::{
    StepperConfig, settings_group, settings_option_pill, settings_page_header, settings_row,
    settings_stacked_row, settings_stepper,
};
use crate::{
    Session,
    i18n::{InterfaceLanguage, TextKey, tr},
    store::{NavStyle, UI_SCALE_MAX, UI_SCALE_MIN},
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

const UI_SCALES: [u16; 5] = [75, 100, 125, 150, 175];

fn nav_style_card(
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    selected: bool,
    style: NavStyle,
    preview: Div,
    cx: &Context<Session>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w(sp(220.))
        .max_w_full()
        .p(sp(14.))
        .rounded(sp(14.))
        .bg(if selected {
            ca(SURFACE_HOVER)
        } else {
            c(CARD_BG)
        })
        .border_2()
        .border_color(if selected {
            c(ACCENT)
        } else {
            ca(BORDER_SUBTLE)
        })
        .flex()
        .flex_col()
        .gap(sp(12.))
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)))
        .child(preview)
        .child(
            row()
                .w_full()
                .justify_between()
                .gap(sp(10.))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(sp(2.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(title),
                        )
                        .child(muted(subtitle)),
                )
                .child(
                    div()
                        .size(sp(20.))
                        .flex_shrink_0()
                        .rounded_full()
                        .border_2()
                        .border_color(if selected {
                            c(ACCENT)
                        } else {
                            ca(BORDER_MEDIUM)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(selected, |d| {
                            d.child(div().size(sp(10.)).rounded_full().bg(c(ACCENT)))
                        }),
                ),
        )
        .on_click(cx.listener(move |s, _, _, cx| {
            s.data.nav_style = style;
            s.save();
            cx.notify();
        }))
        .tip(format!("Use {title} navigation ({subtitle})"))
}

fn minimal_nav_preview() -> Div {
    let preview_tile = || {
        div()
            .flex_1()
            .h_full()
            .rounded(sp(4.))
            .bg(ca(SURFACE_HOVER))
    };
    div()
        .w_full()
        .h(sp(88.))
        .p(sp(10.))
        .rounded(sp(10.))
        .bg(c(BG_PRIMARY))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(sp(10.))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(div().size(sp(14.)).rounded_full().bg(ca(SURFACE_STRONG)))
                .child(
                    div()
                        .w(sp(84.))
                        .h(sp(14.))
                        .rounded_full()
                        .bg(ca(SURFACE_STRONG))
                        .p(sp(2.))
                        .flex()
                        .items_center()
                        .child(div().w(sp(22.)).h_full().rounded_full().bg(c(ACCENT))),
                )
                .child(div().size(sp(14.)).rounded_full().bg(ca(SURFACE_STRONG))),
        )
        .child(
            div()
                .flex_1()
                .w_full()
                .rounded(sp(6.))
                .bg(ca(SURFACE))
                .flex()
                .gap(sp(6.))
                .p(sp(6.))
                .child(preview_tile())
                .child(preview_tile())
                .child(preview_tile()),
        )
}

fn standard_nav_preview() -> Div {
    let preview_tile = || {
        div()
            .flex_1()
            .h_full()
            .rounded(sp(4.))
            .bg(ca(SURFACE_HOVER))
    };
    div()
        .w_full()
        .h(sp(88.))
        .p(sp(10.))
        .rounded(sp(10.))
        .bg(c(BG_PRIMARY))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .gap(sp(8.))
        .child(
            div()
                .w(sp(20.))
                .h_full()
                .rounded(sp(6.))
                .bg(ca(SURFACE_STRONG))
                .py(sp(6.))
                .flex()
                .flex_col()
                .items_center()
                .gap(sp(5.))
                .child(div().size(sp(8.)).rounded_full().bg(c(ACCENT)))
                .child(div().size(sp(7.)).rounded_full().bg(ca(SURFACE_HOVER)))
                .child(div().size(sp(7.)).rounded_full().bg(ca(SURFACE_HOVER))),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .gap(sp(8.))
                .child(
                    div()
                        .w_full()
                        .h(sp(14.))
                        .rounded(sp(4.))
                        .bg(ca(SURFACE_STRONG)),
                )
                .child(
                    div()
                        .flex_1()
                        .w_full()
                        .rounded(sp(6.))
                        .bg(ca(SURFACE))
                        .flex()
                        .gap(sp(6.))
                        .p(sp(6.))
                        .child(preview_tile())
                        .child(preview_tile()),
                ),
        )
}

impl Session {
    pub(super) fn render_settings_interface(&self, cx: &Context<Self>) -> Div {
        let current_theme = ThemeId::from_id(&self.data.theme_id);
        let mut theme_pills = div().w_full().flex().flex_wrap().gap(sp(8.));
        for (idx, theme) in ThemeId::ALL.into_iter().enumerate() {
            let active = theme == current_theme;
            theme_pills = theme_pills.child(
                div()
                    .id(("set-theme", idx))
                    .h(sp(32.))
                    .px(sp(12.))
                    .rounded_full()
                    .bg(ca(if active { SURFACE_HOVER } else { SURFACE }))
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                    .flex()
                    .items_center()
                    .gap(sp(8.))
                    .text_xs()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(ca(if active { FG_PRIMARY } else { FG_SECONDARY }))
                    .whitespace_nowrap()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                    .child(
                        div()
                            .size(sp(12.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(c(theme.swatch()))
                            .border_1()
                            .border_color(ca(if active { BORDER_MEDIUM } else { BORDER_SUBTLE })),
                    )
                    .child(theme.label())
                    .when(active, |d| {
                        d.child(icons::icon(icons::CHECK, 12., ch(ACTION)))
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.set_theme(theme);
                        cx.notify();
                    }))
                    .tip(format!("Switch theme to {}", theme.label())),
            );
        }

        let theme_block = settings_stacked_row(
            tr(TextKey::SettingsTheme),
            Some(tr(TextKey::SettingsThemeSubtitle)),
            false,
            None,
            theme_pills,
        );

        let current_lang = self.data.interface_language;
        let mut lang_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, lang) in InterfaceLanguage::ALL.into_iter().enumerate() {
            lang_pills = lang_pills.child(
                settings_option_pill(
                    ("set-interface-lang", idx),
                    lang.label(),
                    current_lang == lang,
                    false,
                    cx,
                    move |s, _| s.set_interface_language(lang),
                )
                .tip(format!("Set interface language to {}", lang.label())),
            );
        }

        let lang_block = settings_stacked_row(
            tr(TextKey::SettingsInterfaceLanguage),
            Some(tr(TextKey::SettingsInterfaceLanguageSubtitle)),
            false,
            None,
            lang_pills,
        );

        let current_scale = self.data.ui_scale;
        let mut scale_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, scale_pct) in UI_SCALES.into_iter().enumerate() {
            scale_pills = scale_pills.child(
                settings_option_pill(
                    ("set-ui-scale", idx),
                    format!("{scale_pct}%"),
                    current_scale == scale_pct,
                    false,
                    cx,
                    move |s, _| s.set_ui_scale(scale_pct),
                )
                .tip(format!("Set UI scale to {scale_pct}%")),
            );
        }

        let scale_stepper = settings_stepper(
            StepperConfig {
                dec_id: "set-ui-scale-dec".into(),
                inc_id: "set-ui-scale-inc".into(),
                dec_tip: "Decrease UI scale (Ctrl+-)".into(),
                inc_tip: "Increase UI scale (Ctrl++)".into(),
                value: format!("{current_scale}%").into(),
                at_min: current_scale <= UI_SCALE_MIN,
                at_max: current_scale >= UI_SCALE_MAX,
                on_dec: Box::new(|s, _| s.zoom_out()),
                on_inc: Box::new(|s, _| s.zoom_in()),
            },
            cx,
        );

        let scale_block = settings_stacked_row(
            tr(TextKey::SettingsUiScale),
            Some("Adjust interface zoom (Ctrl++ / Ctrl+- / Ctrl+0). Saved across restarts."),
            false,
            Some(scale_stepper.into_any_element()),
            scale_pills,
        );

        let lang_display_group = settings_group(
            tr(TextKey::SettingsLanguageAndDisplay),
            vec![
                lang_block.into_any_element(),
                theme_block.into_any_element(),
                scale_block.into_any_element(),
            ],
        );

        let is_minimal = self.data.nav_style == NavStyle::Minimalistic;
        let nav_style_group = settings_group(
            "Navigation Style",
            vec![
                div()
                    .w_full()
                    .p(sp(16.))
                    .flex()
                    .flex_wrap()
                    .gap(sp(14.))
                    .child(nav_style_card(
                        "nav-style-minimal",
                        "Minimalistic",
                        "Floating pill bar",
                        is_minimal,
                        NavStyle::Minimalistic,
                        minimal_nav_preview(),
                        cx,
                    ))
                    .child(nav_style_card(
                        "nav-style-standard",
                        "Standard",
                        "Top bar + Left icon rail",
                        !is_minimal,
                        NavStyle::Standard,
                        standard_nav_preview(),
                        cx,
                    ))
                    .into_any_element(),
            ],
        );

        let board_group = settings_group(
            "Board",
            vec![
                settings_row(
                    "Show Spotlight",
                    Some("Display the featured hero banner at the top of Board"),
                    toggle_switch(
                        "set-show-spotlight",
                        self.data.show_spotlight,
                        cx,
                        |s, _| {
                            s.data.show_spotlight = !s.data.show_spotlight;
                            if !s.data.show_spotlight {
                                s.clear_spotlight_backdrops();
                            }
                            s.save();
                        },
                    )
                    .tip(if self.data.show_spotlight {
                        "Hide featured hero banner on Board"
                    } else {
                        "Show featured hero banner on Board"
                    }),
                )
                .into_any_element(),
            ],
        );

        let behavior_group = settings_group(
            "Behavior",
            vec![
                settings_row(
                    "Blur unwatched episode images",
                    Some("Blur episode thumbnails on Details until marked watched"),
                    toggle_switch(
                        "set-blur-unwatched",
                        self.data.blur_unwatched,
                        cx,
                        |s, _| {
                            s.data.blur_unwatched = !s.data.blur_unwatched;
                            s.save();
                        },
                    )
                    .tip(if self.data.blur_unwatched {
                        "Disable unwatched episode thumbnail blur"
                    } else {
                        "Enable unwatched episode thumbnail blur"
                    }),
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(settings_page_header(
                "Interface",
                "Customize appearance, navigation layout, and board behavior.",
            ))
            .child(lang_display_group)
            .child(nav_style_group)
            .child(board_group)
            .child(behavior_group)
    }
}
