use super::widgets::{
    DisabledPillStyle, disabled_pill, settings_group, settings_option_pill, settings_page_header,
    settings_readout_pill, settings_row, settings_stacked_row,
};
use crate::{
    ActiveInput, PinSetupMode, Session,
    profiles::ProfileLockTimeout,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn format_account_summary(saved: usize, history: usize, addons: usize) -> String {
    format!(
        "{saved} saved {} · {history} history {} · {addons} {}",
        if saved == 1 { "title" } else { "titles" },
        if history == 1 { "entry" } else { "entries" },
        if addons == 1 { "add-on" } else { "add-ons" },
    )
}

fn sign_in_required_btn(id: &'static str, tip: &'static str) -> AnyElement {
    disabled_pill(id, None, "Sign in required", DisabledPillStyle::SURFACE)
        .h(sp(36.))
        .tip(tip)
        .into_any_element()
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
            let mut subtitle = format!(
                "{lib} saved · {hist} history · {addons} {}",
                if addons == 1 { "add-on" } else { "add-ons" },
            );
            if let Some(addr) = email {
                subtitle.push_str(" · ");
                subtitle.push_str(addr);
            }

            let mut title_row = row().flex_wrap().gap(sp(8.)).child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(meta.name.clone()),
            );
            if is_active {
                title_row = title_row.child(status_badge(
                    "Active",
                    ACTION_SOFT,
                    ACTION_BORDER,
                    ch(ACTION),
                ));
            }
            if meta.is_admin {
                title_row = title_row.child(status_badge(
                    "Admin",
                    ACCENT_SOFT,
                    ACCENT_BORDER,
                    ch(ACCENT),
                ));
            }
            if meta.has_pin() {
                title_row = title_row.child(status_badge(
                    "PIN",
                    SURFACE_HOVER,
                    BORDER_MEDIUM,
                    cha(FG_SECONDARY),
                ));
            }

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
                    danger_pill_btn(("profile-delete", idx), None, "Delete", cx, move |s, _| {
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
                    .px(sp(18.))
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
                                    .child(title_row)
                                    .child(muted(subtitle)),
                            ),
                    )
                    .child(actions)
                    .into_any_element(),
            );
        }

        let profiles_group = settings_group("Profiles", profile_rows);

        let has_pin = active_profile.has_pin();
        let pin_badge = if has_pin {
            status_badge("Enabled", ACTION_SOFT, ACTION_BORDER, ch(ACTION))
        } else {
            status_badge("Off", SURFACE_HOVER, BORDER_SUBTLE, cha(FG_SECONDARY))
        };

        let pin_actions = if has_pin {
            let change_id = active_id.clone();
            let remove_id = active_id.clone();
            row()
                .flex_wrap()
                .gap(sp(8.))
                .child(pin_badge)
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
                    danger_pill_btn("profile-pin-remove", None, "Remove PIN", cx, move |s, _| {
                        s.open_pin_setup_modal(remove_id.clone(), PinSetupMode::Remove);
                    })
                    .h(sp(36.))
                    .tip("Remove PIN protection from the active profile"),
                )
        } else {
            let set_id = active_id.clone();
            row().flex_wrap().gap(sp(8.)).child(pin_badge).child(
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

        let mut timeout_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, timeout) in ProfileLockTimeout::ALL.into_iter().enumerate() {
            timeout_pills = timeout_pills.child(
                settings_option_pill(
                    ("profile-lock-timeout", idx),
                    timeout.label(),
                    active_profile.lock_timeout == timeout,
                    !has_pin,
                    cx,
                    move |s, _| s.set_active_profile_lock_timeout(timeout),
                )
                .tip(format!(
                    "Set inactivity lock timeout to {}",
                    timeout.label()
                )),
            );
        }
        let timeout_subtitle = if has_pin {
            "Automatically lock this profile after inactivity (paused during active playback)"
        } else {
            "Set a PIN to enable inactivity lock"
        };
        let timeout_row = settings_stacked_row(
            "Profile Lock Timeout",
            Some(timeout_subtitle),
            !has_pin,
            Some(
                settings_readout_pill(active_profile.lock_timeout.label(), has_pin)
                    .into_any_element(),
            ),
            timeout_pills,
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
            disabled_pill(
                "profile-clone-addons",
                None,
                "Add a profile first",
                DisabledPillStyle::SURFACE,
            )
            .h(sp(36.))
            .tip("Create a second profile to clone add-ons")
            .into_any_element()
        };

        let controls_header = div()
            .w_full()
            .px(sp(18.))
            .py(sp(10.))
            .bg(ca(SURFACE_HOVER))
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ca(FG_SECONDARY))
            .child(format!("Controls for {}", active_profile.name));

        let controls_group = settings_group(
            "Profile Controls",
            vec![
                controls_header.into_any_element(),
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
            .child(
                settings_page_header(
                    "Manage Profiles",
                    "Create separate household profiles, set PIN locks, and share add-ons.",
                )
                .flex_1()
                .min_w(sp(220.)),
            )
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
            .gap(sp(22.))
            .child(header)
            .child(profiles_group)
            .child(controls_group)
    }

    fn render_lumenfin_sync_card(&self, cx: &Context<Self>) -> Div {
        let sync_account = self.data.sync_account.clone();
        let busy = self.sync_busy;
        let register_mode = self.sync_register_mode;

        let badge = if busy {
            status_badge("Syncing…", ACCENT_SOFT, ACCENT_BORDER, ch(ACCENT))
        } else if sync_account.is_some() {
            status_badge("Connected", ACTION_SOFT, ACTION_BORDER, ch(ACTION))
        } else {
            status_badge(
                "Signed out",
                SURFACE_HOVER,
                BORDER_SUBTLE,
                cha(FG_SECONDARY),
            )
        };

        let header = row()
            .w_full()
            .gap(sp(14.))
            .child(
                div()
                    .size(sp(46.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(ca(ACCENT_SOFT))
                    .border_2()
                    .border_color(c(ACCENT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::DOWNLOAD, 22., cha(FG_PRIMARY))),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(4.))
                    .child(
                        row()
                            .flex_wrap()
                            .gap(sp(10.))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(
                                        sync_account
                                            .as_ref()
                                            .map(|a| a.email.clone())
                                            .unwrap_or_else(|| "Lumenfin Cloud Sync".to_owned()),
                                    ),
                            )
                            .child(badge),
                    )
                    .child(muted(
                        self.sync_status_text
                            .clone()
                            .or_else(|| {
                                sync_account
                                    .as_ref()
                                    .map(|a| format!("Server: {}", a.server_url))
                            })
                            .unwrap_or_else(|| {
                                "Sync exact watch position and lists between desktop and iPhone."
                                    .to_owned()
                            }),
                    )),
            );

        let body =
            if let Some(acc) = sync_account {
                let sync_btn = if busy {
                    disabled_pill(
                        "lumenfin-sync-now",
                        Some(icons::REFRESH),
                        "Syncing…",
                        DisabledPillStyle::SURFACE,
                    )
                } else {
                    surface_pill_btn(
                        "lumenfin-sync-now",
                        Some(icons::REFRESH),
                        "Sync now",
                        cx,
                        |s, _| s.sync_now(false),
                    )
                };
                let sign_out_btn = danger_pill_btn(
                    "lumenfin-sync-signout",
                    Some(icons::CLOSE),
                    "Sign out",
                    cx,
                    |s, _| s.sign_out_sync(),
                );
                column()
                .w_full()
                .gap(sp(12.))
                .child(caption(format!(
                    "Signed in on {} · Exact-position resume enabled (never auto-skips episodes).",
                    acc.server_url
                )))
                .child(row().flex_wrap().gap(sp(10.)).child(sync_btn).child(sign_out_btn))
            } else {
                let mode_toggle = row()
                    .gap(sp(8.))
                    .child(settings_option_pill(
                        "sync-mode-signin",
                        "Sign in",
                        !register_mode,
                        false,
                        cx,
                        |s, _| {
                            s.sync_register_mode = false;
                            s.sync_status_text = None;
                        },
                    ))
                    .child(settings_option_pill(
                        "sync-mode-register",
                        "Create account",
                        register_mode,
                        false,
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
                    disabled_pill(
                        "lumenfin-sync-submit",
                        None,
                        submit_label,
                        DisabledPillStyle::SURFACE,
                    )
                } else {
                    accent_pill_btn("lumenfin-sync-submit", None, submit_label, cx, |s, _| {
                        s.submit_sync_auth()
                    })
                };

                let mut form = column()
                    .w_full()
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

        div()
            .w_full()
            .p(sp(20.))
            .rounded(sp(16.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(sp(16.))
            .child(header)
            .child(body)
    }

    pub(super) fn render_settings_account(&self, cx: &Context<Self>) -> Div {
        let signed_in = self.data.sync_account.is_some();
        let profile_count = self.data.profiles.len();
        let summary_line = format!(
            "{} · {profile_count} {}",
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

        let change_pw_btn: AnyElement = if signed_in {
            surface_pill_btn(
                "account-change-password",
                Some(icons::LOCK),
                "Change Password",
                cx,
                |s, _| s.open_change_password_modal(),
            )
            .h(sp(36.))
            .tip("Update your Lumenfin Sync account password")
            .into_any_element()
        } else {
            sign_in_required_btn(
                "account-change-password",
                "Sign in to Lumenfin Sync to change your password",
            )
        };

        let sessions_right: AnyElement = if signed_in {
            let mut wrap = row().flex_wrap().gap(sp(8.));
            if self.account_security_form.sessions_loaded {
                let count = self.account_security_form.sessions.len();
                wrap = wrap.child(status_badge(
                    format!("{count} active"),
                    SURFACE_HOVER,
                    BORDER_SUBTLE,
                    cha(FG_SECONDARY),
                ));
            }
            wrap.child(
                surface_pill_btn(
                    "account-manage-sessions",
                    Some(icons::SERVER),
                    "Manage Sessions",
                    cx,
                    |s, _| s.open_active_sessions_modal(),
                )
                .h(sp(36.))
                .tip("View and revoke active sign-in sessions"),
            )
            .into_any_element()
        } else {
            sign_in_required_btn(
                "account-manage-sessions",
                "Sign in to Lumenfin Sync to manage active sessions",
            )
        };

        let security_group = settings_group(
            "Security",
            vec![
                settings_row(
                    "Password",
                    Some("Update your Lumenfin account password"),
                    change_pw_btn,
                )
                .into_any_element(),
                settings_row(
                    "Active Sessions",
                    Some("View and revoke active sign-in sessions across devices"),
                    sessions_right,
                )
                .into_any_element(),
            ],
        );

        let clear_history_btn: AnyElement = if signed_in {
            danger_pill_btn(
                "account-clear-cloud-history",
                None,
                "Clear History",
                cx,
                |s, _| s.open_clear_cloud_history_modal(),
            )
            .h(sp(36.))
            .tip("Reset synced watch progress on Lumenfin Cloud")
            .into_any_element()
        } else {
            sign_in_required_btn(
                "account-clear-cloud-history",
                "Sign in to Lumenfin Sync to clear cloud watch history",
            )
        };

        let data_group = settings_group(
            "Your Data",
            vec![
                settings_row("Account Summary", Some(&summary_line), div().into_any_element())
                    .into_any_element(),
                settings_row(
                    "Export Account Data",
                    Some("Download a sanitized JSON copy of your lists, history, add-ons, and profiles"),
                    surface_pill_btn(
                        "account-export-data",
                        Some(icons::DOWNLOAD),
                        "Export JSON",
                        cx,
                        |s, _| s.export_account_data(),
                    )
                    .h(sp(36.))
                    .tip("Export sanitized local and cloud account data as JSON"),
                )
                .into_any_element(),
                settings_row(
                    "Clear Cloud History",
                    Some("Reset synced watch progress on Lumenfin"),
                    clear_history_btn,
                )
                .into_any_element(),
            ],
        );

        let delete_account_btn: AnyElement = if signed_in {
            danger_pill_btn(
                "account-delete-account",
                None,
                "Delete Account",
                cx,
                |s, _| s.open_delete_account_modal(),
            )
            .h(sp(36.))
            .tip("Permanently remove your Lumenfin Sync cloud account")
            .into_any_element()
        } else {
            sign_in_required_btn(
                "account-delete-account",
                "Sign in to Lumenfin Sync to delete your cloud account",
            )
        };

        let deletion_group = settings_group(
            "Account Deletion",
            vec![
                settings_row(
                    "Delete Lumenfin Account",
                    Some("Permanently remove your Lumenfin account and cloud data"),
                    delete_account_btn,
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(settings_page_header(
                "Account",
                "Sign in to Lumenfin Cloud Sync for instant exact-position sync across desktop and iPhone.",
            ))
            .child(self.render_lumenfin_sync_card(cx))
            .child(security_group)
            .child(data_group)
            .child(deletion_group)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        addons::{format_addon_version, matches_addon_type},
        player::format_speed,
        settings_search_matches,
    };
    use super::format_account_summary;
    use crate::SettingsSection;

    #[test]
    fn matches_addon_type_allows_empty_types() {
        assert!(matches_addon_type(&[], Some("movie")));
        assert!(matches_addon_type(&[], Some("other")));
        assert!(matches_addon_type(&["movie".to_owned()], Some("movie")));
        assert!(!matches_addon_type(&["series".to_owned()], Some("movie")));
        assert!(matches_addon_type(&["anime".to_owned()], Some("other")));
    }

    #[test]
    fn format_addon_version_strips_leading_v() {
        assert_eq!(format_addon_version("1.2.0").as_deref(), Some("v1.2.0"));
        assert_eq!(format_addon_version("v1.2.0").as_deref(), Some("v1.2.0"));
        assert_eq!(format_addon_version("V2.0.1").as_deref(), Some("v2.0.1"));
        assert_eq!(format_addon_version("   "), None);
    }

    #[test]
    fn format_speed_handles_presets() {
        assert_eq!(format_speed(0.5), "0.5x");
        assert_eq!(format_speed(0.75), "0.75x");
        assert_eq!(format_speed(1.0), "1x");
        assert_eq!(format_speed(1.25), "1.25x");
        assert_eq!(format_speed(1.5), "1.5x");
        assert_eq!(format_speed(1.75), "1.75x");
        assert_eq!(format_speed(2.0), "2x");
        assert_eq!(format_speed(2.5), "2.5x");
    }

    #[test]
    fn format_account_summary_singular_and_plural() {
        assert_eq!(
            format_account_summary(1, 1, 1),
            "1 saved title · 1 history entry · 1 add-on"
        );
        assert_eq!(
            format_account_summary(0, 2, 3),
            "0 saved titles · 2 history entries · 3 add-ons"
        );
    }

    #[test]
    fn settings_search_matches_multi_word_and_new_entries() {
        assert!(!settings_search_matches("subtitle size").is_empty());
        assert!(!settings_search_matches("next episode").is_empty());
        assert!(!settings_search_matches("external mpv").is_empty());
        assert!(!settings_search_matches("playback speed").is_empty());
        assert!(!settings_search_matches("up next").is_empty());
        assert!(
            settings_search_matches("skip intro")
                .iter()
                .any(|item| item.title == "Skip Intro & Recap"
                    && item.section == SettingsSection::Player)
        );
        assert!(
            settings_search_matches("recap timeline")
                .iter()
                .any(|item| item.title == "Skip Intro & Recap")
        );
        assert!(!settings_search_matches("subtitle offset").is_empty());
        assert!(!settings_search_matches("background color").is_empty());
        assert!(!settings_search_matches("outline color").is_empty());
        assert!(!settings_search_matches("secondary subtitle").is_empty());
        assert!(!settings_search_matches("clear cache").is_empty());
        assert!(!settings_search_matches("bittorrent p2p").is_empty());
        assert!(settings_search_matches("trakt").is_empty());
        assert!(settings_search_matches("scrobble").is_empty());
        assert!(settings_search_matches("calendar").is_empty());
        assert!(settings_search_matches("integration").is_empty());
        let sync_matches = settings_search_matches("sync");
        assert_eq!(sync_matches.len(), 1);
        assert_eq!(sync_matches[0].section, SettingsSection::Account);
        assert!(
            settings_search_matches("discord rich presence")
                .iter()
                .any(|item| item.title == "Discord Rich Presence")
        );
        assert!(
            settings_search_matches("application id")
                .iter()
                .any(|item| item.title == "Discord Rich Presence")
        );

        for query in [
            "password",
            "sessions",
            "delete account",
            "clear history",
            "export",
        ] {
            let hits = settings_search_matches(query);
            assert!(
                hits.iter()
                    .any(|item| item.section == SettingsSection::Account),
                "expected Account match for {query}"
            );
        }
        for query in ["clone", "pin", "lock timeout", "household", "switch"] {
            let hits = settings_search_matches(query);
            assert!(
                hits.iter()
                    .any(|item| item.section == SettingsSection::ManageProfiles),
                "expected ManageProfiles match for {query}"
            );
        }
    }

    #[test]
    fn settings_search_device_excludes_removed_entries_and_keeps_active_ones() {
        for removed in [
            "audio passthrough",
            "system tray",
            "gpu video processing",
            "esc key exits fullscreen",
        ] {
            assert!(
                !settings_search_matches(removed)
                    .iter()
                    .any(|item| item.section == SettingsSection::Device),
                "expected no Device match for removed setting query: {removed}"
            );
        }

        for kept in [
            "discord rich presence",
            "surround sound",
            "audio channels",
            "hardware-accelerated decoding",
            "pause on minimize",
            "custom mpv config",
        ] {
            assert!(
                settings_search_matches(kept)
                    .iter()
                    .any(|item| item.section == SettingsSection::Device),
                "expected Device match for kept setting query: {kept}"
            );
        }
    }
}
