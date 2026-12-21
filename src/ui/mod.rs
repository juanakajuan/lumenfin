pub mod addons_settings;
pub mod board;
pub mod components;
pub mod details;
pub mod discover_library;
pub mod icons;
pub mod modals;
pub mod nav;
pub mod player;
pub(crate) mod search;
pub(crate) mod spotlight;
pub mod theme;

use crate::{
    ActiveInput, Dropdown, Modal, Page, PinSetupMode, PlayerMenu, SearchAction, Session,
    classify_search_input,
    player::Control,
    profiles::PROFILE_NAME_MAX_CHARS,
    store::{NavStyle, PLAYBACK_SPEED_MAX, PLAYBACK_SPEED_MIN, SUB_SIZE_STEP},
};
use components::TooltipExt;
use gpui::{prelude::*, *};
use theme::*;

const TOP_NAV_INSET: f32 = 76.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLayout {
    pub cols: usize,
    pub card_width: f32,
}

impl GridLayout {
    pub fn compute(
        avail: f32,
        target_width: f32,
        gap: f32,
        min_cols: usize,
        max_cols: usize,
        min_card_width: f32,
    ) -> Self {
        let avail = avail.max(0.0);
        let cols =
            (((avail + gap) / (target_width + gap)).round() as usize).clamp(min_cols, max_cols);
        let card_width =
            ((avail - (cols.saturating_sub(1) as f32) * gap) / (cols as f32)).max(min_card_width);
        Self { cols, card_width }
    }
}

