use super::{
    AccountSecurityFormState, ActiveInput, CINEMA, CloneAddonsFormState, Dropdown, Modal, Page,
    PinSetupMode, ProfileFormState, Session, SettingsSection, WatchlistView,
    resolve_watchlist_view, submit_create_list_action,
};
use crate::{addon::{self, Meta}, profiles, sync};
use std::time::Instant;

impl Session {
    pub fn active_watchlist_view(&self) -> WatchlistView {
        resolve_watchlist_view(&self.data, &self.screen.watchlist_view)
    }

    pub fn open_create_list_modal(&mut self, attach_meta: Option<Meta>) {
        self.list_name_input.clear();
        self.list_modal_error = None;
        self.open_modal(Modal::CreateList {
            attach_meta: attach_meta.map(Box::new),
        });
    }

    pub fn submit_create_list(&mut self) {
        let Modal::CreateList { attach_meta } = self.modal.clone() else {
            return;
        };
        let now = chrono::Utc::now().timestamp_millis();
        match submit_create_list_action(
            &mut self.data,
            &self.list_name_input,
            attach_meta.map(|meta| *meta),
            now,
        ) {
            Ok((list, attached)) => {
                if self.screen.page == Page::Library && !attached {
                    self.screen.watchlist_view = WatchlistView::Custom(list.id.clone());
                    self.screen.library_type = None;
                }
                self.save();
                self.sync_lists_now();
                self.close_modal();
                self.show_toast(if attached {
                    format!("Created \"{}\" and added title.", list.name)
                } else {
                    format!("Created list \"{}\".", list.name)
                });
            }
            Err(err) => {
                self.list_modal_error = Some(err);
            }
        }
    }

    pub fn open_rename_list_modal(&mut self, list_id: String) {
        let Some(list) = self.data.custom_list_by_id(&list_id) else {
            return;
        };
        self.list_name_input = list.name.clone();
        self.list_modal_error = None;
        self.open_modal(Modal::RenameList { list_id });
    }

    pub fn submit_rename_list(&mut self) {
        let Modal::RenameList { list_id } = self.modal.clone() else {
            return;
        };
        let now = chrono::Utc::now().timestamp_millis();
        match self
            .data
            .rename_custom_list(&list_id, &self.list_name_input, now)
        {
            Ok(()) => {
                let name = self
                    .data
                    .custom_list_by_id(&list_id)
                    .map(|list| list.name.clone())
                    .unwrap_or_default();
                self.save();
                self.sync_lists_now();
                self.close_modal();
                self.show_toast(format!("Renamed list to \"{name}\"."));
            }
            Err(err) => {
                self.list_modal_error = Some(err);
            }
        }
    }

    pub fn open_delete_list_modal(&mut self, list_id: String) {
        if self.data.custom_list_by_id(&list_id).is_none() {
            return;
        }
        self.list_modal_error = None;
        self.open_modal(Modal::DeleteList { list_id });
    }

    pub fn submit_delete_list(&mut self) {
        let Modal::DeleteList { list_id } = self.modal.clone() else {
            return;
        };
        let Some(name) = self
            .data
            .custom_list_by_id(&list_id)
            .map(|list| list.name.clone())
        else {
            self.close_modal();
            return;
        };
        let now = chrono::Utc::now().timestamp_millis();
        if self.data.delete_custom_list(&list_id, now) {
            if self.screen.watchlist_view == WatchlistView::Custom(list_id) {
                self.screen.watchlist_view = WatchlistView::WatchLater;
                self.screen.library_type = None;
            }
            self.save();
            self.sync_lists_now();
            self.close_modal();
            self.show_toast(format!("Deleted list \"{name}\"."));
        } else {
            self.close_modal();
        }
    }

    pub fn record_profile_activity(&mut self) {
        self.profile_lock.record_activity(Instant::now());
    }

    pub fn check_profile_inactivity(&mut self) -> bool {
        let actively_playing = self.playing.is_some() && !self.playback_state.paused;
        let locked_now = self.profile_lock.check_inactivity(
            self.data.active_profile(),
            actively_playing,
            Instant::now(),
        );
        if locked_now {
            self.stop_playback();
            self.close_modal();
            self.dropdown = Dropdown::None;
            self.active_input = ActiveInput::None;
            self.lock_pin_input.clear();
            self.lock_pin_error = None;
        }
        locked_now
    }

