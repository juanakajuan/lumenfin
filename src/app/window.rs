use super::{
    ActiveInput, Dropdown, Modal, PinSetupMode, Session, TOAST_AUTO_DISMISS,
    should_pause_for_window_visibility,
};
use crate::{i18n, player, profiles as user_profiles, store, ui};
use gpui::{Context, Window};
use std::time::Duration;

impl Session {
    pub(super) fn install_window_observers(window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_bounds(window, |s, window, cx| {
            s.sync_video_geometry(window);
            if s.sync_window_state(window) {
                s.window_save_dirty = true;
                s.window_save_gen = s.window_save_gen.wrapping_add(1);
                let save_gen = s.window_save_gen;
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    let _ = this.update(cx, |s, _| {
                        if s.window_save_dirty && s.window_save_gen == save_gen {
                            s.window_save_dirty = false;
                            s.save();
                        }
                    });
                })
                .detach();
            }
        })
        .detach();
        cx.observe_window_visibility(window, |s, visibility, _, cx| {
            s.window_visibility = visibility;
            s.sync_spotlight_autoplay(cx);
            if should_pause_for_window_visibility(
                visibility,
                &s.data,
                s.playing.is_some(),
                &s.playback_state,
            ) {
                s.send_control(player::Control::SetPause(true));
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |s, window, cx| {
            let active = window.is_window_active();
            if s.window_active != active {
                s.window_active = active;
                s.sync_spotlight_autoplay(cx);
                cx.notify();
            }
            if !active {
                s.hide_player_overlay_on_focus_loss(cx);
            }
        })
        .detach();
    }

    pub fn sync_window_state(&mut self, window: &Window) -> bool {
        if window.is_fullscreen() {
            return false;
        }
        let maximized = window.is_maximized();
        let next = if maximized {
            self.awaiting_initial_maximize = false;
            store::WindowState {
                width: self.data.window.width,
                height: self.data.window.height,
                maximized: true,
            }
            .sanitized()
        } else {
            if self.awaiting_initial_maximize {
                if self.opened_at.elapsed() < Duration::from_secs(2) {
                    return false;
                }
                self.awaiting_initial_maximize = false;
            }
            let vp = window.viewport_size();
            let width = f32::from(vp.width);
            let height = f32::from(vp.height);
            if !width.is_finite() || !height.is_finite() || width < 100.0 || height < 100.0 {
                return false;
            }
            store::WindowState {
                width,
                height,
                maximized: false,
            }
            .sanitized()
        };
        if next != self.data.window {
            self.data.window = next;
            true
        } else {
            false
        }
    }

    pub fn flush_window_state(&mut self, window: &Window) {
        let changed = self.sync_window_state(window);
        if changed || self.window_save_dirty {
            self.window_save_dirty = false;
            self.save();
        }
    }

    pub fn ui_scale_factor(&self) -> f32 {
        f32::from(store::clamp_ui_scale(self.data.ui_scale)) / 100.0
    }

    pub fn set_ui_scale(&mut self, scale: u16) {
        let clamped = store::clamp_ui_scale(scale);
        if self.data.ui_scale == clamped {
            return;
        }
        self.data.ui_scale = clamped;
        self.save();
        self.show_toast(format!("Zoom: {clamped}%"));
    }

    pub fn set_theme(&mut self, theme: ui::theme::ThemeId) {
        if self.data.theme_id == theme.id() && ui::theme::active_theme() == theme {
            return;
        }
        self.data.theme_id = theme.id().to_owned();
        ui::theme::set_active_theme(theme);
        self.save();
        self.show_toast(format!("Theme: {}", theme.label()));
    }

    pub fn set_interface_language(&mut self, language: i18n::InterfaceLanguage) {
        if self.data.interface_language == language && i18n::active_language() == language {
            return;
        }
        self.data.interface_language = language;
        i18n::set_active_language(language);
        self.save();
        self.show_toast(format!("Interface language: {}", language.label()));
    }

    pub fn zoom_in(&mut self) {
        let next = store::clamp_ui_scale(self.data.ui_scale.saturating_add(store::UI_SCALE_STEP));
        self.set_ui_scale(next);
    }

    pub fn zoom_out(&mut self) {
        let next = store::clamp_ui_scale(self.data.ui_scale.saturating_sub(store::UI_SCALE_STEP));
        self.set_ui_scale(next);
    }

    pub fn zoom_reset(&mut self) {
        self.set_ui_scale(store::UI_SCALE_DEFAULT);
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = Some(msg.into());
    }

    pub(crate) fn clear_toast(&mut self) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = None;
        self.toast_timer = None;
    }

    pub fn dismiss_toast(&mut self) {
        self.clear_toast();
        self.status.clear();
    }

    pub fn arm_toast_timer(&mut self, cx: &Context<Self>) {
        if self.toast.is_none() {
            self.toast_timer = None;
            self.toast_armed_seq = self.toast_seq;
            return;
        }
        if self.toast_armed_seq == self.toast_seq {
            return;
        }
        let seq = self.toast_seq;
        self.toast_armed_seq = seq;
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_AUTO_DISMISS).await;
            let _ = this.update(cx, |s, cx| {
                if s.toast_seq == seq {
                    s.toast = None;
                    s.toast_timer = None;
                    cx.notify();
                }
            });
        }));
    }

    pub fn open_modal(&mut self, modal: Modal) {
        self.smooth_scroll.reset("modal-body-scroll");
        self.dropdown = Dropdown::None;
        self.card_context_menu = None;
        self.profile_form.error = None;
        self.pin_form.error = None;
        self.clone_addons_form.error = None;
        self.account_security_form.error = None;
        self.list_modal_error = None;
        self.rating_hover = None;
        self.active_input = match &modal {
            Modal::AddAddon => ActiveInput::AddAddonUrl,
            Modal::CreateProfile | Modal::EditProfile { .. } => ActiveInput::ProfileName,
            Modal::CreateList { .. } | Modal::RenameList { .. } => ActiveInput::ListName,
            Modal::DeleteProfile { profile_id } => {
                if self
                    .data
                    .profile_meta(profile_id)
                    .is_some_and(user_profiles::ProfileMeta::has_pin)
                {
                    ActiveInput::PinCurrent
                } else {
                    ActiveInput::None
                }
            }
            Modal::PinSetup { mode, .. } => match mode {
                PinSetupMode::Set => ActiveInput::PinNew,
                PinSetupMode::Change | PinSetupMode::Remove => ActiveInput::PinCurrent,
            },
            Modal::PinChallenge { .. } => ActiveInput::PinChallenge,
            Modal::ChangePassword => ActiveInput::AccountCurrentPassword,
            Modal::DeleteAccount => ActiveInput::AccountDeletePassword,
            _ => ActiveInput::None,
        };
        self.modal = modal;
    }

    pub fn close_modal(&mut self) {
        self.modal = Modal::None;
        self.smooth_scroll.reset("modal-body-scroll");
        self.pin_form.clear();
        self.profile_form.error = None;
        self.clone_addons_form.error = None;
        self.account_security_form.clear_secrets();
        self.list_name_input.clear();
        self.list_modal_error = None;
        self.rating_hover = None;
        if matches!(
            self.active_input,
            ActiveInput::AddAddonUrl
                | ActiveInput::ProfileName
                | ActiveInput::PinCurrent
                | ActiveInput::PinNew
                | ActiveInput::PinConfirm
                | ActiveInput::PinChallenge
                | ActiveInput::AccountCurrentPassword
                | ActiveInput::AccountNewPassword
                | ActiveInput::AccountConfirmPassword
                | ActiveInput::AccountDeletePassword
                | ActiveInput::ListName
        ) {
            self.active_input = ActiveInput::None;
        }
    }
}
