use super::modal_footer;
use crate::{
    ActiveInput, AddonDetailInfo, CINEMA, Session,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn disabled_install_pill_btn(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .h(sp(42.))
        .px(sp(20.))
        .rounded_full()
        .bg(ca(ACTION_SOFT))
        .border_1()
        .border_color(ca(ACTION_BORDER))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_TERTIARY))
        .whitespace_nowrap()
        .cursor_default()
        .child("Installing…")
        .tip("Add-on installation in progress")
}

impl Session {
    pub(super) fn render_add_addon_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let focused = self.active_input == ActiveInput::AddAddonUrl;
        let has_url = !self.addon_url_input.is_empty();

        let install_btn = if self.installing {
            disabled_install_pill_btn("addon-modal-install")
        } else {
            accent_pill_btn("addon-modal-install", None, "Install", cx, |s, _| {
                if s.installing {
                    return;
                }
                let url = s.addon_url_input.trim().to_owned();
                if url.is_empty() {
                    s.show_toast("Paste or type a manifest.json URL first.");
                } else {
                    s.install(url, false);
                    s.close_modal();
                }
            })
            .flex_1()
            .h(sp(42.))
            .tip("Install add-on from URL")
        };

        let quick_actions = row()
            .flex_wrap()
            .gap(sp(8.))
            .child(
                surface_pill_btn(
                    "addon-modal-paste",
                    Some(icons::LINK),
                    "Paste from clipboard",
                    cx,
                    |s, cx| {
                        if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text())
                            && !t.trim().is_empty()
                        {
                            s.addon_url_input = t.trim().to_owned();
                            s.active_input = ActiveInput::AddAddonUrl;
                        } else {
                            s.show_toast("Clipboard has no text.");
                        }
                    },
                )
                .tip_with_shortcut("Paste URL from clipboard", "Ctrl+V"),
            )
            .child(
                surface_pill_btn("addon-modal-cinemeta", None, "Cinemeta", cx, |s, _| {
                    s.addon_url_input = CINEMA.into();
                    s.active_input = ActiveInput::AddAddonUrl;
                })
                .tip("Fill Cinemeta official catalog URL"),
            )
            .child(
                surface_pill_btn(
                    "addon-modal-opensub",
                    None,
                    "OpenSubtitles v3",
                    cx,
                    |s, _| {
                        s.addon_url_input =
                            "https://opensubtitles-v3.strem.io/manifest.json".into();
                        s.active_input = ActiveInput::AddAddonUrl;
                    },
                )
                .tip("Fill OpenSubtitles v3 add-on URL"),
            )
            .when(has_url, |d| {
                d.child(
                    surface_pill_btn(
                        "addon-url-clear",
                        Some(icons::CLOSE),
                        "Clear",
                        cx,
                        |s, _| {
                            s.addon_url_input.clear();
                            s.active_input = ActiveInput::AddAddonUrl;
                        },
                    )
                    .tip("Clear URL"),
                )
            });

        let body = column()
            .gap(sp(16.))
            .child(
                div()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .child("You can install an add-on via an external link, which will appear under Installed Add-ons."),
            )
            .child(form_input_field(
                InputFieldProps {
                    id: "addon-url-input",
                    label: "Add-on Manifest URL",
                    placeholder: "Paste add-on URL (https://... or stremio://.../manifest.json)",
                    value: &self.addon_url_input,
                    masked: false,
                    target: ActiveInput::AddAddonUrl,
                },
                focused,
                cx,
            ))
            .child(quick_actions)
            .child(modal_footer("addon-modal-cancel", "Cancel", install_btn, cx));

        self.modal_shell("Install from URL", 500., body, cx)
    }

    pub(super) fn render_addon_details_modal(
        &mut self,
        info: AddonDetailInfo,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let logo = info.logo.clone();
        let types = if info.types.is_empty() {
            "All".to_owned()
        } else {
            info.types.join(", ")
        };
        let resources = if info.resources.is_empty() {
            "Standard".to_owned()
        } else {
            info.resources.join(", ")
        };
        let manifest_url = info.manifest_url.clone();
        let configure_url = info.configure_url.clone();
        let installed = info.installed;
        let required = info.required;

        let mut footer = row().flex_wrap().mt(sp(16.)).gap(sp(12.)).child(
            surface_pill_btn("addon-detail-cancel", None, "Close", cx, |s, _| {
                s.close_modal();
            })
            .flex_1()
            .h(sp(42.))
            .tip_with_shortcut("Close details", "Esc"),
        );

        if let Some(cfg) = configure_url {
            let configure_btn = if required {
                accent_pill_btn(
                    "addon-detail-configure",
                    Some(icons::SETTINGS_OUTLINE),
                    "Configure",
                    cx,
                    move |_, cx| cx.open_url(&cfg),
                )
            } else {
                surface_pill_btn(
                    "addon-detail-configure",
                    Some(icons::SETTINGS_OUTLINE),
                    "Configure",
                    cx,
                    move |_, cx| cx.open_url(&cfg),
                )
            };
            footer = footer.child(
                configure_btn
                    .flex_1()
                    .h(sp(42.))
                    .tip("Open add-on configuration in browser"),
            );
        }

        if installed {
            if manifest_url == CINEMA {
                footer = footer.child(status_badge("Core", ACCENT_SOFT, ACCENT_BORDER, ch(ACCENT)));
            } else {
                let remove_url = manifest_url.clone();
                footer = footer.child(
                    danger_pill_btn(
                        "addon-detail-uninstall",
                        None,
                        "Uninstall",
                        cx,
                        move |s, _| {
                            s.uninstall_addon(&remove_url);
                            s.close_modal();
                        },
                    )
                    .flex_1()
                    .h(sp(42.))
                    .tip("Remove this add-on"),
                );
            }
        } else if !required {
            if self.installing {
                footer = footer.child(disabled_install_pill_btn("addon-detail-install"));
            } else {
                let install_url = manifest_url.clone();
                footer = footer.child(
                    accent_pill_btn("addon-detail-install", None, "Install", cx, move |s, _| {
                        if s.installing {
                            return;
                        }
                        s.install(install_url.clone(), false);
                        s.close_modal();
                    })
                    .flex_1()
                    .h(sp(42.))
                    .tip("Install this add-on"),
                );
            }
        }

        let logo_inner = if let Some(url) = logo.as_ref() {
            self.request_art_in(url, crate::ArtBucket::Poster);
            if let Some(image) = self.loaded_art_in(url, crate::ArtBucket::Poster).cloned() {
                div()
                    .size_full()
                    .rounded(sp(12.))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(contained_logo(image, Some(sp(70.)), sp(70.)).rounded(sp(12.)))
            } else {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::ADDONS, 32., cha(FG_SECONDARY)))
            }
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icons::ADDONS, 32., cha(FG_SECONDARY)))
        };

        let logo_node = div()
            .size(sp(72.))
            .flex_shrink_0()
            .rounded(sp(12.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(logo_inner);

        let version_badge = info.version.as_deref().and_then(|v| {
            let clean = v.trim().trim_start_matches(['v', 'V']);
            (!clean.is_empty()).then(|| {
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(ca(FG_TERTIARY))
                    .child(format!("v{clean}"))
            })
        });

        let body = column()
            .gap(sp(16.))
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .gap(sp(16.))
                    .child(logo_node)
                    .child(
                        column()
                            .gap(sp(4.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                row()
                                    .w_full()
                                    .min_w_0()
                                    .gap(sp(10.))
                                    .child(
                                        div()
                                            .w_full()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_xl()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ca(FG_PRIMARY))
                                            .child(info.name),
                                    )
                                    .children(version_badge),
                            )
                            .child(div().text_sm().text_color(ca(FG_SECONDARY)).child(
                                if info.description.is_empty() {
                                    "No description provided.".to_owned()
                                } else {
                                    info.description
                                },
                            )),
                    ),
            )
            .child(
                column()
                    .w_full()
                    .min_w_0()
                    .gap(sp(8.))
                    .p(sp(14.))
                    .rounded(sp(10.))
                    .bg(ca(SURFACE))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("MANIFEST URL"),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .child(manifest_url),
                    )
                    .child(
                        row()
                            .w_full()
                            .min_w_0()
                            .flex_wrap()
                            .items_start()
                            .mt(sp(4.))
                            .gap(sp(24.))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(sp(2.))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(ca(FG_TERTIARY))
                                            .child("Supported types"),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .text_sm()
                                            .text_color(ca(FG_PRIMARY))
                                            .child(types),
                                    ),
                            )
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(sp(2.))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(ca(FG_TERTIARY))
                                            .child("Resources"),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .text_sm()
                                            .text_color(ca(FG_PRIMARY))
                                            .child(resources),
                                    ),
                            ),
                    ),
            )
            .child(footer);

        self.modal_shell("Add-on Details", 580., body, cx)
    }
}
