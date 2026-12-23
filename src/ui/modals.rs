use crate::{
    ActiveInput, AddonDetailInfo, CINEMA, Dropdown, Modal, PinSetupMode, Session,
    profiles::{CloneAddonsMode, ProfileAvatarColor, ProfileId},
    ui::{components::*, icons, theme::*},
};
use chrono::{DateTime, Local};
use gpui::{prelude::*, *};

pub(crate) fn format_session_timestamp(ms: i64) -> String {
    if ms <= 0 {
        return "Unknown".to_owned();
    }
    DateTime::from_timestamp_millis(ms)
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%b %d, %Y %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "Unknown".to_owned())
}

fn short_session_label(id: &str) -> String {
    let prefix: String = id.chars().take(8).collect();
    if prefix.is_empty() {
        "Session".to_owned()
    } else {
        format!("Session #{prefix}")
    }
}

fn clear_pin_challenge(s: &mut Session) {
    s.pin_form.current_pin.clear();
    s.pin_form.error = None;
}

fn pop_pin_challenge(s: &mut Session) {
    s.pin_form.current_pin.pop();
    s.pin_form.error = None;
}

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
            Modal::CreateProfile => Some(self.render_create_profile_modal(cx)),
            Modal::EditProfile { profile_id } => {
                Some(self.render_edit_profile_modal(profile_id, cx))
            }
            Modal::DeleteProfile { profile_id } => {
                Some(self.render_delete_profile_modal(profile_id, cx))
            }
            Modal::PinSetup { profile_id, mode } => {
                Some(self.render_pin_setup_modal(profile_id, mode, cx))
            }
            Modal::PinChallenge {
                target_profile_id, ..
            } => Some(self.render_pin_challenge_modal(target_profile_id, cx)),
            Modal::CloneAddons => Some(self.render_clone_addons_modal(cx)),
            Modal::ChangePassword => Some(self.render_change_password_modal(cx)),
            Modal::ActiveSessions => Some(self.render_active_sessions_modal(cx)),
            Modal::ConfirmClearCloudHistory => Some(self.render_clear_cloud_history_modal(cx)),
            Modal::DeleteAccount => Some(self.render_delete_account_modal(cx)),
            Modal::CreateList { attach_meta } => {
                Some(self.render_create_list_modal(attach_meta.map(|meta| *meta), cx))
            }
            Modal::RenameList { list_id } => Some(self.render_rename_list_modal(list_id, cx)),
            Modal::DeleteList { list_id } => Some(self.render_delete_list_modal(list_id, cx)),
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
            .occlude()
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

    fn render_avatar_color_swatches(
        &self,
        id_prefix: &'static str,
        selected: ProfileAvatarColor,
        cx: &Context<Self>,
    ) -> Div {
        let mut swatches = row().flex_wrap().gap(sp(10.));
        for (idx, color) in ProfileAvatarColor::ALL.into_iter().enumerate() {
            let active = color == selected;
            swatches = swatches.child(
                div()
                    .id((id_prefix, idx))
                    .size(sp(34.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(c(color.hex()))
                    .border_2()
                    .border_color(if active {
                        ca(FG_PRIMARY)
                    } else {
                        ca(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.border_color(ca(FG_PRIMARY)))
                    .when(active, |d| {
                        d.child(icons::icon(icons::CHECK, 16., cha(FG_PRIMARY)))
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.profile_form.avatar_color = color;
                        cx.notify();
                    }))
                    .tip(color.label()),
            );
        }
        column()
            .w_full()
            .gap(sp(8.))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_SECONDARY))
                    .child("Avatar Color"),
            )
            .child(swatches)
    }

    fn render_pin_input_row(
        &self,
        id: &'static str,
        label: &'static str,
        value: &str,
        target: ActiveInput,
        has_error: bool,
        cx: &Context<Self>,
    ) -> Div {
        let focused = self.active_input == target;
        column()
            .w_full()
            .gap(sp(8.))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_SECONDARY))
                            .child(label),
                    )
                    .child(muted(if focused {
                        "Type 4 digits"
                    } else {
                        "Click to focus"
                    })),
            )
            .child(
                div()
                    .id(id)
                    .w_full()
                    .py(sp(10.))
                    .px(sp(12.))
                    .rounded(sp(12.))
                    .bg(if focused {
                        ca(SURFACE_HOVER)
                    } else {
                        ca(SURFACE)
                    })
                    .border_1()
                    .border_color(if has_error {
                        c(DANGER)
                    } else if focused {
                        c(ACCENT)
                    } else {
                        ca(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.active_input = target;
                        s.dropdown = Dropdown::None;
                        cx.notify();
                    }))
                    .child(pin_dots_display(value.len(), focused, has_error)),
            )
    }

    fn render_create_profile_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let preview_name = if self.profile_form.name.trim().is_empty() {
            "New Profile".to_owned()
        } else {
            self.profile_form.name.trim().to_owned()
        };
        let addon_count = self.data.addons.len();
        let active_name = self.data.active_profile().name.clone();
        let copy_sub = format!(
            "Copies {addon_count} {} from {active_name}",
            if addon_count == 1 {
                "add-on"
            } else {
                "add-ons"
            }
        );

        let preview = row()
            .w_full()
            .p(sp(14.))
            .rounded(sp(12.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .gap(sp(14.))
            .child(profile_avatar_circle(
                self.profile_form.avatar_color,
                52.,
                24.,
                false,
                true,
            ))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(2.))
                    .child(
                        div()
                            .truncate()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(preview_name),
                    )
                    .child(muted(format!(
                        "{} avatar",
                        self.profile_form.avatar_color.label()
                    ))),
            );

        let copy_row = row()
            .w_full()
            .p(sp(14.))
            .rounded(sp(12.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .justify_between()
            .gap(sp(12.))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(2.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_PRIMARY))
                            .child("Copy installed add-ons from active profile"),
                    )
                    .child(muted(copy_sub)),
            )
            .child(toggle_switch(
                "create-profile-copy-addons",
                self.profile_form.copy_addons,
                cx,
                |s, _| s.profile_form.copy_addons = !s.profile_form.copy_addons,
            ));

        let body = column()
            .gap(sp(16.))
            .child(preview)
            .child(form_input_field(
                InputFieldProps {
                    id: "create-profile-name",
                    label: "Profile Name",
                    placeholder: "e.g. Kids, Living Room, Guest",
                    value: &self.profile_form.name,
                    masked: false,
                    target: ActiveInput::ProfileName,
                },
                self.active_input == ActiveInput::ProfileName,
                cx,
            ))
            .child(self.render_avatar_color_swatches(
                "create-profile-color",
                self.profile_form.avatar_color,
                cx,
            ))
            .child(copy_row)
            .when_some(self.profile_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("create-profile-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal()
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(
                        accent_pill_btn(
                            "create-profile-submit",
                            Some(icons::ADD),
                            "Create Profile",
                            cx,
                            |s, _| s.submit_create_profile(),
                        )
                        .flex_1()
                        .h(sp(42.))
                        .tip("Create new local profile"),
                    ),
            );

        self.modal_shell("Create Profile", 480., body, cx)
    }

    fn render_edit_profile_modal(
        &self,
        profile_id: ProfileId,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let has_pin = self
            .data
            .profile_meta(&profile_id)
            .is_some_and(crate::profiles::ProfileMeta::has_pin);
        let preview_name = if self.profile_form.name.trim().is_empty() {
            "Profile".to_owned()
        } else {
            self.profile_form.name.trim().to_owned()
        };

        let preview = row()
            .w_full()
            .p(sp(14.))
            .rounded(sp(12.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .gap(sp(14.))
            .child(profile_avatar_circle(
                self.profile_form.avatar_color,
                52.,
                24.,
                has_pin,
                true,
            ))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(2.))
                    .child(
                        div()
                            .truncate()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(preview_name),
                    )
                    .child(muted(format!(
                        "{} avatar",
                        self.profile_form.avatar_color.label()
                    ))),
            );

        let body = column()
            .gap(sp(16.))
            .child(preview)
            .child(form_input_field(
                InputFieldProps {
                    id: "edit-profile-name",
                    label: "Profile Name",
                    placeholder: "Enter profile name",
                    value: &self.profile_form.name,
                    masked: false,
                    target: ActiveInput::ProfileName,
                },
                self.active_input == ActiveInput::ProfileName,
                cx,
            ))
            .child(self.render_avatar_color_swatches(
                "edit-profile-color",
                self.profile_form.avatar_color,
                cx,
            ))
            .when_some(self.profile_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("edit-profile-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal()
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(
                        accent_pill_btn(
                            "edit-profile-submit",
                            Some(icons::CHECK),
                            "Save",
                            cx,
                            |s, _| s.submit_edit_profile(),
                        )
                        .flex_1()
                        .h(sp(42.))
                        .tip("Save profile changes"),
                    ),
            );

        self.modal_shell("Edit Profile", 460., body, cx)
    }

    fn render_delete_profile_modal(
        &self,
        profile_id: ProfileId,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let meta = self.data.profile_meta(&profile_id);
        let name = meta.map_or("this profile", |m| m.name.as_str()).to_owned();
        let has_pin = meta.is_some_and(crate::profiles::ProfileMeta::has_pin);
        let (lib, hist, addons) = self.data.profile_counts(&profile_id);
        let counts_text = format!(
            "Deleting \"{name}\" removes {lib} saved {}, {hist} history {}, and {addons} {} on this device. This cannot be undone.",
            if lib == 1 { "title" } else { "titles" },
            if hist == 1 { "entry" } else { "entries" },
            if addons == 1 { "add-on" } else { "add-ons" },
        );
        let has_err = self.pin_form.error.is_some();

        let body = column()
            .gap(sp(16.))
            .child(
                row()
                    .w_full()
                    .p(sp(14.))
                    .rounded(sp(12.))
                    .bg(ca(DANGER_SOFT))
                    .border_1()
                    .border_color(ca(DANGER_BORDER))
                    .items_start()
                    .gap(sp(10.))
                    .child(icons::icon(icons::WARNING, 18., ch(DANGER)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(ca(FG_PRIMARY))
                            .child(counts_text),
                    ),
            )
            .when(has_pin, |d| {
                d.child(self.render_pin_input_row(
                    "delete-profile-pin",
                    "Profile PIN required to delete",
                    &self.pin_form.current_pin,
                    ActiveInput::PinCurrent,
                    has_err,
                    cx,
                ))
            })
            .when_some(self.pin_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("delete-profile-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal()
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(
                        danger_pill_btn(
                            "delete-profile-confirm",
                            None,
                            "Delete Profile",
                            cx,
                            |s, _| s.submit_delete_profile(),
                        )
                        .flex_1()
                        .h(sp(42.))
                        .tip("Permanently delete this local profile"),
                    ),
            );

        self.modal_shell("Delete Profile", 460., body, cx)
    }

    fn render_pin_setup_modal(
        &self,
        profile_id: ProfileId,
        mode: PinSetupMode,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let profile_name = self
            .data
            .profile_meta(&profile_id)
            .map_or("Active Profile", |m| m.name.as_str())
            .to_owned();
        let (title, subtitle, action_label) = match mode {
            PinSetupMode::Set => (
                "Set Profile PIN",
                format!("Require a 4-digit PIN to open {profile_name}."),
                "Enable PIN",
            ),
            PinSetupMode::Change => (
                "Change Profile PIN",
                format!("Verify your current PIN and choose a new 4-digit PIN for {profile_name}."),
                "Update PIN",
            ),
            PinSetupMode::Remove => (
                "Remove Profile PIN",
                format!("Enter the current PIN to disable PIN protection on {profile_name}."),
                "Remove PIN",
            ),
        };
        let has_err = self.pin_form.error.is_some();

        let mut fields = column().w_full().gap(sp(12.));
        if matches!(mode, PinSetupMode::Change | PinSetupMode::Remove) {
            fields = fields.child(self.render_pin_input_row(
                "pin-setup-current",
                "Current PIN",
                &self.pin_form.current_pin,
                ActiveInput::PinCurrent,
                has_err,
                cx,
            ));
        }
        if matches!(mode, PinSetupMode::Set | PinSetupMode::Change) {
            fields = fields
                .child(self.render_pin_input_row(
                    "pin-setup-new",
                    "New 4-digit PIN",
                    &self.pin_form.new_pin,
                    ActiveInput::PinNew,
                    has_err,
                    cx,
                ))
                .child(self.render_pin_input_row(
                    "pin-setup-confirm",
                    "Confirm 4-digit PIN",
                    &self.pin_form.confirm_pin,
                    ActiveInput::PinConfirm,
                    has_err,
                    cx,
                ));
        }

        let confirm_btn = if mode == PinSetupMode::Remove {
            danger_pill_btn("pin-setup-submit", None, action_label, cx, |s, _| {
                s.submit_pin_setup();
            })
            .flex_1()
            .h(sp(42.))
        } else {
            accent_pill_btn(
                "pin-setup-submit",
                Some(icons::LOCK),
                action_label,
                cx,
                |s, _| s.submit_pin_setup(),
            )
            .flex_1()
            .h(sp(42.))
        };

        let body = column()
            .gap(sp(16.))
            .child(caption(subtitle))
            .child(fields)
            .when_some(self.pin_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("pin-setup-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal()
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(confirm_btn),
            );

        self.modal_shell(title, 440., body, cx)
    }

    fn render_pin_challenge_modal(
        &self,
        target_profile_id: ProfileId,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let meta = self
            .data
            .profile_meta(&target_profile_id)
            .unwrap_or_else(|| self.data.active_profile());
        let name = meta.name.clone();
        let color = meta.avatar_color;
        let has_err = self.pin_form.error.is_some();

        let body = column()
            .items_center()
            .gap(sp(16.))
            .child(profile_avatar_circle(color, 64., 28., true, true))
            .child(
                column()
                    .items_center()
                    .gap(sp(2.))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(name),
                    )
                    .child(muted("Enter 4-digit PIN to switch profile")),
            )
            .child(pin_dots_display(
                self.pin_form.current_pin.len(),
                true,
                has_err,
            ))
            .when_some(self.pin_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(pin_keypad(
                "pin-modal-key",
                cx,
                Session::push_pin_challenge_digit,
                clear_pin_challenge,
                pop_pin_challenge,
            ))
            .child(
                row()
                    .w_full()
                    .mt(sp(4.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("pin-challenge-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal()
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(
                        accent_pill_btn(
                            "pin-challenge-submit",
                            Some(icons::LOCK),
                            "Unlock",
                            cx,
                            |s, _| s.submit_pin_challenge(),
                        )
                        .flex_1()
                        .h(sp(42.))
                        .tip("Verify PIN and switch profile"),
                    ),
            );

        self.modal_shell("Enter Profile PIN", 400., body, cx)
    }

    fn render_clone_addons_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let active_name = self.data.active_profile().name.clone();
        let source_count = self.data.addons.len();
        let selected_target = self.clone_addons_form.target_id.clone();
        let mode = self.clone_addons_form.mode;

        let mut targets_list = column().w_full().gap(sp(8.));
        for (idx, stored) in self
            .data
            .profiles
            .iter()
            .filter(|p| p.meta.id != self.data.active_profile_id)
            .enumerate()
        {
            let target_id = stored.meta.id.clone();
            let is_selected = selected_target.as_ref() == Some(&target_id);
            let (_, _, addon_count) = self.data.profile_counts(&target_id);
            let name = stored.meta.name.clone();
            let color = stored.meta.avatar_color;
            let has_pin = stored.meta.has_pin();

            targets_list = targets_list.child(
                div()
                    .id(("clone-target", idx))
                    .w_full()
                    .p(sp(12.))
                    .rounded(sp(12.))
                    .bg(if is_selected {
                        ca(SURFACE_HOVER)
                    } else {
                        ca(SURFACE)
                    })
                    .border_1()
                    .border_color(if is_selected {
                        c(ACCENT)
                    } else {
                        ca(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(12.))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(
                        row()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(12.))
                            .child(profile_avatar_circle(color, 38., 18., has_pin, is_selected))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(sp(2.))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ca(FG_PRIMARY))
                                            .child(name),
                                    )
                                    .child(muted(format!(
                                        "{addon_count} {} installed",
                                        if addon_count == 1 {
                                            "add-on"
                                        } else {
                                            "add-ons"
                                        }
                                    ))),
                            ),
                    )
                    .child(
                        div()
                            .size(sp(20.))
                            .flex_shrink_0()
                            .rounded_full()
                            .border_2()
                            .border_color(if is_selected {
                                c(ACCENT)
                            } else {
                                ca(BORDER_MEDIUM)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(is_selected, |d| {
                                d.child(div().size(sp(10.)).rounded_full().bg(c(ACCENT)))
                            }),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.clone_addons_form.target_id = Some(target_id.clone());
                        s.clone_addons_form.error = None;
                        cx.notify();
                    })),
            );
        }

        let mode_pill = |id: &'static str, label: &'static str, target_mode: CloneAddonsMode| {
            let active = mode == target_mode;
            div()
                .id(id)
                .flex_1()
                .h(sp(36.))
                .px(sp(12.))
                .rounded_full()
                .bg(if active { c(ACCENT) } else { ca(SURFACE) })
                .border_1()
                .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if active {
                    ca(FG_PRIMARY)
                } else {
                    ca(FG_SECONDARY)
                })
                .cursor_pointer()
                .hover(move |s| {
                    if active {
                        s.bg(c(ACCENT_HOVER))
                    } else {
                        s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                    }
                })
                .child(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.clone_addons_form.mode = target_mode;
                    cx.notify();
                }))
        };

        let mode_hint = match mode {
            CloneAddonsMode::Merge => {
                "Adds missing add-ons and refreshes matching URLs without removing the target's existing add-ons."
            }
            CloneAddonsMode::Replace => {
                "Replaces the target profile's entire add-on list with the active profile's installed add-ons."
            }
        };

        let body = column()
            .gap(sp(16.))
            .child(caption(format!(
                "Copy {source_count} installed {} from {active_name} to another household profile.",
                if source_count == 1 {
                    "add-on"
                } else {
                    "add-ons"
                }
            )))
            .child(
                column()
                    .w_full()
                    .gap(sp(8.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_SECONDARY))
                            .child("Target Profile"),
                    )
                    .child(targets_list),
            )
            .child(
                column()
                    .w_full()
                    .gap(sp(8.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_SECONDARY))
                            .child("Clone Mode"),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(sp(8.))
                            .child(mode_pill(
                                "clone-mode-merge",
                                "Merge (keep existing)",
                                CloneAddonsMode::Merge,
                            ))
                            .child(mode_pill(
                                "clone-mode-replace",
                                "Replace target add-ons",
                                CloneAddonsMode::Replace,
                            )),
                    )
                    .child(muted(mode_hint)),
            )
            .when_some(self.clone_addons_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("clone-addons-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal()
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(
                        accent_pill_btn(
                            "clone-addons-submit",
                            Some(icons::COPY),
                            "Clone Add-ons",
                            cx,
                            |s, _| s.submit_clone_addons(),
                        )
                        .flex_1()
                        .h(sp(42.))
                        .tip("Copy installed add-ons to selected profile"),
                    ),
            );

        self.modal_shell("Clone Add-ons", 480., body, cx)
    }

    fn render_change_password_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let busy = self.account_security_form.busy;
        let revoke_row = row()
            .w_full()
            .p(sp(14.))
            .rounded(sp(12.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .justify_between()
            .gap(sp(12.))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(2.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_PRIMARY))
                            .child("Sign out other devices"),
                    )
                    .child(muted(
                        "Revoke all other active Lumenfin Sync sessions after changing password",
                    )),
            )
            .child(toggle_switch(
                "change-pw-revoke-others",
                self.account_security_form.revoke_other_sessions,
                cx,
                |s, _| {
                    s.account_security_form.revoke_other_sessions =
                        !s.account_security_form.revoke_other_sessions;
                },
            ));

        let submit_btn = if busy {
            disabled_pill_btn("change-pw-submit", "Updating…").flex_1()
        } else {
            accent_pill_btn(
                "change-pw-submit",
                Some(icons::LOCK),
                "Update Password",
                cx,
                |s, _| s.submit_change_password(),
            )
            .flex_1()
            .h(sp(42.))
            .tip("Save new Lumenfin Sync password")
        };

        let body = column()
            .gap(sp(14.))
            .child(form_input_field(
                InputFieldProps {
                    id: "change-pw-current",
                    label: "Current Password",
                    placeholder: "Enter current password",
                    value: &self.account_security_form.current_password,
                    masked: true,
                    target: ActiveInput::AccountCurrentPassword,
                },
                self.active_input == ActiveInput::AccountCurrentPassword,
                cx,
            ))
            .child(form_input_field(
                InputFieldProps {
                    id: "change-pw-new",
                    label: "New Password",
                    placeholder: "At least 8 characters",
                    value: &self.account_security_form.new_password,
                    masked: true,
                    target: ActiveInput::AccountNewPassword,
                },
                self.active_input == ActiveInput::AccountNewPassword,
                cx,
            ))
            .child(form_input_field(
                InputFieldProps {
                    id: "change-pw-confirm",
                    label: "Confirm New Password",
                    placeholder: "Re-enter new password",
                    value: &self.account_security_form.confirm_password,
                    masked: true,
                    target: ActiveInput::AccountConfirmPassword,
                },
                self.active_input == ActiveInput::AccountConfirmPassword,
                cx,
            ))
            .child(revoke_row)
            .when_some(self.account_security_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("change-pw-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal();
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(submit_btn),
            );

        self.modal_shell("Change Password", 460., body, cx)
    }

    fn render_active_sessions_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let sessions = &self.account_security_form.sessions;
        let loading = self.account_security_form.sessions_loading;
        let busy = self.account_security_form.busy;
        let count_text = if loading && !self.account_security_form.sessions_loaded {
            "Checking active sessions…".to_owned()
        } else {
            format!(
                "{} active {}",
                sessions.len(),
                if sessions.len() == 1 {
                    "session"
                } else {
                    "sessions"
                }
            )
        };

        let refresh_btn = if loading {
            disabled_pill_btn("sessions-refresh", "Refreshing…").h(sp(34.))
        } else {
            surface_pill_btn(
                "sessions-refresh",
                Some(icons::REFRESH),
                "Refresh",
                cx,
                |s, _| s.refresh_active_sessions(),
            )
            .h(sp(34.))
            .tip("Reload active sessions from sync server")
        };

        let mut list = column().w_full().gap(sp(10.));
        if loading && sessions.is_empty() {
            list = list.child(
                div()
                    .w_full()
                    .py(sp(28.))
                    .rounded(sp(12.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(caption("Loading active sessions…")),
            );
        } else if sessions.is_empty() {
            list = list.child(
                div()
                    .w_full()
                    .py(sp(28.))
                    .rounded(sp(12.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(caption("No active sessions found.")),
            );
        } else {
            for (idx, session) in sessions.iter().enumerate() {
                let session_id = session.id.clone();
                let title_label = short_session_label(&session.id);
                let dates_text = format!(
                    "Signed in {} · Expires {}",
                    format_session_timestamp(session.created_at_ms),
                    format_session_timestamp(session.expires_at_ms),
                );
                let right_slot: AnyElement = if session.current {
                    status_badge("This device", ACTION_SOFT, ACTION_BORDER, ch(ACTION))
                        .into_any_element()
                } else if busy {
                    disabled_pill_btn(("session-revoke", idx), "Revoke")
                        .h(sp(34.))
                        .into_any_element()
                } else {
                    danger_pill_btn(("session-revoke", idx), None, "Revoke", cx, move |s, _| {
                        s.revoke_single_sync_session(session_id.clone());
                    })
                    .h(sp(34.))
                    .tip("Sign out this session")
                    .into_any_element()
                };

                list = list.child(
                    row()
                        .w_full()
                        .p(sp(14.))
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(if session.current {
                            ca(ACTION_BORDER)
                        } else {
                            ca(BORDER_SUBTLE)
                        })
                        .justify_between()
                        .gap(sp(12.))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap(sp(3.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(ca(FG_PRIMARY))
                                        .child(title_label),
                                )
                                .child(muted(dates_text)),
                        )
                        .child(right_slot),
                );
            }
        }

        let mut footer = row().mt(sp(6.)).gap(sp(12.)).child(
            surface_pill_btn("sessions-close", None, "Close", cx, |s, _| {
                s.close_modal();
            })
            .flex_1()
            .h(sp(42.))
            .tip_with_shortcut("Close", "Esc"),
        );

        if sessions.len() > 1 {
            let revoke_others_btn = if busy {
                disabled_pill_btn("sessions-revoke-others", "Signing out…").flex_1()
            } else {
                danger_pill_btn(
                    "sessions-revoke-others",
                    None,
                    "Sign out other devices",
                    cx,
                    |s, _| s.revoke_other_sync_sessions(),
                )
                .flex_1()
                .h(sp(42.))
                .tip("Revoke every session except this device")
            };
            footer = footer.child(revoke_others_btn);
        }

        let body = column()
            .gap(sp(16.))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .gap(sp(10.))
                    .child(caption(count_text))
                    .child(refresh_btn),
            )
            .when_some(self.account_security_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(list)
            .child(footer);

        self.modal_shell("Active Sessions", 540., body, cx)
    }

    fn render_clear_cloud_history_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let busy = self.account_security_form.busy;
        let confirm_btn = if busy {
            disabled_pill_btn("clear-history-confirm", "Clearing…").flex_1()
        } else {
            danger_pill_btn(
                "clear-history-confirm",
                None,
                "Clear History",
                cx,
                |s, _| s.confirm_clear_cloud_history(),
            )
            .flex_1()
            .h(sp(42.))
            .tip("Reset cloud and local watch history")
        };

        let body = column()
            .gap(sp(16.))
            .child(
                row()
                    .w_full()
                    .p(sp(14.))
                    .rounded(sp(12.))
                    .bg(ca(WARNING_SOFT))
                    .border_1()
                    .border_color(ca(WARNING_BORDER))
                    .items_start()
                    .gap(sp(10.))
                    .child(icons::icon(icons::WARNING, 18., ch(WARNING)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(ca(FG_PRIMARY))
                            .child(
                                "This tombstones your synced watch history in Lumenfin Cloud and clears the active profile's local watch progress. Your lists and installed add-ons will stay intact.",
                            ),
                    ),
            )
            .when_some(self.account_security_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("clear-history-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal();
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(confirm_btn),
            );

        self.modal_shell("Clear Cloud History", 460., body, cx)
    }

    fn render_delete_account_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let busy = self.account_security_form.busy;
        let email = self
            .data
            .sync_account
            .as_ref()
            .map_or("your account", |a| a.email.as_str())
            .to_owned();

        let confirm_btn = if busy {
            disabled_pill_btn("delete-account-confirm", "Deleting…").flex_1()
        } else {
            danger_pill_btn(
                "delete-account-confirm",
                None,
                "Delete Permanently",
                cx,
                |s, _| s.submit_delete_account(),
            )
            .flex_1()
            .h(sp(42.))
            .tip("Permanently delete your Lumenfin Sync cloud account")
        };

        let body = column()
            .gap(sp(16.))
            .child(
                column()
                    .w_full()
                    .p(sp(14.))
                    .rounded(sp(12.))
                    .bg(ca(DANGER_SOFT))
                    .border_1()
                    .border_color(ca(DANGER_BORDER))
                    .gap(sp(6.))
                    .child(
                        row()
                            .gap(sp(8.))
                            .child(icons::icon(icons::WARNING, 18., ch(DANGER)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(format!("Delete {email}?")),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_PRIMARY))
                            .child(
                                "This permanently removes your Lumenfin Cloud account, active sessions, synced watch history, and cloud lists. Your local profiles on this device will remain intact.",
                            ),
                    ),
            )
            .child(form_input_field(
                InputFieldProps {
                    id: "delete-account-password",
                    label: "Confirm with Password",
                    placeholder: "Enter your account password",
                    value: &self.account_security_form.delete_password,
                    masked: true,
                    target: ActiveInput::AccountDeletePassword,
                },
                self.active_input == ActiveInput::AccountDeletePassword,
                cx,
            ))
            .when_some(self.account_security_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("delete-account-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal();
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(confirm_btn),
            );

        self.modal_shell("Delete Lumenfin Account", 480., body, cx)
    }

    fn render_create_list_modal(
        &self,
        attach_meta: Option<crate::addon::Meta>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let body = column()
            .gap(sp(16.))
            .when_some(attach_meta, |d, meta| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(ca(FG_SECONDARY))
                        .child(format!("Create a list and add \"{}\" to it.", meta.name)),
                )
            })
            .child(form_input_field(
                InputFieldProps {
                    id: "create-list-name",
                    label: "List Name",
                    placeholder: "e.g. Weekend Movies, Sci-Fi...",
                    value: &self.list_name_input,
                    masked: false,
                    target: ActiveInput::ListName,
                },
                self.active_input == ActiveInput::ListName,
                cx,
            ))
            .when_some(self.list_modal_error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("create-list-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal();
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(
                        accent_pill_btn(
                            "create-list-submit",
                            Some(icons::ADD),
                            "Create",
                            cx,
                            |s, _| s.submit_create_list(),
                        )
                        .flex_1()
                        .h(sp(42.))
                        .tip("Create new custom list"),
                    ),
            );

        self.modal_shell("New List", 440., body, cx)
    }

    fn render_rename_list_modal(&self, _list_id: String, cx: &Context<Self>) -> Stateful<Div> {
        let body = column()
            .gap(sp(16.))
            .child(form_input_field(
                InputFieldProps {
                    id: "rename-list-name",
                    label: "List Name",
                    placeholder: "Enter list name",
                    value: &self.list_name_input,
                    masked: false,
                    target: ActiveInput::ListName,
                },
                self.active_input == ActiveInput::ListName,
                cx,
            ))
            .when_some(self.list_modal_error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("rename-list-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal();
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(
                        accent_pill_btn(
                            "rename-list-submit",
                            Some(icons::CHECK),
                            "Save",
                            cx,
                            |s, _| s.submit_rename_list(),
                        )
                        .flex_1()
                        .h(sp(42.))
                        .tip("Save new list name"),
                    ),
            );

        self.modal_shell("Rename List", 440., body, cx)
    }

    fn render_delete_list_modal(&self, list_id: String, cx: &Context<Self>) -> Stateful<Div> {
        let name = self
            .data
            .custom_list_by_id(&list_id)
            .map_or("this list", |list| list.name.as_str())
            .to_owned();
        let count = self.data.list_item_count(&list_id);
        let detail = format!(
            "This removes the list and its {count} saved {} from this list. Titles in other lists stay untouched.",
            if count == 1 { "title" } else { "titles" },
        );

        let body = column()
            .gap(sp(16.))
            .child(
                column()
                    .w_full()
                    .p(sp(14.))
                    .rounded(sp(12.))
                    .bg(ca(DANGER_SOFT))
                    .border_1()
                    .border_color(ca(DANGER_BORDER))
                    .gap(sp(6.))
                    .child(
                        row()
                            .gap(sp(8.))
                            .child(icons::icon(icons::WARNING, 18., ch(DANGER)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(format!("Delete \"{name}\"?")),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_PRIMARY))
                            .child(detail),
                    ),
            )
            .child(
                row()
                    .mt(sp(6.))
                    .gap(sp(12.))
                    .child(
                        surface_pill_btn("delete-list-cancel", None, "Cancel", cx, |s, _| {
                            s.close_modal();
                        })
                        .flex_1()
                        .h(sp(42.))
                        .tip_with_shortcut("Cancel", "Esc"),
                    )
                    .child(
                        danger_pill_btn(
                            "delete-list-confirm",
                            Some(icons::TRASH),
                            "Delete",
                            cx,
                            |s, _| s.submit_delete_list(),
                        )
                        .flex_1()
                        .h(sp(42.))
                        .tip("Delete this custom list"),
                    ),
            );

        self.modal_shell("Delete List", 440., body, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{format_session_timestamp, short_session_label};

    #[test]
    fn format_session_timestamp_handles_invalid_and_valid_epochs() {
        assert_eq!(format_session_timestamp(0), "Unknown");
        assert_eq!(format_session_timestamp(-500), "Unknown");
        let formatted = format_session_timestamp(1_700_000_000_000);
        assert_ne!(formatted, "Unknown");
        assert!(formatted.contains("2023"));
    }

    #[test]
    fn short_session_label_truncates_id_prefix() {
        assert_eq!(short_session_label(""), "Session");
        assert_eq!(
            short_session_label("abcdef0123456789abcdef01"),
            "Session #abcdef01"
        );
    }
}
