use super::widgets::{
    SelectOption, disabled_pill, settings_group, settings_page, settings_row,
    settings_row_with_dimmed,
};
use crate::{
    ActiveInput, PinSetupMode, Session, SettingsMenu,
    profiles::ProfileLockTimeout,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn format_account_summary(saved: usize, history: usize, addons: usize) -> String {
    format!(
        "{saved} saved {}, {history} history {}, {addons} {}",
        if saved == 1 { "title" } else { "titles" },
        if history == 1 { "entry" } else { "entries" },
        if addons == 1 { "add-on" } else { "add-ons" },
    )
}

impl Session {
    pub(super) fn render_settings_profiles(&self, cx: &Context<Self>) -> Div {
        let active_profile = self.data.active_profile().clone();
        let active_id = active_profile.id.clone();
        let profile_count = self.data.profiles.len();
        let can_delete = profile_count > 1;

        let mut profile_rows: Vec<AnyElement> = Vec::with_capacity(profile_count);
        for (idx, stored) in self.data.profiles.iter().enumerate() {
            let meta = &stored.meta;
            let is_active = meta.id == active_id;
            let (lib, hist, addons) = self.data.profile_counts(&meta.id);
            let email = if is_active {
                self.data.sync_account.as_ref().map(|a| a.email.as_str())
            } else {
                stored
                    .payload
                    .as_ref()
                    .and_then(|p| p.sync_account.as_ref())
                    .map(|a| a.email.as_str())
            };
            let mut subtitle = format_account_summary(lib, hist, addons);
            if let Some(addr) = email {
                subtitle.push_str(", ");
                subtitle.push_str(addr);
            }

            let mut facts = Vec::new();
            if is_active {
                facts.push("Active".to_owned());
            }
            if meta.is_admin {
                facts.push("Admin".to_owned());
            }
            if meta.has_pin() {
                facts.push("PIN locked".to_owned());
            }
            facts.push(subtitle);

            let mut actions = row().flex_wrap().gap(sp(8.));
            if !is_active {
                let switch_id = meta.id.clone();
                let switch_name = meta.name.clone();
                actions = actions.child(
                    surface_pill_btn(("profile-switch", idx), None, "Switch", cx, move |s, _| {
                        s.request_switch_profile(switch_id.clone(), true)
                    })
                    .h(sp(34.))
                    .tip(format!("Switch to {switch_name}")),
                );
            }
            let edit_id = meta.id.clone();
            let edit_name = meta.name.clone();
            actions = actions.child(
                surface_pill_btn(("profile-edit", idx), None, "Edit", cx, move |s, _| {
                    s.open_edit_profile_modal(edit_id.clone());
                })
                .h(sp(34.))
                .tip(format!("Edit {edit_name}")),
            );
            if can_delete {
                let delete_id = meta.id.clone();
                let delete_name = meta.name.clone();
                actions = actions.child(
                    surface_pill_btn(("profile-delete", idx), None, "Delete", cx, move |s, _| {
                        s.open_delete_profile_modal(delete_id.clone());
                    })
                    .h(sp(34.))
                    .tip(format!("Delete {delete_name}")),
                );
            }

            profile_rows.push(
                div()
                    .id(("settings-profile-row", idx))
                    .w_full()
                    .py(sp(14.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(sp(14.))
                    .child(
                        row()
                            .flex_1()
                            .min_w(sp(220.))
                            .gap(sp(14.))
                            .child(profile_avatar_circle(
                                meta.avatar_color,
                                46.,
                                22.,
                                meta.has_pin(),
                                is_active,
                            ))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(sp(3.))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ca(FG_PRIMARY))
                                            .child(meta.name.clone()),
                                    )
                                    .child(muted(facts.join(" · ")).text_color(ca(FG_SECONDARY))),
                            ),
                    )
                    .child(actions)
                    .into_any_element(),
            );
        }

        let profiles_group = settings_group("On this device", profile_rows);

        let has_pin = active_profile.has_pin();
        let pin_actions = if has_pin {
            let change_id = active_id.clone();
            let remove_id = active_id;
            row()
                .flex_wrap()
                .gap(sp(8.))
                .child(
                    surface_pill_btn(
                        "profile-pin-lock-now",
                        Some(icons::LOCK),
                        "Lock Now",
                        cx,
                        |s, _| s.lock_active_profile_now(),
                    )
                    .h(sp(36.))
                    .tip("Lock the active profile immediately"),
                )
                .child(
                    surface_pill_btn("profile-pin-change", None, "Change PIN", cx, move |s, _| {
                        s.open_pin_setup_modal(change_id.clone(), PinSetupMode::Change);
                    })
                    .h(sp(36.))
                    .tip("Change the active profile's 4-digit PIN"),
                )
                .child(
                    surface_pill_btn("profile-pin-remove", None, "Remove PIN", cx, move |s, _| {
                        s.open_pin_setup_modal(remove_id.clone(), PinSetupMode::Remove);
                    })
                    .h(sp(36.))
                    .tip("Remove PIN protection from the active profile"),
                )
        } else {
            let set_id = active_id;
            row().child(
                surface_pill_btn(
                    "profile-pin-set",
                    Some(icons::LOCK),
                    "Set PIN",
                    cx,
                    move |s, _| s.open_pin_setup_modal(set_id.clone(), PinSetupMode::Set),
                )
                .h(sp(36.))
                .tip("Require a 4-digit PIN to open this profile"),
            )
        };

        let timeout_options = ProfileLockTimeout::ALL
            .into_iter()
            .map(|timeout| {
                SelectOption::new(
                    timeout.label(),
                    active_profile.lock_timeout == timeout,
                    move |s, _| s.set_active_profile_lock_timeout(timeout),
                )
            })
            .collect();
        let timeout_row = settings_row_with_dimmed(
            "Lock After Inactivity",
            Some(if has_pin {
                "Never locks while a video is playing"
            } else {
                "Takes effect once a PIN is set"
            }),
            !has_pin,
            self.settings_select(SettingsMenu::ProfileLockTimeout, timeout_options, cx),
        );

        let active_addon_count = self.data.addons.len();
        let clone_subtitle = format!(
            "Copy {active_addon_count} installed {} to another profile",
            if active_addon_count == 1 {
                "add-on"
            } else {
                "add-ons"
            }
        );
        let clone_btn: AnyElement = if profile_count >= 2 {
            surface_pill_btn(
                "profile-clone-addons",
                Some(icons::COPY),
                "Clone Add-ons",
                cx,
                |s, _| s.open_clone_addons_modal(),
            )
            .h(sp(36.))
            .tip("Copy installed add-ons to another profile")
            .into_any_element()
        } else {
            disabled_pill("profile-clone-addons", None, "Add a profile first")
                .h(sp(36.))
                .tip("Create a second profile to clone add-ons")
                .into_any_element()
        };

        let controls_group = settings_group(
            &active_profile.name,
            vec![
                settings_row(
                    "PIN Lock",
                    Some("Require a 4-digit PIN before opening this profile"),
                    pin_actions,
                )
                .into_any_element(),
                timeout_row.into_any_element(),
                settings_row("Clone Add-ons", Some(&clone_subtitle), clone_btn).into_any_element(),
            ],
        );

        let header = row()
            .w_full()
            .flex_wrap()
            .justify_between()
            .gap(sp(12.))
            .child(page_title("Manage Profiles").flex_1().min_w(sp(220.)))
            .child(
                accent_pill_btn(
                    "profiles-add-btn",
                    Some(icons::ADD),
                    "Add Profile",
                    cx,
                    |s, _| s.open_create_profile_modal(),
                )
                .h(sp(40.))
                .tip("Create a new household profile"),
            );

        column()
            .w_full()
            .gap(sp(32.))
            .child(header)
            .child(profiles_group)
            .child(controls_group)
    }

    fn render_lumenfin_sync_card(&self, cx: &Context<Self>) -> Div {
        let sync_account = self.data.sync_account.clone();
        let busy = self.sync_busy;
        let register_mode = self.sync_register_mode;

        let title = sync_account.as_ref().map_or_else(
            || "Lumenfin Cloud Sync".to_owned(),
            |account| account.email.clone(),
        );
        let status = self.sync_status_text.clone().unwrap_or_else(|| {
            match (&sync_account, busy) {
                (_, true) => "Syncing…",
                (Some(_), false) => "Connected",
                (None, false) => {
                    "Keep your watch position and lists in step on desktop and iPhone."
                }
            }
            .to_owned()
        });
        let header = column()
            .gap(sp(4.))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(title),
            )
            .child(caption(status));

        let body = if let Some(acc) = sync_account {
            let sync_btn = if busy {
                disabled_pill("lumenfin-sync-now", Some(icons::REFRESH), "Syncing…")
            } else {
                surface_pill_btn(
                    "lumenfin-sync-now",
                    Some(icons::REFRESH),
                    "Sync now",
                    cx,
                    |s, _| s.sync_now(false),
                )
            };
            let sign_out_btn =
                surface_pill_btn("lumenfin-sync-signout", None, "Sign out", cx, |s, _| {
                    s.sign_out_sync()
                });
            column()
                .w_full()
                .gap(sp(12.))
                .child(caption(format!("Signed in to {}", acc.server_url)))
                .child(
                    row()
                        .flex_wrap()
                        .gap(sp(10.))
                        .child(sync_btn)
                        .child(sign_out_btn),
                )
        } else {
            let mode_toggle = row()
                .gap(sp(4.))
                .child(filter_chip(
                    "sync-mode-signin",
                    "Sign in",
                    None,
                    !register_mode,
                    cx,
                    |s, _| {
                        s.sync_register_mode = false;
                        s.sync_status_text = None;
                    },
                ))
                .child(filter_chip(
                    "sync-mode-register",
                    "Create account",
                    None,
                    register_mode,
                    cx,
                    |s, _| {
                        s.sync_register_mode = true;
                        s.sync_status_text = None;
                    },
                ));

            let submit_label = match (busy, register_mode) {
                (true, true) => "Creating…",
                (true, false) => "Signing in…",
                (false, true) => "Create account",
                (false, false) => "Sign in",
            };
            let submit_btn = if busy {
                disabled_pill("lumenfin-sync-submit", None, submit_label)
            } else {
                accent_pill_btn("lumenfin-sync-submit", None, submit_label, cx, |s, _| {
                    s.submit_sync_auth()
                })
            };

            let mut form = column()
                .w_full()
                .max_w(sp(440.))
                .gap(sp(12.))
                .child(mode_toggle)
                .child(form_input_field(
                    InputFieldProps {
                        id: "sync-input-server",
                        label: "Sync server URL",
                        placeholder: "https://lumenfin-sync.juanix.workers.dev",
                        value: &self.sync_server_input,
                        masked: false,
                        target: ActiveInput::SyncServerUrl,
                    },
                    self.active_input == ActiveInput::SyncServerUrl,
                    cx,
                ))
                .child(form_input_field(
                    InputFieldProps {
                        id: "sync-input-email",
                        label: "Email",
                        placeholder: "you@example.com",
                        value: &self.sync_email_input,
                        masked: false,
                        target: ActiveInput::SyncEmail,
                    },
                    self.active_input == ActiveInput::SyncEmail,
                    cx,
                ))
                .child(form_input_field(
                    InputFieldProps {
                        id: "sync-input-password",
                        label: "Password",
                        placeholder: "At least 8 characters",
                        value: &self.sync_password_input,
                        masked: true,
                        target: ActiveInput::SyncPassword,
                    },
                    self.active_input == ActiveInput::SyncPassword,
                    cx,
                ));
            if register_mode {
                form = form.child(form_input_field(
                    InputFieldProps {
                        id: "sync-input-confirm",
                        label: "Confirm password",
                        placeholder: "Re-enter password",
                        value: &self.sync_confirm_password_input,
                        masked: true,
                        target: ActiveInput::SyncConfirmPassword,
                    },
                    self.active_input == ActiveInput::SyncConfirmPassword,
                    cx,
                ));
            }
            form.child(row().pt(sp(4.)).child(submit_btn))
        };

        column().w_full().gap(sp(16.)).child(header).child(body)
    }

    pub(super) fn render_settings_account(&self, cx: &Context<Self>) -> Div {
        let signed_in = self.data.sync_account.is_some();
        let profile_count = self.data.profiles.len();
        let summary_line = format!(
            "{}, {profile_count} {}",
            format_account_summary(
                self.data.total_saved_titles_count(),
                self.data.history.len(),
                self.data.addons.len(),
            ),
            if profile_count == 1 {
                "profile"
            } else {
                "profiles"
            },
        );

        let mut data_rows = vec![
            settings_row(
                "Export Account Data",
                Some(&format!("{summary_line}. Saved to your Downloads folder.")),
                surface_pill_btn(
                    "account-export-data",
                    Some(icons::DOWNLOAD),
                    "Export JSON",
                    cx,
                    |s, _| s.export_account_data(),
                )
                .h(sp(36.)),
            )
            .into_any_element(),
        ];
        let mut sections = vec![self.render_lumenfin_sync_card(cx)];
        if signed_in {
            sections.push(self.render_account_security(cx));
            data_rows.push(
                settings_row(
                    "Clear Cloud History",
                    Some("Reset synced watch progress on every device"),
                    danger_pill_btn(
                        "account-clear-cloud-history",
                        None,
                        "Clear History",
                        cx,
                        |s, _| s.open_clear_cloud_history_modal(),
                    )
                    .h(sp(36.)),
                )
                .into_any_element(),
            );
            data_rows.push(
                settings_row(
                    "Delete Account",
                    Some("Permanently remove your Lumenfin account and cloud data"),
                    danger_pill_btn(
                        "account-delete-account",
                        None,
                        "Delete Account",
                        cx,
                        |s, _| s.open_delete_account_modal(),
                    )
                    .h(sp(36.)),
                )
                .into_any_element(),
            );
        }
        sections.push(settings_group("Your data", data_rows));
        settings_page("Account", sections)
    }

    fn render_account_security(&self, cx: &Context<Self>) -> Div {
        let form = &self.account_security_form;
        let sessions_subtitle = if form.sessions_loaded {
            format!("{} active across your devices", form.sessions.len())
        } else {
            "See where you are signed in and revoke access".to_owned()
        };
        settings_group(
            "Security",
            vec![
                settings_row(
                    "Password",
                    None,
                    surface_pill_btn(
                        "account-change-password",
                        None,
                        "Change Password",
                        cx,
                        |s, _| s.open_change_password_modal(),
                    )
                    .h(sp(36.)),
                )
                .into_any_element(),
                settings_row(
                    "Sessions",
                    Some(&sessions_subtitle),
                    surface_pill_btn(
                        "account-manage-sessions",
                        None,
                        "Manage Sessions",
                        cx,
                        |s, _| s.open_active_sessions_modal(),
                    )
                    .h(sp(36.)),
                )
                .into_any_element(),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::settings_search_matches;
    use crate::SettingsSection;

    #[test]
    fn settings_search_matches_multi_word_and_cross_field_queries() {
        assert!(
            settings_search_matches("  SKIP  intro  ")
                .iter()
                .any(|item| item.title == "Skip Intro & Recap"
                    && item.section == SettingsSection::Player)
        );
        assert!(
            settings_search_matches("application id")
                .iter()
                .any(|item| item.title == "Discord Rich Presence"
                    && item.section == SettingsSection::Device)
        );
        assert!(
            settings_search_matches("delete account")
                .iter()
                .any(|item| item.section == SettingsSection::Account)
        );
        assert!(settings_search_matches("   ").is_empty());
        assert!(settings_search_matches("zzzz-no-setting-matches").is_empty());
    }
}
