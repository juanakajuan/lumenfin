mod account;
mod addons;
mod lists;
mod profiles;
mod ratings;

use crate::{
    Modal, Session,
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

pub(super) struct DangerConfirmSpec<'a> {
    pub modal_title: &'static str,
    pub width: f32,
    pub banner_tone: DangerBannerTone,
    pub banner_heading: Option<String>,
    pub banner_body: String,
    pub extra: Option<Div>,
    pub error: Option<&'a str>,
    pub cancel_id: &'static str,
    pub confirm_btn: Stateful<Div>,
}

#[derive(Clone, Copy)]
pub(super) enum DangerBannerTone {
    Danger,
    Warning,
}

pub(super) fn modal_footer(
    cancel_id: &'static str,
    cancel_label: &'static str,
    primary_btn: Stateful<Div>,
    cx: &Context<Session>,
) -> Div {
    row()
        .w_full()
        .mt(sp(6.))
        .gap(sp(12.))
        .child(
            surface_pill_btn(cancel_id, None, cancel_label, cx, |s, _| s.close_modal())
                .flex_1()
                .h(sp(42.))
                .tip_with_shortcut(cancel_label, "Esc"),
        )
        .child(primary_btn)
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
            Modal::RateTitle { meta, finished } => {
                Some(self.render_rate_title_modal(&meta, finished, cx))
            }
        }
    }

    pub(super) fn modal_shell(
        &self,
        title: impl Into<SharedString>,
        width: f32,
        body: Div,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let body_handle = self.smooth_scroll.area("modal-body-scroll");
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
                            .track_scroll(&body_handle)
                            .pt(sp(20.))
                            .child(body),
                    ),
            )
    }

    pub(super) fn confirm_danger_modal(
        &self,
        spec: DangerConfirmSpec<'_>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (bg, border, icon_color) = match spec.banner_tone {
            DangerBannerTone::Danger => (ca(DANGER_SOFT), ca(DANGER_BORDER), ch(DANGER)),
            DangerBannerTone::Warning => (ca(WARNING_SOFT), ca(WARNING_BORDER), ch(WARNING)),
        };

        let banner = if let Some(heading_text) = spec.banner_heading {
            column()
                .w_full()
                .p(sp(14.))
                .rounded(sp(12.))
                .bg(bg)
                .border_1()
                .border_color(border)
                .gap(sp(6.))
                .child(
                    row()
                        .gap(sp(8.))
                        .child(icons::icon(icons::WARNING, 18., icon_color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(heading_text),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(ca(FG_PRIMARY))
                        .child(spec.banner_body),
                )
        } else {
            row()
                .w_full()
                .p(sp(14.))
                .rounded(sp(12.))
                .bg(bg)
                .border_1()
                .border_color(border)
                .items_start()
                .gap(sp(10.))
                .child(icons::icon(icons::WARNING, 18., icon_color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(ca(FG_PRIMARY))
                        .child(spec.banner_body),
                )
        };

        let body = column()
            .gap(sp(16.))
            .child(banner)
            .children(spec.extra)
            .when_some(spec.error, |d, err| d.child(inline_error_banner(err)))
            .child(modal_footer(spec.cancel_id, "Cancel", spec.confirm_btn, cx));

        self.modal_shell(spec.modal_title, spec.width, body, cx)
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

            let social_btn = |id: &'static str,
                              label: &'static str,
                              tip: &'static str,
                              bg: Rgba,
                              border: Rgba,
                              target: Option<String>| {
                div()
                    .id(id)
                    .flex_1()
                    .h(sp(40.))
                    .px(sp(16.))
                    .rounded_full()
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.88).border_color(ca(BORDER_MEDIUM)))
                    .child(label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if let Some(target_url) = target.as_deref() {
                            cx.open_url(target_url);
                        }
                    }))
                    .tip(tip)
            };

            row()
                .flex_wrap()
                .gap(sp(10.))
                .child(social_btn(
                    "share-fb",
                    "Facebook",
                    "Share on Facebook",
                    c(FACEBOOK_BLUE),
                    ca(TRANSPARENT),
                    fb_url,
                ))
                .child(
                    social_btn(
                        "share-x",
                        "X",
                        "Share on X",
                        ca(SURFACE_HOVER),
                        ca(BORDER_MEDIUM),
                        x_url,
                    )
                    .hover(|s| s.bg(ca(SURFACE_STRONG)).border_color(ca(BORDER_ACTIVE))),
                )
                .child(social_btn(
                    "share-reddit",
                    "Reddit",
                    "Share on Reddit",
                    c(REDDIT_ORANGE),
                    ca(TRANSPARENT),
                    reddit_url,
                ))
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
                        accent_pill_btn(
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
            .child(make_group("General", SHORTCUTS_GENERAL))
            .child(make_group("Player", SHORTCUTS_PLAYER));
        self.modal_shell("Keyboard Shortcuts", 760., body, cx)
    }
}