    fn sync_runtime_from_active_profile(&mut self) {
        addon::invalidate_cache();
        self.prefetch = Default::default();
        self.sync_generation = self.sync_generation.wrapping_add(1);
        self.calendar_generation = self.calendar_generation.wrapping_add(1);
        self.release_check_generation = self.release_check_generation.wrapping_add(1);
        self.release_check_in_flight = false;
        self.generation = self.generation.wrapping_add(1);
        self.streams_generation = self.streams_generation.wrapping_add(1);
        self.clear_art_cache();
        self.sync_busy = false;
        self.sync_pending = false;
        self.sync_pending_silent = true;
        self.sync_status_text = None;
        self.calendar_loading = false;
        self.calendar_fetched = false;
        self.calendar_fetched_series.clear();
        self.hydrated_cw_meta.clear();
        self.hydrated_watched_meta.clear();
        self.series_posters_requested.clear();
        self.series_posters_in_flight.clear();
        self.certifications_requested.clear();
        self.certifications_in_flight.clear();
        self.nav_history.clear();
        self.account_security_form = AccountSecurityFormState::default();
        self.sync_server_input = self
            .data
            .sync_account
            .as_ref()
            .map(|a| a.server_url.clone())
            .unwrap_or_else(|| sync::DEFAULT_SYNC_URL.to_owned());
        self.sync_email_input.clear();
        self.sync_password_input.clear();
        self.sync_confirm_password_input.clear();
        self.sync_register_mode = false;
        self.playback_state.volume = self.data.player_prefs.volume;
        self.player_stats_open = self.data.show_player_stats;
    }

    pub fn request_switch_profile(
        &mut self,
        target_id: profiles::ProfileId,
        stay_in_settings: bool,
    ) {
        if target_id == self.data.active_profile_id {
            if !self.profile_lock.is_locked() && self.screen.page == Page::UserProfiles {
                self.navigate_root(Page::Board);
            }
            return;
        }
        if self
            .data
            .profile_meta(&target_id)
            .is_some_and(profiles::ProfileMeta::has_pin)
        {
            self.pin_form.clear();
            self.open_modal(Modal::PinChallenge {
                target_profile_id: target_id,
                stay_in_settings,
            });
        } else {
            self.apply_profile_switch(target_id, stay_in_settings);
        }
    }

    pub fn apply_profile_switch(&mut self, target_id: profiles::ProfileId, stay_in_settings: bool) {
        if self.data.profile_meta(&target_id).is_none() {
            self.show_toast("Profile not found.");
            return;
        }
        self.stop_playback();
        if let Err(err) = self.data.switch_profile(&target_id) {
            self.show_toast(err);
            return;
        }
        self.sync_runtime_from_active_profile();
        self.clear_spotlight_backdrops();
        self.profile_lock.unlock(Instant::now());
        self.lock_pin_input.clear();
        self.lock_pin_error = None;
        self.close_modal();
        self.save();
        if stay_in_settings {
            self.navigate_root(Page::Settings);
            self.screen.settings_section = SettingsSection::ManageProfiles;
        } else {
            self.navigate_root(Page::Board);
        }
        if self.data.addons.is_empty() && !self.read_only {
            self.install(CINEMA.into(), true);
        }
        if self.data.sync_account.is_some() {
            self.sync_now(true);
        }
        let name = self.data.active_profile().name.clone();
        self.show_toast(format!("Switched to {name}."));
    }

    pub fn push_lock_pin_digit(&mut self, digit: char) {
        if !digit.is_ascii_digit() || self.lock_pin_input.len() >= 4 {
            return;
        }
        self.lock_pin_error = None;
        self.lock_pin_input.push(digit);
        if self.lock_pin_input.len() == 4 {
            self.submit_lock_pin();
        }
    }

    pub fn pop_lock_pin_digit(&mut self) {
        self.lock_pin_input.pop();
        self.lock_pin_error = None;
    }

