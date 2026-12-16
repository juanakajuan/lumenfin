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
pub mod theme;

use crate::{
    ActiveInput, Dropdown, Modal, Page, PlayerMenu, SearchAction, Session, classify_search_input,
    player::Control,
    store::{NavStyle, PLAYBACK_SPEED_MAX, PLAYBACK_SPEED_MIN, SUB_SIZE_STEP},
};
use components::TooltipExt;
use gpui::{prelude::*, *};
use theme::*;

const TOP_NAV_INSET: f32 = 76.0;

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

impl Session {
    pub fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;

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

        if self.playing.is_some() && !self.data.external_player {
            if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
                return;
            }
            let seek_secs = self.data.seek_seconds as f64;
            let mut stopping = false;
            match k.key.as_str() {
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
                "q" => {
                    self.stop_playback();
                    stopping = true;
                }
                "f" => window.toggle_fullscreen(),
                "escape" => {
                    if self.player_menu != PlayerMenu::None {
                        self.player_menu = PlayerMenu::None;
                    } else if self.player_stats_open {
                        self.player_stats_open = false;
                    } else if window.is_fullscreen() {
                        window.toggle_fullscreen();
                    } else {
                        self.stop_playback();
                        stopping = true;
                    }
                }
                "d" => {
                    self.player_stats_open = !self.player_stats_open;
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

        if k.key.as_str() == "escape" {
            if self.dropdown != Dropdown::None {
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
                        match self.active_input {
                            ActiveInput::Search => match classify_search_input(&pasted) {
                                SearchAction::Empty => {}
                                SearchAction::InstallAddon(url) => self.install(url, false),
                                SearchAction::PlayDirectUrl(url) => self.play_direct_url(&url),
                                SearchAction::SearchQuery => self.edit_search(&pasted, cx),
                            },
                            ActiveInput::EpisodeSearch => {
                                self.screen.episode_search.push_str(&pasted)
                            }
                            ActiveInput::AddonsSearch => {
                                self.screen.addons_filter.push_str(&pasted)
                            }
                            ActiveInput::SettingsSearch => {
                                self.screen.settings_search.push_str(&pasted)
                            }
                            ActiveInput::SyncServerUrl => self.sync_server_input.push_str(&pasted),
                            ActiveInput::SyncEmail => self.sync_email_input.push_str(&pasted),
                            ActiveInput::SyncPassword => self.sync_password_input.push_str(&pasted),
                            ActiveInput::SyncConfirmPassword => {
                                self.sync_confirm_password_input.push_str(&pasted)
                            }
                            ActiveInput::DiscordClientId => {
                                self.discord_client_id_input.push_str(&pasted)
                            }
                            ActiveInput::AddAddonUrl | ActiveInput::None => {}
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
                "backspace" => {
                    match self.active_input {
                        ActiveInput::EpisodeSearch => {
                            self.screen.episode_search.pop();
                        }
                        ActiveInput::AddonsSearch => {
                            self.screen.addons_filter.pop();
                        }
                        ActiveInput::SettingsSearch => {
                            self.screen.settings_search.pop();
                        }
                        ActiveInput::SyncServerUrl => {
                            self.sync_server_input.pop();
                        }
                        ActiveInput::SyncEmail => {
                            self.sync_email_input.pop();
                        }
                        ActiveInput::SyncPassword => {
                            self.sync_password_input.pop();
                        }
                        ActiveInput::SyncConfirmPassword => {
                            self.sync_confirm_password_input.pop();
                        }
                        ActiveInput::DiscordClientId => {
                            self.discord_client_id_input.pop();
                        }
                        ActiveInput::Search | ActiveInput::AddAddonUrl | ActiveInput::None => {}
                    }
                    cx.notify();
                }
                "space" => {
                    match self.active_input {
                        ActiveInput::EpisodeSearch => self.screen.episode_search.push(' '),
                        ActiveInput::AddonsSearch => self.screen.addons_filter.push(' '),
                        ActiveInput::SettingsSearch => self.screen.settings_search.push(' '),
                        ActiveInput::SyncPassword => self.sync_password_input.push(' '),
                        ActiveInput::SyncConfirmPassword => {
                            self.sync_confirm_password_input.push(' ')
                        }
                        ActiveInput::SyncServerUrl
                        | ActiveInput::SyncEmail
                        | ActiveInput::DiscordClientId
                        | ActiveInput::Search
                        | ActiveInput::AddAddonUrl
                        | ActiveInput::None => {}
                    }
                    cx.notify();
                }
                _ if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform => {
                    if let Some(t) = &k.key_char
                        && !t.chars().any(char::is_control)
                    {
                        match self.active_input {
                            ActiveInput::EpisodeSearch => self.screen.episode_search.push_str(t),
                            ActiveInput::AddonsSearch => self.screen.addons_filter.push_str(t),
                            ActiveInput::SettingsSearch => self.screen.settings_search.push_str(t),
                            ActiveInput::SyncServerUrl => self.sync_server_input.push_str(t),
                            ActiveInput::SyncEmail => self.sync_email_input.push_str(t),
                            ActiveInput::SyncPassword => self.sync_password_input.push_str(t),
                            ActiveInput::SyncConfirmPassword => {
                                self.sync_confirm_password_input.push_str(t)
                            }
                            ActiveInput::DiscordClientId => {
                                self.discord_client_id_input.push_str(t)
                            }
                            ActiveInput::Search | ActiveInput::AddAddonUrl | ActiveInput::None => {}
                        }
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
                "f" => window.toggle_fullscreen(),
                "backspace" => self.previous(),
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
                && self.modal == Modal::AddAddon
                && self.active_input == ActiveInput::AddAddonUrl
                && let Some(t) = cx.read_from_clipboard().and_then(|c| c.text())
            {
                let pasted = normalize_pasted_text(&t);
                self.addon_url_input.push_str(&pasted);
                cx.notify();
            }
            return;
        }
        if self.modal == Modal::AddAddon && self.active_input == ActiveInput::AddAddonUrl {
            match k.key.as_str() {
                "enter" => {
                    if !self.installing && !self.addon_url_input.trim().is_empty() {
                        let url = self.addon_url_input.clone();
                        self.install(url, false);
                        self.close_modal();
                        cx.notify();
                    }
                }
                "backspace" => {
                    self.addon_url_input.pop();
                    cx.notify();
                }
                "space" => {
                    self.addon_url_input.push(' ');
                    cx.notify();
                }
                _ if !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform => {
                    if let Some(t) = &k.key_char
                        && !t.chars().any(char::is_control)
                    {
                        self.addon_url_input.push_str(t);
                        cx.notify();
                    }
                }
                _ => {}
            }
        }
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.flush_stale_frames(cx);
        self.arm_toast_timer(cx);
        let scale = self.ui_scale_factor();
        window.set_rem_size(px(BASE_REM_PX * scale));

        if self.playing.is_some() && !self.data.external_player {
            return div()
                .id("player-root")
                .size_full()
                .bg(c(PURE_BLACK))
                .text_color(ca(FG_PRIMARY))
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key))
                .child(self.render_player(window, cx));
        }

        let page = self.screen.page;
        let vw = window.viewport_size().width;
        let standard = self.data.nav_style == NavStyle::Standard;
        let full_bleed = matches!(page, Page::Details | Page::UserProfiles | Page::Intro);
        let side_offset = if standard && !full_bleed { 84.0 } else { 0.0 };
        let avail = (f32::from(vw) / scale - side_offset - 64.0).max(0.0);
        let cols = (((avail + 16.0) / 178.0).round() as usize).clamp(2, 24);
        let cw_cols = (((avail + 14.0) / 302.0).round() as usize).clamp(1, 16);
        let row_avail = (avail - 1.0).max(0.0);
        let card_width =
            ((row_avail - (cols.saturating_sub(1) as f32) * 16.0) / (cols as f32)).max(110.0);
        let cw_width =
            ((row_avail - (cw_cols.saturating_sub(1) as f32) * 14.0) / (cw_cols as f32)).max(200.0);

        let body = match page {
            Page::Board => self.render_board(cols, card_width, cw_cols, cw_width, cx),
            Page::Discover => self.render_discover(cols, cx),
            Page::Library => self.render_library(false, cx),
            Page::ContinueWatching => self.render_library(true, cx),
            Page::Calendar => self.render_calendar(cx),
            Page::Addons => self.render_addons(cx),
            Page::Settings => self.render_settings(cx),
            Page::Search => self.render_search(cols, cx),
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

        let toast_bottom = if ext_bar.is_some() { 92. } else { 22. };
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
            .on_click(cx.listener(|s, _, _, cx| {
                let mut changed = false;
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
            .children(toast)
            .children(modal)
    }
}
