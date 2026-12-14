use crate::{
    ActiveInput, Dropdown, Modal, Page, Session,
    store::NavStyle,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

impl Session {
    pub fn render_nav_chrome(&self, window: &Window, cx: &Context<Self>) -> Div {
        match self.data.nav_style {
            NavStyle::Minimalistic => self.render_floating_nav(window, cx),
            NavStyle::Standard => self.render_standard_top_bar(window, cx),
        }
    }

    /// Mode B (Default): Stremio 6.2.0 Minimalistic FloatingNavBar (matches live Stremio Desktop window).
    fn render_floating_nav(&self, window: &Window, cx: &Context<Self>) -> Div {
        let page = self.screen.page;
        let is_details = page == Page::Details;
        let simplified = matches!(page, Page::Details | Page::UserProfiles | Page::Intro);
        let is_search = page == Page::Search;
        let fullscreen = window.is_fullscreen();

        // Left circular frosted pill: Back `<` on Details/secondary pages, Logo on top-level tabs.
        let left_pill = if is_details || !self.back.is_empty() {
            div()
                .id("float-back-btn")
                .size(sp(46.))
                .rounded_full()
                .bg(ca(OVERLAY_NAV))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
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
        } else {
            div()
                .id("float-logo-btn")
                .size(sp(46.))
                .rounded_full()
                .bg(ca(OVERLAY_NAV))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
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
        };

        // Center frosted RoutePill (or expanded search pill on Search).
        let center_slot = if simplified {
            div()
        } else if is_search {
            self.render_floating_search_pill(cx)
        } else {
            let mut pill = div()
                .h(sp(46.))
                .p(sp(4.))
                .rounded_full()
                .bg(ca(OVERLAY_NAV))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .gap(sp(2.))
                .shadow_md();

            for (idx, (p, _label, filled_ic, outline_ic)) in [
                (Page::Board, "Board", icons::HOME, icons::HOME_OUTLINE),
                (
                    Page::Discover,
                    "Discover",
                    icons::DISCOVER,
                    icons::DISCOVER_OUTLINE,
                ),
                (
                    Page::Library,
                    "Library",
                    icons::LIBRARY,
                    icons::LIBRARY_OUTLINE,
                ),
                (
                    Page::Calendar,
                    "Calendar",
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
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| {
                            if active {
                                s.bg(c(ACCENT_HOVER))
                            } else {
                                s.bg(ca(SURFACE_HOVER))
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
                        })),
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
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::SEARCH, 19., cha(FG_SECONDARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.open_search();
                            cx.notify();
                        })),
                );
            pill
        };

        // Right circular frosted action pills: Fullscreen + Profile Avatar trigger.
        let menu_open = self.dropdown == Dropdown::ProfileMenu;
        let right_slot = div()
            .relative()
            .flex()
            .items_center()
            .gap(sp(8.))
            .child(
                div()
                    .id("float-fullscreen")
                    .size(sp(46.))
                    .rounded_full()
                    .bg(ca(OVERLAY_NAV))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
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
                    .on_click(|_, w, _| w.toggle_fullscreen()),
            )
            .child(
                div()
                    .id("float-profile-btn")
                    .size(sp(46.))
                    .rounded_full()
                    .bg(ca(OVERLAY_NAV))
                    .border_2()
                    .border_color(if menu_open || self.data.account.is_some() {
                        c(ACCENT)
                    } else {
                        ca(BORDER_MEDIUM)
                    })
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
                    })),
            )
            .when(menu_open, |d| d.child(self.render_profile_menu(cx)));

        div()
            .absolute()
            .top(sp(14.))
            .left(sp(20.))
            .right(sp(20.))
            .h(sp(48.))
            .flex()
            .items_center()
            .justify_between()
            .child(div().flex_1().flex().items_center().child(left_pill))
            .child(center_slot)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(right_slot),
            )
    }

    fn render_floating_search_pill(&self, cx: &Context<Self>) -> Div {
        let focused = self.active_input == ActiveInput::Search;
        let query = self.input.clone();
        let show_dropdown = self.dropdown == Dropdown::SearchDropdown
            && (!self.data.search_history.is_empty() || !query.is_empty());
        div()
            .relative()
            .child(
                div()
                    .id("float-search-pill")
                    .w(sp(420.))
                    .h(sp(46.))
                    .p(sp(4.))
                    .rounded_full()
                    .bg(ca(OVERLAY_NAV))
                    .border_1()
                    .border_color(if focused {
                        ca(BORDER_ACTIVE)
                    } else {
                        ca(BORDER_MEDIUM)
                    })
                    .flex()
                    .items_center()
                    .gap(sp(6.))
                    .shadow_md()
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.active_input = ActiveInput::Search;
                        s.dropdown = Dropdown::SearchDropdown;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id("float-search-back")
                            .size(sp(38.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::CHEVRON_BACK, 18., cha(FG_PRIMARY)))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.navigate(Page::Board);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if query.is_empty() {
                                ca(FG_TERTIARY)
                            } else {
                                ca(FG_PRIMARY)
                            })
                            .child(if query.is_empty() {
                                "Search or paste link".to_owned()
                            } else if focused {
                                format!("{query}│")
                            } else {
                                query.clone()
                            }),
                    )
                    .child(
                        div()
                            .id("float-search-action")
                            .size(sp(38.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(
                                if query.is_empty() {
                                    icons::SEARCH
                                } else {
                                    icons::CLOSE
                                },
                                17.,
                                cha(FG_SECONDARY),
                            ))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                if s.input.is_empty() {
                                    s.search();
                                } else {
                                    s.input.clear();
                                    s.screen.query.clear();
                                    s.screen.shelves.clear();
                                    s.active_input = ActiveInput::Search;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .when(show_dropdown, |d| d.child(self.render_search_dropdown(cx)))
    }

    /// Mode A: Stremio 6.2.0 Standard Top HorizontalNavBar.
    fn render_standard_top_bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let page = self.screen.page;
        let is_details = page == Page::Details;
        let fullscreen = window.is_fullscreen();
        let menu_open = self.dropdown == Dropdown::ProfileMenu;

        let left = if is_details || !self.back.is_empty() {
            div()
                .w(sp(84.))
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
                        })),
                )
        } else {
            div()
                .w(sp(84.))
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
                        .child(icons::icon(icons::BRAND, 34., ch(ACCENT)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.navigate(Page::Board);
                            cx.notify();
                        })),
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
            let show_dropdown = self.dropdown == Dropdown::SearchDropdown
                && page == Page::Search
                && !self.data.search_history.is_empty();
            div()
                .relative()
                .child(
                    div()
                        .id("std-search-bar")
                        .w(sp(440.))
                        .h(sp(44.))
                        .px(sp(20.))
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
                        .justify_between()
                        .cursor_text()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.open_search();
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if query.is_empty() {
                                    ca(FG_TERTIARY)
                                } else {
                                    ca(FG_PRIMARY)
                                })
                                .child(if query.is_empty() {
                                    "Search or paste link".to_owned()
                                } else if focused {
                                    format!("{query}│")
                                } else {
                                    query.clone()
                                }),
                        )
                        .child(icons::icon(icons::SEARCH, 18., cha(FG_SECONDARY))),
                )
                .when(show_dropdown, |d| d.child(self.render_search_dropdown(cx)))
        };

        let right = div()
            .relative()
            .flex()
            .items_center()
            .gap(sp(8.))
            .pr(sp(16.))
            .child(
                div()
                    .id("std-fullscreen")
                    .size(sp(44.))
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
                        cha(FG_SECONDARY),
                    ))
                    .on_click(|_, w, _| w.toggle_fullscreen()),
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
                            .rounded_full()
                            .bg(ca(SURFACE))
                            .border_2()
                            .border_color(c(ACCENT))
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
                    })),
            )
            .when(menu_open, |d| d.child(self.render_profile_menu(cx)));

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

    /// Mode A: Stremio 6.2.0 Standard Left VerticalNavBar (icon rail with 6 tabs).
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

        for (idx, (p, label, filled_ic, outline_ic)) in [
            (Page::Board, "Board", icons::HOME, icons::HOME_OUTLINE),
            (
                Page::Discover,
                "Discover",
                icons::DISCOVER,
                icons::DISCOVER_OUTLINE,
            ),
            (
                Page::Library,
                "Library",
                icons::LIBRARY,
                icons::LIBRARY_OUTLINE,
            ),
            (
                Page::Calendar,
                "Calendar",
                icons::CALENDAR,
                icons::CALENDAR_OUTLINE,
            ),
            (Page::Addons, "Addons", icons::ADDONS, icons::ADDONS_OUTLINE),
            (
                Page::Settings,
                "Settings",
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
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(
                        if active { filled_ic } else { outline_ic },
                        24.,
                        if active { ch(ACCENT) } else { cha(FG_TERTIARY) },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if active { ch(ACCENT) } else { cha(FG_TERTIARY) })
                            .child(label),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.navigate(p);
                        cx.notify();
                    })),
            );
        }
        rail
    }

    fn render_search_dropdown(&self, cx: &Context<Self>) -> Stateful<Div> {
        let mut hist = row().flex_wrap().gap(sp(8.));
        for (i, q) in self.data.search_history.iter().take(8).enumerate() {
            let q_clone = q.clone();
            hist = hist.child(
                div()
                    .id(("search-hist", i))
                    .h(sp(32.))
                    .px(sp(14.))
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .flex()
                    .items_center()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(q.clone())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.input = q_clone.clone();
                        s.dropdown = Dropdown::None;
                        s.search();
                        cx.notify();
                    })),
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
            .bg(c(MODAL_BG))
            .border_1()
            .border_color(ca(BORDER_MEDIUM))
            .shadow_lg()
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
                            })),
                    ),
            )
            .child(hist)
    }

    fn render_profile_menu(&self, cx: &Context<Self>) -> Stateful<Div> {
        let linked = self.data.account.is_some();
        let menu_row = |id: &'static str,
                        ic: &'static [u8],
                        label: &'static str,
                        badge: Option<&'static str>,
                        action: SessionAction| {
            div()
                .id(id)
                .h(sp(42.))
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
                        .gap(sp(12.))
                        .child(icons::icon(ic, 18., cha(FG_SECONDARY)))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_PRIMARY))
                                .child(label),
                        ),
                )
                .when_some(badge, |d, b| {
                    d.child(
                        div()
                            .px(sp(6.))
                            .py(sp(2.))
                            .rounded_full()
                            .bg(ca(WARNING_SOFT))
                            .text_xs()
                            .text_color(c(WARNING))
                            .child(b),
                    )
                })
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.dropdown = Dropdown::None;
                    action(s, cx);
                    cx.notify();
                }))
        };

        div()
            .id("profile-menu-dropdown")
            .absolute()
            .top(sp(54.))
            .right_0()
            .w(sp(296.))
            .p(sp(10.))
            .rounded(sp(18.))
            .bg(c(MODAL_BG))
            .border_1()
            .border_color(ca(BORDER_MEDIUM))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(sp(4.))
            .on_click(|_, _, cx| cx.stop_propagation())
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
                                    .rounded_full()
                                    .bg(ca(SURFACE_HOVER))
                                    .border_2()
                                    .border_color(c(ACCENT))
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
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ca(FG_PRIMARY))
                                            .child(if linked {
                                                "Stremio Account"
                                            } else {
                                                "Guest Profile"
                                            }),
                                    )
                                    .child(div().text_xs().text_color(ca(FG_TERTIARY)).child(
                                        if linked {
                                            "Linked via device code"
                                        } else {
                                            "Local profile"
                                        },
                                    )),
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
                                    .cursor_pointer()
                                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                    .child("Switch profile")
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.dropdown = Dropdown::None;
                                        s.navigate(Page::UserProfiles);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("menu-auth-btn")
                                    .flex_1()
                                    .h(sp(34.))
                                    .rounded_full()
                                    .bg(if linked { ca(SURFACE_HOVER) } else { c(ACCENT) })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(sp(6.))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        if linked {
                                            s.bg(ca(SURFACE_STRONG))
                                        } else {
                                            s.bg(c(ACCENT_HOVER))
                                        }
                                    })
                                    .child(if linked {
                                        "Log out"
                                    } else {
                                        "Log in / Sign up"
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.dropdown = Dropdown::None;
                                        if linked {
                                            s.data.account = None;
                                            s.save();
                                            s.show_toast("Unlinked Stremio account.");
                                        } else {
                                            s.navigate(Page::Intro);
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(menu_row(
                "menu-addons",
                icons::ADDONS_OUTLINE,
                "Addons",
                None,
                Box::new(|s, _| s.navigate(Page::Addons)),
            ))
            .child(menu_row(
                "menu-settings",
                icons::SETTINGS_OUTLINE,
                "Settings",
                None,
                Box::new(|s, _| s.navigate(Page::Settings)),
            ))
            .child(menu_row(
                "menu-continue",
                icons::PLAY,
                "Continue Watching",
                None,
                Box::new(|s, _| s.navigate(Page::ContinueWatching)),
            ))
            .child(menu_row(
                "menu-downloads",
                icons::DOWNLOAD,
                "Downloads",
                Some("Soon"),
                Box::new(|s, _| s.navigate(Page::Downloads)),
            ))
            .child(menu_row(
                "menu-play-url",
                icons::LINK,
                "Play URL / Magnet link",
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
                Box::new(|s, _| s.modal = Modal::Shortcuts),
            ))
            .child(menu_row(
                "menu-help",
                icons::HELP,
                "Help & Feedback",
                None,
                Box::new(|_, cx| cx.open_url("https://stremio.zendesk.com/hc/en-us")),
            ))
    }
}