    pub fn clear_lock_pin(&mut self) {
        self.lock_pin_input.clear();
        self.lock_pin_error = None;
    }

    pub fn submit_lock_pin(&mut self) {
        let profiles::ProfileLockState::Locked { profile_id, .. } = self.profile_lock.clone()
        else {
            return;
        };
        let pin = match profiles::PinCode::parse(&self.lock_pin_input) {
            Ok(pin) => pin,
            Err(err) => {
                self.lock_pin_error = Some(err);
                return;
            }
        };
        if self.data.verify_profile_pin(&profile_id, &pin) {
            if profile_id != self.data.active_profile_id {
                self.apply_profile_switch(profile_id, false);
            } else {
                self.profile_lock.unlock(Instant::now());
                self.lock_pin_input.clear();
                self.lock_pin_error = None;
                self.show_toast("Profile unlocked.");
            }
        } else {
            self.lock_pin_input.clear();
            self.lock_pin_error = Some("Incorrect PIN. Try again.".into());
        }
    }

    pub fn select_profile_from_lock_screen(&mut self, target_id: profiles::ProfileId) {
        if !self
            .data
            .profile_meta(&target_id)
            .is_some_and(profiles::ProfileMeta::has_pin)
        {
            self.apply_profile_switch(target_id, false);
            return;
        }
        let reason = match &self.profile_lock {
            profiles::ProfileLockState::Locked { profile_id, reason }
                if *profile_id == target_id =>
            {
                *reason
            }
            _ => profiles::LockReason::ManualLock,
        };
        self.profile_lock = profiles::ProfileLockState::Locked {
            profile_id: target_id,
            reason,
        };
        self.lock_pin_input.clear();
        self.lock_pin_error = None;
    }

    pub fn open_create_profile_modal(&mut self) {
        let color_idx = self.data.profiles.len() % profiles::ProfileAvatarColor::ALL.len();
        self.profile_form = ProfileFormState {
            name: String::new(),
            avatar_color: profiles::ProfileAvatarColor::ALL[color_idx],
            copy_addons: true,
            error: None,
        };
        self.open_modal(Modal::CreateProfile);
    }

    pub fn submit_create_profile(&mut self) {
        match self.data.create_profile(
            &self.profile_form.name,
            self.profile_form.avatar_color,
            self.profile_form.copy_addons,
        ) {
            Ok(meta) => {
                self.save();
                self.close_modal();
                self.show_toast(format!("Created profile \"{}\".", meta.name));
            }
            Err(err) => {
                self.profile_form.error = Some(err);
            }
        }
    }

    pub fn open_edit_profile_modal(&mut self, profile_id: profiles::ProfileId) {
        let Some(meta) = self.data.profile_meta(&profile_id).cloned() else {
            return;
        };
        self.profile_form = ProfileFormState {
            name: meta.name,
            avatar_color: meta.avatar_color,
            copy_addons: false,
            error: None,
        };
        self.open_modal(Modal::EditProfile { profile_id });
    }

    pub fn submit_edit_profile(&mut self) {
        let Modal::EditProfile { profile_id } = self.modal.clone() else {
            return;
        };
        match self.data.update_profile(
            &profile_id,
            &self.profile_form.name,
            self.profile_form.avatar_color,
        ) {
            Ok(()) => {
                let updated_name = self
                    .data
                    .profile_meta(&profile_id)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                self.save();
                self.close_modal();
                self.show_toast(format!("Updated profile \"{updated_name}\"."));
            }
            Err(err) => {
                self.profile_form.error = Some(err);
            }
        }
    }

    pub fn open_delete_profile_modal(&mut self, profile_id: profiles::ProfileId) {
        if self.data.profiles.len() <= 1 {
            self.show_toast("Cannot delete the last remaining profile.");
            return;
        }
        self.pin_form.clear();
        self.open_modal(Modal::DeleteProfile { profile_id });
    }

