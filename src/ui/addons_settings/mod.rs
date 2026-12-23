mod account;
mod addons;
mod device;
mod interface;
mod player;
mod widgets;

use crate::{
    ActiveInput, Session, SettingsSection,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};
use widgets::{InlineSearchBox, inline_search_box, settings_group};

pub(super) struct SettingsSearchItem {
    pub(super) title: &'static str,
    pub(super) subtitle: &'static str,
    keywords: &'static str,
    pub(super) section: SettingsSection,
}

impl SettingsSearchItem {
    const fn new(
        title: &'static str,
        subtitle: &'static str,
        keywords: &'static str,
        section: SettingsSection,
    ) -> Self {
        Self {
            title,
            subtitle,
            keywords,
            section,
        }
    }
}

const SETTINGS_SEARCH_INDEX: &[SettingsSearchItem] = &[
    SettingsSearchItem::new(
        "Lumenfin Account & Sync",
        "Sign in, sync watch progress, change password, manage sessions, export or delete account",
        "account login sign in link sync import export unlink password security sessions active devices delete clear history",
        SettingsSection::Account,
    ),
    SettingsSearchItem::new(
        "Interface Language",
        "Display language for menus and labels",
        "language locale english interface",
        SettingsSection::Interface,
    ),
    SettingsSearchItem::new(
        "Theme",
        "Monochrome dark theme and theme previews",
        "theme color monochrome blueberry night ocean lime vulcano paper dark",
        SettingsSection::Interface,
    ),
    SettingsSearchItem::new(
        "UI Scale",
        "Interface zoom scale percentage",
        "scale zoom dpi size 75 100 125 150 175",
        SettingsSection::Interface,
    ),
    SettingsSearchItem::new(
        "Navigation Style",
        "Switch between Minimalistic floating pill bar and Standard side rail",
        "navigation style minimalistic standard sidebar floating pill bar layout",
        SettingsSection::Interface,
    ),
    SettingsSearchItem::new(
        "Show Spotlight",
        "Toggle featured hero banner on Board",
        "board spotlight hero banner featured",
        SettingsSection::Interface,
    ),
    SettingsSearchItem::new(
        "Blur unwatched episode images",
        "Hide episode thumbnail spoilers until watched",
        "blur spoiler unwatched episodes thumbnails",
        SettingsSection::Interface,
    ),
    SettingsSearchItem::new(
        "Subtitles & Default Language",
        "Default subtitle/audio language and subtitle appearance",
        "subtitles language english spanish french german japanese portuguese size text color bold ass captions",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Secondary Subtitle Language",
        "Fallback subtitle language when primary is unavailable",
        "secondary subtitle language fallback captions",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Vertical Position",
        "Distance of subtitles from the bottom edge of the video",
        "vertical position subtitle offset bottom margin height",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Subtitle Background Color",
        "Backdrop box behind subtitle text",
        "subtitle background color backdrop box opacity",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Subtitle Outline Color",
        "Border stroke around subtitle glyphs",
        "subtitle outline color border stroke",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Audio Tracks",
        "Default and secondary audio language",
        "audio track language sound",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Volume Leveling",
        "Balance loud action scenes and quiet dialogue with dynamic compression",
        "audio volume leveling compression dynamic range night mode dialogue loud quiet",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Seek Time Duration",
        "Set arrow-key seek step (5s to 30s)",
        "seek skip forward backward duration 5s 10s 15s 20s 30s controls",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Default Playback Speed",
        "Initial playback rate applied when starting videos",
        "default playback speed rate 0.5x 0.75x 1x 1.25x 1.5x 1.75x 2x 2.5x fast slow",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Show Clock in Player",
        "Display current wall-clock time in player HUD",
        "clock time hud player overlay",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Debug & Frame-Drop Overlay",
        "Show FPS and frame-drop diagnostics by default (press D)",
        "debug stats fps frame drop overlay diagnostics",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Skip Intro & Recap",
        "Highlight intros and recaps on the timeline and show a skip button",
        "skip intro recap segments opening timeline highlight",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Auto-Play Next Episode",
        "Automatically advance to the next episode",
        "autoplay auto play next episode binge",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Next Video Popup Duration",
        "How early the Up Next overlay appears before credits end",
        "next video popup duration up next countdown overlay autoplay credits",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Use Separate External mpv Window",
        "Launch standalone mpv with native GPU video output",
        "external player mpv window gpu hwdec embedded lumenfin-video",
        SettingsSection::Player,
    ),
    SettingsSearchItem::new(
        "Audio Channels",
        "Choose auto, stereo, 5.1, or 7.1 surround sound output",
        "device playback audio channels surround sound stereo 5.1 7.1",
        SettingsSection::Device,
    ),
    SettingsSearchItem::new(
        "Hardware-Accelerated Decoding",
        "Select automatic, software, VA-API, or NVDEC video decoding",
        "device playback hardware-accelerated decoding hwdec vaapi nvdec cpu lumenfin-video",
        SettingsSection::Device,
    ),
    SettingsSearchItem::new(
        "Pause on Minimize",
        "Pause embedded playback automatically when the window is minimized or hidden",
        "device playback pause minimize hidden window",
        SettingsSection::Device,
    ),
    SettingsSearchItem::new(
        "Custom MPV Config",
        "Load custom mpv.conf parameters on next playback",
        "device playback custom mpv config mpv.conf include",
        SettingsSection::Device,
    ),
    SettingsSearchItem::new(
        "Discord Rich Presence",
        "Show Lumenfin with your current title, episode, progress, and IMDb link on Discord",
        "desktop app discord rich presence rpc status activity watching client application id",
        SettingsSection::Device,
    ),
    SettingsSearchItem::new(
        "Streaming Server",
        "Built-in Rust BitTorrent engine status, cache size, and torrent profile",
        "streaming server rust engine bittorrent p2p torrent clear cache disk cache caching size profile peers online offline reload",
        SettingsSection::Streaming,
    ),
    SettingsSearchItem::new(
        "Manage Profiles",
        "Create profiles, switch profiles, set PIN lock, lock timeout, clone add-ons",
        "profiles pin lock timeout clone addons add-ons household switch edit delete",
        SettingsSection::ManageProfiles,
    ),
    SettingsSearchItem::new(
        "Keyboard Shortcuts",
        "General navigation and video player hotkeys",
        "shortcuts hotkeys keyboard keys space fullscreen seek",
        SettingsSection::Shortcuts,
    ),
    SettingsSearchItem::new(
        "Help & About Lumenfin",
        "Version info, renderer details, diagnostics, and third-party legal notices",
        "help about version support renderer copy details diagnostics legal terms privacy",
        SettingsSection::Help,
    ),
];