fn bleeds_under_top_nav(page: Page, show_spotlight: bool) -> bool {
    page == Page::Details || (page == Page::Board && show_spotlight)
}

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
            ActiveInput::AddAddonUrl => Some((
                &mut self.addon_url_input,
                InputKind::Text {
                    allow_space: true,
                    max_chars: None,
                },
            )),
            ActiveInput::EpisodeSearch => Some((
                &mut self.screen.episode_search,
                InputKind::Text {
                    allow_space: true,
                    max_chars: None,
                },
            )),
            ActiveInput::AddonsSearch => Some((
                &mut self.screen.addons_filter,
                InputKind::Text {
                    allow_space: true,
                    max_chars: None,
                },
            )),
            ActiveInput::SettingsSearch => Some((
                &mut self.screen.settings_search,
                InputKind::Text {
                    allow_space: true,
                    max_chars: None,
                },
            )),
            ActiveInput::DownloadsSearch => Some((
                &mut self.screen.downloads_search,
                InputKind::Text {
                    allow_space: true,
                    max_chars: None,
                },
            )),
            ActiveInput::IntroEmail => Some((
                &mut self.intro_email_input,
                InputKind::Text {
                    allow_space: false,
                    max_chars: None,
                },
            )),
            ActiveInput::IntroPassword => Some((
                &mut self.intro_password_input,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(128),
                },
            )),
            ActiveInput::SyncServerUrl => Some((
                &mut self.sync_server_input,
                InputKind::Text {
                    allow_space: false,
                    max_chars: None,
                },
            )),
            ActiveInput::SyncEmail => Some((
                &mut self.sync_email_input,
                InputKind::Text {
                    allow_space: false,
                    max_chars: None,
                },
            )),
            ActiveInput::SyncPassword => Some((
                &mut self.sync_password_input,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(128),
                },
            )),
            ActiveInput::SyncConfirmPassword => Some((
                &mut self.sync_confirm_password_input,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(128),
                },
            )),
            ActiveInput::DiscordClientId => Some((
                &mut self.discord_client_id_input,
                InputKind::Text {
                    allow_space: false,
                    max_chars: None,
                },
            )),
            ActiveInput::ProfileName => Some((
                &mut self.profile_form.name,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(PROFILE_NAME_MAX_CHARS),
                },
            )),
            ActiveInput::PinCurrent | ActiveInput::PinChallenge => Some((
                &mut self.pin_form.current_pin,
                InputKind::Digits { max_len: 4 },
            )),
            ActiveInput::PinNew => {
                Some((&mut self.pin_form.new_pin, InputKind::Digits { max_len: 4 }))
            }
            ActiveInput::PinConfirm => Some((
                &mut self.pin_form.confirm_pin,
                InputKind::Digits { max_len: 4 },
            )),
            ActiveInput::AccountCurrentPassword => Some((
                &mut self.account_security_form.current_password,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(128),
                },
            )),
            ActiveInput::AccountNewPassword => Some((
                &mut self.account_security_form.new_password,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(128),
                },
            )),
            ActiveInput::AccountConfirmPassword => Some((
                &mut self.account_security_form.confirm_password,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(128),
                },
            )),
            ActiveInput::AccountDeletePassword => Some((
                &mut self.account_security_form.delete_password,
                InputKind::Text {
                    allow_space: true,
                    max_chars: Some(128),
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
            ActiveInput::IntroEmail | ActiveInput::IntroPassword => self.intro_auth_error = None,
            _ => {}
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
            if self.cw_context_menu.is_some() {
                self.cw_context_menu = None;
            } else if self.dropdown != Dropdown::None {
                self.dropdown = Dropdown::None;
            } else if self.active_input != ActiveInput::None && self.screen.page != Page::Search {
                self.active_input = ActiveInput::None;
            } else if window.is_fullscreen() {
                window.toggle_fullscreen();
            } else if self.screen.page == Page::Details
                && !self.screen.video.is_empty()
                && self
                    .screen
                    .title
                    .as_ref()
                    .is_some_and(|m| !m.videos.is_empty())
            {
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
                "v" => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        let pasted = normalize_pasted_text(&t);
                        if self.active_input == ActiveInput::Search {
                            match classify_search_input(&pasted) {
                                SearchAction::Empty => {}
                                SearchAction::InstallAddon(url) => self.install(url, false),
                                SearchAction::PlayDirectUrl(url) => self.play_direct_url(&url),
                                SearchAction::SearchQuery => self.edit_search(&pasted, cx),
                            }
                            cx.notify();
                        } else if let Some((buf, kind)) = self.active_input_mut()
                            && apply_input_chars(buf, &pasted, kind)
                        {
                            cx.notify();
                        }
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
            match k.key.as_str() {
                "enter" => {
                    match self.active_input {
                        ActiveInput::SyncServerUrl
                        | ActiveInput::SyncEmail
                        | ActiveInput::SyncPassword
                        | ActiveInput::SyncConfirmPassword => self.submit_sync_auth(),
                        ActiveInput::IntroEmail | ActiveInput::IntroPassword => {
                            self.submit_stremio_email_auth();
                        }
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
                        ActiveInput::IntroEmail => ActiveInput::IntroPassword,
                        ActiveInput::IntroPassword => ActiveInput::IntroEmail,
                        other => other,
                    };
                    cx.notify();
                }
                "backspace" => {
                    if let Some((buf, _)) = self.active_input_mut() {
                        buf.pop();
                        cx.notify();
                    }
                }
                "space" => {
                    if let Some((buf, kind)) = self.active_input_mut()
                        && apply_input_chars(buf, " ", kind)
                    {
                        cx.notify();
                    }
                }
                _ if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform => {
                    if let Some(text) = printable_from_keystroke(k)
                        && let Some((buf, kind)) = self.active_input_mut()
                        && apply_input_chars(buf, text, kind)
                    {
                        cx.notify();
                    }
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
        if k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform {
            if k.key.as_str() == "/" && self.modal == Modal::Shortcuts {
                self.close_modal();
                cx.notify();
            } else if k.key.as_str() == "v"
                && let Some(t) = cx.read_from_clipboard().and_then(|c| c.text())
            {
                let pasted = normalize_pasted_text(&t);
                self.clear_active_input_error();
                let is_pin_challenge = self.active_input == ActiveInput::PinChallenge;
                if let Some((buf, kind)) = self.active_input_mut()
                    && apply_input_chars(buf, &pasted, kind)
                {
                    if is_pin_challenge && self.pin_form.current_pin.len() == 4 {
                        self.submit_pin_challenge();
                    }
                    cx.notify();
                }
            }
            return;
        }
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        match k.key.as_str() {
            "tab" => {
                let next = match (&self.modal, self.active_input) {
                    (
                        Modal::PinSetup {
                            mode: PinSetupMode::Set,
                            ..
                        },
                        ActiveInput::PinNew,
                    ) => Some(ActiveInput::PinConfirm),
                    (
                        Modal::PinSetup {
                            mode: PinSetupMode::Set,
                            ..
                        },
                        _,
                    ) => Some(ActiveInput::PinNew),
                    (
                        Modal::PinSetup {
                            mode: PinSetupMode::Change,
                            ..
                        },
                        ActiveInput::PinCurrent,
                    ) => Some(ActiveInput::PinNew),
                    (
                        Modal::PinSetup {
                            mode: PinSetupMode::Change,
                            ..
                        },
                        ActiveInput::PinNew,
                    ) => Some(ActiveInput::PinConfirm),
                    (
                        Modal::PinSetup {
                            mode: PinSetupMode::Change,
                            ..
                        },
                        _,
                    ) => Some(ActiveInput::PinCurrent),
                    (Modal::ChangePassword, ActiveInput::AccountCurrentPassword) => {
                        Some(ActiveInput::AccountNewPassword)
                    }
                    (Modal::ChangePassword, ActiveInput::AccountNewPassword) => {
                        Some(ActiveInput::AccountConfirmPassword)
                    }
                    (Modal::ChangePassword, _) => Some(ActiveInput::AccountCurrentPassword),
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
                    _ => {}
                }
                cx.notify();
            }
            "backspace" => {
                self.clear_active_input_error();
                if let Some((buf, _)) = self.active_input_mut() {
                    buf.pop();
                    cx.notify();
                }
            }
            "space" => {
                self.clear_active_input_error();
                if let Some((buf, kind)) = self.active_input_mut()
                    && apply_input_chars(buf, " ", kind)
                {
                    cx.notify();
                }
            }
            _ => {
                if let Some(text) = printable_from_keystroke(k) {
                    let text = text.to_owned();
                    let is_pin_challenge = self.active_input == ActiveInput::PinChallenge;
                    self.clear_active_input_error();
                    if let Some((buf, kind)) = self.active_input_mut()
                        && apply_input_chars(buf, &text, kind)
                    {
                        if is_pin_challenge && self.pin_form.current_pin.len() == 4 {
                            self.submit_pin_challenge();
                        }
                        cx.notify();
                    }
                }
            }
        }
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.flush_stale_frames(cx);
        self.arm_toast_timer(cx);
        self.sync_spotlight_autoplay(cx);
        self.sync_window_background(window);
        self.sync_video_geometry(window);
        if let Some(url) = self.pending_open_url.take() {
            cx.open_url(&url);
        }
        let scale = self.ui_scale_factor();
        window.set_rem_size(px(BASE_REM_PX * scale));

        if self.profile_lock.is_locked() {
            let toast_text = self
                .toast
                .as_ref()
                .filter(|s| !s.is_empty())
                .or_else(|| (!self.status.is_empty()).then_some(&self.status))
                .cloned();
            let toast = toast_text.map(|msg| {
                div()
                    .id("toast-banner")
                    .absolute()
                    .bottom(sp(22.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(components::toast_banner_pill(
                        "toast-pill",
                        msg,
                        cx,
                        |s, _| s.dismiss_toast(),
                    ))
            });
            return div()
                .id("lock-gate-root")
                .relative()
                .size_full()
                .bg(page_bg())
                .text_color(ca(FG_PRIMARY))
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key))
                .child(self.render_profile_lock_gate(cx))
                .children(toast);
        }

        if self.is_in_player() {
            let root = div()
                .id("player-root")
                .size_full()
                .text_color(ca(FG_PRIMARY))
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key))
                .on_mouse_down(
                    MouseButton::Navigate(NavigationDirection::Back),
                    cx.listener(|s, _, _, cx| {
                        if s.handle_nav_direction(NavigationDirection::Back) {
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Navigate(NavigationDirection::Forward),
                    cx.listener(|s, _, _, cx| {
                        if s.handle_nav_direction(NavigationDirection::Forward) {
                            cx.notify();
                        }
                    }),
                );
            let root = if self.native_video_ready {
                root
            } else {
                root.bg(c(PURE_BLACK))
            };
            return root.child(self.render_player(window, cx));
        }

        let page = self.screen.page;
        let vw = window.viewport_size().width;
        let standard = self.data.nav_style == NavStyle::Standard;
        let full_bleed = matches!(page, Page::Details | Page::UserProfiles | Page::Intro);
        let side_offset = if standard && !full_bleed { 84.0 } else { 0.0 };
        let content_width = (f32::from(vw) / scale - side_offset).max(0.0);
        let hero_width = content_width.max(320.0);
        let board_grid = GridLayout::compute(content_width - 64.0, 162.0, 16.0, 2, 24, 110.0);
        let board_cw = GridLayout::compute(content_width - 64.0, 288.0, 14.0, 1, 16, 200.0);
        let library_grid = GridLayout::compute(content_width - 56.0, 162.0, 16.0, 2, 24, 110.0);
        let library_cw = GridLayout::compute(content_width - 56.0, 288.0, 14.0, 1, 16, 200.0);
        let discover_grid =
            GridLayout::compute(content_width - 380.0 - 48.0, 152.0, 16.0, 2, 24, 110.0);

        let body = match page {
            Page::Board => self.render_board(
                board_grid.cols,
                board_grid.card_width,
                board_cw.cols,
                board_cw.card_width,
                hero_width,
                cx,
            ),
            Page::Discover => self.render_discover(discover_grid, cx),
            Page::Library => self.render_library(false, library_grid, cx),
            Page::ContinueWatching => self.render_library(true, library_cw, cx),
            Page::Calendar => self.render_calendar(cx),
            Page::Addons => self.render_addons(cx),
            Page::Settings => self.render_settings(cx),
            Page::Search => self.render_search(board_grid, cx),
            Page::Details => self.render_details(cx),
            Page::Downloads => self.render_downloads(cx),
            Page::UserProfiles => self.render_user_profiles(cx),
            Page::Intro => self.render_intro(cx),
        };

        let top_pad = if bleeds_under_top_nav(page, self.data.show_spotlight) {
            sp(0.)
        } else {
            sp(TOP_NAV_INSET)
        };

        let main_area = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .pt(top_pad)
            .child(body);

        let ext_bar = if self.data.external_player
            && let Some(e) = &self.playing
        {
            let paused = self.playback_state.paused;
            let left_inset = if standard && !full_bleed { 100. } else { 24. };
            Some(
                div()
                    .id("ext-mpv-bar")
                    .absolute()
                    .bottom(sp(16.))
                    .left(sp(left_inset))
                    .right(sp(24.))
                    .px(sp(18.))
                    .py(sp(12.))
                    .rounded(sp(14.))
                    .bg(glass_modal_bg())
                    .border_1()
                    .border_color(c(ACCENT))
                    .shadow(glass_shadow_lg())
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(12.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        components::row()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(12.))
                            .child(icons::icon(
                                if paused { icons::PAUSE } else { icons::PLAY },
                                16.,
                                if paused { ch(WARNING) } else { ch(ACTION) },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!(
                                        "{}: {} · {} / {}",
                                        if paused {
                                            "Paused in external mpv"
                                        } else {
                                            "Playing in external mpv"
                                        },
                                        e.meta.name,
                                        components::clock(e.position),
                                        components::clock(e.duration)
                                    )),
                            ),
                    )
                    .child(
                        components::row()
                            .flex_shrink_0()
                            .gap(sp(8.))
                            .child(
                                components::surface_pill_btn(
                                    "ext-pause",
                                    None,
                                    if paused { "Resume" } else { "Pause" },
                                    cx,
                                    |s, _| s.send_control(Control::Pause),
                                )
                                .tip(if paused {
                                    "Resume playback in external mpv"
                                } else {
                                    "Pause playback in external mpv"
                                }),
                            )
                            .child(
                                components::surface_pill_btn(
                                    "ext-stop",
                                    None,
                                    "Stop",
                                    cx,
                                    |s, _| s.stop_playback(),
                                )
                                .tip("Stop external mpv playback"),
                            ),
                    ),
            )
        } else {
            None
        };

        let update_bottom = if ext_bar.is_some() { 92. } else { 22. };
        let update_banner = self.update_watch.banner_visible().then(|| {
            div()
                .id("update-banner-wrap")
                .absolute()
                .bottom(sp(update_bottom))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("update-banner")
                        .max_w(sp(560.))
                        .pl(sp(16.))
                        .pr(sp(10.))
                        .py(sp(9.))
                        .rounded_full()
                        .bg(glass_modal_bg())
                        .border_1()
                        .border_color(c(ACCENT))
                        .shadow(glass_shadow_lg())
                        .occlude()
                        .flex()
                        .items_center()
                        .gap(sp(12.))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(icons::icon(icons::REFRESH, 16., ch(ACCENT)))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child("New changes installed · Restart to apply"),
                        )
                        .child(
                            div()
                                .id("update-restart-btn")
                                .h(sp(32.))
                                .px(sp(14.))
                                .rounded_full()
                                .bg(c(ACCENT))
                                .hover(|s| s.bg(c(ACCENT_HOVER)))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cha(FG_PRIMARY))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(sp(6.))
                                .cursor_pointer()
                                .child(icons::icon(icons::REFRESH, 13., cha(FG_PRIMARY)))
                                .child("Restart")
                                .on_click(cx.listener(|s, _, window, cx| {
                                    cx.stop_propagation();
                                    s.restart_for_update(window, cx);
                                }))
                                .tip("Restart Lumenfin to apply the installed update"),
                        )
                        .child(
                            div()
                                .id("update-dismiss-btn")
                                .size(sp(28.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                                .child(icons::icon(icons::CLOSE, 14., cha(FG_SECONDARY)))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    cx.stop_propagation();
                                    if s.dismiss_update_banner() {
                                        cx.notify();
                                    }
                                }))
                                .tip("Dismiss until the next update"),
                        ),
                )
        });

        let toast_bottom = 22.
            + if ext_bar.is_some() { 70. } else { 0. }
            + if update_banner.is_some() { 64. } else { 0. };
        let toast_text = self
            .toast
            .as_ref()
            .filter(|s| !s.is_empty())
            .or_else(|| (!self.status.is_empty()).then_some(&self.status))
            .cloned();
        let toast = toast_text.map(|msg| {
            div()
                .id("toast-banner")
                .absolute()
                .bottom(sp(toast_bottom))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(components::toast_banner_pill(
                    "toast-pill",
                    msg,
                    cx,
                    |s, _| s.dismiss_toast(),
                ))
        });

        let modal = self.render_modal(cx);

        div()
            .id("root")
            .relative()
            .size_full()
            .bg(page_bg())
            .text_color(ca(FG_PRIMARY))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, _, _, cx| {
                    if s.cw_context_menu.is_some() {
                        s.cw_context_menu = None;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|s, _, _, cx| {
                    if s.handle_nav_direction(NavigationDirection::Back) {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|s, _, _, cx| {
                    if s.handle_nav_direction(NavigationDirection::Forward) {
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.record_profile_activity();
                let mut changed = false;
                if s.cw_context_menu.is_some() {
                    s.cw_context_menu = None;
                    changed = true;
                }
                if s.dropdown != Dropdown::None {
                    s.dropdown = Dropdown::None;
                    changed = true;
                }
                if s.modal == Modal::None
                    && s.active_input != ActiveInput::None
                    && s.screen.page != Page::Search
                {
                    s.active_input = ActiveInput::None;
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            }))
            .child(
                div()
                    .size_full()
                    .flex()
                    .when(standard && !full_bleed, |d| {
                        d.child(self.render_standard_side_rail(cx))
                    })
                    .child(main_area),
            )
            .child(self.render_nav_chrome(window, cx))
            .children(ext_bar)
            .children(self.render_pip_overlay(cx))
            .when(self.dev_launch, |root| {
                root.child(
                    div()
                        .absolute()
                        .bottom(sp(8.))
                        .right(sp(12.))
                        .px(sp(8.))
                        .py(sp(3.))
                        .rounded(sp(6.))
                        .bg(c(NOTICE))
                        .text_color(c(NOTICE_FG))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .child("DEV"),
                )
            })
            .children(update_banner)
            .children(toast)
            .children(self.render_cw_context_menu(window, cx))
            .children(modal)
    }
}

#[cfg(test)]
mod tests {
    use super::{GridLayout, InputKind, apply_input_chars, nav_direction_from_keystroke};
    use gpui::{Keystroke, Modifiers, NavigationDirection};

    #[test]
    fn grid_layout_fills_available_width_without_right_gap_or_overflow() {
        let presets = [
            (162.0, 16.0, 2, 24, 110.0),
            (288.0, 14.0, 1, 16, 200.0),
            (152.0, 16.0, 2, 24, 110.0),
        ];
        for (target, gap, min_cols, max_cols, min_card) in presets {
            for vw in (640..=3840).step_by(17) {
                let avail = vw as f32;
                let layout = GridLayout::compute(avail, target, gap, min_cols, max_cols, min_card);
                assert!(layout.cols >= min_cols && layout.cols <= max_cols);
                assert!(layout.card_width >= min_card);
                let row_span =
                    layout.cols as f32 * layout.card_width + (layout.cols - 1) as f32 * gap;
                assert!(
                    (avail - row_span).abs() <= 0.05,
                    "row mismatch for avail={avail}: span={row_span} cols={} w={}",
                    layout.cols,
                    layout.card_width
                );
            }
        }
    }

    #[test]
    fn grid_layout_library_1280_and_2560_scaled_130_compute_exact_tracks() {
        let g1280 = GridLayout::compute(1280.0 - 56.0, 162.0, 16.0, 2, 24, 110.0);
        assert_eq!(g1280.cols, 7);
        let span1280 = g1280.cols as f32 * g1280.card_width + (g1280.cols - 1) as f32 * 16.0;
        assert!(((1280.0 - 56.0) - span1280).abs() < 0.01);

        let avail_2560_130 = 2560.0 / 1.3 - 56.0;
        let g2560 = GridLayout::compute(avail_2560_130, 162.0, 16.0, 2, 24, 110.0);
        assert_eq!(g2560.cols, 11);
        let span2560 = g2560.cols as f32 * g2560.card_width + (g2560.cols - 1) as f32 * 16.0;
        assert!((avail_2560_130 - span2560).abs() < 0.01);
    }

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