    pub fn submit_delete_profile(&mut self) {
        let Modal::DeleteProfile { profile_id } = self.modal.clone() else {
            return;
        };
        let Some(meta) = self.data.profile_meta(&profile_id).cloned() else {
            self.close_modal();
            return;
        };
        if meta.has_pin() {
            let pin = match profiles::PinCode::parse(&self.pin_form.current_pin) {
                Ok(pin) => pin,
                Err(err) => {
                    self.pin_form.error = Some(err);
                    return;
                }
            };
            if !self.data.verify_profile_pin(&profile_id, &pin) {
                self.pin_form.current_pin.clear();
                self.pin_form.error = Some("Incorrect PIN. Try again.".into());
                return;
            }
        }
        let deleted_name = meta.name;
        if profile_id == self.data.active_profile_id {
            self.stop_playback();
        }
        match self.data.delete_profile(&profile_id) {
            Ok(deleted_active) => {
                self.close_modal();
                if deleted_active {
                    self.sync_runtime_from_active_profile();
                    if self.data.active_profile().has_pin() {
                        self.profile_lock
                            .lock_manual(self.data.active_profile_id.clone());
                        self.lock_pin_input.clear();
                        self.lock_pin_error = None;
                    } else {
                        self.profile_lock.unlock(Instant::now());
                    }
                    self.save();
                    if self.data.addons.is_empty() && !self.read_only {
                        self.install(CINEMA.into(), true);
                    }
                    if self.data.sync_account.is_some() {
                        self.sync_now(true);
                    }
                    let fallback = self.data.active_profile().name.clone();
                    self.show_toast(format!(
                        "Deleted \"{deleted_name}\". Switched to {fallback}."
                    ));
                } else {
                    self.save();
                    self.show_toast(format!("Deleted profile \"{deleted_name}\"."));
                }
            }
            Err(err) => {
                self.pin_form.error = Some(err);
            }
        }
    }

    pub fn open_pin_setup_modal(&mut self, profile_id: profiles::ProfileId, mode: PinSetupMode) {
        self.pin_form.clear();
        self.open_modal(Modal::PinSetup { profile_id, mode });
    }

    pub fn submit_pin_setup(&mut self) {
        let Modal::PinSetup { profile_id, mode } = self.modal.clone() else {
            return;
        };
        match mode {
            PinSetupMode::Set => {
                let next_pin = match profiles::PinCode::parse(&self.pin_form.new_pin) {
                    Ok(pin) => pin,
                    Err(err) => {
                        self.pin_form.error = Some(err);
                        return;
                    }
                };
                if self.pin_form.new_pin != self.pin_form.confirm_pin {
                    self.pin_form.confirm_pin.clear();
                    self.pin_form.error = Some("PINs do not match.".into());
                    return;
                }
                match self.data.set_profile_pin(&profile_id, &next_pin) {
                    Ok(()) => {
                        self.save();
                        self.close_modal();
                        self.show_toast("Profile PIN enabled.");
                    }
                    Err(err) => {
                        self.pin_form.error = Some(err);
                    }
                }
            }
            PinSetupMode::Change => {
                let current_pin = match profiles::PinCode::parse(&self.pin_form.current_pin) {
                    Ok(pin) => pin,
                    Err(_) => {
                        self.pin_form.error = Some("Enter your current 4-digit PIN.".into());
                        return;
                    }
                };
                let next_pin = match profiles::PinCode::parse(&self.pin_form.new_pin) {
                    Ok(pin) => pin,
                    Err(_) => {
                        self.pin_form.error = Some("New PIN must be exactly 4 digits.".into());
                        return;
                    }
                };
                if self.pin_form.new_pin != self.pin_form.confirm_pin {
                    self.pin_form.confirm_pin.clear();
                    self.pin_form.error = Some("New PINs do not match.".into());
                    return;
                }
                match self
                    .data
                    .change_profile_pin(&profile_id, &current_pin, &next_pin)
                {
                    Ok(()) => {
                        self.save();
                        self.close_modal();
                        self.show_toast("Profile PIN updated.");
                    }
                    Err(err) => {
                        self.pin_form.current_pin.clear();
                        self.pin_form.error = Some(err);
                    }
                }
            }
            PinSetupMode::Remove => {
                let current_pin = match profiles::PinCode::parse(&self.pin_form.current_pin) {
                    Ok(pin) => pin,
                    Err(_) => {
                        self.pin_form.error = Some("Enter your current 4-digit PIN.".into());
                        return;
                    }
                };
                match self.data.remove_profile_pin(&profile_id, &current_pin) {
                    Ok(()) => {
                        self.save();
                        self.close_modal();
                        self.show_toast("Profile PIN removed.");
                    }
                    Err(err) => {
                        self.pin_form.current_pin.clear();
                        self.pin_form.error = Some(err);
                    }
                }
            }
        }
    }

