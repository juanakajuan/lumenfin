use crate::{
    ActiveInput, Dropdown, Modal, Page, Session, SettingsSection,
    i18n::{TextKey, tr},
    store::NavStyle,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

struct NavTabSpec {
    page: Page,
    label: TextKey,
    shortcut: &'static str,
    filled_icon: &'static [u8],
    outline_icon: &'static [u8],
}

impl NavTabSpec {
    const fn new(
        page: Page,
        label: TextKey,
        shortcut: &'static str,
        filled_icon: &'static [u8],
        outline_icon: &'static [u8],
    ) -> Self {
        Self {
            page,
            label,
            shortcut,
            filled_icon,
            outline_icon,
        }
    }
}

const PRIMARY_NAV_TABS: [NavTabSpec; 4] = [
    NavTabSpec::new(
        Page::Board,
        TextKey::NavBoard,
        "1",
        icons::HOME,
        icons::HOME_OUTLINE,
    ),
    NavTabSpec::new(
        Page::Discover,
        TextKey::NavDiscover,
        "2",
        icons::DISCOVER,
        icons::DISCOVER_OUTLINE,
    ),
    NavTabSpec::new(
        Page::Library,
        TextKey::NavLibrary,
        "3",
        icons::BOOKMARK,
        icons::BOOKMARK_OUTLINE,
    ),
    NavTabSpec::new(
        Page::Calendar,
        TextKey::NavCalendar,
        "4",
        icons::CALENDAR,
        icons::CALENDAR_OUTLINE,
    ),
];

const SECONDARY_RAIL_TABS: [NavTabSpec; 2] = [
    NavTabSpec::new(
        Page::Addons,
        TextKey::NavAddons,
        "5",
        icons::ADDONS,
        icons::ADDONS_OUTLINE,
    ),
    NavTabSpec::new(
        Page::Settings,
        TextKey::NavSettings,
        "6",
        icons::SETTINGS,
        icons::SETTINGS_OUTLINE,
    ),
];

fn is_tab_active(current: Page, tab: Page) -> bool {
    current == tab
        || (tab == Page::Library && matches!(current, Page::ContinueWatching | Page::WatchStats))
}

fn centered_btn(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
}

fn nav_icon_button(id: &'static str, style: NavStyle) -> Stateful<Div> {
    match style {
        NavStyle::Minimalistic => centered_btn(id)
            .size(sp(46.))
            .rounded_full()
            .bg(glass_nav_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow())
            .occlude()
            .hover(|s| s.bg(ca(SURFACE_STRONG))),
        NavStyle::Standard => centered_btn(id)
            .size(sp(44.))
            .rounded(sp(12.))
            .hover(|s| s.bg(ca(SURFACE_HOVER))),
    }
}

fn search_circle_btn(id: &'static str, diameter: f32) -> Stateful<Div> {
    centered_btn(id).size(sp(diameter)).rounded_full()
}

fn profile_card_pill(
    id: &'static str,
    label: &'static str,
    accent: bool,
    cx: &Context<Session>,
    on_click: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    centered_btn(id)
        .flex_1()
        .h(sp(34.))
        .rounded_full()
        .bg(if accent { c(ACCENT) } else { ca(SURFACE_HOVER) })
        .gap(sp(6.))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if accent {
            c(ON_MEDIA_FG)
        } else {
            ca(FG_PRIMARY)
        })
        .whitespace_nowrap()
        .hover(move |s| {
            if accent {
                s.bg(c(ACCENT_HOVER))
            } else {
                s.bg(ca(SURFACE_STRONG))
            }
        })
        .child(label)
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.dropdown = Dropdown::None;
            on_click(s, cx);
            cx.notify();
        }))
}

type ProfileMenuAction = fn(&mut Session, &mut Context<Session>);

struct ProfileMenuItem {
    id: &'static str,
    icon: &'static [u8],
    label: &'static str,
    tooltip: &'static str,
    shortcut: Option<&'static str>,
    action: ProfileMenuAction,
}