pub(super) fn settings_search_matches(query: &str) -> Vec<&'static SettingsSearchItem> {
    let tokens: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    SETTINGS_SEARCH_INDEX
        .iter()
        .filter(|item| {
            let haystack = format!(
                "{} {} {} {}",
                item.title.to_lowercase(),
                item.subtitle.to_lowercase(),
                item.keywords.to_lowercase(),
                item.section.label().to_lowercase(),
            );
            tokens.iter().all(|token| haystack.contains(token.as_str()))
        })
        .collect()
}

impl Session {
    pub fn render_settings(&mut self, cx: &Context<Self>) -> Div {
        let section = self.screen.settings_section;
        let search_raw = self.screen.settings_search.clone();
        let search_trimmed = search_raw.trim().to_owned();
        let search_focused = self.active_input == ActiveInput::SettingsSearch;
        let sync_email = self.data.sync_account.as_ref().map(|a| a.email.clone());
        let active_profile = self.data.active_profile();
        let sidebar_account_title = active_profile.name.clone();
        let sidebar_account_color = active_profile.avatar_color;
        let sidebar_account_has_pin = active_profile.has_pin();
        let sidebar_account_sub =
            sync_email.unwrap_or_else(|| "Local profile · Sign in".to_owned());

        let account_selected = section == SettingsSection::Account && search_trimmed.is_empty();
        let account_row = div()
            .id("settings-account-row")
            .w_full()
            .min_h(sp(60.))
            .px(sp(12.))
            .py(sp(10.))
            .rounded_full()
            .bg(ca(if account_selected {
                SURFACE_HOVER
            } else {
                TRANSPARENT
            }))
            .flex()
            .items_center()
            .gap(sp(12.))
            .cursor_pointer()
            .hover(move |s| {
                s.bg(ca(if account_selected {
                    SURFACE_HOVER
                } else {
                    SURFACE
                }))
            })
            .child(profile_avatar_circle(
                sidebar_account_color,
                38.,
                18.,
                sidebar_account_has_pin,
                true,
            ))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(sidebar_account_title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(ca(FG_TERTIARY))
                            .child(sidebar_account_sub),
                    ),
            )
            .child(icons::icon(icons::CHEVRON_FORWARD, 16., cha(FG_TERTIARY)))
            .on_click(cx.listener(|s, _, _, cx| {
                s.screen.settings_section = SettingsSection::Account;
                s.screen.settings_search.clear();
                s.active_input = ActiveInput::None;
                cx.notify();
            }))
            .tip(if self.data.sync_account.is_some() {
                "Manage your Lumenfin account"
            } else {
                "Sign in or create a Lumenfin account"
            });

