use crate::{
    Page, Session, SettingsSection,
    profiles::{LockReason, ProfileLockState},
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

impl Session {
    pub fn render_profile_lock_gate(&self, cx: &Context<Self>) -> Div {
        let locked_id = match &self.profile_lock {
            ProfileLockState::Locked { profile_id, .. } => profile_id.clone(),
            ProfileLockState::Unlocked { .. } => self.data.active_profile_id.clone(),
        };
        let meta = self
            .data
            .profile_meta(&locked_id)
            .unwrap_or_else(|| self.data.active_profile());
        let name = meta.name.clone();
        let color = meta.avatar_color;
        let reason_text = match self.profile_lock.locked_reason() {
            Some(LockReason::AppLaunch) => "Enter your 4-digit PIN to open this profile",
            Some(LockReason::InactivityTimeout) => {
                "Locked after inactivity · Enter your 4-digit PIN"
            }
            Some(LockReason::ManualLock) | None => "Profile locked · Enter your 4-digit PIN",
        };
        let has_error = self.lock_pin_error.is_some();

        let card = column()
            .w(sp(420.))
            .max_w(relative(0.9))
            .p(sp(32.))
            .rounded(sp(24.))
            .bg(glass_modal_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .items_center()
            .gap(sp(18.))
            .child(profile_avatar_circle(color, 84., 38., true, true))
            .child(
                column()
                    .items_center()
                    .gap(sp(4.))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(name),
                    )
                    .child(div().text_center().child(caption(reason_text))),
            )
            .child(pin_dots_display(self.lock_pin_input.len(), true, has_error))
            .when_some(self.lock_pin_error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(pin_keypad(
                "lock-key",
                cx,
                Session::push_lock_pin_digit,
                Session::clear_lock_pin,
                Session::pop_lock_pin_digit,
            ))
            .child(
                accent_pill_btn(
                    "lock-gate-unlock",
                    Some(icons::LOCK),
                    "Unlock",
                    cx,
                    |s, _| s.submit_lock_pin(),
                )
                .w(sp(234.))
                .h(sp(42.))
                .tip("Verify PIN and unlock profile"),
            );

        let switcher = (self.data.profiles.len() > 1).then(|| {
            let mut pills = row().flex_wrap().justify_center().gap(sp(10.));
            for (idx, stored) in self
                .data
                .profiles
                .iter()
                .filter(|p| p.meta.id != locked_id)
                .enumerate()
            {
                let other_id = stored.meta.id.clone();
                let other_name = stored.meta.name.clone();
                let other_color = stored.meta.avatar_color;
                let other_has_pin = stored.meta.has_pin();
                pills = pills.child(
                    div()
                        .id(("lock-switch-profile", idx))
                        .h(sp(38.))
                        .px(sp(14.))
                        .rounded_full()
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .gap(sp(8.))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(FG_PRIMARY))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)).border_color(ca(BORDER_MEDIUM)))
                        .child(
                            div()
                                .size(sp(12.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(c(other_color.hex())),
                        )
                        .child(other_name.clone())
                        .when(other_has_pin, |d| {
                            d.child(icons::icon(icons::LOCK, 13., cha(FG_TERTIARY)))
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.select_profile_from_lock_screen(other_id.clone());
                            cx.notify();
                        }))
                        .tip(format!("Switch to {other_name}")),
                );
            }
            column()
                .items_center()
                .gap(sp(10.))
                .child(muted("Or switch profile"))
                .child(pills)
        });

        div().size_full().child(
            div()
                .id("profile-lock-gate-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .min_h_full()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(sp(24.))
                        .p(sp(32.))
                        .child(card)
                        .children(switcher),
                ),
        )
    }

    pub fn render_user_profiles(&self, cx: &Context<Self>) -> Div {
        let mut cards_row = row()
            .flex_wrap()
            .justify_center()
            .gap(sp(24.))
            .items_start();

        for (idx, stored) in self.data.profiles.iter().enumerate() {
            let meta = &stored.meta;
            let profile_id = meta.id.clone();
            let is_active = meta.id == self.data.active_profile_id;
            let (lib, _, addons) = self.data.profile_counts(&meta.id);
            let counts_line = format!(
                "{lib} {} · {addons} {}",
                if lib == 1 { "title" } else { "titles" },
                if addons == 1 { "add-on" } else { "add-ons" },
            );
            let name = meta.name.clone();
            let tip_text = if is_active {
                format!("Continue as {name}")
            } else if meta.has_pin() {
                format!("Switch to {name} (PIN required)")
            } else {
                format!("Switch to {name}")
            };

            let mut badges = row().flex_wrap().justify_center().gap(sp(6.));
            let mut has_badges = false;
            if is_active {
                has_badges = true;
                badges = badges.child(status_badge(
                    "Active",
                    ACTION_SOFT,
                    ACTION_BORDER,
                    ch(ACTION),
                ));
            }
            if meta.is_admin {
                has_badges = true;
                badges = badges.child(status_badge(
                    "Admin",
                    ACCENT_SOFT,
                    ACCENT_BORDER,
                    ch(ACCENT),
                ));
            }

            cards_row = cards_row.child(
                div()
                    .id(("profile-card", idx))
                    .w(sp(184.))
                    .p(sp(18.))
                    .rounded(sp(20.))
                    .bg(if is_active {
                        ca(SURFACE)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .border_1()
                    .border_color(if is_active {
                        ca(BORDER_SUBTLE)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(10.))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(profile_avatar_circle(
                        meta.avatar_color,
                        112.,
                        48.,
                        meta.has_pin(),
                        is_active,
                    ))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_center()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(name),
                    )
                    .when(has_badges, |d| d.child(badges))
                    .child(muted(counts_line))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.request_switch_profile(profile_id.clone(), false);
                        cx.notify();
                    }))
                    .tip(tip_text),
            );
        }

        let add_profile_card = div()
            .id("profile-card-add")
            .w(sp(184.))
            .p(sp(18.))
            .rounded(sp(20.))
            .flex()
            .flex_col()
            .items_center()
            .gap(sp(10.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE)))
            .child(
                div()
                    .size(sp(112.))
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .border_2()
                    .border_color(ca(BORDER_MEDIUM))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::ADD, 36., cha(FG_SECONDARY))),
            )
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_SECONDARY))
                    .child("Add Profile"),
            )
            .child(muted("New local profile"))
            .on_click(cx.listener(|s, _, _, cx| {
                s.open_create_profile_modal();
                cx.notify();
            }))
            .tip("Create a new user profile");

        cards_row = cards_row.child(add_profile_card);

        let bottom_actions = row()
            .flex_wrap()
            .justify_center()
            .gap(sp(12.))
            .child(
                surface_pill_btn(
                    "profiles-manage",
                    Some(icons::PERSON),
                    "Manage Profiles",
                    cx,
                    |s, _| {
                        s.navigate(Page::Settings);
                        s.screen.settings_section = SettingsSection::ManageProfiles;
                    },
                )
                .tip("Manage profiles, PIN locks, and add-on cloning"),
            )
            .child(
                surface_pill_btn(
                    "profiles-account-settings",
                    Some(icons::SETTINGS_OUTLINE),
                    "Account Settings",
                    cx,
                    |s, _| {
                        s.navigate(Page::Settings);
                        s.screen.settings_section = SettingsSection::Account;
                    },
                )
                .tip("Open Account Settings"),
            )
            .child(
                surface_pill_btn(
                    "profiles-downloads",
                    Some(icons::DOWNLOAD),
                    "Downloads",
                    cx,
                    |s, _| s.navigate(Page::Downloads),
                )
                .tip("Open Downloads"),
            );

        div().size_full().child(
            div()
                .id("user-profiles-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .min_h_full()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(sp(32.))
                        .p(sp(32.))
                        .child(
                            div()
                                .text_3xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child("Who's watching?"),
                        )
                        .child(cards_row)
                        .child(bottom_actions),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        CalendarCellMetrics,
        calendar::{CALENDAR_POSTER_MAX_H, CALENDAR_POSTER_MIN_H},
    };

    #[test]
    fn calendar_cell_metrics_scales_posters_down_as_episode_count_grows() {
        let compact = CalendarCellMetrics::compute(1280.0, 620.0, 6);
        let compact_two = compact.multi_poster_layout(2);
        assert_eq!(compact_two.height, CALENDAR_POSTER_MIN_H);
        assert!(compact_two.width >= 28.0);

        let hd = CalendarCellMetrics::compute(1920.0, 1080.0 - 76.0, 5);
        let two = hd.multi_poster_layout(2);
        let three = hd.multi_poster_layout(3);
        let five = hd.multi_poster_layout(5);
        assert_eq!(two.shown, 2);
        assert_eq!(three.shown, 3);
        assert!(two.width >= three.width);
        assert!(three.width >= five.width);
        assert!(two.height > 80.0 && two.height <= CALENDAR_POSTER_MAX_H);

        let qhd = CalendarCellMetrics::compute(2560.0, 1440.0 - 76.0, 5);
        assert_eq!(qhd.multi_poster_layout(2).height, CALENDAR_POSTER_MAX_H);
    }

    #[test]
    fn calendar_multi_poster_layout_never_overflows_cell_inner_width() {
        for &(w, h, rows) in &[
            (1024.0, 640.0, 6),
            (1280.0, 820.0 - 76.0, 5),
            (1920.0, 1080.0 - 76.0, 5),
            (2560.0, 1440.0 - 76.0, 5),
        ] {
            let m = CalendarCellMetrics::compute(w, h, rows);
            for count in 2..=6 {
                let layout = m.multi_poster_layout(count);
                assert!(layout.shown >= 1 && layout.shown <= count);
                if layout.shown == count {
                    let used = layout.shown as f32 * layout.width
                        + (layout.shown - 1) as f32 * m.poster_gap;
                    assert!(
                        used <= m.cell_inner_width + 0.5,
                        "overflow for ({w}x{h}, rows={rows}, count={count}): used={used} > inner={}",
                        m.cell_inner_width
                    );
                } else if layout.shown > 1 {
                    let used = layout.shown as f32 * layout.width
                        + layout.shown as f32 * m.poster_gap
                        + 32.0;
                    assert!(
                        used <= m.cell_inner_width + 0.5,
                        "overflow+pill for ({w}x{h}, rows={rows}, count={count}): used={used} > inner={}",
                        m.cell_inner_width
                    );
                }
            }
        }
    }
}
