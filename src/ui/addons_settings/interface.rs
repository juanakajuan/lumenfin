use super::widgets::{
    SelectOption, StepperConfig, settings_group, settings_page, settings_row, settings_stacked_row,
    settings_stepper, settings_swatch_chip,
};
use crate::{
    Session, SettingsMenu,
    i18n::{InterfaceLanguage, TextKey, tr},
    store::{NavStyle, UI_SCALE_MAX, UI_SCALE_MIN},
    ui::{components::*, theme::*},
};
use gpui::{prelude::*, *};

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
        .hover(|s| s.bg(ca(SURFACE)))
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
                        .child(caption(subtitle)),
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
        let themes = div().w_full().flex().flex_wrap().gap(sp(8.)).children(
            ThemeId::ALL.into_iter().enumerate().map(|(idx, theme)| {
                settings_swatch_chip(
                    ("set-theme", idx),
                    theme.label(),
                    c(theme.swatch()),
                    theme == current_theme,
                    cx,
                    move |s, _| s.set_theme(theme),
                )
            }),
        );

        let current_lang = self.data.interface_language;
        let languages = InterfaceLanguage::ALL
            .into_iter()
            .map(|lang| {
                SelectOption::new(lang.label(), current_lang == lang, move |s, _| {
                    s.set_interface_language(lang)
                })
            })
            .collect();

        let current_scale = self.data.ui_scale;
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

        let display_group = settings_group(
            tr(TextKey::SettingsLanguageAndDisplay),
            vec![
                settings_row(
                    tr(TextKey::SettingsInterfaceLanguage),
                    None,
                    self.settings_select(SettingsMenu::InterfaceLanguage, languages, cx),
                )
                .into_any_element(),
                settings_row(tr(TextKey::SettingsUiScale), None, scale_stepper).into_any_element(),
                settings_stacked_row(tr(TextKey::SettingsTheme), None, themes).into_any_element(),
            ],
        );

        let is_minimal = self.data.nav_style == NavStyle::Minimalistic;
        let nav_choices = div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(sp(14.))
            .child(nav_style_card(
                "nav-style-minimal",
                "Minimalistic",
                "Floating toolbar",
                is_minimal,
                NavStyle::Minimalistic,
                minimal_nav_preview(),
                cx,
            ))
            .child(nav_style_card(
                "nav-style-standard",
                "Standard",
                "Top bar and sidebar",
                !is_minimal,
                NavStyle::Standard,
                standard_nav_preview(),
                cx,
            ));

        let layout_group = settings_group(
            "Layout",
            vec![
                settings_stacked_row("Navigation Style", None, nav_choices).into_any_element(),
                settings_row(
                    "Show Spotlight",
                    Some("Feature titles in a large banner at the top of Board"),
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

        settings_page("Interface", [display_group, layout_group])
    }
}
