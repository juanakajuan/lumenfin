use crate::{
    ActiveInput, CINEMA, Dropdown, Page, Session, SettingsSection, Shelf,
    addon::Meta,
    store::Entry,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};
use std::collections::HashSet;

fn capitalize_kind(kind: &str) -> String {
    if kind.eq_ignore_ascii_case("tv") {
        return "TV".to_owned();
    }
    let mut chars = kind.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn see_all_btn(
    id: impl Into<ElementId>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(34.))
        .px(sp(14.))
        .rounded_full()
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(6.))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_SECONDARY))
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
        .child("See All")
        .child(icons::icon(icons::CHEVRON_FORWARD, 14., cha(FG_SECONDARY)))
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

fn skeleton_card() -> Div {
    div()
        .w(sp(162.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(sp(8.))
        .child(
            div()
                .w(sp(162.))
                .h(sp(237.))
                .rounded(sp(12.))
                .bg(ca(SURFACE)),
        )
        .child(div().w(sp(116.)).h(sp(13.)).rounded(sp(4.)).bg(ca(SURFACE)))
}

impl Session {
    pub fn render_board(&mut self, cols: usize, cx: &Context<Self>) -> Div {
        let mut scroll = div()
            .id(("board-scroll", self.generation))
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col();

        let spotlight_items: Vec<Meta> = if self.data.show_spotlight {
            self.screen
                .shelves
                .first()
                .map(|s| s.items.iter().take(6).cloned().collect())
                .unwrap_or_default()
        } else {
            vec![]
        };

        let first_loading =
            self.data.show_spotlight && self.screen.shelves.first().is_some_and(|s| s.loading);

        let has_spotlight = if !spotlight_items.is_empty() {
            scroll = scroll.child(self.render_spotlight_hero(&spotlight_items, cx));
            true
        } else if first_loading {
            scroll = scroll.child(self.render_spotlight_skeleton());
            true
        } else {
            false
        };

        let mut rows_body = div()
            .w_full()
            .px(sp(32.))
            .pb(sp(56.))
            .flex()
            .flex_col()
            .gap(sp(28.));

        rows_body = if has_spotlight {
            rows_body.mt(sp(-20.))
        } else if self.data.show_spotlight {
            rows_body.pt(sp(88.))
        } else {
            rows_body.pt(sp(16.))
        };

        if self.server_online == Some(false) && !self.data.dismissed_server_warning {
            rows_body = rows_body.child(self.render_server_warning(cx));
        }

        if self.data.history.iter().any(|e| !e.watched) {
            rows_body = rows_body.child(self.render_continue_watching_row(cx));
        }

        let shelves = self.screen.shelves.clone();
        if shelves.is_empty() && !self.installing {
            rows_body = rows_body.child(
                div()
                    .w_full()
                    .py(sp(64.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(16.))
                    .child(icons::icon(icons::ADDONS_OUTLINE, 44., cha(FG_TERTIARY)))
                    .child(heading("No catalogs installed"))
                    .child(caption(
                        "Install Cinemeta or add a Stremio add-on to populate your Board.",
                    ))
                    .child(
                        row()
                            .mt(sp(8.))
                            .gap(sp(12.))
                            .child(action_pill_btn(
                                "board-install-cinemeta",
                                Some(icons::ADD),
                                "Install Cinemeta",
                                cx,
                                |s, _| s.install(CINEMA.into(), true),
                            ))
                            .child(surface_pill_btn(
                                "board-open-addons",
                                Some(icons::ADDONS_OUTLINE),
                                "Browse Addons",
                                cx,
                                |s, _| s.navigate(Page::Addons),
                            )),
                    ),
            );
        } else {
            let skel_count = cols.max(6);
            for (i, shelf) in shelves.into_iter().enumerate() {
                rows_body =
                    rows_body.child(self.render_catalog_row("board", i, shelf, skel_count, 16, cx));
            }
        }

        if !self.data.history.iter().any(|e| e.meta.kind == "tv") {
            rows_body = rows_body.child(
                row()
                    .w_full()
                    .justify_between()
                    .px(sp(18.))
                    .py(sp(14.))
                    .rounded(sp(12.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .child(
                        row()
                            .gap(sp(12.))
                            .child(icons::icon(icons::TV, 20., cha(FG_TERTIARY)))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_SECONDARY))
                                    .child("Live TV Channels"),
                            )
                            .child(not_implemented_badge()),
                    )
                    .child(muted("Live TV Continue Watching & EPG")),
            );
        }

        div().size_full().child(scroll.child(rows_body))
    }

    fn render_spotlight_hero(&mut self, items: &[Meta], cx: &Context<Self>) -> Div {
        let count = items.len();
        let active_idx = self.screen.spotlight_index % count;
        let item = items[active_idx].clone();

        let backdrop = self.art_cover(item.background.as_ref().or(item.poster.as_ref()));

        let logo_el = item
            .logo
            .as_ref()
            .map(|_| self.art_contain(item.logo.as_ref()));
        let logo_loaded = item
            .logo
            .as_ref()
            .and_then(|u| self.art.get(u))
            .is_some_and(Option::is_some);

        let title_item = item.clone();
        let title_block = if logo_loaded && let Some(logo) = logo_el {
            div()
                .id("spotlight-title")
                .h(sp(88.))
                .max_w(sp(360.))
                .cursor_pointer()
                .child(logo)
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.details(title_item.clone());
                    cx.notify();
                }))
        } else {
            div()
                .id("spotlight-title")
                .text_3xl()
                .font_weight(FontWeight::BOLD)
                .text_color(ca(FG_PRIMARY))
                .cursor_pointer()
                .child(item.name.clone())
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.details(title_item.clone());
                    cx.notify();
                }))
        };

        let mut facts = row().gap(sp(18.)).flex_wrap();
        if let Some(year) = &item.year {
            facts = facts.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .child(year.clone()),
            );
        }
        if let Some(runtime) = &item.runtime {
            facts = facts.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .child(runtime.clone()),
            );
        }
        if let Some(rating) = &item.rating {
            facts = facts.child(imdb_badge(rating));
        }
        if !item.genres.is_empty() {
            let genres = item
                .genres
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            facts = facts.child(div().text_sm().text_color(ca(FG_SECONDARY)).child(genres));
        }

        let watch_item = item.clone();
        let lib_item = item.clone();
        let in_library = self.is_in_library(&item);

        let lib_btn = div()
            .relative()
            .child(circle_icon_btn(
                "spotlight-library",
                48.,
                if in_library {
                    icons::LIBRARY
                } else {
                    icons::LIBRARY_OUTLINE
                },
                20.,
                in_library,
                cx,
                move |s, _| s.toggle_library(lib_item.clone()),
            ))
            .when(in_library, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(sp(-2.))
                        .right(sp(-2.))
                        .size(sp(18.))
                        .rounded_full()
                        .bg(c(ACCENT))
                        .border_1()
                        .border_color(c(BG_PRIMARY))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icons::CHECK, 10., cha(FG_PRIMARY))),
                )
            });

        let mut actions = row()
            .mt(sp(6.))
            .gap(sp(12.))
            .child(accent_pill_btn(
                "spotlight-watch",
                Some(icons::PLAY),
                "Watch",
                cx,
                move |s, _| s.details(watch_item.clone()),
            ))
            .child(lib_btn);

        if let Some(trailer) = &item.trailer {
            let url = trailer.to_string();
            actions = actions.child(circle_icon_btn(
                "spotlight-trailer",
                48.,
                icons::TRAILER,
                20.,
                false,
                cx,
                move |_, cx| cx.open_url(&url),
            ));
        }

        let mut content = div()
            .absolute()
            .left(sp(44.))
            .bottom(sp(56.))
            .w(sp(560.))
            .flex()
            .flex_col()
            .gap(sp(14.))
            .child(title_block)
            .child(facts);

        if let Some(desc) = &item.description {
            content = content.child(
                div()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .line_clamp(3)
                    .child(desc.clone()),
            );
        }
        content = content.child(actions);

        let mut bars = row().gap(sp(6.)).px(sp(4.));
        for idx in 0..count {
            let active = idx == active_idx;
            bars = bars.child(
                div()
                    .id(("spotlight-dot", idx))
                    .h(sp(5.))
                    .w(sp(if active { 36. } else { 18. }))
                    .rounded_full()
                    .bg(if active { c(ACCENT) } else { ca(0xffffff4d) })
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.bg(c(ACCENT_HOVER))
                        } else {
                            s.bg(ca(FG_SECONDARY))
                        }
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.screen.spotlight_index = idx;
                        cx.notify();
                    })),
            );
        }

        let paused = self.screen.spotlight_paused;
        let pager = div()
            .absolute()
            .right(sp(36.))
            .bottom(sp(58.))
            .flex()
            .items_center()
            .gap(sp(8.))
            .child(circle_icon_btn(
                "spotlight-prev",
                38.,
                icons::CHEVRON_BACK,
                16.,
                false,
                cx,
                move |s, _| {
                    s.screen.spotlight_index =
                        (s.screen.spotlight_index % count + count - 1) % count;
                },
            ))
            .child(bars)
            .child(circle_icon_btn(
                "spotlight-next",
                38.,
                icons::CHEVRON_FORWARD,
                16.,
                false,
                cx,
                move |s, _| {
                    s.screen.spotlight_index = (s.screen.spotlight_index % count + 1) % count;
                },
            ))
            .child(circle_icon_btn(
                "spotlight-pause",
                38.,
                if paused { icons::PLAY } else { icons::PAUSE },
                14.,
                paused,
                cx,
                |s, _| {
                    s.screen.spotlight_paused = !s.screen.spotlight_paused;
                },
            ));

        div()
            .w_full()
            .h(sp(470.))
            .relative()
            .overflow_hidden()
            .flex_shrink_0()
            .bg(c(CARD_BG))
            .child(div().absolute().inset_0().child(backdrop))
            .child(div().absolute().inset_0().bg(scrim_left()))
            .child(div().absolute().inset_0().bg(scrim_bottom()))
            .child(div().absolute().inset_0().bg(scrim_top()))
            .child(content)
            .child(pager)
    }

    fn render_spotlight_skeleton(&self) -> Div {
        div()
            .w_full()
            .h(sp(470.))
            .relative()
            .overflow_hidden()
            .flex_shrink_0()
            .bg(c(CARD_BG))
            .child(div().absolute().inset_0().bg(scrim_left()))
            .child(div().absolute().inset_0().bg(scrim_bottom()))
            .child(div().absolute().inset_0().bg(scrim_top()))
            .child(
                div()
                    .absolute()
                    .left(sp(44.))
                    .bottom(sp(56.))
                    .w(sp(520.))
                    .flex()
                    .flex_col()
                    .gap(sp(14.))
                    .child(
                        div()
                            .w(sp(280.))
                            .h(sp(44.))
                            .rounded(sp(10.))
                            .bg(ca(SURFACE)),
                    )
                    .child(div().w(sp(220.)).h(sp(16.)).rounded(sp(6.)).bg(ca(SURFACE)))
                    .child(div().w(sp(460.)).h(sp(44.)).rounded(sp(8.)).bg(ca(SURFACE)))
                    .child(
                        row()
                            .mt(sp(6.))
                            .gap(sp(12.))
                            .child(div().w(sp(124.)).h(sp(48.)).rounded_full().bg(ca(SURFACE)))
                            .child(div().size(sp(48.)).rounded_full().bg(ca(SURFACE))),
                    ),
            )
    }

    fn render_server_warning(&self, cx: &Context<Self>) -> Div {
        row()
            .w_full()
            .justify_between()
            .gap(sp(16.))
            .bg(ca(WARNING_SOFT))
            .border_1()
            .border_color(c(WARNING))
            .rounded(sp(12.))
            .px(sp(16.))
            .py(sp(12.))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(12.))
                    .child(icons::icon(icons::WARNING, 20., ch(WARNING)))
                    .child(
                        div()
                            .text_sm()
                            .text_color(ca(FG_PRIMARY))
                            .child(
                                self.engine_stats.error.clone().unwrap_or_else(|| {
                                    "Built-in Rust streaming engine failed to start. Open Settings → Streaming to retry.".into()
                                }),
                            ),
                    ),
            )
            .child(
                row()
                    .gap(sp(8.))
                    .flex_shrink_0()
                    .child(surface_pill_btn(
                        "server-warn-settings",
                        Some(icons::SETTINGS_OUTLINE),
                        "Open Settings",
                        cx,
                        |s, _| {
                            s.navigate(Page::Settings);
                            s.screen.settings_section = SettingsSection::Streaming;
                        },
                    ))
                    .child(surface_pill_btn(
                        "server-warn-dismiss",
                        Some(icons::CLOSE),
                        "Dismiss",
                        cx,
                        |s, _| {
                            s.data.dismissed_server_warning = true;
                            s.save();
                        },
                    )),
            )
    }

    fn render_continue_watching_row(&mut self, cx: &Context<Self>) -> Div {
        let mut seen = HashSet::new();
        let entries: Vec<Entry> = self
            .data
            .history
            .iter()
            .filter(|e| !e.watched && seen.insert((e.meta.kind.clone(), e.meta.id.clone())))
            .take(16)
            .cloned()
            .collect();

        let header = row()
            .w_full()
            .justify_between()
            .child(heading("Continue Watching"))
            .child(see_all_btn("cw-see-all", cx, |s, _| {
                s.navigate(Page::ContinueWatching);
            }));

        let mut strip = div()
            .id("cw-row")
            .w_full()
            .overflow_x_scroll()
            .flex()
            .gap(sp(16.))
            .pb(sp(6.));

        for (idx, entry) in entries.into_iter().enumerate() {
            let pct = if entry.duration > 0. {
                (entry.position / entry.duration) as f32
            } else {
                0.05
            };
            let click_meta = entry.meta.clone();
            let click_video = entry.video_id.clone();
            let dismiss_kind = entry.meta.kind.clone();
            let dismiss_id = entry.meta.id.clone();
            strip = strip.child(self.poster_card(
                ("cw-card", idx),
                entry.meta,
                CardOptions {
                    width: 162.,
                    progress: Some(pct),
                    show_dismiss: true,
                    show_play_overlay: true,
                    ..Default::default()
                },
                cx,
                move |s, _| s.details_with_episode(click_meta.clone(), click_video.clone()),
                Some(Box::new(move |s, _| {
                    s.data.history.retain(|h| {
                        h.watched || h.meta.kind != dismiss_kind || h.meta.id != dismiss_id
                    });
                    s.save();
                    s.show_toast("Removed from Continue Watching.");
                })),
            ));
        }

        column().w_full().gap(sp(14.)).child(header).child(strip)
    }

    fn render_catalog_row(
        &mut self,
        prefix: &'static str,
        shelf_idx: usize,
        shelf: Shelf,
        skel_count: usize,
        item_cap: usize,
        cx: &Context<Self>,
    ) -> Div {
        let addon_idx = shelf.addon;
        let catalog_for_click = shelf.catalog.clone();
        let title = format!(
            "{} - {}",
            shelf.catalog.name,
            capitalize_kind(&shelf.catalog.kind)
        );

        let header = row()
            .w_full()
            .justify_between()
            .child(heading(title))
            .child(see_all_btn(
                SharedString::from(format!("{prefix}-see-all-{shelf_idx}")),
                cx,
                move |s, _| s.discover(addon_idx, catalog_for_click.clone(), String::new()),
            ));

        let body: AnyElement = if shelf.loading {
            let mut strip = div()
                .id(SharedString::from(format!("{prefix}-skel-{shelf_idx}")))
                .w_full()
                .overflow_x_scroll()
                .flex()
                .gap(sp(16.))
                .pb(sp(8.));
            for _ in 0..skel_count {
                strip = strip.child(skeleton_card());
            }
            strip.into_any_element()
        } else if let Some(err) = shelf.error {
            row()
                .w_full()
                .justify_between()
                .p(sp(16.))
                .rounded(sp(12.))
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .child(
                    row()
                        .gap(sp(10.))
                        .child(icons::icon(icons::WARNING, 18., ch(WARNING)))
                        .child(caption(err)),
                )
                .child(surface_pill_btn(
                    SharedString::from(format!("{prefix}-retry-{shelf_idx}")),
                    Some(icons::REFRESH),
                    "Retry",
                    cx,
                    move |s, _| s.load(shelf_idx),
                ))
                .into_any_element()
        } else if shelf.items.is_empty() {
            div()
                .w_full()
                .p(sp(16.))
                .rounded(sp(12.))
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .child(caption("No items found in this catalog."))
                .into_any_element()
        } else {
            let mut strip = div()
                .id(SharedString::from(format!("{prefix}-shelf-{shelf_idx}")))
                .w_full()
                .overflow_x_scroll()
                .flex()
                .gap(sp(16.))
                .pb(sp(8.));
            for (j, item) in shelf.items.into_iter().take(item_cap).enumerate() {
                let watched = self.is_watched(item.video_id());
                let click_item = item.clone();
                strip = strip.child(self.poster_card(
                    SharedString::from(format!("{prefix}-card-{shelf_idx}-{j}")),
                    item,
                    CardOptions {
                        width: 162.,
                        watched,
                        ..Default::default()
                    },
                    cx,
                    move |s, _| s.details(click_item.clone()),
                    None,
                ));
            }
            strip.into_any_element()
        };

        column().w_full().gap(sp(14.)).child(header).child(body)
    }

    pub fn render_search(&mut self, cols: usize, cx: &Context<Self>) -> Div {
        let mut scroll = div()
            .id(("search-scroll", self.generation))
            .size_full()
            .overflow_y_scroll()
            .px(sp(32.))
            .pb(sp(56.));

        if self.screen.query.is_empty() {
            scroll = scroll.child(self.render_search_empty(cx));
        } else {
            scroll = scroll.child(self.render_search_results(cols, cx));
        }

        div().size_full().child(scroll)
    }

    fn render_search_empty(&self, cx: &Context<Self>) -> Div {
        let hints = [
            (icons::TRAILER, "Categories", "Movies, Series, Anime"),
            (icons::PERSON, "Persons", "Actors, Directors"),
            (icons::LINK, "Protocols", "Paste HTTP / stremio:// links"),
            (icons::TV, "Types", "IMDb IDs & Addon catalogs"),
        ];

        let mut grid = div()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(sp(36.))
            .max_w(sp(760.));

        for (ic, title, desc) in hints {
            grid = grid.child(
                div()
                    .w(sp(160.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(10.))
                    .child(
                        div()
                            .size(sp(76.))
                            .rounded(sp(20.))
                            .bg(ca(SURFACE))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(ic, 44., cha(FG_SECONDARY))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .text_center()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_TERTIARY))
                            .text_center()
                            .child(desc),
                    ),
            );
        }

        let mut empty = div()
            .w_full()
            .py(sp(64.))
            .flex()
            .flex_col()
            .items_center()
            .gap(sp(32.))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_TERTIARY))
                    .text_center()
                    .child("Search for movies, series, YouTube and TV channels"),
            )
            .child(grid);

        if !self.data.search_history.is_empty() {
            let mut pills = row().flex_wrap().justify_center().gap(sp(10.));
            for (idx, q) in self.data.search_history.iter().enumerate() {
                let q_click = q.clone();
                pills = pills.child(surface_pill_btn(
                    ("search-recent", idx),
                    Some(icons::SEARCH),
                    q.clone(),
                    cx,
                    move |s, _| {
                        s.input = q_click.clone();
                        s.dropdown = Dropdown::None;
                        s.search();
                    },
                ));
            }

            empty = empty.child(
                column()
                    .mt(sp(8.))
                    .max_w(sp(760.))
                    .items_center()
                    .gap(sp(14.))
                    .child(
                        row()
                            .gap(sp(16.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(ca(FG_TERTIARY))
                                    .child("RECENT SEARCHES"),
                            )
                            .child(
                                div()
                                    .id("search-clear-history")
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_SECONDARY))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(ca(FG_PRIMARY)))
                                    .child("Clear")
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.data.search_history.clear();
                                        s.save();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(pills),
            );
        }

        empty
    }

    fn render_search_results(&mut self, cols: usize, cx: &Context<Self>) -> Div {
        let mut results = div()
            .w_full()
            .pt(sp(16.))
            .flex()
            .flex_col()
            .gap(sp(28.))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(heading(format!(
                        "Search results for \"{}\"",
                        self.screen.query
                    )))
                    .child(surface_pill_btn(
                        "search-clear-query",
                        Some(icons::CLOSE),
                        "Clear",
                        cx,
                        |s, _| {
                            s.input.clear();
                            s.screen.query.clear();
                            s.screen.shelves.clear();
                            s.active_input = ActiveInput::Search;
                        },
                    )),
            );

        let shelves = self.screen.shelves.clone();
        if shelves.is_empty() {
            results = results.child(
                div()
                    .w_full()
                    .py(sp(64.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(16.))
                    .child(icons::icon(icons::SEARCH, 44., cha(FG_TERTIARY)))
                    .child(heading("No searchable addons installed"))
                    .child(caption(
                        "Install Cinemeta or another catalog add-on with search support.",
                    ))
                    .child(action_pill_btn(
                        "search-open-addons",
                        Some(icons::ADDONS_OUTLINE),
                        "Open Addons",
                        cx,
                        |s, _| s.navigate(Page::Addons),
                    )),
            );
        } else {
            let skel_count = cols.max(6);
            let item_cap = cols.max(5) * 2;
            for (i, shelf) in shelves.into_iter().enumerate() {
                results = results
                    .child(self.render_catalog_row("search", i, shelf, skel_count, item_cap, cx));
            }
        }

        results
    }
}