        let search_field = inline_search_box(
            InlineSearchBox {
                id: "settings-search-box",
                clear_id: "settings-search-clear",
                value: &search_raw,
                placeholder: "Search settings…",
                tip: "Search all settings",
                clear_tip: "Clear settings search",
                target: ActiveInput::SettingsSearch,
                focused: search_focused,
                on_clear: |s| s.screen.settings_search.clear(),
            },
            cx,
        )
        .w_full()
        .my(sp(6.));

        type NavGroup<'a> = (&'a str, &'a [(SettingsSection, &'a [u8])]);
        let nav_groups: [NavGroup<'_>; 4] = [
            (
                "PREFERENCES",
                &[
                    (SettingsSection::Interface, icons::GRID),
                    (SettingsSection::Player, icons::TRAILER),
                ],
            ),
            (
                "THIS DEVICE",
                &[
                    (SettingsSection::Device, icons::TV),
                    (SettingsSection::Streaming, icons::SERVER),
                ],
            ),
            (
                "ACCOUNT",
                &[(SettingsSection::ManageProfiles, icons::PERSON)],
            ),
            (
                "HELP",
                &[
                    (SettingsSection::Shortcuts, icons::KEYBOARD),
                    (SettingsSection::Help, icons::HELP),
                ],
            ),
        ];

        let mut sidebar_inner = div()
            .w_full()
            .pr(sp(8.))
            .pb(sp(32.))
            .flex()
            .flex_col()
            .gap(sp(6.))
            .child(account_row)
            .child(search_field);

        for (group_title, items) in nav_groups {
            sidebar_inner = sidebar_inner.child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_TERTIARY))
                    .mt(sp(12.))
                    .mb(sp(4.))
                    .px(sp(12.))
                    .child(group_title),
            );
            for &(target, icon_bytes) in items {
                let selected = section == target && search_trimmed.is_empty();
                sidebar_inner = sidebar_inner.child(
                    div()
                        .id(("settings-nav", target as usize))
                        .w_full()
                        .h(sp(42.))
                        .px(sp(14.))
                        .rounded_full()
                        .bg(ca(if selected { SURFACE_HOVER } else { TRANSPARENT }))
                        .flex()
                        .items_center()
                        .gap(sp(12.))
                        .text_sm()
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(ca(if selected { FG_PRIMARY } else { FG_SECONDARY }))
                        .cursor_pointer()
                        .hover(move |s| {
                            if selected {
                                s.bg(ca(SURFACE_HOVER))
                            } else {
                                s.bg(ca(SURFACE)).text_color(ca(FG_PRIMARY))
                            }
                        })
                        .child(icons::icon(
                            icon_bytes,
                            18.,
                            cha(if selected { FG_PRIMARY } else { FG_SECONDARY }),
                        ))
                        .child(div().flex_1().min_w_0().truncate().child(target.label()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.screen.settings_section = target;
                            s.screen.settings_search.clear();
                            s.active_input = ActiveInput::None;
                            cx.notify();
                        }))
                        .tip(format!("Open {} settings", target.label())),
                );
            }
        }

        let sidebar = div()
            .id("settings-sidebar")
            .w(sp(268.))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .child(sidebar_inner);

        let content = if !search_trimmed.is_empty() {
            self.render_settings_search(&search_trimmed, cx)
        } else {
            match section {
                SettingsSection::Interface => self.render_settings_interface(cx),
                SettingsSection::Player => self.render_settings_player(cx),
                SettingsSection::Device => self.render_settings_device(cx),
                SettingsSection::Streaming => self.render_settings_streaming(cx),
                SettingsSection::ManageProfiles => self.render_settings_profiles(cx),
                SettingsSection::Account => self.render_settings_account(cx),
                SettingsSection::Shortcuts => self.render_settings_shortcuts(),
                SettingsSection::Help => self.render_settings_help(cx),
            }
        };

        let pane_id = if !search_trimmed.is_empty() {
            usize::MAX
        } else {
            section as usize
        };

        let pane = div()
            .id(("settings-pane", pane_id))
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .pr(sp(16.))
            .child(
                div()
                    .w_full()
                    .max_w(sp(740.))
                    .pb(sp(48.))
                    .flex()
                    .flex_col()
                    .gap(sp(22.))
                    .child(content),
            );

        div()
            .flex()
            .size_full()
            .px(sp(24.))
            .gap(sp(28.))
            .child(sidebar)
            .child(pane)
    }

    fn render_settings_search(&self, query: &str, cx: &Context<Self>) -> Div {
        let matches = settings_search_matches(query);

        let header = row()
            .w_full()
            .flex_wrap()
            .justify_between()
            .gap(sp(12.))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(4.))
                    .child(
                        heading(format!("Search: \"{query}\""))
                            .w_full()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(caption(format!(
                        "{} matching setting{}",
                        matches.len(),
                        if matches.len() == 1 { "" } else { "s" }
                    ))),
            )
            .child(
                surface_pill_btn(
                    "settings-search-reset",
                    Some(icons::CLOSE),
                    "Clear Search",
                    cx,
                    |s, _| {
                        s.screen.settings_search.clear();
                        s.active_input = ActiveInput::None;
                    },
                )
                .tip("Clear search and return to settings"),
            );

        if matches.is_empty() {
            return column().w_full().gap(sp(18.)).child(header).child(
                column()
                    .w_full()
                    .py(sp(48.))
                    .px(sp(24.))
                    .rounded(sp(16.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .items_center()
                    .gap(sp(8.))
                    .child(icons::icon(icons::SEARCH, 28., cha(FG_TERTIARY)))
                    .child(caption(format!("No settings match \"{query}\"."))),
            );
        }

        let rows: Vec<AnyElement> = matches
            .into_iter()
            .enumerate()
            .map(|(idx, item)| {
                let target = item.section;
                div()
                    .id(("settings-search-hit", idx))
                    .w_full()
                    .min_h(sp(62.))
                    .px(sp(18.))
                    .py(sp(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(14.))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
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
                                    .child(item.title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(ca(FG_TERTIARY))
                                    .child(item.subtitle),
                            ),
                    )
                    .child(
                        row()
                            .flex_shrink_0()
                            .gap(sp(10.))
                            .child(
                                div()
                                    .px(sp(10.))
                                    .py(sp(4.))
                                    .rounded_full()
                                    .bg(ca(SURFACE_HOVER))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ca(FG_SECONDARY))
                                    .whitespace_nowrap()
                                    .flex_shrink_0()
                                    .child(target.label()),
                            )
                            .child(icons::icon(icons::CHEVRON_FORWARD, 16., cha(FG_TERTIARY))),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.screen.settings_section = target;
                        s.screen.settings_search.clear();
                        s.active_input = ActiveInput::None;
                        cx.notify();
                    }))
                    .tip(format!("Jump to {} → {}", target.label(), item.title))
                    .into_any_element()
            })
            .collect();

        column()
            .w_full()
            .gap(sp(18.))
            .child(header)
            .child(settings_group("Results", rows))
    }
}
