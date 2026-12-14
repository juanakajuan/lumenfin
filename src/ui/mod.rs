pub mod addons_settings;
pub mod board;
pub mod components;
pub mod details;
pub mod discover_library;
pub mod icons;
pub mod modals;
pub mod nav;
pub mod player;
pub mod theme;

use crate::{
    ActiveInput, Dropdown, Modal, Page, PlayerMenu, Session, player::Control, store::NavStyle,
};
use gpui::{prelude::*, *};
use theme::*;

impl Session {
    pub fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;

        // Global UI zoom shortcuts (Ctrl + +/-/0, including = and numpad add/subtract).
        if k.modifiers.control && !k.modifiers.alt {
            match k.key.as_str() {
                "+" | "=" | "add" => {
                    self.zoom_in();
                    window.set_rem_size(px(16.0 * self.ui_scale_factor()));
                    cx.notify();
                    return;
                }
                "-" | "_" | "subtract" => {
                    self.zoom_out();
                    window.set_rem_size(px(16.0 * self.ui_scale_factor()));
                    cx.notify();
                    return;
                }
                "0" => {
                    self.zoom_reset();
                    window.set_rem_size(px(16.0 * self.ui_scale_factor()));
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Player keyboard controls (matching Stremio Desktop shortcuts + D for Debug/Stats).
        if self.playing.is_some() && !self.data.external_player {
            let seek_secs = self.data.seek_seconds as f64;
            match k.key.as_str() {
                "space" => self.send_control(Control::Pause),
                "left" => self.send_control(Control::SeekRelative(if k.modifiers.shift {
                    -(seek_secs / 2.0).max(3.0)
                } else {
                    -seek_secs
                })),
                "right" => self.send_control(Control::SeekRelative(if k.modifiers.shift {
                    (seek_secs / 2.0).max(3.0)
                } else {
                    seek_secs
                })),
                "up" => self.send_control(Control::Louder),
                "down" => self.send_control(Control::Quieter),
                "m" => self.send_control(Control::ToggleMute),
                "q" => self.send_control(Control::Stop),
                "f" => window.toggle_fullscreen(),
                "escape" => {
                    if self.player_menu != PlayerMenu::None {
                        self.player_menu = PlayerMenu::None;
                    } else if window.is_fullscreen() {
                        window.toggle_fullscreen();
                    } else {
                        self.send_control(Control::Stop);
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
                    self.player_menu = if self.player_menu == PlayerMenu::SideDrawer {
                        PlayerMenu::None
                    } else {
                        PlayerMenu::SideDrawer
                    };
                }
                "j" | "c" => self.send_control(Control::Subtitle),
                "g" => self.send_control(Control::AddSubDelay(-0.25)),
                "h" => self.send_control(Control::AddSubDelay(0.25)),
                "[" => self.send_control(Control::SetSpeed(
                    (self.playback_state.speed - 0.25).max(0.25),
                )),
                "]" => self.send_control(Control::SetSpeed(
                    (self.playback_state.speed + 0.25).min(4.0),
                )),
                "-" => self.send_control(Control::AddSubScale(-0.1)),
                "=" => self.send_control(Control::AddSubScale(0.1)),
                _ => return,
            }
            cx.notify();
            return;
        }

        // Escape closes modal -> dropdown -> active input -> navigates back.
        if k.key.as_str() == "escape" {
            if self.modal != Modal::None {
                self.close_modal();
            } else if self.dropdown != Dropdown::None {
                self.dropdown = Dropdown::None;
            } else if self.active_input != ActiveInput::None && self.screen.page != Page::Search {
                self.active_input = ActiveInput::None;
            } else if self.screen.page == Page::Details
                && !self.screen.video.is_empty()
                && self
                    .screen
                    .title
                    .as_ref()
                    .is_some_and(|m| !m.videos.is_empty())
            {
                self.screen.video.clear();
                self.screen.sources.clear();
            } else {
                self.previous();
            }
            cx.notify();
            return;
        }

        // Global Ctrl shortcuts
        if k.modifiers.control {
            match k.key.as_str() {
                "k" => {
                    self.open_search();
                    cx.notify();
                    return;
                }
                "/" => {
                    self.modal = if self.modal == Modal::Shortcuts {
                        Modal::None
                    } else {
                        Modal::Shortcuts
                    };
                    cx.notify();
                    return;
                }
                "v" => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        let pasted = t.trim();
                        match self.active_input {
                            ActiveInput::Search => {
                                if pasted.starts_with("http://")
                                    || pasted.starts_with("https://")
                                    || pasted.starts_with("magnet:")
                                    || pasted.starts_with("stremio://")
                                {
                                    if pasted.ends_with("/manifest.json") {
                                        self.install(pasted.to_owned(), false);
                                    } else {
                                        self.play_direct_url(pasted);
                                    }
                                } else {
                                    self.input.push_str(pasted);
                                }
                            }
                            ActiveInput::AddAddonUrl => self.addon_url_input.push_str(pasted),
                            ActiveInput::EpisodeSearch => {
                                self.screen.episode_search.push_str(pasted)
                            }
                            ActiveInput::AddonsSearch => self.screen.addons_filter.push_str(pasted),
                            ActiveInput::SettingsSearch => {
                                self.screen.settings_search.push_str(pasted)
                            }
                            ActiveInput::None => {}
                        }
                        cx.notify();
                    }
                    return;
                }
                _ => {}
            }
        }

        // Active text input handling
        if self.active_input != ActiveInput::None {
            match k.key.as_str() {
                "enter" => {
                    match self.active_input {
                        ActiveInput::Search => {
                            self.dropdown = Dropdown::None;
                            self.search();
                        }
                        ActiveInput::AddAddonUrl => {
                            let url = self.addon_url_input.clone();
                            if !url.trim().is_empty() {
                                self.install(url, false);
                                self.close_modal();
                            }
                        }
                        _ => {}
                    }
                    cx.notify();
                    return;
                }
                "backspace" => {
                    match self.active_input {
                        ActiveInput::Search => {
                            self.input.pop();
                        }
                        ActiveInput::AddAddonUrl => {
                            self.addon_url_input.pop();
                        }
                        ActiveInput::EpisodeSearch => {
                            self.screen.episode_search.pop();
                        }
                        ActiveInput::AddonsSearch => {
                            self.screen.addons_filter.pop();
                        }
                        ActiveInput::SettingsSearch => {
                            self.screen.settings_search.pop();
                        }
                        ActiveInput::None => {}
                    }
                    cx.notify();
                    return;
                }
                "space" => {
                    match self.active_input {
                        ActiveInput::Search => self.input.push(' '),
                        ActiveInput::AddAddonUrl => self.addon_url_input.push(' '),
                        ActiveInput::EpisodeSearch => self.screen.episode_search.push(' '),
                        ActiveInput::AddonsSearch => self.screen.addons_filter.push(' '),
                        ActiveInput::SettingsSearch => self.screen.settings_search.push(' '),
                        ActiveInput::None => {}
                    }
                    cx.notify();
                    return;
                }
                _ if !k.modifiers.control && !k.modifiers.alt => {
                    if let Some(t) = &k.key_char {
                        match self.active_input {
                            ActiveInput::Search => self.input.push_str(t),
                            ActiveInput::AddAddonUrl => self.addon_url_input.push_str(t),
                            ActiveInput::EpisodeSearch => self.screen.episode_search.push_str(t),
                            ActiveInput::AddonsSearch => self.screen.addons_filter.push_str(t),
                            ActiveInput::SettingsSearch => self.screen.settings_search.push_str(t),
                            ActiveInput::None => {}
                        }
                        cx.notify();
                        return;
                    }
                }
                _ => return,
            }
        }

        // Global single-key Stremio navigation shortcuts (when not typing in an input)
        if !k.modifiers.control && !k.modifiers.alt {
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
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = self.ui_scale_factor();
        window.set_rem_size(px(16.0 * scale));

        // Fullscreen embedded player owns the entire viewport (exact Stremio Player route).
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
        let cols = (1usize..=12)
            .take_while(|n| {
                px((side_offset + 64. + f32::from(u16::try_from(*n).unwrap_or(10)) * 180.) * scale)
                    <= vw
            })
            .count()
            .max(2);

        let body = match page {
            Page::Board => self.render_board(cols, cx),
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

        // Top inset leaves room for the floating/standard top nav (except Board spotlight & Details which bleed underneath).
        let top_pad = if page == Page::Details || (page == Page::Board && self.data.show_spotlight)
        {
            sp(0.)
        } else {
            sp(76.)
        };

        let main_area = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .pt(top_pad)
            .child(body);

        // External mpv active playback bar (when "Use external mpv" is enabled)
        let ext_bar = if self.data.external_player
            && let Some(e) = &self.playing
        {
            Some(
                div()
                    .absolute()
                    .bottom(sp(16.))
                    .left(sp(100.))
                    .right(sp(24.))
                    .px(sp(18.))
                    .py(sp(12.))
                    .rounded(sp(14.))
                    .bg(c(MODAL_BG))
                    .border_1()
                    .border_color(c(ACCENT))
                    .shadow_lg()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        components::row()
                            .gap(sp(12.))
                            .child(icons::icon(icons::PLAY, 16., ch(ACTION)))
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                                format!(
                                    "Playing in external mpv: {} · {} / {}",
                                    e.meta.name,
                                    components::clock(e.position),
                                    components::clock(e.duration)
                                ),
                            )),
                    )
                    .child(
                        components::row()
                            .gap(sp(8.))
                            .child(components::surface_pill_btn(
                                "ext-pause",
                                None,
                                "Play / Pause",
                                cx,
                                |s, _| s.send_control(Control::Pause),
                            ))
                            .child(components::surface_pill_btn(
                                "ext-stop",
                                None,
                                "Stop",
                                cx,
                                |s, _| s.send_control(Control::Stop),
                            )),
                    ),
            )
        } else {
            None
        };

        // Floating toast (status or notice)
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
                .child(
                    div()
                        .id("toast-pill")
                        .px(sp(18.))
                        .py(sp(10.))
                        .rounded_full()
                        .bg(c(MODAL_BG))
                        .border_1()
                        .border_color(ca(BORDER_MEDIUM))
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .gap(sp(10.))
                        .cursor_pointer()
                        .child(div().size(sp(8.)).rounded_full().bg(c(ACCENT)))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_PRIMARY))
                                .child(msg),
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.toast = None;
                            s.status.clear();
                            cx.notify();
                        })),
                )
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
                if s.dropdown != Dropdown::None {
                    s.dropdown = Dropdown::None;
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
            .children(toast)
            .children(modal)
    }
}
