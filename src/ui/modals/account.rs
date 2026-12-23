use super::{DangerBannerTone, DangerConfirmSpec, format_session_timestamp, modal_footer};
use crate::{
    ActiveInput, Session,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

pub(super) fn short_session_label(id: &str) -> String {
    let prefix: String = id.chars().take(8).collect();
    if prefix.is_empty() {
        "Session".to_owned()
    } else {
        format!("Session #{prefix}")
    }
}

impl Session {
    pub(super) fn render_change_password_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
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
            .child(modal_footer("change-pw-cancel", "Cancel", submit_btn, cx));

        self.modal_shell("Change Password", 460., body, cx)
    }

    pub(super) fn render_active_sessions_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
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
            list = list.child(session_placeholder_card("Loading active sessions…"));
        } else if sessions.is_empty() {
            list = list.child(session_placeholder_card("No active sessions found."));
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

        let footer = if sessions.len() > 1 {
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
            modal_footer("sessions-close", "Close", revoke_others_btn, cx)
        } else {
            row().mt(sp(6.)).gap(sp(12.)).child(
                surface_pill_btn("sessions-close", None, "Close", cx, |s, _| {
                    s.close_modal();
                })
                .flex_1()
                .h(sp(42.))
                .tip_with_shortcut("Close", "Esc"),
            )
        };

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

    pub(super) fn render_clear_cloud_history_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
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

        self.confirm_danger_modal(
            DangerConfirmSpec {
                modal_title: "Clear Cloud History",
                width: 460.,
                banner_tone: DangerBannerTone::Warning,
                banner_heading: None,
                banner_body: "This tombstones your synced watch history in Lumenfin Cloud and clears the active profile's local watch progress. Your lists and installed add-ons will stay intact.".to_owned(),
                extra: None,
                error: self.account_security_form.error.as_deref(),
                cancel_id: "clear-history-cancel",
                confirm_btn,
            },
            cx,
        )
    }

    pub(super) fn render_delete_account_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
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

        let password_field = form_input_field(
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
        );

        self.confirm_danger_modal(
            DangerConfirmSpec {
                modal_title: "Delete Lumenfin Account",
                width: 480.,
                banner_tone: DangerBannerTone::Danger,
                banner_heading: Some(format!("Delete {email}?")),
                banner_body: "This permanently removes your Lumenfin Cloud account, active sessions, synced watch history, and cloud lists. Your local profiles on this device will remain intact.".to_owned(),
                extra: Some(password_field),
                error: self.account_security_form.error.as_deref(),
                cancel_id: "delete-account-cancel",
                confirm_btn,
            },
            cx,
        )
    }
}

fn session_placeholder_card(message: &'static str) -> Div {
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
        .child(caption(message))
}
