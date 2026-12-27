use crate::{
    ActiveInput, Dropdown, Modal, Page, PinSetupMode, PlayerMenu, SearchAction, Session,
    classify_search_input,
    player::Control,
    profiles::PROFILE_NAME_MAX_CHARS,
    store::{PLAYBACK_SPEED_MAX, PLAYBACK_SPEED_MIN, SUB_SIZE_STEP, StarRating},
    ui::theme::BASE_REM_PX,
};
use gpui::{Context, KeyDownEvent, Keystroke, NavigationDirection, Window, px};
use unicode_segmentation::UnicodeSegmentation;

const TEXT_FREE: InputKind = InputKind::Text {
    allow_space: true,
    max_chars: None,
};
const TEXT_NO_SPACE: InputKind = InputKind::Text {
    allow_space: false,
    max_chars: None,
};
const TEXT_PASSWORD: InputKind = InputKind::Text {
    allow_space: true,
    max_chars: Some(128),
};
const PIN_DIGITS: InputKind = InputKind::Digits { max_len: 4 };

fn normalize_pasted_text(raw: &str) -> String {
    raw.chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum InputKind {
    Text {
        allow_space: bool,
        max_chars: Option<usize>,
    },
    Digits {
        max_len: usize,
    },
}

pub(crate) fn apply_input_chars(target: &mut String, text: &str, kind: InputKind) -> bool {
    let mut changed = false;
    match kind {
        InputKind::Text {
            allow_space,
            max_chars,
        } => {
            let mut count = target.chars().count();
            for ch in text.chars() {
                if ch.is_control() || (!allow_space && ch.is_whitespace()) {
                    continue;
                }
                if max_chars.is_some_and(|limit| count >= limit) {
                    break;
                }
                target.push(ch);
                count += 1;
                changed = true;
            }
        }
        InputKind::Digits { max_len } => {
            for ch in text.chars() {
                if ch.is_ascii_digit() && target.len() < max_len {
                    target.push(ch);
                    changed = true;
                }
            }
        }
    }
    changed
}

fn remove_last_grapheme(target: &mut String) {
    if let Some((start, _)) = target.grapheme_indices(true).next_back() {
        target.truncate(start);
    }
}

fn digit_from_keystroke(k: &Keystroke) -> Option<char> {
    if let Some(ch) = k
        .key_char
        .as_deref()
        .and_then(|s| s.chars().next())
        .filter(char::is_ascii_digit)
    {
        return Some(ch);
    }
    if k.key.len() == 1 {
        return k.key.chars().next().filter(char::is_ascii_digit);
    }
    None
}

fn printable_from_keystroke(k: &Keystroke) -> Option<&str> {
    if let Some(t) = k.key_char.as_deref()
        && !t.is_empty()
        && !t.chars().any(char::is_control)
    {
        return Some(t);
    }
    if k.key.len() == 1 && k.key.bytes().all(|b| b.is_ascii_digit()) {
        return Some(k.key.as_str());
    }
    None
}

fn nav_direction_from_keystroke(
    k: &Keystroke,
    allow_alt_arrows: bool,
) -> Option<NavigationDirection> {
    if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform && !k.modifiers.shift {
        match k.key.as_str() {
            "back" => return Some(NavigationDirection::Back),
            "forward" => return Some(NavigationDirection::Forward),
            _ => {}
        }
    }
    if allow_alt_arrows
        && k.modifiers.alt
        && !k.modifiers.control
        && !k.modifiers.platform
        && !k.modifiers.shift
    {
        match k.key.as_str() {
            "left" => return Some(NavigationDirection::Back),
            "right" => return Some(NavigationDirection::Forward),
            _ => {}
        }
    }
    None
}

impl Session {
    fn active_input_mut(&mut self) -> Option<(&mut String, InputKind)> {
        match self.active_input {
            ActiveInput::AddAddonUrl => Some((&mut self.addon_url_input, TEXT_FREE)),
            ActiveInput::EpisodeSearch => Some((&mut self.screen.episode_search, TEXT_FREE)),
            ActiveInput::AddonsSearch => Some((&mut self.screen.addons_filter, TEXT_FREE)),
            ActiveInput::SettingsSearch => Some((&mut self.screen.settings_search, TEXT_FREE)),
            ActiveInput::DownloadsSearch => Some((&mut self.screen.downloads_search, TEXT_FREE)),
            ActiveInput::SyncServerUrl => Some((&mut self.sync_server_input, TEXT_NO_SPACE)),
            ActiveInput::SyncEmail => Some((&mut self.sync_email_input, TEXT_NO_SPACE)),
            ActiveInput::SyncPassword => Some((&mut self.sync_password_input, TEXT_PASSWORD)),
            ActiveInput::SyncConfirmPassword => {
                Some((&mut self.sync_confirm_password_input, TEXT_PASSWORD))
            }
            ActiveInput::DiscordClientId => {
                Some((&mut self.discord_client_id_input, TEXT_NO_SPACE))
            }
            ActiveInput::ProfileName => Some((
                &mut self.profile_form.name,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(PROFILE_NAME_MAX_CHARS),
                },
            )),
            ActiveInput::PinCurrent | ActiveInput::PinChallenge => {
                Some((&mut self.pin_form.current_pin, PIN_DIGITS))
            }
            ActiveInput::PinNew => Some((&mut self.pin_form.new_pin, PIN_DIGITS)),
            ActiveInput::PinConfirm => Some((&mut self.pin_form.confirm_pin, PIN_DIGITS)),
            ActiveInput::AccountCurrentPassword => Some((
                &mut self.account_security_form.current_password,
                TEXT_PASSWORD,
            )),
            ActiveInput::AccountNewPassword => {
                Some((&mut self.account_security_form.new_password, TEXT_PASSWORD))
            }
            ActiveInput::AccountConfirmPassword => Some((
                &mut self.account_security_form.confirm_password,
                TEXT_PASSWORD,
            )),
            ActiveInput::AccountDeletePassword => Some((
                &mut self.account_security_form.delete_password,
                TEXT_PASSWORD,
            )),
            ActiveInput::ListName => Some((
                &mut self.list_name_input,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(crate::store::CUSTOM_LIST_NAME_MAX_CHARS),
                },
            )),
            ActiveInput::Search | ActiveInput::None => None,
        }
    }

    fn clear_active_input_error(&mut self) {
        match self.active_input {
            ActiveInput::ProfileName => self.profile_form.error = None,
            ActiveInput::PinCurrent
            | ActiveInput::PinNew
            | ActiveInput::PinConfirm
            | ActiveInput::PinChallenge => self.pin_form.error = None,
            ActiveInput::AccountCurrentPassword
            | ActiveInput::AccountNewPassword
            | ActiveInput::AccountConfirmPassword
            | ActiveInput::AccountDeletePassword => self.account_security_form.error = None,
            ActiveInput::ListName => self.list_modal_error = None,
            _ => {}
        }
    }

    fn insert_active_input_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let is_pin_challenge = self.active_input == ActiveInput::PinChallenge;
        self.clear_active_input_error();
        let Some((buf, kind)) = self.active_input_mut() else {
            return false;
        };
        if apply_input_chars(buf, text, kind) {
            if is_pin_challenge && self.pin_form.current_pin.len() == 4 {
                self.submit_pin_challenge();
            }
            cx.notify();
        }
        true
    }

    fn handle_active_input_edit(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        if (k.modifiers.control || k.modifiers.platform) && !k.modifiers.alt {
            if k.key.as_str() == "v" {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    let pasted = normalize_pasted_text(&t);
                    self.insert_active_input_text(&pasted, cx);
                }
                return true;
            }
            return false;
        }
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return false;
        }
        match k.key.as_str() {
            "backspace" => {
                self.clear_active_input_error();
                if let Some((buf, _)) = self.active_input_mut() {
                    remove_last_grapheme(buf);
                    cx.notify();
                    return true;
                }
                false
            }
            "space" => self.insert_active_input_text(" ", cx),
            "enter" | "tab" | "escape" => false,
            _ => printable_from_keystroke(k)
                .map(str::to_owned)
                .is_some_and(|text| self.insert_active_input_text(&text, cx)),
        }
    }

    pub fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if !self.profile_lock.is_locked() {
            self.record_profile_activity();
        }

        if k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform {
            match k.key.as_str() {
                "+" | "=" | "add" => {
                    self.zoom_in();
                    window.set_rem_size(px(BASE_REM_PX * self.ui_scale_factor()));
                    cx.notify();
                    return;
                }
                "-" | "_" | "subtract" => {
                    self.zoom_out();
                    window.set_rem_size(px(BASE_REM_PX * self.ui_scale_factor()));
                    cx.notify();
                    return;
                }
                "0" => {
                    self.zoom_reset();
                    window.set_rem_size(px(BASE_REM_PX * self.ui_scale_factor()));
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        if self.profile_lock.is_locked() {
            if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform {
                match k.key.as_str() {
                    "backspace" => {
                        self.pop_lock_pin_digit();
                        cx.notify();
                    }
                    "enter" => {
                        self.submit_lock_pin();
                        cx.notify();
                    }
                    "escape" => {
                        self.clear_lock_pin();
                        cx.notify();
                    }
                    _ => {
                        if let Some(digit) = digit_from_keystroke(k) {
                            self.push_lock_pin_digit(digit);
                            cx.notify();
                        }
                    }
                }
            }
            return;
        }

        if let Some(direction) = nav_direction_from_keystroke(k, false) {
            if self.handle_nav_direction(direction) {
                cx.notify();
            }
            return;
        }

        if self.pending_episode.is_some() && !self.data.external_player {
            if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
                return;
            }
            match k.key.as_str() {
                "q" | "escape" => {
                    self.cancel_pending_episode();
                    cx.notify();
                }
                "f" => window.toggle_fullscreen(),
                _ => {}
            }
            return;
        }

        if self.playing.is_some() && !self.data.external_player && !self.is_in_pip() {
            if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
                return;
            }
            let seek_secs = self.data.seek_seconds as f64;
            let mut stopping = false;
            match k.key.as_str() {
                "enter" => {
                    if !self.skip_active_segment() {
                        return;
                    }
                    if !self.player_overlay.is_hidden() {
                        self.arm_player_overlay_timer(cx);
                    }
                    cx.notify();
                    return;
                }
                "space" => self.send_control(Control::Pause),
                "left" => {
                    self.frame_metrics.clear_gap();
                    self.send_control(Control::SeekRelative(if k.modifiers.shift {
                        -(seek_secs / 2.0).max(3.0)
                    } else {
                        -seek_secs
                    }));
                }
                "right" => {
                    self.frame_metrics.clear_gap();
                    self.send_control(Control::SeekRelative(if k.modifiers.shift {
                        (seek_secs / 2.0).max(3.0)
                    } else {
                        seek_secs
                    }));
                }
                "up" => {
                    if self.playback_state.muted {
                        self.send_control(Control::SetMute(false));
                    }
                    self.send_control(Control::Louder);
                }
                "down" => self.send_control(Control::Quieter),
                "m" => self.send_control(Control::ToggleMute),
                "p" => {
                    self.toggle_pip();
                    cx.notify();
                    return;
                }
                "q" => {
                    self.stop_playback();
                    stopping = true;
                }
                "f" => window.toggle_fullscreen(),
                "escape" => {
                    if self.player_menu != PlayerMenu::None {
                        self.player_menu = PlayerMenu::None;
                    } else if self.player_stats_open {
                        self.set_player_stats_open(false);
                    } else if window.is_fullscreen() {
                        window.toggle_fullscreen();
                    } else {
                        self.stop_playback();
                        stopping = true;
                    }
                }
                "d" => {
                    self.set_player_stats_open(!self.player_stats_open);
                }
                "s" => {
                    self.player_menu = if self.player_menu == PlayerMenu::Subtitles {
                        PlayerMenu::None
                    } else {
                        PlayerMenu::Subtitles
                    };
                }
                "a" => {
                    self.player_menu = if self.player_menu == PlayerMenu::Audio {
                        PlayerMenu::None
                    } else {
                        PlayerMenu::Audio
                    };
                }
                "r" => {
                    self.player_menu = if self.player_menu == PlayerMenu::Speed {
                        PlayerMenu::None
                    } else {
                        PlayerMenu::Speed
                    };
                }
                "i" => {
                    if self
                        .playing
                        .as_ref()
                        .is_some_and(|e| !e.meta.videos.is_empty())
                    {
                        self.player_menu = if self.player_menu == PlayerMenu::SideDrawer {
                            PlayerMenu::None
                        } else {
                            PlayerMenu::SideDrawer
                        };
                    } else {
                        return;
                    }
                }
                "j" | "c" => self.send_control(Control::Subtitle),
                "g" => self.send_control(Control::AddSubDelay(-0.25)),
                "h" => self.send_control(Control::AddSubDelay(0.25)),
                "[" => {
                    let next = (self.playback_state.speed - 0.25)
                        .clamp(PLAYBACK_SPEED_MIN, PLAYBACK_SPEED_MAX);
                    self.set_playback_speed(next);
                }
                "]" => {
                    let next = (self.playback_state.speed + 0.25)
                        .clamp(PLAYBACK_SPEED_MIN, PLAYBACK_SPEED_MAX);
                    self.set_playback_speed(next);
                }
                "-" => {
                    let next = self
                        .data
                        .player_prefs
                        .sub_size_pct
                        .saturating_sub(SUB_SIZE_STEP);
                    self.set_sub_size_pct(next);
                }
                "=" => {
                    let next = self
                        .data
                        .player_prefs
                        .sub_size_pct
                        .saturating_add(SUB_SIZE_STEP);
                    self.set_sub_size_pct(next);
                }
                _ => return,
            }
            if !stopping {
                self.wake_player_overlay();
                self.arm_player_overlay_timer(cx);
            }
            cx.notify();
            return;
        }

        if self.modal != Modal::None {
            self.handle_modal_key(k, cx);
            return;
        }

        if (self.active_input == ActiveInput::None || self.active_input == ActiveInput::Search)
            && let Some(direction) = nav_direction_from_keystroke(k, true)
        {
            if self.handle_nav_direction(direction) {
                cx.notify();
            }
            return;
        }

        if k.key.as_str() == "escape" {
            if self.card_context_menu.is_some() {
                self.card_context_menu = None;
            } else if self.dropdown != Dropdown::None {
                self.dropdown = Dropdown::None;
            } else if self.active_input != ActiveInput::None && self.screen.page != Page::Search {
                self.active_input = ActiveInput::None;
            } else if window.is_fullscreen() {
                window.toggle_fullscreen();
            } else if self.screen.page == Page::Details && !self.screen.video.is_empty() {
                self.clear_episode_streams();
            } else {
                self.previous();
            }
            cx.notify();
            return;
        }

        if k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform {
            match k.key.as_str() {
                "k" => {
                    self.open_search();
                    cx.notify();
                    return;
                }
                "/" => {
                    self.open_modal(Modal::Shortcuts);
                    cx.notify();
                    return;
                }
                "v" if self.active_input == ActiveInput::Search => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        let pasted = normalize_pasted_text(&t);
                        match classify_search_input(&pasted) {
                            SearchAction::Empty => {}
                            SearchAction::InstallAddon(url) => self.install(url, false),
                            SearchAction::PlayDirectUrl(url) => self.play_direct_url(&url),
                            SearchAction::SearchQuery => self.edit_search(&pasted, cx),
                        }
                        cx.notify();
                    }
                    return;
                }
                _ => {}
            }
        }

        if self.active_input == ActiveInput::Search {
            self.search_key(k, cx);
            cx.notify();
            return;
        }

        if self.active_input != ActiveInput::None {
            if self.handle_active_input_edit(k, cx) {
                return;
            }
            match k.key.as_str() {
                "enter" => {
                    match self.active_input {
                        ActiveInput::SyncServerUrl
                        | ActiveInput::SyncEmail
                        | ActiveInput::SyncPassword
                        | ActiveInput::SyncConfirmPassword => self.submit_sync_auth(),
                        ActiveInput::DiscordClientId => self.save_discord_client_id(),
                        _ => {}
                    }
                    cx.notify();
                }
                "tab" => {
                    self.active_input = match self.active_input {
                        ActiveInput::SyncServerUrl => ActiveInput::SyncEmail,
                        ActiveInput::SyncEmail => ActiveInput::SyncPassword,
                        ActiveInput::SyncPassword => {
                            if self.sync_register_mode {
                                ActiveInput::SyncConfirmPassword
                            } else {
                                ActiveInput::SyncServerUrl
                            }
                        }
                        ActiveInput::SyncConfirmPassword => ActiveInput::SyncServerUrl,
                        other => other,
                    };
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform {
            match k.key.as_str() {
                "1" => self.navigate(Page::Board),
                "2" => self.navigate(Page::Discover),
                "3" => self.navigate(Page::Library),
                "4" => self.navigate(Page::Calendar),
                "5" => self.navigate(Page::Addons),
                "6" => self.navigate(Page::Settings),
                "0" => self.open_search(),
                "p" if self.is_in_pip() => self.toggle_pip(),
                "f" => window.toggle_fullscreen(),
                "backspace" => {
                    self.previous();
                }
                _ => return,
            }
            cx.notify();
        }
    }

    fn handle_modal_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) {
        if k.key.as_str() == "escape" {
            self.close_modal();
            cx.notify();
            return;
        }
        if k.modifiers.control
            && !k.modifiers.alt
            && !k.modifiers.platform
            && k.key.as_str() == "/"
            && self.modal == Modal::Shortcuts
        {
            self.close_modal();
            cx.notify();
            return;
        }
        if self.handle_active_input_edit(k, cx) {
            return;
        }
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        match k.key.as_str() {
            digit @ ("1" | "2" | "3" | "4" | "5")
                if matches!(self.modal, Modal::RateTitle { .. }) =>
            {
                if let Ok(value) = digit.parse::<u8>()
                    && let Ok(stars) = StarRating::try_from(value)
                {
                    self.submit_rating(stars);
                    cx.notify();
                }
            }
            "tab" => {
                let next = match &self.modal {
                    Modal::PinSetup { mode, .. } => match (mode, self.active_input) {
                        (PinSetupMode::Set, ActiveInput::PinNew) => Some(ActiveInput::PinConfirm),
                        (PinSetupMode::Set, _) => Some(ActiveInput::PinNew),
                        (PinSetupMode::Change, ActiveInput::PinCurrent) => {
                            Some(ActiveInput::PinNew)
                        }
                        (PinSetupMode::Change, ActiveInput::PinNew) => {
                            Some(ActiveInput::PinConfirm)
                        }
                        (PinSetupMode::Change, _) => Some(ActiveInput::PinCurrent),
                        _ => None,
                    },
                    Modal::ChangePassword => match self.active_input {
                        ActiveInput::AccountCurrentPassword => {
                            Some(ActiveInput::AccountNewPassword)
                        }
                        ActiveInput::AccountNewPassword => {
                            Some(ActiveInput::AccountConfirmPassword)
                        }
                        _ => Some(ActiveInput::AccountCurrentPassword),
                    },
                    _ => None,
                };
                if let Some(target) = next {
                    self.active_input = target;
                    cx.notify();
                }
            }
            "enter" => {
                match self.modal.clone() {
                    Modal::AddAddon => {
                        if !self.installing && !self.addon_url_input.trim().is_empty() {
                            let url = self.addon_url_input.clone();
                            self.install(url, false);
                            self.close_modal();
                        }
                    }
                    Modal::CreateProfile => self.submit_create_profile(),
                    Modal::EditProfile { .. } => self.submit_edit_profile(),
                    Modal::DeleteProfile { .. } => self.submit_delete_profile(),
                    Modal::PinSetup { .. } => self.submit_pin_setup(),
                    Modal::PinChallenge { .. } => self.submit_pin_challenge(),
                    Modal::CloneAddons => self.submit_clone_addons(),
                    Modal::ChangePassword => self.submit_change_password(),
                    Modal::ConfirmClearCloudHistory => self.confirm_clear_cloud_history(),
                    Modal::DeleteAccount => self.submit_delete_account(),
                    Modal::CreateList { .. } => self.submit_create_list(),
                    Modal::RenameList { .. } => self.submit_rename_list(),
                    Modal::DeleteList { .. } => self.submit_delete_list(),
                    _ => {}
                }
                cx.notify();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InputKind, apply_input_chars, nav_direction_from_keystroke, remove_last_grapheme};
    use gpui::{Keystroke, Modifiers, NavigationDirection};

    #[test]
    fn apply_input_chars_filters_digits_and_caps_pin_length() {
        let mut pin = String::new();
        assert!(apply_input_chars(
            &mut pin,
            "1a2b 3!4567",
            InputKind::Digits { max_len: 4 }
        ));
        assert_eq!(pin, "1234");
        assert!(!apply_input_chars(
            &mut pin,
            "9",
            InputKind::Digits { max_len: 4 }
        ));
        assert_eq!(pin, "1234");
    }

    #[test]
    fn apply_input_chars_enforces_whitespace_control_and_unicode_char_limits() {
        let mut email = String::new();
        assert!(apply_input_chars(
            &mut email,
            " user@example.com\n\t ",
            InputKind::Text {
                allow_space: false,
                max_chars: None,
            }
        ));
        assert_eq!(email, "user@example.com");

        let mut name = String::new();
        assert!(apply_input_chars(
            &mut name,
            "Café \x07Room Extra",
            InputKind::Text {
                allow_space: true,
                max_chars: Some(9),
            }
        ));
        assert_eq!(name, "Café Room");
        assert_eq!(name.chars().count(), 9);
    }

    #[test]
    fn backspace_removes_one_complete_grapheme() {
        let mut text = "room 👩‍🚀e\u{301}".to_owned();
        remove_last_grapheme(&mut text);
        assert_eq!(text, "room 👩‍🚀");
        remove_last_grapheme(&mut text);
        assert_eq!(text, "room ");
    }

    #[test]
    fn nav_direction_from_keystroke_matches_browser_keys_and_alt_arrows() {
        let key = |name: &str, modifiers: Modifiers| Keystroke {
            modifiers,
            key: name.to_owned(),
            key_char: None,
        };
        assert_eq!(
            nav_direction_from_keystroke(&key("back", Modifiers::none()), false),
            Some(NavigationDirection::Back)
        );
        assert_eq!(
            nav_direction_from_keystroke(&key("forward", Modifiers::none()), false),
            Some(NavigationDirection::Forward)
        );
        assert_eq!(
            nav_direction_from_keystroke(&key("left", Modifiers::alt()), false),
            None
        );
        assert_eq!(
            nav_direction_from_keystroke(&key("left", Modifiers::alt()), true),
            Some(NavigationDirection::Back)
        );
        assert_eq!(
            nav_direction_from_keystroke(&key("right", Modifiers::alt()), true),
            Some(NavigationDirection::Forward)
        );
        assert_eq!(
            nav_direction_from_keystroke(&key("left", Modifiers::control()), true),
            None
        );
        assert_eq!(
            nav_direction_from_keystroke(&key("left", Modifiers::alt() | Modifiers::shift()), true),
            None
        );
    }
}
