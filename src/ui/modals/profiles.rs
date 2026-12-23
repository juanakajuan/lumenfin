use super::{DangerBannerTone, DangerConfirmSpec, modal_footer};
use crate::{
    ActiveInput, Dropdown, PinSetupMode, Session,
    profiles::{CloneAddonsMode, ProfileAvatarColor, ProfileId},
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn section_label(text: &'static str) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(ca(FG_SECONDARY))
        .child(text)
}

fn clear_pin_challenge(s: &mut Session) {
    s.pin_form.current_pin.clear();
    s.pin_form.error = None;
}

fn pop_pin_challenge(s: &mut Session) {
    s.pin_form.current_pin.pop();
    s.pin_form.error = None;
}

struct ProfileFormSpec {
    modal_title: &'static str,
    width: f32,
    fallback_name: &'static str,
    has_pin: bool,
    input_id: &'static str,
    placeholder: &'static str,
    color_prefix: &'static str,
    extra: Option<Div>,
    cancel_id: &'static str,
    submit_btn: Stateful<Div>,
}

impl Session {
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
            .child(section_label("Avatar Color"))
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
                    .child(section_label(label))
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

    fn render_profile_form_modal(
        &self,
        spec: ProfileFormSpec,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let preview_name = if self.profile_form.name.trim().is_empty() {
            spec.fallback_name.to_owned()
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
                spec.has_pin,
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
                    id: spec.input_id,
                    label: "Profile Name",
                    placeholder: spec.placeholder,
                    value: &self.profile_form.name,
                    masked: false,
                    target: ActiveInput::ProfileName,
                },
                self.active_input == ActiveInput::ProfileName,
                cx,
            ))
            .child(self.render_avatar_color_swatches(
                spec.color_prefix,
                self.profile_form.avatar_color,
                cx,
            ))
            .children(spec.extra)
            .when_some(self.profile_form.error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(modal_footer(spec.cancel_id, "Cancel", spec.submit_btn, cx));

        self.modal_shell(spec.modal_title, spec.width, body, cx)
    }

    pub(super) fn render_create_profile_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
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

        self.render_profile_form_modal(
            ProfileFormSpec {
                modal_title: "Create Profile",
                width: 480.,
                fallback_name: "New Profile",
                has_pin: false,
                input_id: "create-profile-name",
                placeholder: "e.g. Kids, Living Room, Guest",
                color_prefix: "create-profile-color",
                extra: Some(copy_row),
                cancel_id: "create-profile-cancel",
                submit_btn: accent_pill_btn(
                    "create-profile-submit",
                    Some(icons::ADD),
                    "Create Profile",
                    cx,
                    |s, _| s.submit_create_profile(),
                )
                .flex_1()
                .h(sp(42.))
                .tip("Create new local profile"),
            },
            cx,
        )
    }

    pub(super) fn render_edit_profile_modal(
        &self,
        profile_id: ProfileId,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let has_pin = self
            .data
            .profile_meta(&profile_id)
            .is_some_and(crate::profiles::ProfileMeta::has_pin);

        self.render_profile_form_modal(
            ProfileFormSpec {
                modal_title: "Edit Profile",
                width: 460.,
                fallback_name: "Profile",
                has_pin,
                input_id: "edit-profile-name",
                placeholder: "Enter profile name",
                color_prefix: "edit-profile-color",
                extra: None,
                cancel_id: "edit-profile-cancel",
                submit_btn: accent_pill_btn(
                    "edit-profile-submit",
                    Some(icons::CHECK),
                    "Save",
                    cx,
                    |s, _| s.submit_edit_profile(),
                )
                .flex_1()
                .h(sp(42.))
                .tip("Save profile changes"),
            },
            cx,
        )
    }

    pub(super) fn render_delete_profile_modal(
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
        let pin_row = has_pin.then(|| {
            self.render_pin_input_row(
                "delete-profile-pin",
                "Profile PIN required to delete",
                &self.pin_form.current_pin,
                ActiveInput::PinCurrent,
                has_err,
                cx,
            )
        });

        self.confirm_danger_modal(
            DangerConfirmSpec {
                modal_title: "Delete Profile",
                width: 460.,
                banner_tone: DangerBannerTone::Danger,
                banner_heading: None,
                banner_body: counts_text,
                extra: pin_row,
                error: self.pin_form.error.as_deref(),
                cancel_id: "delete-profile-cancel",
                confirm_btn: danger_pill_btn(
                    "delete-profile-confirm",
                    None,
                    "Delete Profile",
                    cx,
                    |s, _| s.submit_delete_profile(),
                )
                .flex_1()
                .h(sp(42.))
                .tip("Permanently delete this local profile"),
            },
            cx,
        )
    }

    pub(super) fn render_pin_setup_modal(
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
            .child(modal_footer("pin-setup-cancel", "Cancel", confirm_btn, cx));

        self.modal_shell(title, 440., body, cx)
    }

    pub(super) fn render_pin_challenge_modal(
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
            .child(modal_footer(
                "pin-challenge-cancel",
                "Cancel",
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
                cx,
            ));

        self.modal_shell("Enter Profile PIN", 400., body, cx)
    }

    pub(super) fn render_clone_addons_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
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
                    .child(section_label("Target Profile"))
                    .child(targets_list),
            )
            .child(
                column()
                    .w_full()
                    .gap(sp(8.))
                    .child(section_label("Clone Mode"))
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
            .child(modal_footer(
                "clone-addons-cancel",
                "Cancel",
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
                cx,
            ));

        self.modal_shell("Clone Add-ons", 480., body, cx)
    }
}
