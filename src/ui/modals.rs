use crate::{
    ActiveInput, AddonDetailInfo, CINEMA, Modal, Session,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

impl Session {
    pub fn render_modal(&mut self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let modal = self.modal.clone();
        match modal {
            Modal::None => None,
            Modal::AddAddon => Some(self.render_add_addon_modal(cx)),
            Modal::AddonDetails(info) => Some(self.render_addon_details_modal(info, cx)),
            Modal::Share { title, url } => Some(self.render_share_modal(title, url, cx)),
            Modal::Shortcuts => Some(self.render_shortcuts_modal(cx)),
            Modal::NotImplemented { feature, detail } => {
                Some(self.render_not_implemented_modal(feature, detail, cx))
            }
        }
    }

    fn modal_shell(
        &self,
        title: impl Into<SharedString>,
        width: f32,
        body: Div,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id("modal-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(ca(MODAL_BACKDROP))
            .on_click(cx.listener(|s, _, _, cx| {
                s.close_modal();
                cx.notify();
            }))
            .child(
                div()
                    .id("modal-dialog")
                    .relative()
                    .w(sp(width))
                    .max_w(relative(0.86))
                    .max_h(relative(0.84))
                    .flex()
                    .flex_col()
                    .bg(c(MODAL_BG))
                    .border_1()
                    .border_color(ca(BORDER_MEDIUM))
                    .rounded(sp(14.))
                    .shadow_lg()
                    .px(sp(28.))
                    .pb(sp(24.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .h(sp(64.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .border_b_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(title.into()),
                            )
                            .child(
                                div()
                                    .id("modal-close")
                                    .size(sp(36.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                                    .child(icons::icon(icons::CLOSE, 18., cha(FG_SECONDARY)))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.close_modal();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("modal-body-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .pt(sp(20.))
                            .child(body),
                    ),
            )
    }

    fn render_add_addon_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let focused = self.active_input == ActiveInput::AddAddonUrl;
        let url_value = self.addon_url_input.clone();
        let body = column()
            .gap(sp(16.))
            .child(
                div()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .child("You can install an add-on via an external link, which will appear under Installed Add-ons."),
            )
            .child(
                div()
                    .id("addon-url-input")
                    .w_full()
                    .h(sp(48.))
                    .px(sp(16.))
                    .rounded(sp(10.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(if focused {
                        ca(FG_PRIMARY)
                    } else {
                        ca(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .cursor_text()
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.active_input = ActiveInput::AddAddonUrl;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(if url_value.is_empty() {
                                ca(FG_TERTIARY)
                            } else {
                                ca(FG_PRIMARY)
                            })
                            .child(if url_value.is_empty() {
                                "Paste add-on URL (https://... or stremio://.../manifest.json)"
                                    .to_owned()
                            } else if focused {
                                format!("{url_value}│")
                            } else {
                                url_value.clone()
                            }),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap(sp(8.))
                    .child(surface_pill_btn(
                        "addon-modal-paste",
                        Some(icons::LINK),
                        "Paste from clipboard",
                        cx,
                        |s, cx| {
                            if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                                s.addon_url_input = t.trim().to_owned();
                                s.active_input = ActiveInput::AddAddonUrl;
                            } else {
                                s.show_toast("Clipboard has no text.");
                            }
                        },
                    ))
                    .child(surface_pill_btn(
                        "addon-modal-cinemeta",
                        None,
                        "Cinemeta",
                        cx,
                        |s, _| {
                            s.addon_url_input = CINEMA.into();
                        },
                    ))
                    .child(surface_pill_btn(
                        "addon-modal-opensub",
                        None,
                        "OpenSubtitles v3",
                        cx,
                        |s, _| {
                            s.addon_url_input =
                                "https://opensubtitles-v3.strem.io/manifest.json".into();
                        },
                    )),
            )
            .child(
                row()
                    .mt(sp(8.))
                    .gap(sp(12.))
                    .child(
                        div()
                            .id("addon-modal-cancel")
                            .flex_1()
                            .h(sp(46.))
                            .rounded_full()
                            .bg(ca(SURFACE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                            .child("Cancel")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.close_modal();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("addon-modal-install")
                            .flex_1()
                            .h(sp(46.))
                            .rounded_full()
                            .bg(c(ACTION))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(ACTION_HOVER)))
                            .child(if self.installing { "Installing…" } else { "Install" })
                            .on_click(cx.listener(|s, _, _, cx| {
                                let url = if s.addon_url_input.trim().is_empty() {
                                    cx.read_from_clipboard()
                                        .and_then(|c| c.text())
                                        .unwrap_or_default()
                                } else {
                                    s.addon_url_input.clone()
                                };
                                if url.trim().is_empty() {
                                    s.show_toast("Paste or type a manifest.json URL first.");
                                } else {
                                    s.install(url, false);
                                    s.close_modal();
                                }
                                cx.notify();
                            })),
                    ),
            );
        self.modal_shell("Add addon", 500., body, cx)
    }

    fn render_addon_details_modal(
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

        let mut footer = row().mt(sp(16.)).gap(sp(12.)).child(
            div()
                .id("addon-detail-cancel")
                .flex_1()
                .h(sp(46.))
                .rounded_full()
                .bg(ca(SURFACE))
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_SECONDARY))
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                .child("Close")
                .on_click(cx.listener(|s, _, _, cx| {
                    s.close_modal();
                    cx.notify();
                })),
        );

        if let Some(cfg) = configure_url {
            footer = footer.child(
                div()
                    .id("addon-detail-configure")
                    .flex_1()
                    .h(sp(46.))
                    .rounded_full()
                    .bg(ca(SURFACE_HOVER))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(sp(8.))
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(icons::SETTINGS_OUTLINE, 16., cha(FG_PRIMARY)))
                    .child("Configure")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.open_url(&cfg);
                    })),
            );
        }

        if installed {
            let remove_url = manifest_url.clone();
            footer = footer.child(
                div()
                    .id("addon-detail-uninstall")
                    .flex_1()
                    .h(sp(46.))
                    .rounded_full()
                    .border_1()
                    .border_color(c(DANGER))
                    .bg(ca(DANGER_SOFT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(DANGER)))
                    .child("Uninstall")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.data.addons.retain(|a| a.url.as_str() != remove_url);
                        s.back.clear();
                        s.save();
                        s.close_modal();
                        s.show_toast("Add-on removed.");
                        cx.notify();
                    })),
            );
        } else if !required {
            let install_url = manifest_url.clone();
            footer = footer.child(
                div()
                    .id("addon-detail-install")
                    .flex_1()
                    .h(sp(46.))
                    .rounded_full()
                    .bg(c(ACTION))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(ACTION_HOVER)))
                    .child("Install")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.install(install_url.clone(), false);
                        s.close_modal();
                        cx.notify();
                    })),
            );
        }

        let logo_node = div()
            .size(sp(72.))
            .rounded(sp(12.))
            .bg(ca(SURFACE))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(if logo.is_some() {
                self.art_contain(logo.as_ref())
            } else {
                div().child(icons::icon(icons::ADDONS, 32., cha(FG_SECONDARY)))
            });

        let body = column()
            .gap(sp(16.))
            .child(
                row().gap(sp(16.)).child(logo_node).child(
                    column()
                        .gap(sp(4.))
                        .flex_1()
                        .min_w_0()
                        .child(
                            row()
                                .gap(sp(10.))
                                .child(
                                    div()
                                        .text_xl()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(ca(FG_PRIMARY))
                                        .child(info.name),
                                )
                                .when_some(info.version, |d, v| {
                                    d.child(
                                        div()
                                            .text_sm()
                                            .text_color(ca(FG_TERTIARY))
                                            .child(format!("v{v}")),
                                    )
                                }),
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
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .child(manifest_url),
                    )
                    .child(
                        row()
                            .mt(sp(4.))
                            .gap(sp(24.))
                            .child(
                                column()
                                    .gap(sp(2.))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(ca(FG_TERTIARY))
                                            .child("SUPPORTED TYPES"),
                                    )
                                    .child(div().text_sm().text_color(ca(FG_PRIMARY)).child(types)),
                            )
                            .child(
                                column()
                                    .gap(sp(2.))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(ca(FG_TERTIARY))
                                            .child("RESOURCES"),
                                    )
                                    .child(
                                        div().text_sm().text_color(ca(FG_PRIMARY)).child(resources),
                                    ),
                            ),
                    ),
            )
            .child(footer);

        self.modal_shell("Stremio Community Addon", 580., body, cx)
    }

    fn render_share_modal(&self, title: String, url: String, cx: &Context<Self>) -> Stateful<Div> {
        let copy_url = url.clone();
        let fb_url = format!("https://www.facebook.com/sharer/sharer.php?u={url}");
        let x_url = format!("https://twitter.com/intent/tweet?url={url}");
        let reddit_url = format!("https://www.reddit.com/submit?url={url}");
        let body = column()
            .gap(sp(16.))
            .child(
                div()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .child(format!("Share \"{title}\"")),
            )
            .child(
                row()
                    .gap(sp(12.))
                    .child(
                        div()
                            .id("share-fb")
                            .flex_1()
                            .h(sp(44.))
                            .rounded(sp(10.))
                            .bg(c(FACEBOOK_BLUE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .child("Facebook")
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&fb_url))),
                    )
                    .child(
                        div()
                            .id("share-x")
                            .flex_1()
                            .h(sp(44.))
                            .rounded(sp(10.))
                            .bg(c(PURE_BLACK))
                            .border_1()
                            .border_color(ca(BORDER_MEDIUM))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .child("X")
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&x_url))),
                    )
                    .child(
                        div()
                            .id("share-reddit")
                            .flex_1()
                            .h(sp(44.))
                            .rounded(sp(10.))
                            .bg(c(REDDIT_ORANGE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .child("Reddit")
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&reddit_url))),
                    ),
            )
            .child(
                row()
                    .gap_0()
                    .rounded(sp(10.))
                    .overflow_hidden()
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(sp(14.))
                            .py(sp(12.))
                            .truncate()
                            .text_sm()
                            .text_color(ca(FG_PRIMARY))
                            .child(url),
                    )
                    .child(
                        div()
                            .id("share-copy-btn")
                            .px(sp(20.))
                            .h(sp(44.))
                            .bg(c(ACTION))
                            .flex()
                            .items_center()
                            .gap(sp(8.))
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(ACTION_HOVER)))
                            .child(icons::icon(icons::LINK, 16., cha(FG_PRIMARY)))
                            .child("Copy")
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_url.clone()));
                                s.show_toast("Link copied to clipboard.");
                                s.close_modal();
                                cx.notify();
                            })),
                    ),
            );
        self.modal_shell("Share", 500., body, cx)
    }

    fn render_shortcuts_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let general = [
            ("Navigate Menus", vec!["1", "2", "3", "4", "5", "6"]),
            ("UI Zoom", vec!["Ctrl++", "Ctrl+-", "Ctrl+0"]),
            ("Go to Search", vec!["0", "Ctrl+K"]),
            ("Navigate Back", vec!["Esc"]),
            ("Fullscreen", vec!["F"]),
            ("Keyboard Shortcuts", vec!["Ctrl+/"]),
        ];
        let player = [
            ("Play / Pause", vec!["Space"]),
            ("Seek Forward / Backward", vec!["→", "←"]),
            ("Volume Up / Down", vec!["↑", "↓"]),
            ("Mute", vec!["M"]),
            ("Subtitles Menu", vec!["S"]),
            ("Audio Menu", vec!["A"]),
            ("Playback Speed Menu", vec!["R"]),
            ("Debug / Frame-Drop Stats", vec!["D"]),
            ("Info / Episodes Drawer", vec!["I"]),
            ("Subtitle Delay -/+", vec!["G", "H"]),
            ("Playback Speed -/+", vec!["[", "]"]),
            ("Exit Player", vec!["Q", "Esc"]),
        ];
        let make_group = |title: &str, rows: &[(&str, Vec<&str>)]| {
            let mut col = column().flex_1().min_w(sp(280.)).gap(sp(8.)).child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child(title.to_owned()),
            );
            for (label, keys) in rows {
                let mut krow = row().gap(sp(6.));
                for k in keys {
                    krow = krow.child(keycap(*k));
                }
                col = col.child(
                    row()
                        .justify_between()
                        .py(sp(2.))
                        .child(
                            div()
                                .text_sm()
                                .text_color(ca(FG_PRIMARY))
                                .child((*label).to_owned()),
                        )
                        .child(krow),
                );
            }
            col
        };
        let body = row()
            .items_start()
            .flex_wrap()
            .gap(sp(32.))
            .child(make_group("GENERAL", &general))
            .child(make_group("PLAYER", &player));
        self.modal_shell("Keyboard Shortcuts", 760., body, cx)
    }

    fn render_not_implemented_modal(
        &self,
        feature: String,
        detail: String,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let body = column()
            .gap(sp(16.))
            .child(
                row().gap(sp(10.)).child(not_implemented_badge()).child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child(feature),
                ),
            )
            .child(div().text_sm().text_color(ca(FG_SECONDARY)).child(detail))
            .child(
                div()
                    .id("ni-modal-ok")
                    .mt(sp(8.))
                    .w_full()
                    .h(sp(44.))
                    .rounded_full()
                    .bg(ca(SURFACE_HOVER))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child("Got it")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.close_modal();
                        cx.notify();
                    })),
            );
        self.modal_shell("Not yet implemented", 440., body, cx)
    }
}