    pub fn push_pin_challenge_digit(&mut self, digit: char) {
        if !digit.is_ascii_digit() || self.pin_form.current_pin.len() >= 4 {
            return;
        }
        self.pin_form.error = None;
        self.pin_form.current_pin.push(digit);
        if self.pin_form.current_pin.len() == 4 {
            self.submit_pin_challenge();
        }
    }

    pub fn submit_pin_challenge(&mut self) {
        let Modal::PinChallenge {
            target_profile_id,
            stay_in_settings,
        } = self.modal.clone()
        else {
            return;
        };
        let pin = match profiles::PinCode::parse(&self.pin_form.current_pin) {
            Ok(pin) => pin,
            Err(err) => {
                self.pin_form.error = Some(err);
                return;
            }
        };
        if self.data.verify_profile_pin(&target_profile_id, &pin) {
            self.apply_profile_switch(target_profile_id, stay_in_settings);
        } else {
            self.pin_form.current_pin.clear();
            self.pin_form.error = Some("Incorrect PIN. Try again.".into());
        }
    }

    pub fn lock_active_profile_now(&mut self) {
        if !self.data.active_profile().has_pin() {
            self.show_toast("Set a PIN before locking this profile.");
            return;
        }
        let active_id = self.data.active_profile_id.clone();
        self.stop_playback();
        self.close_modal();
        self.dropdown = Dropdown::None;
        self.active_input = ActiveInput::None;
        self.lock_pin_input.clear();
        self.lock_pin_error = None;
        self.profile_lock.lock_manual(active_id);
    }

    pub fn set_active_profile_lock_timeout(&mut self, timeout: profiles::ProfileLockTimeout) {
        let active_id = self.data.active_profile_id.clone();
        if self.data.active_profile().lock_timeout == timeout {
            return;
        }
        if let Err(err) = self.data.set_profile_lock_timeout(&active_id, timeout) {
            self.show_toast(err);
            return;
        }
        self.record_profile_activity();
        self.save();
        self.show_toast(format!("Profile lock timeout: {}", timeout.label()));
    }

    pub fn open_clone_addons_modal(&mut self) {
        let first_other = self
            .data
            .profiles
            .iter()
            .find(|p| p.meta.id != self.data.active_profile_id)
            .map(|p| p.meta.id.clone());
        let Some(target_id) = first_other else {
            self.show_toast("Create another profile before cloning add-ons.");
            return;
        };
        self.clone_addons_form = CloneAddonsFormState {
            target_id: Some(target_id),
            mode: profiles::CloneAddonsMode::Merge,
            error: None,
        };
        self.open_modal(Modal::CloneAddons);
    }

    pub fn submit_clone_addons(&mut self) {
        let Some(target_id) = self.clone_addons_form.target_id.clone() else {
            self.clone_addons_form.error = Some("Select a target profile.".into());
            return;
        };
        let active_id = self.data.active_profile_id.clone();
        let mode = self.clone_addons_form.mode;
        let target_name = self
            .data
            .profile_meta(&target_id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "profile".into());
        match self.data.clone_addons(&active_id, &target_id, mode) {
            Ok(result) => {
                addon::invalidate_cache();
                self.save();
                self.close_modal();
                let msg = match mode {
                    profiles::CloneAddonsMode::Merge => format!(
                        "Cloned add-ons to {target_name}: {} added, {} updated ({} total).",
                        result.copied, result.updated, result.total
                    ),
                    profiles::CloneAddonsMode::Replace => format!(
                        "Replaced add-ons on {target_name} ({} copied, {} total).",
                        result.copied, result.total
                    ),
                };
                self.show_toast(msg);
            }
            Err(err) => {
                self.clone_addons_form.error = Some(err);
            }
        }
    }
}
