use crate::{
    ActiveInput, AddonDetailInfo, CINEMA, Modal, Session,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn render_input_value(value: &str, placeholder: &'static str, focused: bool) -> Div {
    let mut wrap = div().flex_1().min_w_0().flex().items_center().text_sm();
    if value.is_empty() {
        if focused {
            wrap = wrap
                .child(div().flex_shrink_0().text_color(ca(FG_PRIMARY)).child("│"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(ca(FG_TERTIARY))
                        .child(placeholder),
                );
        } else {
            wrap = wrap.child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_color(ca(FG_TERTIARY))
                    .child(placeholder),
            );
        }
    } else {
        wrap = wrap.child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_color(ca(FG_PRIMARY))
                .child(if focused {
                    format!("{value}│")
                } else {
                    value.to_owned()
                }),
        );
    }
    wrap
}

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
                cx.stop_propagation();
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
                    .bg(glass_modal_bg())
                    .border_1()
                    .border_color(ca(BORDER_GLASS))
                    .rounded(sp(16.))
                    .shadow(glass_shadow_lg())
                    .px(sp(28.))
                    .pb(sp(24.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .h(sp(64.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(sp(12.))
                            .border_b_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(title.into()),
                            )
                            .child(
                                div()
                                    .id("modal-close")
                                    .size(sp(32.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                                    .child(icons::icon(icons::CLOSE, 16., cha(FG_SECONDARY)))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.close_modal();
                                        cx.notify();
                                    }))
                                    .tip_with_shortcut("Close", "Esc"),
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
        let has_url = !url_value.is_empty();

        let install_btn = if self.installing {
            disabled_install_pill_btn("addon-modal-install")
        } else {
            action_pill_btn("addon-modal-install", None, "Install", cx, |s, _| {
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
                    .pl(sp(16.))
                    .pr(sp(10.))
                    .rounded(sp(10.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(if focused {
                        ca(BORDER_ACTIVE)
                    } else {
                        ca(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .gap(sp(8.))
                    .cursor_text()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.active_input = ActiveInput::AddAddonUrl;
                        cx.notify();
                    }))
                    .tip_with_shortcut("Enter or paste an add-on manifest URL", "Ctrl+V")
                    .child(render_input_value(
                        &url_value,
                        "Paste add-on URL (https://... or stremio://.../manifest.json)",
                        focused,
                    ))
                    .when(has_url, |d| {
                        d.child(
                            div()
                                .id("addon-url-clear")
                                .size(sp(26.))
                                .flex_shrink_0()
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                .child(icons::icon(icons::CLOSE, 14., cha(FG_SECONDARY)))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.addon_url_input.clear();
                                    s.active_input = ActiveInput::AddAddonUrl;
                                    cx.notify();
                                }))
                                .tip("Clear URL"),
                        )
                    }),
            )
            .child(
                row()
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
                        surface_pill_btn(
                            "addon-modal-cinemeta",
                            None,
                            "Cinemeta",
                            cx,
                            |s, _| {
                                s.addon_url_input = CINEMA.into();
                                s.active_input = ActiveInput::AddAddonUrl;
                            },
                        )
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
                    ),
            )
            .child(
                row()
                    .mt(sp(8.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("addon-modal-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal();
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel and close", "Esc"),
                    )
                    .child(install_btn),
            );
        self.modal_shell("Add Add-on", 500., body, cx)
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
                    action_pill_btn("addon-detail-install", None, "Install", cx, move |s, _| {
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
            self.request_art(url);
            if let Some(image) = self.loaded_art(url).cloned() {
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
                                            .child("SUPPORTED TYPES"),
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
                                            .child("RESOURCES"),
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

    fn render_share_modal(&self, title: String, url: String, cx: &Context<Self>) -> Stateful<Div> {
        let copy_url = url.clone();
        let is_http_url = url::Url::parse(&url)
            .ok()
            .is_some_and(|parsed| matches!(parsed.scheme(), "http" | "https"));

        let social_section = if is_http_url {
            let fb_url = url::Url::parse_with_params(
                "https://www.facebook.com/sharer/sharer.php",
                &[("u", url.as_str())],
            )
            .ok()
            .map(String::from);
            let x_url = url::Url::parse_with_params(
                "https://twitter.com/intent/tweet",
                &[("url", url.as_str()), ("text", title.as_str())],
            )
            .ok()
            .map(String::from);
            let reddit_url = url::Url::parse_with_params(
                "https://www.reddit.com/submit",
                &[("url", url.as_str()), ("title", title.as_str())],
            )
            .ok()
            .map(String::from);

            row()
                .flex_wrap()
                .gap(sp(10.))
                .child(
                    div()
                        .id("share-fb")
                        .flex_1()
                        .h(sp(40.))
                        .px(sp(16.))
                        .rounded_full()
                        .bg(c(FACEBOOK_BLUE))
                        .border_1()
                        .border_color(ca(TRANSPARENT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.88).border_color(ca(BORDER_MEDIUM)))
                        .child("Facebook")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if let Some(target) = fb_url.as_deref() {
                                cx.open_url(target);
                            }
                        }))
                        .tip("Share on Facebook"),
                )
                .child(
                    div()
                        .id("share-x")
                        .flex_1()
                        .h(sp(40.))
                        .px(sp(16.))
                        .rounded_full()
                        .bg(ca(SURFACE_HOVER))
                        .border_1()
                        .border_color(ca(BORDER_MEDIUM))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_STRONG)).border_color(ca(BORDER_ACTIVE)))
                        .child("X")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if let Some(target) = x_url.as_deref() {
                                cx.open_url(target);
                            }
                        }))
                        .tip("Share on X"),
                )
                .child(
                    div()
                        .id("share-reddit")
                        .flex_1()
                        .h(sp(40.))
                        .px(sp(16.))
                        .rounded_full()
                        .bg(c(REDDIT_ORANGE))
                        .border_1()
                        .border_color(ca(TRANSPARENT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.88).border_color(ca(BORDER_MEDIUM)))
                        .child("Reddit")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if let Some(target) = reddit_url.as_deref() {
                                cx.open_url(target);
                            }
                        }))
                        .tip("Share on Reddit"),
                )
        } else {
            muted("Social sharing is available only for HTTP(S) links.")
        };

        let body = column()
            .gap(sp(16.))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .child(format!("Share \"{title}\"")),
            )
            .child(social_section)
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .gap(sp(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(sp(40.))
                            .px(sp(14.))
                            .rounded(sp(10.))
                            .bg(ca(SURFACE))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .text_color(ca(FG_PRIMARY))
                                    .child(url),
                            ),
                    )
                    .child(
                        action_pill_btn(
                            "share-copy-btn",
                            Some(icons::COPY),
                            "Copy",
                            cx,
                            move |s, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_url.clone()));
                                s.show_toast("Link copied to clipboard.");
                                s.close_modal();
                            },
                        )
                        .h(sp(40.))
                        .tip("Copy link to clipboard"),
                    ),
            );
        self.modal_shell("Share", 500., body, cx)
    }

    fn render_shortcuts_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let make_group = |title: &str, rows: &[(&str, &[&str])]| {
            let mut col = column().flex_1().min_w(sp(280.)).gap(sp(4.)).child(
                div()
                    .pb(sp(2.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child(title.to_owned()),
            );
            for (label, keys) in rows {
                let mut krow = row().flex_shrink_0().gap(sp(5.));
                for k in *keys {
                    krow = krow.child(keycap(*k).h(sp(24.)).min_w(sp(24.)).px(sp(7.)));
                }
                col = col.child(
                    row()
                        .w_full()
                        .min_w_0()
                        .justify_between()
                        .gap(sp(10.))
                        .py(sp(1.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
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
            .gap(sp(28.))
            .child(make_group("GENERAL", SHORTCUTS_GENERAL))
            .child(make_group("PLAYER", SHORTCUTS_PLAYER));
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
                row()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .gap(sp(10.))
                    .child(not_implemented_badge())
                    .child(
                        div()
                            .min_w_0()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(feature),
                    ),
            )
            .child(div().text_sm().text_color(ca(FG_SECONDARY)).child(detail))
            .child(
                surface_pill_btn("ni-modal-ok", None, "Got it", cx, |s, _| {
                    s.close_modal();
                })
                .mt(sp(8.))
                .w_full()
                .h(sp(42.))
                .tip_with_shortcut("Dismiss notice", "Esc"),
            );
        self.modal_shell("Not yet implemented", 440., body, cx)
    }
}