impl ProfileMenuItem {
    const fn new(
        id: &'static str,
        icon: &'static [u8],
        label: &'static str,
        tooltip: &'static str,
        shortcut: Option<&'static str>,
        action: ProfileMenuAction,
    ) -> Self {
        Self {
            id,
            icon,
            label,
            tooltip,
            shortcut,
            action,
        }
    }
}

impl Session {
    pub fn render_nav_chrome(&self, window: &Window, cx: &Context<Self>) -> Div {
        match self.data.nav_style {
            NavStyle::Minimalistic => self.render_floating_nav(window, cx),
            NavStyle::Standard => self.render_standard_top_bar(window, cx),
        }
    }

    fn profile_menu_max_height(&self, window: &Window) -> Pixels {
        let vh = window.viewport_size().height;
        let top_clearance = px(88.0 * self.ui_scale_factor());
        (vh - top_clearance).min(vh * 0.82).max(px(160.0))
    }

    fn nav_back_or_logo(&self, page: Page, style: NavStyle, cx: &Context<Self>) -> Stateful<Div> {
        let is_minimal = style == NavStyle::Minimalistic;
        if matches!(page, Page::Details | Page::Search | Page::WatchStats) {
            nav_icon_button(
                if is_minimal {
                    "float-back-btn"
                } else {
                    "std-back-btn"
                },
                style,
            )
            .child(icons::icon(
                icons::CHEVRON_BACK,
                if is_minimal { 20. } else { 22. },
                cha(FG_PRIMARY),
            ))
            .on_click(cx.listener(|s, _, _, cx| {
                s.previous();
                cx.notify();
            }))
            .tip_with_shortcut(tr(TextKey::NavGoBack), "Esc")
        } else {
            nav_icon_button(
                if is_minimal {
                    "float-logo-btn"
                } else {
                    "std-logo"
                },
                style,
            )
            .child(icons::icon(
                icons::BRAND,
                if is_minimal { 24. } else { 34. },
                ch(ACCENT),
            ))
            .on_click(cx.listener(|s, _, _, cx| {
                s.navigate(Page::Board);
                cx.notify();
            }))
            .tip_with_shortcut("Go to Board", "1")
        }
    }

