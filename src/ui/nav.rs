use crate::{
    ActiveInput, Dropdown, Modal, Page, Session, SettingsSection,
    store::NavStyle,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn render_search_query_text(query: &str, focused: bool) -> Div {
    let mut wrap = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .text_sm()
        .font_weight(FontWeight::MEDIUM);

    if query.is_empty() {
        if focused {
            wrap = wrap
                .child(div().flex_shrink_0().text_color(ca(FG_PRIMARY)).child("│"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(ca(FG_TERTIARY))
                        .child("Search or paste link"),
                );
        } else {
            wrap = wrap.child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_color(ca(FG_TERTIARY))
                    .child("Search or paste link"),
            );
        }
    } else {
        wrap = wrap.child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_color(ca(FG_PRIMARY))
                .child(if focused {
                    format!("{query}│")
                } else {
                    query.to_owned()
                }),
        );
    }
    wrap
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

    fn suppress_empty_search_dropdown(&self) -> bool {
        self.screen.page == Page::Search && self.screen.shelves.is_empty()
    }

    fn render_floating_nav(&self, window: &Window, cx: &Context<Self>) -> Div {
        let page = self.screen.page;
        let is_details = page == Page::Details;
        let simplified = matches!(page, Page::Details | Page::UserProfiles | Page::Intro);
        let is_search = page == Page::Search;
        let fullscreen = window.is_fullscreen();
        let profile_max_h = self.profile_menu_max_height(window);

        let left_pill = if is_details || !self.back.is_empty() {
            div()
                .id("float-back-btn")
                .size(sp(46.))
                .flex_shrink_0()
                .rounded_full()
                .bg(glass_nav_bg())
                .border_1()
                .border_color(ca(BORDER_GLASS))
                .shadow(glass_shadow())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_STRONG)))
                .child(icons::icon(icons::CHEVRON_BACK, 20., cha(FG_PRIMARY)))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.previous();
                    cx.notify();
                }))
                .tip_with_shortcut("Go Back", "Esc")
        } else {
            div()
                .id("float-logo-btn")
                .size(sp(46.))
                .flex_shrink_0()
                .rounded_full()
                .bg(glass_nav_bg())
                .border_1()
                .border_color(ca(BORDER_GLASS))
                .shadow(glass_shadow())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_STRONG)))
                .child(icons::icon(icons::BRAND, 24., ch(ACCENT)))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.navigate(Page::Board);
                    cx.notify();
                }))
                .tip_with_shortcut("Go to Board", "1")
        };

        let center_slot = if simplified {
            div()
        } else if is_search {
            self.render_floating_search_pill(cx)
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
                .shadow(glass_shadow());

            for (idx, (p, label, shortcut, filled_ic, outline_ic)) in [
                (Page::Board, "Board", "1", icons::HOME, icons::HOME_OUTLINE),
                (
                    Page::Discover,
                    "Discover",
                    "2",
                    icons::DISCOVER,
                    icons::DISCOVER_OUTLINE,
                ),
                (
                    Page::Library,
                    "Library",
                    "3",
                    icons::LIBRARY,
                    icons::LIBRARY_OUTLINE,
                ),
                (
                    Page::Calendar,
                    "Calendar",
                    "4",
                    icons::CALENDAR,
                    icons::CALENDAR_OUTLINE,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let active = page == p || (p == Page::Library && page == Page::ContinueWatching);
                pill = pill.child(
                    div()
                        .id(("float-tab", idx))
                        .w(sp(52.))
                        .h(sp(38.))
                        .rounded_full()
                        .bg(if active { c(ACCENT) } else { ca(TRANSPARENT) })
                        .text_color(if active {
                            cha(FG_PRIMARY)
                        } else {
                            cha(FG_SECONDARY)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| {
                            if active {
                                s.bg(c(ACCENT_HOVER))
                            } else {
                                s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                            }
                        })
                        .child(icons::icon(
                            if active { filled_ic } else { outline_ic },
                            20.,
                            if active {
                                cha(FG_PRIMARY)
                            } else {
                                cha(FG_SECONDARY)
                            },
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.navigate(p);
                            cx.notify();
                        }))
                        .tip_with_shortcut(label, shortcut),
                );
            }

            pill = pill
                .child(div().w(sp(1.)).h(sp(22.)).mx(sp(4.)).bg(ca(BORDER_MEDIUM)))
                .child(
                    div()
                        .id("float-tab-search")
                        .w(sp(46.))
                        .h(sp(38.))
                        .rounded_full()
                        .text_color(cha(FG_SECONDARY))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                        .child(icons::icon(icons::SEARCH, 19., cha(FG_SECONDARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.open_search();
                            cx.notify();
                        }))
                        .tip_with_shortcut("Search", "Ctrl+K"),
                );
            pill
        };

        let menu_open = self.dropdown == Dropdown::ProfileMenu;
        let has_account = self.data.sync_account.is_some() || self.data.account.is_some();
        let profile_active = menu_open
            || has_account
            || matches!(page, Page::Addons | Page::Settings);
        let right_slot = div()
            .relative()
            .flex()
            .items_center()
            .gap(sp(8.))
            .flex_shrink_0()
            .child(
                div()
                    .id("float-fullscreen")
                    .size(sp(46.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(glass_nav_bg())
                    .border_1()
                    .border_color(ca(BORDER_GLASS))
                    .shadow(glass_shadow())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(
                        if fullscreen {
                            icons::MINIMIZE
                        } else {
                            icons::MAXIMIZE
                        },
                        19.,
                        cha(FG_PRIMARY),
                    ))
                    .on_click(|_, w, _| w.toggle_fullscreen())
                    .tip_with_shortcut(
                        if fullscreen {
                            "Exit Fullscreen"
                        } else {
                            "Enter Fullscreen"
                        },
                        "F",
                    ),
            )
            .child(
                div()
                    .id("float-profile-btn")
                    .size(sp(46.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(glass_nav_bg())
                    .border_2()
                    .border_color(if profile_active {
                        c(ACCENT)
                    } else {
                        ca(BORDER_GLASS)
                    })
                    .shadow(glass_shadow())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(icons::PERSON, 20., cha(FG_PRIMARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.dropdown = if s.dropdown == Dropdown::ProfileMenu {
                            Dropdown::None
                        } else {
                            Dropdown::ProfileMenu
                        };
                        cx.notify();
                    }))
                    .tip(if menu_open {
                        "Close Account Menu"
                    } else {
                        "Account & Menu"
                    }),
            )
            .when(menu_open, |d| {
                d.child(self.render_profile_menu(profile_max_h, cx))
            });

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
                    .child(left_pill),
            )
            .child(center_slot)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(right_slot),
            )
    }

    fn render_floating_search_pill(&self, cx: &Context<Self>) -> Div {
        let focused = self.active_input == ActiveInput::Search;
        let query = self.input.clone();
        let has_query = !query.is_empty();
        let show_dropdown = self.dropdown == Dropdown::SearchDropdown
            && !self.data.search_history.is_empty()
            && !self.suppress_empty_search_dropdown();

        div()
            .relative()
            .w(sp(420.))
            .max_w(relative(0.56))
            .min_w_0()
            .flex_shrink(1.)
            .child(
                div()
                    .id("float-search-pill")
                    .w_full()
                    .min_w_0()
                    .h(sp(46.))
                    .p(sp(4.))
                    .rounded_full()
                    .bg(glass_nav_bg())
                    .border_1()
                    .border_color(if focused {
                        ca(BORDER_ACTIVE)
                    } else {
                        ca(BORDER_GLASS)
                    })
                    .flex()
                    .items_center()
                    .gap(sp(6.))
                    .shadow(glass_shadow())
                    .cursor_text()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.active_input = ActiveInput::Search;
                        s.dropdown = if !s.data.search_history.is_empty()
                            && !s.suppress_empty_search_dropdown()
                        {
                            Dropdown::SearchDropdown
                        } else {
                            Dropdown::None
                        };
                        cx.notify();
                    }))
                    .tip_with_shortcut("Search or paste a stream or add-on link", "Ctrl+K")
                    .child(
                        div()
                            .id("float-search-back")
                            .size(sp(38.))
                            .flex_shrink_0()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::CHEVRON_BACK, 18., cha(FG_PRIMARY)))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.previous();
                                cx.notify();
                            }))
                            .tip_with_shortcut("Go Back", "Esc"),
                    )
                    .child(render_search_query_text(&query, focused))
                    .when(has_query, |d| {
                        d.child(
                            div()
                                .id("float-search-clear")
                                .size(sp(30.))
                                .flex_shrink_0()
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                .child(icons::icon(icons::CLOSE, 15., cha(FG_SECONDARY)))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.input.clear();
                                    s.screen.query.clear();
                                    s.screen.shelves.clear();
                                    s.active_input = ActiveInput::Search;
                                    s.dropdown = Dropdown::None;
                                    cx.notify();
                                }))
                                .tip("Clear Search"),
                        )
                    })
                    .child(
                        div()
                            .id("float-search-submit")
                            .size(sp(38.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(if has_query {
                                c(ACCENT)
                            } else {
                                ca(TRANSPARENT)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| {
                                if has_query {
                                    s.bg(c(ACCENT_HOVER))
                                } else {
                                    s.bg(ca(SURFACE_HOVER))
                                }
                            })
                            .child(icons::icon(
                                icons::SEARCH,
                                17.,
                                if has_query {
                                    cha(FG_PRIMARY)
                                } else {
                                    cha(FG_SECONDARY)
                                },
                            ))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                if s.input.trim().is_empty() {
                                    s.active_input = ActiveInput::Search;
                                } else {
                                    s.submit_search();
                                }
                                cx.notify();
                            }))
                            .tip(if has_query {
                                "Submit Search"
                            } else {
                                "Focus Search"
                            }),
                    ),
            )
            .when(show_dropdown, |d| d.child(self.render_search_dropdown(cx)))
    }

    fn render_standard_top_bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let page = self.screen.page;
        let is_details = page == Page::Details;
        let fullscreen = window.is_fullscreen();
        let menu_open = self.dropdown == Dropdown::ProfileMenu;
        let profile_max_h = self.profile_menu_max_height(window);

        let left = if is_details || !self.back.is_empty() {
            div()
                .w(sp(84.))
                .flex_shrink_0()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("std-back-btn")
                        .size(sp(44.))
                        .rounded(sp(12.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::CHEVRON_BACK, 22., cha(FG_PRIMARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.previous();
                            cx.notify();
                        }))
                        .tip_with_shortcut("Go Back", "Esc"),
                )
        } else {
            div()
                .w(sp(84.))
                .flex_shrink_0()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("std-logo")
                        .size(sp(44.))
                        .rounded(sp(12.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::BRAND, 34., ch(ACCENT)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.navigate(Page::Board);
                            cx.notify();
                        }))
                        .tip_with_shortcut("Go to Board", "1"),
                )
        };

        let center = if matches!(
            page,
            Page::Addons | Page::Details | Page::UserProfiles | Page::Intro
        ) {
            div()
        } else {
            let focused = self.active_input == ActiveInput::Search;
            let query = self.input.clone();
            let has_query = !query.is_empty();
            let show_dropdown = self.dropdown == Dropdown::SearchDropdown
                && page == Page::Search
                && !self.data.search_history.is_empty()
                && !self.suppress_empty_search_dropdown();

            div()
                .relative()
                .flex_1()
                .min_w_0()
                .max_w(sp(440.))
                .mx(sp(12.))
                .child(
                    div()
                        .id("std-search-bar")
                        .w_full()
                        .min_w_0()
                        .h(sp(44.))
                        .pl(sp(18.))
                        .pr(sp(5.))
                        .rounded_full()
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(if focused {
                            ca(BORDER_ACTIVE)
                        } else {
                            ca(BORDER_SUBTLE)
                        })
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
                        .tip_with_shortcut("Search or paste a stream or add-on link", "Ctrl+K")
                        .child(render_search_query_text(&query, focused))
                        .when(has_query, |d| {
                            d.child(
                                div()
                                    .id("std-search-clear")
                                    .size(sp(30.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                    .child(icons::icon(icons::CLOSE, 15., cha(FG_SECONDARY)))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.input.clear();
                                        if s.screen.page == Page::Search {
                                            s.screen.query.clear();
                                            s.screen.shelves.clear();
                                        }
                                        s.active_input = ActiveInput::Search;
                                        s.dropdown = Dropdown::None;
                                        cx.notify();
                                    }))
                                    .tip("Clear Search"),
                            )
                        })
                        .child(
                            div()
                                .id("std-search-submit")
                                .size(sp(34.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(if has_query {
                                    c(ACCENT)
                                } else {
                                    ca(TRANSPARENT)
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| {
                                    if has_query {
                                        s.bg(c(ACCENT_HOVER))
                                    } else {
                                        s.bg(ca(SURFACE_STRONG))
                                    }
                                })
                                .child(icons::icon(
                                    icons::SEARCH,
                                    16.,
                                    if has_query {
                                        cha(FG_PRIMARY)
                                    } else {
                                        cha(FG_SECONDARY)
                                    },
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
                                .tip(if has_query {
                                    "Submit Search"
                                } else {
                                    "Open Search"
                                }),
                        ),
                )
                .when(show_dropdown, |d| d.child(self.render_search_dropdown(cx)))
        };

        let right = div()
            .relative()
            .flex()
            .items_center()
            .gap(sp(8.))
            .pr(sp(16.))
            .flex_shrink_0()
            .child(
                div()
                    .id("std-fullscreen")
                    .size(sp(44.))
                    .flex_shrink_0()
                    .rounded(sp(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(
                        if fullscreen {
                            icons::MINIMIZE
                        } else {
                            icons::MAXIMIZE
                        },
                        20.,
                        cha(FG_PRIMARY),
                    ))
                    .on_click(|_, w, _| w.toggle_fullscreen())
                    .tip_with_shortcut(
                        if fullscreen {
                            "Exit Fullscreen"
                        } else {
                            "Enter Fullscreen"
                        },
                        "F",
                    ),
            )
            .child(
                div()
                    .id("std-profile-btn")
                    .px(sp(10.))
                    .py(sp(8.))
                    .rounded(sp(12.))
                    .flex()
                    .items_center()
                    .gap(sp(8.))
                    .cursor_pointer()
                    .bg(if menu_open {
                        ca(SURFACE_HOVER)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(
                        div()
                            .size(sp(32.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(ca(SURFACE))
                            .border_2()
                            .border_color(if menu_open || self.data.sync_account.is_some() || self.data.account.is_some() {
                                c(ACCENT)
                            } else {
                                ca(BORDER_MEDIUM)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::PERSON, 17., cha(FG_PRIMARY))),
                    )
                    .child(icons::icon(icons::CARET_DOWN, 14., cha(FG_SECONDARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.dropdown = if s.dropdown == Dropdown::ProfileMenu {
                            Dropdown::None
                        } else {
                            Dropdown::ProfileMenu
                        };
                        cx.notify();
                    }))
                    .tip(if menu_open {
                        "Close Account Menu"
                    } else {
                        "Account & Menu"
                    }),
            )
            .when(menu_open, |d| {
                d.child(self.render_profile_menu(profile_max_h, cx))
            });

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
            .child(right)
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

        for (idx, (p, label, shortcut, filled_ic, outline_ic)) in [
            (Page::Board, "Board", "1", icons::HOME, icons::HOME_OUTLINE),
            (
                Page::Discover,
                "Discover",
                "2",
                icons::DISCOVER,
                icons::DISCOVER_OUTLINE,
            ),
            (
                Page::Library,
                "Library",
                "3",
                icons::LIBRARY,
                icons::LIBRARY_OUTLINE,
            ),
            (
                Page::Calendar,
                "Calendar",
                "4",
                icons::CALENDAR,
                icons::CALENDAR_OUTLINE,
            ),
            (
                Page::Addons,
                "Add-ons",
                "5",
                icons::ADDONS,
                icons::ADDONS_OUTLINE,
            ),
            (
                Page::Settings,
                "Settings",
                "6",
                icons::SETTINGS,
                icons::SETTINGS_OUTLINE,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let active = page == p || (p == Page::Library && page == Page::ContinueWatching);
            rail = rail.child(
                div()
                    .id(("rail-tab", idx))
                    .w(sp(66.))
                    .h(sp(62.))
                    .rounded(sp(12.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(sp(5.))
                    .bg(if active { ca(SURFACE) } else { ca(TRANSPARENT) })
                    .text_color(if active { ch(ACCENT) } else { cha(FG_TERTIARY) })
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.bg(ca(SURFACE_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                        }
                    })
                    .child(icons::icon(
                        if active { filled_ic } else { outline_ic },
                        24.,
                        if active { ch(ACCENT) } else { cha(FG_TERTIARY) },
                    ))
                    .child(div().text_xs().font_weight(FontWeight::MEDIUM).child(label))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.navigate(p);
                        cx.notify();
                    }))
                    .tip_with_shortcut(label, shortcut),
            );
        }
        rail
    }

    fn render_search_dropdown(&self, cx: &Context<Self>) -> Stateful<Div> {
        let mut hist = row().w_full().min_w_0().flex_wrap().gap(sp(8.));
        for (i, q) in self.data.search_history.iter().take(8).enumerate() {
            let q_clone = q.clone();
            hist = hist.child(
                div()
                    .id(("search-hist", i))
                    .h(sp(32.))
                    .max_w_full()
                    .px(sp(14.))
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(
                        div()
                            .min_w_0()
                            .max_w_full()
                            .truncate()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_PRIMARY))
                            .child(q.clone()),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.input = q_clone.clone();
                        s.dropdown = Dropdown::None;
                        s.search();
                        cx.notify();
                    }))
                    .tip(format!("Search \"{q}\"")),
            );
        }
        div()
            .id("search-dropdown-box")
            .absolute()
            .top(sp(54.))
            .left_0()
            .right_0()
            .p(sp(14.))
            .rounded(sp(16.))
            .bg(glass_modal_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .flex()
            .flex_col()
            .gap(sp(10.))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("SEARCH HISTORY"),
                    )
                    .child(
                        div()
                            .id("clear-search-history")
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.text_color(ca(FG_PRIMARY)))
                            .child("Clear History")
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.data.search_history.clear();
                                s.dropdown = Dropdown::None;
                                s.save();
                                cx.notify();
                            }))
                            .tip("Clear all search history"),
                    ),
            )
            .child(hist)
    }

    fn render_profile_menu(&self, max_h: Pixels, cx: &Context<Self>) -> Stateful<Div> {
        let sync_email = self.data.sync_account.as_ref().map(|a| a.email.clone());
        let stremio_linked = self.data.account.is_some();
        let signed_in = sync_email.is_some() || stremio_linked;
        let profile_title = sync_email.clone().unwrap_or_else(|| {
            if stremio_linked {
                "Stremio Account".to_owned()
            } else {
                "Guest Profile".to_owned()
            }
        });
        let profile_subtitle = if sync_email.is_some() {
            self.sync_status_text
                .clone()
                .unwrap_or_else(|| "Lumenfin Cloud Sync active".to_owned())
        } else if stremio_linked {
            "Linked via device code".to_owned()
        } else {
            "Local profile".to_owned()
        };
        let has_sync = sync_email.is_some();
        let menu_row = |id: &'static str,
                        ic: &'static [u8],
                        label: &'static str,
                        badge: Option<&'static str>,
                        tooltip: &'static str,
                        shortcut: Option<&'static str>,
                        action: SessionAction| {
            let el = div()
                .id(id)
                .h(sp(42.))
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
                        .child(icons::icon(ic, 18., cha(FG_SECONDARY)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_PRIMARY))
                                .child(label),
                        ),
                )
                .when_some(badge, |d, b| {
                    d.child(status_badge(b, WARNING_SOFT, WARNING_BORDER, ch(WARNING)))
                })
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.dropdown = Dropdown::None;
                    action(s, cx);
                    cx.notify();
                }));
            if let Some(sc) = shortcut {
                el.tip_with_shortcut(tooltip, sc)
            } else {
                el.tip(tooltip)
            }
        };

        let content = column()
            .gap(sp(4.))
            .child(
                column()
                    .p(sp(12.))
                    .mb(sp(4.))
                    .rounded(sp(12.))
                    .bg(ca(SURFACE))
                    .gap(sp(10.))
                    .child(
                        row()
                            .gap(sp(12.))
                            .child(
                                div()
                                    .size(sp(44.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(ca(SURFACE_HOVER))
                                    .border_2()
                                    .border_color(if signed_in {
                                        c(ACCENT)
                                    } else {
                                        ca(BORDER_MEDIUM)
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icons::icon(icons::PERSON, 22., cha(FG_PRIMARY))),
                            )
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
                                            .text_color(ca(FG_TERTIARY))
                                            .child(profile_subtitle),
                                    ),
                            ),
                    )
                    .child(
                        row()
                            .gap(sp(8.))
                            .child(
                                div()
                                    .id("menu-switch-profile")
                                    .flex_1()
                                    .h(sp(34.))
                                    .rounded_full()
                                    .bg(ca(SURFACE_HOVER))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(sp(6.))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .whitespace_nowrap()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                    .child("Switch profile")
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.dropdown = Dropdown::None;
                                        s.navigate(Page::UserProfiles);
                                        cx.notify();
                                    }))
                                    .tip("Switch or manage user profiles"),
                            )
                            .child(
                                div()
                                    .id("menu-auth-btn")
                                    .flex_1()
                                    .h(sp(34.))
                                    .rounded_full()
                                    .bg(if signed_in { ca(SURFACE_HOVER) } else { c(ACCENT) })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(sp(6.))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .whitespace_nowrap()
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        if signed_in {
                                            s.bg(ca(SURFACE_STRONG))
                                        } else {
                                            s.bg(c(ACCENT_HOVER))
                                        }
                                    })
                                    .child(if signed_in {
                                        "Log out"
                                    } else {
                                        "Log in / Sign up"
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.dropdown = Dropdown::None;
                                        if has_sync {
                                            s.sign_out_sync();
                                        } else if stremio_linked {
                                            s.unlink_account();
                                        } else {
                                            s.screen.settings_section =
                                                crate::SettingsSection::Account;
                                            s.navigate(Page::Settings);
                                        }
                                        cx.notify();
                                    }))
                                    .tip(if has_sync {
                                        "Sign out of Lumenfin Cloud Sync"
                                    } else if stremio_linked {
                                        "Unlink Stremio account"
                                    } else {
                                        "Sign in or create a Lumenfin Sync account"
                                    }),
                            ),
                    ),
            )
            .child(menu_row(
                "menu-addons",
                icons::ADDONS_OUTLINE,
                "Add-ons",
                None,
                "Manage installed and community add-ons",
                Some("5"),
                Box::new(|s, _| s.navigate(Page::Addons)),
            ))
            .child(menu_row(
                "menu-settings",
                icons::SETTINGS_OUTLINE,
                "Settings",
                None,
                "Open application settings",
                Some("6"),
                Box::new(|s, _| s.navigate(Page::Settings)),
            ))
            .child(menu_row(
                "menu-continue",
                icons::PLAY,
                "Continue Watching",
                None,
                "View in-progress titles",
                None,
                Box::new(|s, _| s.navigate(Page::ContinueWatching)),
            ))
            .child(menu_row(
                "menu-downloads",
                icons::DOWNLOAD,
                "Downloads",
                Some("Soon"),
                "View offline downloads",
                None,
                Box::new(|s, _| s.navigate(Page::Downloads)),
            ))
            .child(menu_row(
                "menu-play-url",
                icons::LINK,
                "Play URL / Magnet link",
                None,
                "Play a stream or magnet URL from clipboard",
                None,
                Box::new(|s, cx| {
                    if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        s.play_direct_url(text.trim());
                    } else {
                        s.show_toast("Copy an HTTP/HTTPS stream or magnet URL first.");
                    }
                }),
            ))
            .child(menu_row(
                "menu-shortcuts",
                icons::KEYBOARD,
                "Keyboard Shortcuts",
                None,
                "View keyboard shortcuts",
                Some("Ctrl+/"),
                Box::new(|s, _| s.open_modal(Modal::Shortcuts)),
            ))
            .child(menu_row(
                "menu-help",
                icons::HELP,
                "Help & Feedback",
                None,
                "Open help, support, and feedback",
                None,
                Box::new(|s, _| {
                    s.navigate(Page::Settings);
                    s.screen.settings_section = SettingsSection::Help;
                }),
            ));

        div()
            .id("profile-menu-dropdown")
            .absolute()
            .top(sp(54.))
            .right_0()
            .w(sp(296.))
            .max_h(max_h)
            .overflow_y_scroll()
            .p(sp(10.))
            .rounded(sp(18.))
            .bg(glass_modal_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(content)
    }
}