    fn nav_search_bar(&self, style: NavStyle, cx: &Context<Self>) -> Div {
        let is_minimal = style == NavStyle::Minimalistic;
        let focused = self.active_input == ActiveInput::Search;
        let has_query = !self.input.is_empty();
        let show_dropdown = self.dropdown == Dropdown::SearchDropdown;

        let container = if is_minimal {
            div()
                .relative()
                .w(sp(420.))
                .max_w(relative(0.56))
                .min_w_0()
                .flex_shrink(1.)
        } else {
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .max_w(sp(440.))
                .mx(sp(12.))
        };

        let mut bar = div()
            .id(if is_minimal {
                "float-search-pill"
            } else {
                "std-search-bar"
            })
            .w_full()
            .min_w_0()
            .h(sp(if is_minimal { 46. } else { 44. }))
            .rounded_full()
            .border_1()
            .flex()
            .items_center()
            .gap(sp(6.))
            .cursor_text()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.open_search();
                cx.notify();
            }))
            .tip_with_shortcut("Search or paste a stream or add-on link", "Ctrl+K");

        bar = if is_minimal {
            bar.p(sp(4.))
                .bg(glass_nav_bg())
                .border_color(ca(if focused { BORDER_ACTIVE } else { BORDER_GLASS }))
                .shadow(glass_shadow())
                .occlude()
                .child(
                    search_circle_btn("float-search-back", 38.)
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::CHEVRON_BACK, 18., cha(FG_PRIMARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.previous();
                            cx.notify();
                        }))
                        .tip_with_shortcut(tr(TextKey::NavGoBack), "Esc"),
                )
        } else {
            bar.pl(sp(18.))
                .pr(sp(5.))
                .bg(ca(SURFACE))
                .border_color(ca(if focused {
                    BORDER_ACTIVE
                } else {
                    BORDER_SUBTLE
                }))
        };

        let idle_hover = if is_minimal {
            SURFACE_HOVER
        } else {
            SURFACE_STRONG
        };
        let idle_tip = if is_minimal {
            "Focus Search"
        } else {
            "Open Search"
        };

        bar = bar
            .child(self.render_search_text(cx))
            .when(has_query, |d| {
                d.child(
                    search_circle_btn(
                        if is_minimal {
                            "float-search-clear"
                        } else {
                            "std-search-clear"
                        },
                        30.,
                    )
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(icons::CLOSE, 15., cha(FG_SECONDARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.clear_search();
                        cx.notify();
                    }))
                    .tip("Clear Search"),
                )
            })
            .child(
                search_circle_btn(
                    if is_minimal {
                        "float-search-submit"
                    } else {
                        "std-search-submit"
                    },
                    if is_minimal { 38. } else { 34. },
                )
                .bg(if has_query {
                    c(ACCENT)
                } else {
                    ca(TRANSPARENT)
                })
                .hover(move |s| {
                    if has_query {
                        s.bg(c(ACCENT_HOVER))
                    } else {
                        s.bg(ca(idle_hover))
                    }
                })
                .child(icons::icon(
                    icons::SEARCH,
                    if is_minimal { 17. } else { 16. },
                    cha(if has_query { FG_PRIMARY } else { FG_SECONDARY }),
                ))
                .on_click(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    if s.input.trim().is_empty() {
                        s.open_search();
                    } else {
                        s.submit_search();
                    }
                    cx.notify();
                }))
                .tip(if has_query { "Submit Search" } else { idle_tip }),
            );

        container
            .child(bar)
            .when(show_dropdown, |d| d.child(self.render_search_dropdown(cx)))
    }

    fn nav_fullscreen_btn(&self, fullscreen: bool, style: NavStyle) -> Stateful<Div> {
        let is_minimal = style == NavStyle::Minimalistic;
        nav_icon_button(
            if is_minimal {
                "float-fullscreen"
            } else {
                "std-fullscreen"
            },
            style,
        )
        .child(icons::icon(
            if fullscreen {
                icons::MINIMIZE
            } else {
                icons::MAXIMIZE
            },
            if is_minimal { 19. } else { 20. },
            cha(FG_PRIMARY),
        ))
        .on_click(|_, w, _| w.toggle_fullscreen())
        .tip_with_shortcut(
            if fullscreen {
                tr(TextKey::NavFullscreenExit)
            } else {
                tr(TextKey::NavFullscreenEnter)
            },
            "F",
        )
    }

    fn nav_profile_btn(&self, page: Page, style: NavStyle, cx: &Context<Self>) -> Stateful<Div> {
        let menu_open = self.dropdown == Dropdown::ProfileMenu;
        let active_profile = self.data.active_profile();
        let active_color = active_profile.avatar_color;
        let active_has_pin = active_profile.has_pin();
        let active_name = active_profile.name.clone();
        let has_account = self.data.sync_account.is_some();
        let tooltip = if menu_open {
            "Close Account Menu".to_owned()
        } else {
            format!("Open menu for {active_name}")
        };

        let btn = match style {
            NavStyle::Minimalistic => {
                let active_ring =
                    menu_open || has_account || matches!(page, Page::Addons | Page::Settings);
                centered_btn("float-profile-btn")
                    .size(sp(46.))
                    .rounded_full()
                    .bg(glass_nav_bg())
                    .border_2()
                    .border_color(if active_ring {
                        c(active_color.hex())
                    } else {
                        ca(BORDER_GLASS)
                    })
                    .shadow(glass_shadow())
                    .occlude()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(icons::PERSON, 20., cha(FG_PRIMARY)))
            }
            NavStyle::Standard => div()
                .id("std-profile-btn")
                .px(sp(10.))
                .py(sp(8.))
                .rounded(sp(12.))
                .flex()
                .items_center()
                .gap(sp(8.))
                .cursor_pointer()
                .bg(ca(if menu_open {
                    SURFACE_HOVER
                } else {
                    TRANSPARENT
                }))
                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                .child(profile_avatar_circle(
                    active_color,
                    32.,
                    17.,
                    active_has_pin,
                    menu_open || has_account,
                ))
                .child(icons::icon(icons::CARET_DOWN, 14., cha(FG_SECONDARY))),
        };

        btn.on_click(cx.listener(|s, _, _, cx| {
            cx.stop_propagation();
            s.dropdown = if s.dropdown == Dropdown::ProfileMenu {
                Dropdown::None
            } else {
                Dropdown::ProfileMenu
            };
            cx.notify();
        }))
        .tip(tooltip)
    }

    fn nav_right_controls(
        &self,
        page: Page,
        fullscreen: bool,
        style: NavStyle,
        profile_max_h: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let menu_open = self.dropdown == Dropdown::ProfileMenu;
        div()
            .relative()
            .flex()
            .items_center()
            .gap(sp(8.))
            .flex_shrink_0()
            .when(style == NavStyle::Standard, |d| d.pr(sp(16.)))
            .child(self.nav_fullscreen_btn(fullscreen, style))
            .child(self.nav_profile_btn(page, style, cx))
            .when(menu_open, |d| {
                d.child(self.render_profile_menu(profile_max_h, cx))
            })
    }

    fn render_floating_nav(&self, window: &Window, cx: &Context<Self>) -> Div {
        let style = NavStyle::Minimalistic;
        let page = self.screen.page;
        let fullscreen = window.is_fullscreen();
        let profile_max_h = self.profile_menu_max_height(window);

        let center_slot = if matches!(page, Page::Details | Page::UserProfiles) {
            div()
        } else if page == Page::Search {
            self.nav_search_bar(style, cx)
        } else {
            let mut pill = div()
                .h(sp(46.))
                .p(sp(4.))
                .rounded_full()
                .bg(glass_nav_bg())
                .border_1()
                .border_color(ca(BORDER_GLASS))
                .flex()
                .items_center()
                .gap(sp(2.))
                .flex_shrink_0()
                .shadow(glass_shadow())
                .occlude();

            for (idx, tab) in PRIMARY_NAV_TABS.iter().enumerate() {
                let active = is_tab_active(page, tab.page);
                let target_page = tab.page;
                let label = tr(tab.label);
                let fg = cha(if active { FG_PRIMARY } else { FG_SECONDARY });
                pill = pill.child(
                    centered_btn(("float-tab", idx))
                        .w(sp(52.))
                        .h(sp(38.))
                        .rounded_full()
                        .bg(if active { c(ACCENT) } else { ca(TRANSPARENT) })
                        .text_color(fg)
                        .hover(move |s| {
                            if active {
                                s.bg(c(ACCENT_HOVER))
                            } else {
                                s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                            }
                        })
                        .child(icons::icon(
                            if active {
                                tab.filled_icon
                            } else {
                                tab.outline_icon
                            },
                            20.,
                            fg,
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.navigate(target_page);
                            cx.notify();
                        }))
                        .tip_with_shortcut(label, tab.shortcut),
                );
            }

            pill.child(div().w(sp(1.)).h(sp(22.)).mx(sp(4.)).bg(ca(BORDER_MEDIUM)))
                .child(
                    centered_btn("float-tab-search")
                        .w(sp(46.))
                        .h(sp(38.))
                        .rounded_full()
                        .text_color(cha(FG_SECONDARY))
                        .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                        .child(icons::icon(icons::SEARCH, 19., cha(FG_SECONDARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.open_search();
                            cx.notify();
                        }))
                        .tip_with_shortcut(tr(TextKey::NavSearch), "Ctrl+K"),
                )
        };

        div()
            .absolute()
            .top(sp(14.))
            .left(sp(20.))
            .right(sp(20.))
            .h(sp(48.))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .child(self.nav_back_or_logo(page, style, cx)),
            )
            .child(center_slot)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(self.nav_right_controls(page, fullscreen, style, profile_max_h, cx)),
            )
    }

    fn render_standard_top_bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let style = NavStyle::Standard;
        let page = self.screen.page;
        let fullscreen = window.is_fullscreen();
        let profile_max_h = self.profile_menu_max_height(window);

        let left = div()
            .w(sp(84.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(self.nav_back_or_logo(page, style, cx));

        let center = if matches!(page, Page::Addons | Page::Details | Page::UserProfiles) {
            div()
        } else {
            self.nav_search_bar(style, cx)
        };

        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(sp(74.))
            .flex()
            .items_center()
            .justify_between()
            .child(left)
            .child(center)
            .child(self.nav_right_controls(page, fullscreen, style, profile_max_h, cx))
    }

    pub fn render_standard_side_rail(&self, cx: &Context<Self>) -> Div {
        let page = self.screen.page;
        let mut rail = div()
            .w(sp(84.))
            .flex_shrink_0()
            .h_full()
            .pt(sp(80.))
            .pb(sp(16.))
            .flex()
            .flex_col()
            .items_center()
            .gap(sp(10.));

        for (idx, tab) in PRIMARY_NAV_TABS
            .iter()
            .chain(SECONDARY_RAIL_TABS.iter())
            .enumerate()
        {
            let active = is_tab_active(page, tab.page);
            let target_page = tab.page;
            let label = tr(tab.label);
            let fg = if active { ch(ACCENT) } else { cha(FG_TERTIARY) };
            rail = rail.child(
                centered_btn(("rail-tab", idx))
                    .w(sp(66.))
                    .h(sp(62.))
                    .rounded(sp(12.))
                    .flex_col()
                    .gap(sp(5.))
                    .bg(ca(if active { SURFACE } else { TRANSPARENT }))
                    .text_color(fg)
                    .hover(move |s| {
                        if active {
                            s.bg(ca(SURFACE_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                        }
                    })
                    .child(icons::icon(
                        if active {
                            tab.filled_icon
                        } else {
                            tab.outline_icon
                        },
                        24.,
                        fg,
                    ))
                    .child(div().text_xs().font_weight(FontWeight::MEDIUM).child(label))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.navigate(target_page);
                        cx.notify();
                    }))
                    .tip_with_shortcut(label, tab.shortcut),
            );
        }
        rail
    }

    fn render_profile_menu(&self, max_h: Pixels, cx: &Context<Self>) -> Stateful<Div> {
        let active_profile = self.data.active_profile();
        let active_color = active_profile.avatar_color;
        let active_has_pin = active_profile.has_pin();
        let sync_email = self.data.sync_account.as_ref().map(|a| a.email.clone());
        let signed_in = sync_email.is_some();
        let profile_title = active_profile.name.clone();
        let profile_subtitle = sync_email.unwrap_or_else(|| "Local profile".to_owned());

        let menu_row = |item: ProfileMenuItem| {
            let action = item.action;
            let el = div()
                .id(item.id)
                .h(sp(40.))
                .flex_shrink_0()
                .px(sp(12.))
                .rounded(sp(10.))
                .flex()
                .items_center()
                .justify_between()
                .gap(sp(10.))
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                .child(
                    row()
                        .flex_1()
                        .min_w_0()
                        .gap(sp(12.))
                        .child(icons::icon(item.icon, 18., cha(FG_SECONDARY)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_PRIMARY))
                                .child(item.label),
                        ),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.dropdown = Dropdown::None;
                    action(s, cx);
                    cx.notify();
                }));
            match item.shortcut {
                Some(sc) => el.tip_with_shortcut(item.tooltip, sc),
                None => el.tip(item.tooltip),
            }
        };

        let header_card = column()
            .px(sp(12.))
            .pt(sp(8.))
            .pb(sp(6.))
            .gap(sp(12.))
            .child(
                row()
                    .gap(sp(12.))
                    .child(profile_avatar_circle(
                        active_color,
                        44.,
                        22.,
                        active_has_pin,
                        signed_in,
                    ))
                    .child(
                        column()
                            .gap(sp(2.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(profile_title),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(ca(FG_SECONDARY))
                                    .child(profile_subtitle),
                            ),
                    ),
            )
            .child(
                row()
                    .gap(sp(8.))
                    .child(
                        profile_card_pill(
                            "menu-switch-profile",
                            "Switch profile",
                            false,
                            cx,
                            |s, _| {
                                s.navigate(Page::UserProfiles);
                            },
                        )
                        .tip("Switch or manage user profiles"),
                    )
                    .child(
                        profile_card_pill(
                            "menu-auth-btn",
                            if signed_in { "Sign out" } else { "Sign in" },
                            !signed_in,
                            cx,
                            move |s, _| {
                                if signed_in {
                                    s.sign_out_sync();
                                } else {
                                    s.navigate(Page::Settings);
                                    s.screen.settings_section = SettingsSection::Account;
                                }
                            },
                        )
                        .tip(if signed_in {
                            "Sign out of Lumenfin Cloud Sync"
                        } else {
                            "Sign in or create a Lumenfin Sync account"
                        }),
                    ),
            );

        let item_groups: [Vec<ProfileMenuItem>; 3] = [
            vec![
                ProfileMenuItem::new(
                    "menu-continue",
                    icons::PLAY,
                    "Continue Watching",
                    "View in-progress titles",
                    None,
                    |s, _| s.navigate(Page::ContinueWatching),
                ),
                ProfileMenuItem::new(
                    "menu-downloads",
                    icons::DOWNLOAD,
                    tr(TextKey::NavDownloads),
                    "View offline downloads",
                    None,
                    |s, _| s.navigate(Page::Downloads),
                ),
                ProfileMenuItem::new(
                    "menu-watch-stats",
                    icons::NETWORK_STATS,
                    "Watch Stats",
                    "View watch time, rewatches and history for this profile",
                    None,
                    |s, _| s.navigate(Page::WatchStats),
                ),
                ProfileMenuItem::new(
                    "menu-play-url",
                    icons::LINK,
                    "Play link from clipboard",
                    "Play a stream or magnet URL from clipboard",
                    None,
                    |s, cx| {
                        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                            s.play_direct_url(text.trim());
                        } else {
                            s.show_toast("Copy an HTTP/HTTPS stream or magnet URL first.");
                        }
                    },
                ),
            ],
            vec![
                ProfileMenuItem::new(
                    "menu-addons",
                    icons::ADDONS_OUTLINE,
                    "Add-ons",
                    "Manage installed and community add-ons",
                    Some("5"),
                    |s, _| s.navigate(Page::Addons),
                ),
                ProfileMenuItem::new(
                    "menu-settings",
                    icons::SETTINGS_OUTLINE,
                    "Settings",
                    "Open application settings",
                    Some("6"),
                    |s, _| s.navigate(Page::Settings),
                ),
            ],
            vec![
                ProfileMenuItem::new(
                    "menu-shortcuts",
                    icons::KEYBOARD,
                    "Keyboard Shortcuts",
                    "View keyboard shortcuts",
                    Some("Ctrl+/"),
                    |s, _| s.open_modal(Modal::Shortcuts),
                ),
                ProfileMenuItem::new(
                    "menu-help",
                    icons::HELP,
                    "Help & Feedback",
                    "Open help, support, and feedback",
                    None,
                    |s, _| {
                        s.navigate(Page::Settings);
                        s.screen.settings_section = SettingsSection::Help;
                    },
                ),
            ],
        ];

        let mut content = column()
            .gap(sp(2.))
            .child(header_card)
            .when(active_has_pin, |d| {
                d.child(menu_row(ProfileMenuItem::new(
                    "menu-lock-profile",
                    icons::LOCK,
                    "Lock Profile",
                    "Lock this profile and require PIN",
                    None,
                    |s, _| s.lock_active_profile_now(),
                )))
            });
        for items in item_groups {
            content = content
                .child(
                    div()
                        .mx(sp(12.))
                        .my(sp(4.))
                        .h(sp(1.))
                        .flex_shrink_0()
                        .bg(ca(BORDER_SUBTLE)),
                )
                .children(items.into_iter().map(&menu_row));
        }

        let menu_handle = self.smooth_scroll.area("profile-menu-dropdown");
        div()
            .id("profile-menu-dropdown")
            .absolute()
            .top(sp(54.))
            .right_0()
            .w(sp(296.))
            .max_h(max_h)
            .overflow_y_scroll()
            .track_scroll(&menu_handle)
            .p(sp(10.))
            .rounded(sp(18.))
            .bg(glass_modal_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(content)
    }
}
