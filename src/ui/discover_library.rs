use crate::{
    Dropdown, LibrarySort, Page, Session, SettingsSection,
    addon::{Catalog, Meta},
    calendar::{self, CalendarEpisode},
    profiles::{LockReason, ProfileLockState},
    ui::{
        board::{art_cover_rounded, open_genre_in_discover},
        components::*,
        icons,
        theme::*,
    },
};
use chrono::{Datelike, Local, NaiveDate};
use gpui::{prelude::*, *};
use std::cmp::Reverse;

fn kind_label(kind: &str) -> String {
    match kind {
        "movie" => "Movie".into(),
        "series" => "Series".into(),
        "tv" => "TV".into(),
        "channel" => "Channel".into(),
        "local" => "Local".into(),
        "other" => "Other".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "All".into(),
            }
        }
    }
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

fn month_short(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|d| d.pred_opt())
        .map_or(30, |d| d.day())
}

fn relative_date_label(date: NaiveDate, today: NaiveDate) -> String {
    match date.signed_duration_since(today).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ => format!("{} {}", month_short(date.month()), date.day()),
    }
}

struct LibraryRow {
    orig_idx: usize,
    last_hist: Option<usize>,
    times_watched: u32,
    watched: bool,
    progress: Option<f32>,
}

impl Session {
    pub fn render_discover(&mut self, cols: usize, cx: &Context<Self>) -> Div {
        let mut all_catalogs: Vec<(usize, Catalog)> = self
            .catalogs()
            .filter(|(_, c)| c.required.iter().all(|r| r == "genre"))
            .map(|(i, c)| (i, c.clone()))
            .collect();
        if all_catalogs.is_empty() {
            all_catalogs = self.catalogs().map(|(i, c)| (i, c.clone())).collect();
        }

        let mut types: Vec<String> = Vec::new();
        for (_, c) in &all_catalogs {
            if !types.contains(&c.kind) {
                types.push(c.kind.clone());
            }
        }

        let current_type = if self.screen.discover_type.is_empty() {
            types.first().cloned().unwrap_or_else(|| "movie".into())
        } else {
            self.screen.discover_type.clone()
        };

        let matching_catalogs: Vec<(usize, Catalog)> = all_catalogs
            .iter()
            .filter(|(_, c)| c.kind == current_type)
            .cloned()
            .collect();

        let active_addon = self.screen.shelves.first().map(|s| s.addon);
        let active_catalog = self.screen.shelves.first().map(|s| s.catalog.clone());
        let current_genre = self.screen.genre.clone();

        let type_open = self.dropdown == Dropdown::DiscoverType;
        let type_label = kind_label(&current_type);
        let mut type_dropdown = div().relative().child(
            dropdown_trigger(
                "discover-type-trigger",
                type_label,
                170.,
                type_open,
                Dropdown::DiscoverType,
                cx,
            )
            .tip("Select content type"),
        );
        if type_open {
            let mut list = div()
                .id("discover-type-list")
                .max_h(sp(284.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(sp(2.))
                .on_click(|_, _, cx| cx.stop_propagation());
            for (idx, kind) in types.iter().enumerate() {
                let target_cat = all_catalogs.iter().find(|(_, c)| c.kind == *kind).cloned();
                let selected = *kind == current_type;
                let kind_for_click = kind.clone();
                list = list.child(dropdown_option(
                    ("discover-type-opt", idx),
                    kind_label(kind),
                    selected,
                    cx,
                    move |s, _| {
                        if let Some((addon_idx, cat)) = target_cat.clone() {
                            s.discover(addon_idx, cat, String::new());
                        } else {
                            s.screen.discover_type = kind_for_click.clone();
                        }
                    },
                ));
            }
            type_dropdown =
                type_dropdown.child(deferred(dropdown_panel(170.).child(list)).with_priority(1));
        }

        let catalog_open = self.dropdown == Dropdown::DiscoverCatalog;
        let catalog_label = active_catalog
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Select catalog".into());
        let mut catalog_dropdown = div().relative().child(
            dropdown_trigger(
                "discover-catalog-trigger",
                catalog_label,
                220.,
                catalog_open,
                Dropdown::DiscoverCatalog,
                cx,
            )
            .tip("Select catalog"),
        );
        if catalog_open {
            let mut list = div()
                .id("discover-catalog-list")
                .max_h(sp(284.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(sp(2.))
                .on_click(|_, _, cx| cx.stop_propagation());
            if matching_catalogs.is_empty() {
                list = list.child(
                    div()
                        .px(sp(12.))
                        .py(sp(10.))
                        .child(muted("No catalogs installed")),
                );
            } else {
                for (idx, (addon_idx, cat)) in matching_catalogs.iter().enumerate() {
                    let duplicate_name = matching_catalogs
                        .iter()
                        .filter(|(_, other)| other.name == cat.name)
                        .count()
                        > 1;
                    let label = if duplicate_name {
                        let addon_name = self
                            .data
                            .addons
                            .get(*addon_idx)
                            .map(|a| a.name.as_str())
                            .unwrap_or("Addon");
                        format!("{} · {addon_name}", cat.name)
                    } else {
                        cat.name.clone()
                    };
                    let selected = active_addon == Some(*addon_idx)
                        && active_catalog
                            .as_ref()
                            .is_some_and(|c| c.id == cat.id && c.kind == cat.kind);
                    let addon_i = *addon_idx;
                    let cat_clone = cat.clone();
                    list = list.child(dropdown_option(
                        ("discover-cat-opt", idx),
                        label,
                        selected,
                        cx,
                        move |s, _| {
                            s.discover(addon_i, cat_clone.clone(), String::new());
                        },
                    ));
                }
            }
            catalog_dropdown =
                catalog_dropdown.child(deferred(dropdown_panel(220.).child(list)).with_priority(1));
        }

        let has_genres = active_catalog
            .as_ref()
            .is_some_and(|c| !c.genres.is_empty());
        let genre_open = has_genres && self.dropdown == Dropdown::DiscoverGenre;
        let genre_label = if current_genre.is_empty() {
            "All".to_owned()
        } else {
            current_genre.clone()
        };
        let mut genre_dropdown = div().relative().child(
            dropdown_trigger(
                "discover-genre-trigger",
                genre_label,
                190.,
                genre_open,
                Dropdown::DiscoverGenre,
                cx,
            )
            .tip("Filter by genre"),
        );
        if genre_open && let (Some(addon_idx), Some(cat)) = (active_addon, active_catalog) {
            let genre_required = cat.required.iter().any(|r| r == "genre");
            let mut list = div()
                .id("discover-genre-list")
                .max_h(sp(284.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(sp(2.))
                .on_click(|_, _, cx| cx.stop_propagation());
            if !genre_required {
                let cat_all = cat.clone();
                list = list.child(dropdown_option(
                    "discover-genre-all",
                    "All",
                    current_genre.is_empty(),
                    cx,
                    move |s, _| {
                        s.discover(addon_idx, cat_all.clone(), String::new());
                    },
                ));
            }
            for (idx, g) in cat.genres.iter().enumerate() {
                let cat_g = cat.clone();
                let g_clone = g.clone();
                let selected = current_genre == *g;
                list = list.child(dropdown_option(
                    ("discover-genre-opt", idx),
                    g.clone(),
                    selected,
                    cx,
                    move |s, _| {
                        s.discover(addon_idx, cat_g.clone(), g_clone.clone());
                    },
                ));
            }
            genre_dropdown =
                genre_dropdown.child(deferred(dropdown_panel(190.).child(list)).with_priority(1));
        }

        let mut filter_bar = div()
            .px(sp(24.))
            .py(sp(14.))
            .flex()
            .items_center()
            .gap(sp(14.))
            .child(type_dropdown)
            .child(catalog_dropdown);
        if has_genres {
            filter_bar = filter_bar.child(genre_dropdown);
        }

        let loading = self.screen.shelves.first().is_some_and(|s| s.loading);
        let more = self
            .screen
            .shelves
            .first()
            .is_some_and(|s| s.more && s.catalog.paginate);
        let error = self.screen.shelves.first().and_then(|s| s.error.clone());
        let item_count = self.screen.shelves.first().map_or(0, |s| s.items.len());
        let selected_idx = self
            .screen
            .discover_selected
            .min(item_count.saturating_sub(1));

        let mut missing_art = Vec::new();
        if let Some(shelf) = self.screen.shelves.first() {
            for meta in &shelf.items {
                if let Some(url) = meta.poster.as_ref().or(meta.background.as_ref())
                    && self.needs_art(url)
                {
                    missing_art.push(url.clone());
                }
            }
        }
        for url in missing_art {
            self.request_art(&url);
        }

        let history_index = HistoryIndex::build(&self.data);
        let mut grid = div().w_full().flex().flex_wrap().gap(sp(16.));
        if let Some(shelf) = self.screen.shelves.first() {
            for (idx, meta) in shelf.items.iter().enumerate() {
                let selected = idx == selected_idx;
                let watched = history_index.is_meta_watched(meta);
                let card = self.poster_card(
                    ("discover-card", idx),
                    meta,
                    CardOptions {
                        width: 152.,
                        selected,
                        watched,
                        ..Default::default()
                    },
                    cx,
                    move |s, _| {
                        if s.screen.discover_selected == idx {
                            if let Some(m) = s
                                .screen
                                .shelves
                                .first()
                                .and_then(|sh| sh.items.get(idx))
                                .cloned()
                            {
                                s.details(m);
                            }
                        } else {
                            s.screen.discover_selected = idx;
                        }
                    },
                    None,
                );
                grid = grid.child(card);
            }
        }

        if loading {
            let skeleton_count = (cols * 2).clamp(8, 16);
            for _ in 0..skeleton_count {
                grid = grid.child(skeleton_card(152.));
            }
        }

        let mut scroll_body = div()
            .id(("discover-grid", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(sp(24.))
            .pb(sp(32.))
            .flex()
            .flex_col()
            .gap(sp(20.));

        let has_inline_error = error.is_some() && item_count > 0;
        if let Some(ref err) = error
            && item_count == 0
        {
            scroll_body = scroll_body.child(
                column()
                    .p(sp(24.))
                    .rounded(sp(16.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .items_start()
                    .gap(sp(12.))
                    .child(heading("Could not load catalog"))
                    .child(caption(err.clone()))
                    .child(
                        surface_pill_btn(
                            "discover-retry",
                            Some(icons::REFRESH),
                            "Try again",
                            cx,
                            |s, _| {
                                if !s.screen.shelves.is_empty() {
                                    s.load(0);
                                }
                            },
                        )
                        .tip("Retry loading catalog"),
                    ),
            );
        } else if !loading && item_count == 0 {
            scroll_body = scroll_body.child(
                div()
                    .py(sp(64.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(12.))
                    .child(icons::icon(icons::DISCOVER_OUTLINE, 42., cha(FG_TERTIARY)))
                    .child(heading("No titles in this catalog"))
                    .child(caption(
                        "Try another catalog, genre, or install more addons.",
                    )),
            );
        } else {
            scroll_body = scroll_body.child(grid);
            if let Some(err) = error {
                scroll_body = scroll_body.child(
                    row()
                        .w_full()
                        .justify_between()
                        .gap(sp(12.))
                        .p(sp(14.))
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .child(
                            row()
                                .flex_1()
                                .min_w_0()
                                .gap(sp(10.))
                                .child(icons::icon(icons::WARNING, 18., ch(WARNING)))
                                .child(caption(err).flex_1().min_w_0().truncate()),
                        )
                        .child(
                            surface_pill_btn(
                                "discover-load-more-retry",
                                Some(icons::REFRESH),
                                "Retry",
                                cx,
                                |s, _| {
                                    if let Some(shelf) = s.screen.shelves.first()
                                        && !shelf.loading
                                    {
                                        s.load(0);
                                    }
                                },
                            )
                            .flex_shrink_0()
                            .tip("Retry loading more titles"),
                        ),
                );
            }
        }

        if more && item_count > 0 && !has_inline_error {
            let load_more_node: AnyElement = if loading {
                div()
                    .h(sp(40.))
                    .px(sp(18.))
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_TERTIARY))
                    .cursor_default()
                    .child("Loading…")
                    .into_any_element()
            } else {
                surface_pill_btn("discover-load-more", None, "Load more", cx, |s, _| {
                    if let Some(shelf) = s.screen.shelves.first()
                        && !shelf.loading
                    {
                        s.load(0);
                    }
                })
                .tip("Load more titles in this catalog")
                .into_any_element()
            };
            scroll_body = scroll_body.child(
                div()
                    .pt(sp(8.))
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(load_more_node),
            );
        }

        let left_col = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(filter_bar)
            .child(scroll_body);

        let selected_meta = self
            .screen
            .shelves
            .first()
            .and_then(|s| s.items.get(selected_idx).or_else(|| s.items.first()))
            .cloned();
        let right_panel = self.render_discover_preview(selected_meta, selected_idx, cx);

        div().size_full().flex().child(left_col).child(right_panel)
    }

    fn render_discover_preview(
        &mut self,
        meta: Option<Meta>,
        selected_idx: usize,
        cx: &Context<Self>,
    ) -> Div {
        let panel_outer = div()
            .w(sp(380.))
            .flex_shrink_0()
            .h_full()
            .pr(sp(24.))
            .pb(sp(24.))
            .pt(sp(14.));

        let Some(m) = meta else {
            return panel_outer.child(
                div()
                    .size_full()
                    .rounded(sp(24.))
                    .bg(glass_panel_bg())
                    .border_1()
                    .border_color(ca(BORDER_GLASS))
                    .shadow(glass_shadow_lg())
                    .p(sp(24.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(sp(12.))
                    .child(icons::icon(icons::DISCOVER_OUTLINE, 36., cha(FG_TERTIARY)))
                    .child(caption("Select a title to preview")),
            );
        };

        let in_lib = self.is_in_library(&m);
        let video_id = m.video_id().to_owned();
        let watched = self.is_meta_watched(&m);
        let can_toggle_watched = !(m.kind == "series" && m.videos.is_empty());
        let backdrop_url = m.background.clone().or_else(|| m.poster.clone());

        let header_art = div()
            .relative()
            .w_full()
            .h(sp(112.))
            .flex_shrink_0()
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .child(art_cover_rounded(self, backdrop_url.as_ref(), 12.))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(sp(12.))
                    .bg(ca(THUMB_SCRIM)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(sp(12.))
                    .bg(scrim_bottom()),
            );

        let logo_img = m.logo.as_ref().and_then(|url| {
            self.request_art(url);
            self.loaded_art(url).cloned()
        });
        let title_block = if let Some(image) = logo_img {
            div()
                .w_full()
                .h(sp(68.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(contained_logo(image, None, sp(68.)))
        } else {
            div()
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .overflow_hidden()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .text_color(ca(FG_PRIMARY))
                .text_ellipsis()
                .line_clamp(2)
                .child(m.name.clone())
        };

        let mut facts = row().flex_shrink_0().flex_wrap().gap(sp(12.));
        if let Some(year) = &m.year {
            facts = facts.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_SECONDARY))
                    .child(year.clone()),
            );
        }
        if let Some(runtime) = &m.runtime {
            facts = facts.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_SECONDARY))
                    .child(runtime.clone()),
            );
        }
        if let Some(rating) = &m.rating {
            facts = facts.child(imdb_badge(rating));
        }

        let mut details_content = div().w_full().flex().flex_col().gap(sp(14.)).pb(sp(4.));

        if let Some(desc) = &m.description {
            details_content = details_content.child(
                div()
                    .w_full()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .child(desc.clone()),
            );
        }
        if !m.genres.is_empty() {
            let kind = m.kind.clone();
            details_content = details_content.child(metadata_pill_group(
                "discover-genre",
                "GENRES",
                &m.genres,
                6,
                cx,
                move |s, genre, _| open_genre_in_discover(s, &kind, genre),
            ));
        }
        if !m.cast.is_empty() {
            details_content = details_content.child(metadata_pill_group(
                "discover-cast",
                "CAST",
                &m.cast,
                6,
                cx,
                |s, name, _| {
                    s.input = name;
                    s.search();
                },
            ));
        }
        if !m.directors.is_empty() {
            details_content = details_content.child(metadata_pill_group(
                "discover-director",
                "DIRECTORS",
                &m.directors,
                4,
                cx,
                |s, name, _| {
                    s.input = name;
                    s.search();
                },
            ));
        }

        let details_scroll = div()
            .id(SharedString::from(format!(
                "discover-preview-{}-{}",
                self.generation, selected_idx
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pr(sp(4.))
            .child(details_content);

        let mut left_actions = row().gap(sp(10.));
        if let Some(trailer_url) = m.trailer.clone() {
            left_actions = left_actions.child(circle_icon_btn(
                "discover-preview-trailer",
                CircleIconButton {
                    diameter: 44.,
                    icon: icons::TRAILER,
                    icon_size: 18.,
                    active: false,
                    tooltip: "Watch trailer in browser".into(),
                },
                cx,
                move |_, cx| cx.open_url(trailer_url.as_str()),
            ));
        }

        let m_lib = m.clone();
        let m_watch = m.clone();
        let m_show = m;
        let lib_icon = if in_lib {
            icons::LIBRARY
        } else {
            icons::LIBRARY_OUTLINE
        };
        let lib_tip = if in_lib {
            "Remove from Library"
        } else {
            "Add to Library"
        };

        if can_toggle_watched {
            let watched_tip = if !m_watch.videos.is_empty() {
                if watched {
                    "Mark Series as Unwatched"
                } else {
                    "Mark Series as Watched"
                }
            } else if watched {
                "Mark as Unwatched"
            } else {
                "Mark as Watched"
            };
            left_actions = left_actions.child(joined_icon_pill(
                IconHalf::new(
                    "discover-preview-lib",
                    lib_icon,
                    in_lib,
                    lib_tip,
                    move |s, _| s.toggle_library(m_lib.clone()),
                ),
                IconHalf::new(
                    "discover-preview-watched",
                    icons::EYE,
                    watched,
                    watched_tip,
                    move |s, _| {
                        if !m_watch.videos.is_empty() {
                            s.toggle_series_watched(m_watch.clone());
                        } else {
                            s.toggle_watched(m_watch.clone(), video_id.clone());
                        }
                    },
                ),
                cx,
            ));
        } else {
            left_actions = left_actions.child(
                div()
                    .id("discover-preview-lib")
                    .relative()
                    .size(sp(44.))
                    .rounded_full()
                    .bg(if in_lib {
                        ca(SURFACE_HOVER)
                    } else {
                        ca(SURFACE)
                    })
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(
                        lib_icon,
                        18.,
                        if in_lib { ch(NOTICE) } else { cha(FG_PRIMARY) },
                    ))
                    .when(in_lib, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(sp(7.))
                                .right(sp(7.))
                                .size(sp(7.))
                                .rounded_full()
                                .bg(c(NOTICE)),
                        )
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.toggle_library(m_lib.clone());
                        cx.notify();
                    }))
                    .tip(lib_tip),
            );
        }

        let action_bar = div()
            .flex_shrink_0()
            .pt(sp(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(10.))
            .child(left_actions)
            .child(
                accent_pill_btn(
                    "discover-preview-details",
                    Some(icons::PLAY),
                    "Details",
                    cx,
                    move |s, _| s.details(m_show.clone()),
                )
                .tip("Open full title details and streams"),
            );

        panel_outer.child(
            div()
                .size_full()
                .rounded(sp(24.))
                .bg(glass_panel_bg())
                .border_1()
                .border_color(ca(BORDER_GLASS))
                .shadow(glass_shadow_lg())
                .p(sp(20.))
                .flex()
                .flex_col()
                .gap(sp(12.))
                .child(header_art)
                .child(title_block)
                .child(facts)
                .child(details_scroll)
                .child(action_bar),
        )
    }

    pub fn render_library(&mut self, continue_only: bool, cx: &Context<Self>) -> Div {
        let mut header_left = row().flex_wrap().gap(sp(10.));

        if continue_only {
            header_left = header_left
                .gap(sp(16.))
                .child(heading("Continue Watching"))
                .child(
                    surface_pill_btn(
                        "cw-go-library",
                        Some(icons::LIBRARY_OUTLINE),
                        "Go to Library",
                        cx,
                        |s, _| s.navigate(Page::Library),
                    )
                    .tip("View all saved titles in Library"),
                );
        } else {
            let mut kinds: Vec<String> = Vec::new();
            for m in &self.data.library {
                if !kinds.contains(&m.kind) {
                    kinds.push(m.kind.clone());
                }
            }

            let type_open = self.dropdown == Dropdown::LibraryType;
            let type_label = self
                .screen
                .library_type
                .as_deref()
                .map(kind_label)
                .unwrap_or_else(|| "All".into());

            let mut type_dropdown = div().relative().child(
                dropdown_trigger(
                    "library-type-trigger",
                    type_label,
                    170.,
                    type_open,
                    Dropdown::LibraryType,
                    cx,
                )
                .h(sp(40.))
                .tip("Filter library by content type"),
            );
            if type_open {
                let mut list = div()
                    .id("library-type-list")
                    .max_h(sp(284.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(sp(2.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(dropdown_option(
                        "library-type-all",
                        "All",
                        self.screen.library_type.is_none(),
                        cx,
                        |s, _| {
                            s.screen.library_type = None;
                        },
                    ));
                for (idx, kind) in kinds.iter().enumerate() {
                    let selected = self.screen.library_type.as_deref() == Some(kind.as_str());
                    let k = kind.clone();
                    list = list.child(dropdown_option(
                        ("library-type-opt", idx),
                        kind_label(kind),
                        selected,
                        cx,
                        move |s, _| {
                            s.screen.library_type = Some(k.clone());
                        },
                    ));
                }
                type_dropdown = type_dropdown
                    .child(deferred(dropdown_panel(170.).child(list)).with_priority(1));
            }

            let mut sort_chips = row().flex_wrap().gap(sp(4.));
            for (idx, sort) in LibrarySort::ALL.into_iter().enumerate() {
                sort_chips = sort_chips.child(
                    chip_btn(
                        ("library-sort-chip", idx),
                        sort.label(),
                        self.screen.library_sort == sort,
                        cx,
                        move |s, _| {
                            s.screen.library_sort = sort;
                        },
                    )
                    .h(sp(40.))
                    .tip(format!("Sort library by {}", sort.label())),
                );
            }

            header_left = header_left.child(type_dropdown).child(sort_chips);
        }

        let header = div()
            .py(sp(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(14.))
            .child(header_left.flex_1().min_w_0())
            .when(!continue_only, |d| {
                d.child(
                    surface_pill_btn(
                        "library-add-local",
                        Some(icons::ADD),
                        "Add local files",
                        cx,
                        |s, cx| s.open_files(cx),
                    )
                    .flex_shrink_0()
                    .tip("Import local video files into Library"),
                )
            });

        let mut grid_scroll = div()
            .id(("library-grid", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt(sp(8.));

        if continue_only {
            let entry_indices: Vec<usize> = self
                .data
                .history
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.watched)
                .map(|(i, _)| i)
                .collect();

            if entry_indices.is_empty() {
                grid_scroll = grid_scroll.child(self.render_library_empty(
                    icons::PLAY,
                    "Nothing in Continue Watching",
                    "Movies and episodes you start playing will appear here so you can pick up right where you left off.",
                    false,
                    cx,
                ));
            } else {
                let mut missing_art = Vec::new();
                for &hist_idx in &entry_indices {
                    let entry = &self.data.history[hist_idx];
                    let (_, _, ep_thumb) =
                        continue_watching_episode_info(&entry.meta, &entry.video_id);
                    let art_url = ep_thumb
                        .or(entry.meta.background.as_ref())
                        .or(entry.meta.poster.as_ref());
                    if let Some(url) = art_url
                        && self.needs_art(url)
                    {
                        missing_art.push(url.clone());
                    }
                }
                for url in missing_art {
                    self.request_art(&url);
                }

                let mut grid = div().w_full().flex().flex_wrap().gap(sp(14.));
                for (idx, hist_idx) in entry_indices.into_iter().enumerate() {
                    let entry = &self.data.history[hist_idx];
                    let click_kind = entry.meta.kind.clone();
                    let click_id = entry.meta.id.clone();
                    let click_vid = entry.video_id.clone();
                    let dismiss_vid = click_vid.clone();
                    let dismiss_kind = click_kind.clone();
                    let card = self.continue_watching_card(
                        ("cw-card", idx),
                        entry,
                        288.,
                        cx,
                        move |s, _| {
                            if let Some(meta) = s
                                .data
                                .history
                                .iter()
                                .find(|h| {
                                    h.meta.kind == click_kind
                                        && h.meta.id == click_id
                                        && h.video_id == click_vid
                                })
                                .map(|h| h.meta.clone())
                            {
                                s.details_with_episode(meta, click_vid.clone());
                            }
                        },
                        move |s, _| {
                            s.data.history.retain(|h| {
                                !(h.video_id == dismiss_vid && h.meta.kind == dismiss_kind)
                            });
                            s.save();
                            s.show_toast("Removed from Continue Watching.");
                        },
                    );
                    grid = grid.child(card);
                }
                grid_scroll = grid_scroll.child(grid);
            }
        } else {
            let type_filter = self.screen.library_type.clone();
            let sort = self.screen.library_sort;

            let mut missing_art = Vec::new();
            for m in &self.data.library {
                if type_filter.as_deref().is_none_or(|wanted| m.kind == wanted)
                    && let Some(url) = m.poster.as_ref().or(m.background.as_ref())
                    && self.needs_art(url)
                {
                    missing_art.push(url.clone());
                }
            }
            for url in missing_art {
                self.request_art(&url);
            }

            let history_index = HistoryIndex::build(&self.data);
            let mut items: Vec<LibraryRow> = self
                .data
                .library
                .iter()
                .enumerate()
                .filter(|(_, m)| type_filter.as_deref().is_none_or(|wanted| m.kind == wanted))
                .map(|(orig_idx, m)| {
                    let agg = history_index.title_agg(&m.kind, &m.id);
                    let watched = agg.progress.is_none() && history_index.is_meta_watched(m);
                    LibraryRow {
                        orig_idx,
                        last_hist: agg.last_hist,
                        times_watched: agg.times_watched,
                        watched,
                        progress: agg.progress,
                    }
                })
                .collect();

            match sort {
                LibrarySort::LastWatched => {
                    items.sort_by_key(|it| {
                        (
                            it.last_hist.is_none(),
                            it.last_hist.unwrap_or(usize::MAX),
                            it.orig_idx,
                        )
                    });
                }
                LibrarySort::Name => {
                    let library = &self.data.library;
                    items.sort_by(|a, b| {
                        cmp_ignore_case(&library[a.orig_idx].name, &library[b.orig_idx].name)
                            .then_with(|| a.orig_idx.cmp(&b.orig_idx))
                    });
                }
                LibrarySort::NameReverse => {
                    let library = &self.data.library;
                    items.sort_by(|a, b| {
                        cmp_ignore_case(&library[b.orig_idx].name, &library[a.orig_idx].name)
                            .then_with(|| a.orig_idx.cmp(&b.orig_idx))
                    });
                }
                LibrarySort::TimesWatched => {
                    items.sort_by_key(|it| {
                        (
                            Reverse(it.times_watched),
                            it.last_hist.unwrap_or(usize::MAX),
                            it.orig_idx,
                        )
                    });
                }
                LibrarySort::NotWatched => {
                    items.sort_by_key(|it| (it.watched, it.orig_idx));
                }
                LibrarySort::Watched => {
                    items.sort_by_key(|it| (!it.watched, it.orig_idx));
                }
                LibrarySort::LastAdded => {}
            }

            if items.is_empty() {
                let filtered_empty =
                    !self.data.library.is_empty() && self.screen.library_type.is_some();
                let (title, subtitle) = if filtered_empty {
                    (
                        "No matching titles in your library",
                        "No saved titles match the active type filter.",
                    )
                } else if self.data.account.is_some() {
                    (
                        "Your library is empty",
                        "Save movies and series from Discover or sync your library in Account Settings.",
                    )
                } else {
                    (
                        "Your library is empty",
                        "Save movies and series from Discover or link your Stremio account to sync your library.",
                    )
                };
                grid_scroll = grid_scroll.child(self.render_library_empty(
                    icons::LIBRARY_OUTLINE,
                    title,
                    subtitle,
                    filtered_empty,
                    cx,
                ));
            } else {
                let mut grid = div().w_full().flex().flex_wrap().gap(sp(16.));
                for (idx, item) in items.into_iter().enumerate() {
                    let meta = &self.data.library[item.orig_idx];
                    let click_id = meta.id.clone();
                    let click_kind = meta.kind.clone();
                    let dismiss_id = click_id.clone();
                    let dismiss_kind = click_kind.clone();
                    let card = self.poster_card(
                        ("lib-card", idx),
                        meta,
                        CardOptions {
                            width: 162.,
                            progress: item.progress,
                            watched: item.watched,
                            show_dismiss: true,
                            ..Default::default()
                        },
                        cx,
                        move |s, _| {
                            if let Some(m) = s
                                .data
                                .library
                                .iter()
                                .find(|m| m.id == click_id && m.kind == click_kind)
                                .cloned()
                            {
                                s.details(m);
                            }
                        },
                        Some(Box::new(move |s, _| {
                            s.data
                                .library
                                .retain(|m| !(m.id == dismiss_id && m.kind == dismiss_kind));
                            if let Some(wanted) = s.screen.library_type.as_deref()
                                && !s.data.library.iter().any(|m| m.kind == wanted)
                            {
                                s.screen.library_type = None;
                            }
                            s.save();
                            s.show_toast("Removed from Library.");
                        })),
                    );
                    grid = grid.child(card);
                }
                grid_scroll = grid_scroll.child(grid);
            }
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .px(sp(28.))
            .pb(sp(40.))
            .child(header)
            .child(grid_scroll)
    }

    fn render_library_empty(
        &self,
        icon_bytes: &'static [u8],
        title: &'static str,
        subtitle: &'static str,
        filtered_empty: bool,
        cx: &Context<Self>,
    ) -> Div {
        let mut actions = row().pt(sp(6.)).flex_wrap().justify_center().gap(sp(10.));
        if filtered_empty {
            actions = actions.child(
                accent_pill_btn("empty-show-all", None, "Show all", cx, |s, _| {
                    s.screen.library_type = None
                })
                .tip("Clear type filter and show all library titles"),
            );
        } else {
            actions = actions.child(
                accent_pill_btn(
                    "empty-open-discover",
                    Some(icons::DISCOVER_OUTLINE),
                    "Open Discover",
                    cx,
                    |s, _| s.navigate(Page::Discover),
                )
                .tip("Browse catalogs in Discover"),
            );
            if self.data.account.is_none() {
                actions = actions.child(
                    surface_pill_btn(
                        "empty-link-stremio",
                        Some(icons::LINK),
                        "Link Stremio Account",
                        cx,
                        |s, _| s.navigate(Page::Intro),
                    )
                    .h(sp(44.))
                    .tip("Link a Stremio account to sync your library"),
                );
            }
        }

        div()
            .w_full()
            .py(sp(64.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                column()
                    .max_w(sp(460.))
                    .w_full()
                    .p(sp(32.))
                    .rounded(sp(20.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .items_center()
                    .gap(sp(16.))
                    .child(
                        div()
                            .size(sp(68.))
                            .rounded_full()
                            .bg(ca(SURFACE_HOVER))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icon_bytes, 34., cha(FG_SECONDARY))),
                    )
                    .child(heading(title))
                    .child(div().text_center().child(caption(subtitle)))
                    .child(actions),
            )
    }

    pub fn render_calendar(&mut self, cx: &Context<Self>) -> Div {
        let year = self.screen.calendar_year;
        let month = self.screen.calendar_month.clamp(1, 12);
        let total_days = days_in_month(year, month);
        let selected_day = self.screen.calendar_selected_day.clamp(1, total_days);
        let today = Local::now().date_naive();

        let first_date = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(today);
        let leading_blanks = first_date.weekday().num_days_from_monday() as usize;

        let selected_date = NaiveDate::from_ymd_opt(year, month, selected_day);
        let has_library_series = self.data.library.iter().any(|m| m.kind == "series");
        let episodes_by_day =
            calendar::collect_month_episodes(&self.data.library, &self.data.history, year, month);
        let (upcoming_all, recent_all) = calendar::collect_upcoming_and_recent(
            &self.data.library,
            &self.data.history,
            today,
            14,
        );
        let upcoming_eps: Vec<CalendarEpisode> = upcoming_all
            .into_iter()
            .filter(|ep| Some(ep.released) != selected_date)
            .collect();
        let recent_eps: Vec<CalendarEpisode> = recent_all
            .into_iter()
            .filter(|ep| Some(ep.released) != selected_date)
            .collect();

        let month_selector = row()
            .flex_shrink_0()
            .gap(sp(10.))
            .child(circle_icon_btn(
                "cal-prev-month",
                CircleIconButton {
                    diameter: 40.,
                    icon: icons::CHEVRON_BACK,
                    icon_size: 18.,
                    active: false,
                    tooltip: "Previous month".into(),
                },
                cx,
                |s, _| {
                    if s.screen.calendar_month <= 1 {
                        s.screen.calendar_month = 12;
                        s.screen.calendar_year -= 1;
                    } else {
                        s.screen.calendar_month -= 1;
                    }
                    let max_d = days_in_month(s.screen.calendar_year, s.screen.calendar_month);
                    s.screen.calendar_selected_day = s.screen.calendar_selected_day.clamp(1, max_d);
                },
            ))
            .child(
                div()
                    .min_w(sp(128.))
                    .px(sp(4.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(muted(year.to_string()))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .whitespace_nowrap()
                            .child(month_name(month)),
                    ),
            )
            .child(circle_icon_btn(
                "cal-next-month",
                CircleIconButton {
                    diameter: 40.,
                    icon: icons::CHEVRON_FORWARD,
                    icon_size: 18.,
                    active: false,
                    tooltip: "Next month".into(),
                },
                cx,
                |s, _| {
                    if s.screen.calendar_month >= 12 {
                        s.screen.calendar_month = 1;
                        s.screen.calendar_year += 1;
                    } else {
                        s.screen.calendar_month += 1;
                    }
                    let max_d = days_in_month(s.screen.calendar_year, s.screen.calendar_month);
                    s.screen.calendar_selected_day = s.screen.calendar_selected_day.clamp(1, max_d);
                },
            ));

        let refresh_btn: AnyElement = if self.calendar_loading {
            div()
                .id("cal-refresh-series")
                .h(sp(40.))
                .px(sp(16.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .gap(sp(8.))
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_TERTIARY))
                .whitespace_nowrap()
                .flex_shrink_0()
                .cursor_default()
                .child(icons::icon(icons::REFRESH, 16., cha(FG_TERTIARY)))
                .child("Syncing…")
                .into_any_element()
        } else {
            surface_pill_btn(
                "cal-refresh-series",
                Some(icons::REFRESH),
                "Refresh",
                cx,
                |s, _| s.refresh_calendar(),
            )
            .tip("Refresh release schedules for library series")
            .into_any_element()
        };

        let top_bar = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(sp(8.))
            .child(
                surface_pill_btn(
                    "cal-jump-today",
                    Some(icons::CALENDAR_OUTLINE),
                    "Today",
                    cx,
                    |s, _| {
                        let now = Local::now().date_naive();
                        s.screen.calendar_year = now.year();
                        s.screen.calendar_month = now.month();
                        s.screen.calendar_selected_day = now.day();
                    },
                )
                .tip("Jump to today's date"),
            )
            .child(month_selector)
            .child(refresh_btn);

        let mut weekday_header = div().w_full().grid().grid_cols(7).gap(sp(2.));
        for label in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
            weekday_header = weekday_header.child(
                div()
                    .py(sp(6.))
                    .flex()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child(label),
            );
        }

        let mut day_grid = div().w_full().grid().grid_cols(7).gap(sp(4.)).flex_1();
        for _ in 0..leading_blanks {
            day_grid = day_grid.child(div().min_h(sp(92.)).rounded(sp(10.)).bg(ca(CELL_EMPTY_BG)));
        }

        for day in 1..=total_days {
            let is_selected = day == selected_day;
            let is_today = year == today.year() && month == today.month() && day == today.day();
            let cell_date = NaiveDate::from_ymd_opt(year, month, day).unwrap_or(today);

            let day_badge = if is_today {
                div()
                    .size(sp(24.))
                    .rounded_full()
                    .bg(c(ACCENT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(day.to_string())
            } else {
                div()
                    .h(sp(24.))
                    .px(sp(4.))
                    .flex()
                    .items_center()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if is_selected {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .child(day.to_string())
            };

            let mut day_header = div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(day_badge);

            let mut posters_row = row().gap(sp(4.));
            let mut dots_row = row().gap(sp(4.));

            if let Some(eps) = episodes_by_day.get(&day) {
                let all_watched = eps.iter().all(|ep| ep.watched);
                let is_future = cell_date > today;
                let (pill_bg, pill_fg) = if all_watched {
                    (ca(ACTION_SOFT), c(ACTION))
                } else if is_future {
                    (ca(WARNING_SOFT), c(NOTICE))
                } else {
                    (ca(ACCENT_SOFT), c(ACCENT))
                };
                day_header = day_header.child(
                    div()
                        .px(sp(6.))
                        .py(sp(1.))
                        .rounded_full()
                        .bg(pill_bg)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(pill_fg)
                        .child(eps.len().to_string()),
                );

                for ep in eps.iter().take(2) {
                    posters_row = posters_row.child(
                        div()
                            .w(sp(28.))
                            .h(sp(42.))
                            .rounded(sp(6.))
                            .overflow_hidden()
                            .bg(c(CARD_BG))
                            .child(art_cover_rounded(self, ep.meta.poster.as_ref(), 6.)),
                    );
                }
                if eps.len() > 2 {
                    posters_row = posters_row.child(
                        div()
                            .px(sp(5.))
                            .py(sp(2.))
                            .rounded(sp(4.))
                            .bg(ca(ACCENT_SOFT))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .child(format!("+{}", eps.len() - 2)),
                    );
                }

                for ep in eps.iter().take(4) {
                    let dot_color = if ep.watched {
                        c(ACTION)
                    } else if ep.released > today {
                        c(NOTICE)
                    } else {
                        c(ACCENT)
                    };
                    dots_row = dots_row.child(div().size(sp(6.)).rounded_full().bg(dot_color));
                }
            }

            let ep_count = episodes_by_day.get(&day).map_or(0, Vec::len);
            let day_tip = if ep_count == 0 {
                format!("{} {}, {} — No episodes", month_name(month), day, year)
            } else if ep_count == 1 {
                format!("{} {}, {} — 1 episode", month_name(month), day, year)
            } else {
                format!(
                    "{} {}, {} — {ep_count} episodes",
                    month_name(month),
                    day,
                    year
                )
            };

            day_grid = day_grid.child(
                div()
                    .id(("cal-day", day))
                    .min_h(sp(92.))
                    .p(sp(6.))
                    .rounded(sp(10.))
                    .overflow_hidden()
                    .bg(if is_selected {
                        ca(SURFACE_HOVER)
                    } else {
                        ca(SURFACE)
                    })
                    .border_2()
                    .border_color(if is_selected {
                        ca(BORDER_ACTIVE)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap(sp(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(day_header)
                    .child(posters_row)
                    .child(dots_row)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.screen.calendar_selected_day = day;
                        cx.notify();
                    }))
                    .tip(day_tip),
            );
        }

        let used_cells = leading_blanks + total_days as usize;
        let trailing_blanks = (7 - (used_cells % 7)) % 7;
        for _ in 0..trailing_blanks {
            day_grid = day_grid.child(div().min_h(sp(92.)).rounded(sp(10.)).bg(ca(CELL_EMPTY_BG)));
        }

        let left_col = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(sp(14.))
            .child(top_bar)
            .child(weekday_header)
            .child(
                div()
                    .id(("cal-grid-scroll", self.generation))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(day_grid),
            );

        let mut side_list = div()
            .id(SharedString::from(format!(
                "cal-side-{year}-{month}-{selected_day}"
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(sp(10.));

        if !has_library_series {
            side_list = side_list.child(
                column()
                    .w_full()
                    .p(sp(20.))
                    .rounded(sp(14.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .items_center()
                    .gap(sp(12.))
                    .child(
                        div()
                            .size(sp(52.))
                            .rounded_full()
                            .bg(ca(SURFACE_HOVER))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::CALENDAR_OUTLINE, 26., cha(FG_SECONDARY))),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .text_center()
                            .child("No series in your Library"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .text_center()
                            .child(
                                "Save TV series to your Library to populate your release calendar.",
                            ),
                    )
                    .child(
                        accent_pill_btn(
                            "cal-discover-series",
                            Some(icons::DISCOVER_OUTLINE),
                            "Discover Series",
                            cx,
                            |s, _| {
                                let series_cat = s
                                    .catalogs()
                                    .find(|(_, c)| {
                                        c.kind == "series"
                                            && c.required.iter().all(|r| r == "genre")
                                    })
                                    .or_else(|| s.catalogs().find(|(_, c)| c.kind == "series"))
                                    .map(|(i, c)| (i, c.clone()));
                                if let Some((addon_idx, cat)) = series_cat {
                                    s.discover(addon_idx, cat, String::new());
                                } else {
                                    s.navigate(Page::Discover);
                                    s.screen.discover_type = "series".into();
                                }
                            },
                        )
                        .tip("Browse TV series in Discover"),
                    ),
            );
        } else {
            if let Some(selected_eps) = episodes_by_day.get(&selected_day)
                && !selected_eps.is_empty()
            {
                for (idx, ep) in selected_eps.iter().enumerate() {
                    side_list = side_list.child(self.render_calendar_episode_card(
                        ("cal-sel-ep", idx),
                        ep,
                        today,
                        false,
                        cx,
                    ));
                }
            } else {
                side_list = side_list.child(
                    div()
                        .p(sp(14.))
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .flex()
                        .flex_col()
                        .gap(sp(4.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child("No episodes on this date"),
                        )
                        .child(muted(if self.calendar_loading {
                            "Syncing series release schedules…"
                        } else {
                            "Check Upcoming or Recently Aired below."
                        })),
                );
            }

            side_list = side_list.child(
                div()
                    .pt(sp(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("UPCOMING (NEXT 14 DAYS)"),
                    )
                    .child(
                        div()
                            .px(sp(7.))
                            .py(sp(1.))
                            .rounded_full()
                            .bg(ca(WARNING_SOFT))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(NOTICE))
                            .child(upcoming_eps.len().to_string()),
                    ),
            );
            if upcoming_eps.is_empty() {
                side_list = side_list.child(
                    div()
                        .px(sp(12.))
                        .py(sp(10.))
                        .rounded(sp(10.))
                        .bg(ca(SURFACE))
                        .child(muted("No episodes scheduled in the next 14 days.")),
                );
            } else {
                for (idx, ep) in upcoming_eps.iter().enumerate() {
                    side_list = side_list.child(self.render_calendar_episode_card(
                        ("cal-up-ep", idx),
                        ep,
                        today,
                        true,
                        cx,
                    ));
                }
            }

            side_list = side_list.child(
                div()
                    .pt(sp(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("RECENTLY AIRED"),
                    )
                    .child(
                        div()
                            .px(sp(7.))
                            .py(sp(1.))
                            .rounded_full()
                            .bg(ca(ACCENT_SOFT))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .child(recent_eps.len().to_string()),
                    ),
            );
            if recent_eps.is_empty() {
                side_list = side_list.child(
                    div()
                        .px(sp(12.))
                        .py(sp(10.))
                        .rounded(sp(10.))
                        .bg(ca(SURFACE))
                        .child(muted("No episodes aired in the last 14 days.")),
                );
            } else {
                for (idx, ep) in recent_eps.iter().enumerate() {
                    side_list = side_list.child(self.render_calendar_episode_card(
                        ("cal-rec-ep", idx),
                        ep,
                        today,
                        true,
                        cx,
                    ));
                }
            }
        }

        let legend_footer = div()
            .p(sp(10.))
            .rounded(sp(12.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_center()
            .gap(sp(14.))
            .child(
                row()
                    .gap(sp(5.))
                    .child(div().size(sp(7.)).rounded_full().bg(c(ACTION)))
                    .child(muted("Watched")),
            )
            .child(
                row()
                    .gap(sp(5.))
                    .child(div().size(sp(7.)).rounded_full().bg(c(ACCENT)))
                    .child(muted("Unwatched")),
            )
            .child(
                row()
                    .gap(sp(5.))
                    .child(div().size(sp(7.)).rounded_full().bg(c(NOTICE)))
                    .child(muted("Upcoming")),
            );

        let month_total: usize = episodes_by_day.values().map(Vec::len).sum();

        let right_panel = div()
            .w(sp(380.))
            .flex_shrink_0()
            .h_full()
            .rounded(sp(24.))
            .bg(glass_panel_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .p(sp(16.))
            .flex()
            .flex_col()
            .gap(sp(12.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(sp(8.))
                    .child(
                        column()
                            .gap(sp(2.))
                            .child(heading(format!(
                                "{} {}, {}",
                                month_name(month),
                                selected_day,
                                year
                            )))
                            .child(muted(format!(
                                "{month_total} episode{} this month",
                                if month_total == 1 { "" } else { "s" }
                            ))),
                    )
                    .when(self.calendar_loading, |d| {
                        d.child(
                            div()
                                .px(sp(8.))
                                .py(sp(3.))
                                .rounded_full()
                                .bg(ca(ACCENT_SOFT))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(ACCENT))
                                .child("Syncing…"),
                        )
                    }),
            )
            .child(side_list)
            .child(legend_footer);

        div()
            .size_full()
            .px(sp(28.))
            .pb(sp(24.))
            .flex()
            .gap(sp(20.))
            .child(left_col)
            .child(right_panel)
    }

    fn render_calendar_episode_card(
        &mut self,
        id: impl Into<ElementId>,
        ep: &CalendarEpisode,
        today: NaiveDate,
        show_date: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let thumb_url = ep.thumbnail().cloned();
        let click_meta = ep.meta.clone();
        let click_vid = ep.video_id.clone();
        let click_season = ep.season;
        let is_upcoming = ep.released > today;

        let mut meta_row = row().w_full().justify_between().gap(sp(6.)).child(
            row()
                .gap(sp(6.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(ACCENT))
                        .child(format!("S{:02}E{:02}", ep.season, ep.episode)),
                )
                .when(show_date, |r| {
                    r.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_TERTIARY))
                            .child(relative_date_label(ep.released, today)),
                    )
                }),
        );

        if ep.watched {
            meta_row = meta_row.child(
                div()
                    .px(sp(6.))
                    .py(sp(1.))
                    .rounded_full()
                    .bg(ca(ACTION_SOFT))
                    .flex()
                    .items_center()
                    .gap(sp(3.))
                    .child(icons::icon(icons::CHECK, 10., ch(ACTION)))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(ACTION))
                            .child("Watched"),
                    ),
            );
        } else if is_upcoming {
            meta_row = meta_row.child(
                div()
                    .px(sp(6.))
                    .py(sp(1.))
                    .rounded_full()
                    .bg(ca(WARNING_SOFT))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(NOTICE))
                    .child("Upcoming"),
            );
        }

        let blur_spoiler = self.data.blur_unwatched && !ep.watched;
        let thumb_box = div()
            .relative()
            .w(sp(96.))
            .h(sp(56.))
            .flex_shrink_0()
            .rounded(sp(8.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .child(art_cover_rounded(self, thumb_url.as_ref(), 8.))
            .when(blur_spoiler, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(sp(8.))
                        .bg(ca(OVERLAY_SCRIM))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_TERTIARY))
                                .child("Spoiler"),
                        ),
                )
            });

        let ep_tip = format!("Open {} S{:02}E{:02}", ep.meta.name, ep.season, ep.episode);

        div()
            .id(id)
            .w_full()
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .rounded(sp(12.))
            .p(sp(10.))
            .flex()
            .items_center()
            .gap(sp(10.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(thumb_box)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(sp(3.))
                    .child(meta_row)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .truncate()
                            .child(ep.meta.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .truncate()
                            .child(ep.title.clone()),
                    ),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.open_calendar_episode((*click_meta).clone(), click_vid.clone(), click_season, cx);
            }))
            .tip(ep_tip)
    }

    pub fn render_downloads(&self, cx: &Context<Self>) -> Div {
        let mut chips = row().flex_wrap().gap(sp(6.));
        for (idx, label) in ["All", "In Progress", "Downloaded"].into_iter().enumerate() {
            chips = chips.child(
                div()
                    .h(sp(38.))
                    .px(sp(16.))
                    .rounded_full()
                    .bg(if idx == 0 {
                        ca(SURFACE_HOVER)
                    } else {
                        ca(SURFACE)
                    })
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_TERTIARY))
                    .cursor_default()
                    .child(label),
            );
        }

        let search_placeholder = div()
            .id("downloads-search-placeholder")
            .w(sp(260.))
            .h(sp(40.))
            .px(sp(16.))
            .rounded_full()
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(8.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(
                div()
                    .text_sm()
                    .text_color(ca(FG_TERTIARY))
                    .child("Search downloads"),
            )
            .child(icons::icon(icons::SEARCH, 16., cha(FG_TERTIARY)))
            .on_click(cx.listener(|s, _, _, cx| {
                s.show_not_implemented(
                    "Downloads Manager",
                    "Offline video and torrent downloading via Stremio Service is not yet implemented in Lumenfin.",
                );
                cx.notify();
            }))
            .tip("Search downloads (not yet implemented)");

        let header = div()
            .w_full()
            .py(sp(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(14.))
            .child(chips)
            .child(search_placeholder);

        let placeholder_card = div()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                column()
                    .max_w(sp(580.))
                    .w_full()
                    .p(sp(32.))
                    .rounded(sp(20.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .items_center()
                    .gap(sp(20.))
                    .child(
                        div()
                            .size(sp(84.))
                            .rounded_full()
                            .bg(ca(SURFACE_HOVER))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::DOWNLOAD, 48., cha(FG_SECONDARY))),
                    )
                    .child(not_implemented_banner(
                        "Downloads Manager",
                        "Offline video and torrent downloading via Stremio Service is not yet implemented in Lumenfin. Use Library → Add local files to play local media.",
                    ))
                    .child(
                        row()
                            .flex_wrap()
                            .justify_center()
                            .gap(sp(12.))
                            .child(
                                accent_pill_btn(
                                    "downloads-add-local",
                                    Some(icons::ADD),
                                    "Add local files",
                                    cx,
                                    |s, cx| s.open_files(cx),
                                )
                                .tip("Import local video files into Library"),
                            )
                            .child(
                                surface_pill_btn(
                                    "downloads-go-library",
                                    Some(icons::LIBRARY_OUTLINE),
                                    "Open Library",
                                    cx,
                                    |s, _| s.navigate(Page::Library),
                                )
                                .h(sp(44.))
                                .tip("Open Library"),
                            ),
                    ),
            );

        div()
            .size_full()
            .px(sp(28.))
            .pb(sp(32.))
            .flex()
            .flex_col()
            .gap(sp(20.))
            .child(header)
            .child(placeholder_card)
    }

    pub fn render_profile_lock_gate(&self, cx: &Context<Self>) -> Div {
        let locked_id = match &self.profile_lock {
            ProfileLockState::Locked { profile_id, .. } => profile_id.clone(),
            ProfileLockState::Unlocked { .. } => self.data.active_profile_id.clone(),
        };
        let meta = self
            .data
            .profile_meta(&locked_id)
            .unwrap_or_else(|| self.data.active_profile());
        let name = meta.name.clone();
        let color = meta.avatar_color;
        let reason_text = match self.profile_lock.locked_reason() {
            Some(LockReason::AppLaunch) => "Enter your 4-digit PIN to open this profile",
            Some(LockReason::InactivityTimeout) => {
                "Locked after inactivity · Enter your 4-digit PIN"
            }
            Some(LockReason::ManualLock) | None => "Profile locked · Enter your 4-digit PIN",
        };
        let has_error = self.lock_pin_error.is_some();

        let card = column()
            .w(sp(420.))
            .max_w(relative(0.9))
            .p(sp(32.))
            .rounded(sp(24.))
            .bg(glass_modal_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .items_center()
            .gap(sp(18.))
            .child(profile_avatar_circle(color, 84., 38., true, true))
            .child(
                column()
                    .items_center()
                    .gap(sp(4.))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(name),
                    )
                    .child(div().text_center().child(caption(reason_text))),
            )
            .child(pin_dots_display(self.lock_pin_input.len(), true, has_error))
            .when_some(self.lock_pin_error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(pin_keypad(
                "lock-key",
                cx,
                Session::push_lock_pin_digit,
                Session::clear_lock_pin,
                Session::pop_lock_pin_digit,
            ))
            .child(
                accent_pill_btn(
                    "lock-gate-unlock",
                    Some(icons::LOCK),
                    "Unlock",
                    cx,
                    |s, _| s.submit_lock_pin(),
                )
                .w(sp(234.))
                .h(sp(42.))
                .tip("Verify PIN and unlock profile"),
            );

        let switcher = (self.data.profiles.len() > 1).then(|| {
            let mut pills = row().flex_wrap().justify_center().gap(sp(10.));
            for (idx, stored) in self
                .data
                .profiles
                .iter()
                .filter(|p| p.meta.id != locked_id)
                .enumerate()
            {
                let other_id = stored.meta.id.clone();
                let other_name = stored.meta.name.clone();
                let other_color = stored.meta.avatar_color;
                let other_has_pin = stored.meta.has_pin();
                pills = pills.child(
                    div()
                        .id(("lock-switch-profile", idx))
                        .h(sp(38.))
                        .px(sp(14.))
                        .rounded_full()
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .gap(sp(8.))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(FG_PRIMARY))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)).border_color(ca(BORDER_MEDIUM)))
                        .child(
                            div()
                                .size(sp(12.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(c(other_color.hex())),
                        )
                        .child(other_name.clone())
                        .when(other_has_pin, |d| {
                            d.child(icons::icon(icons::LOCK, 13., cha(FG_TERTIARY)))
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.select_profile_from_lock_screen(other_id.clone());
                            cx.notify();
                        }))
                        .tip(format!("Switch to {other_name}")),
                );
            }
            column()
                .items_center()
                .gap(sp(10.))
                .child(muted("Or switch profile"))
                .child(pills)
        });

        div().size_full().child(
            div()
                .id("profile-lock-gate-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .min_h_full()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(sp(24.))
                        .p(sp(32.))
                        .child(card)
                        .children(switcher),
                ),
        )
    }

    pub fn render_user_profiles(&self, cx: &Context<Self>) -> Div {
        let mut cards_row = row()
            .flex_wrap()
            .justify_center()
            .gap(sp(24.))
            .items_start();

        for (idx, stored) in self.data.profiles.iter().enumerate() {
            let meta = &stored.meta;
            let profile_id = meta.id.clone();
            let is_active = meta.id == self.data.active_profile_id;
            let (lib, _, addons) = self.data.profile_counts(&meta.id);
            let counts_line = format!(
                "{lib} {} · {addons} {}",
                if lib == 1 { "title" } else { "titles" },
                if addons == 1 { "add-on" } else { "add-ons" },
            );
            let name = meta.name.clone();
            let tip_text = if is_active {
                format!("Continue as {name}")
            } else if meta.has_pin() {
                format!("Switch to {name} (PIN required)")
            } else {
                format!("Switch to {name}")
            };

            let mut badges = row().flex_wrap().justify_center().gap(sp(6.));
            let mut has_badges = false;
            if is_active {
                has_badges = true;
                badges = badges.child(status_badge(
                    "Active",
                    ACTION_SOFT,
                    ACTION_BORDER,
                    ch(ACTION),
                ));
            }
            if meta.is_admin {
                has_badges = true;
                badges = badges.child(status_badge(
                    "Admin",
                    ACCENT_SOFT,
                    ACCENT_BORDER,
                    ch(ACCENT),
                ));
            }

            cards_row = cards_row.child(
                div()
                    .id(("profile-card", idx))
                    .w(sp(184.))
                    .p(sp(18.))
                    .rounded(sp(20.))
                    .bg(if is_active {
                        ca(SURFACE)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .border_1()
                    .border_color(if is_active {
                        ca(BORDER_SUBTLE)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(10.))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(profile_avatar_circle(
                        meta.avatar_color,
                        112.,
                        48.,
                        meta.has_pin(),
                        is_active,
                    ))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_center()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(name),
                    )
                    .when(has_badges, |d| d.child(badges))
                    .child(muted(counts_line))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.request_switch_profile(profile_id.clone(), false);
                        cx.notify();
                    }))
                    .tip(tip_text),
            );
        }

        let add_profile_card = div()
            .id("profile-card-add")
            .w(sp(184.))
            .p(sp(18.))
            .rounded(sp(20.))
            .flex()
            .flex_col()
            .items_center()
            .gap(sp(10.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE)))
            .child(
                div()
                    .size(sp(112.))
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .border_2()
                    .border_color(ca(BORDER_MEDIUM))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::ADD, 36., cha(FG_SECONDARY))),
            )
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_SECONDARY))
                    .child("Add Profile"),
            )
            .child(muted("New local profile"))
            .on_click(cx.listener(|s, _, _, cx| {
                s.open_create_profile_modal();
                cx.notify();
            }))
            .tip("Create a new user profile");

        cards_row = cards_row.child(add_profile_card);

        let bottom_actions = row()
            .flex_wrap()
            .justify_center()
            .gap(sp(12.))
            .child(
                surface_pill_btn(
                    "profiles-manage",
                    Some(icons::PERSON),
                    "Manage Profiles",
                    cx,
                    |s, _| {
                        s.navigate(Page::Settings);
                        s.screen.settings_section = SettingsSection::ManageProfiles;
                    },
                )
                .tip("Manage profiles, PIN locks, and add-on cloning"),
            )
            .child(
                surface_pill_btn(
                    "profiles-account-settings",
                    Some(icons::SETTINGS_OUTLINE),
                    "Account Settings",
                    cx,
                    |s, _| {
                        s.navigate(Page::Settings);
                        s.screen.settings_section = SettingsSection::Account;
                    },
                )
                .tip("Open Account Settings"),
            )
            .child(
                surface_pill_btn(
                    "profiles-downloads",
                    Some(icons::DOWNLOAD),
                    "Downloads",
                    cx,
                    |s, _| s.navigate(Page::Downloads),
                )
                .tip("Open Downloads"),
            );

        div().size_full().child(
            div()
                .id("user-profiles-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .min_h_full()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(sp(32.))
                        .p(sp(32.))
                        .child(
                            div()
                                .text_3xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child("Who's watching?"),
                        )
                        .child(cards_row)
                        .child(bottom_actions),
                ),
        )
    }

    pub fn render_intro(&self, cx: &Context<Self>) -> Div {
        let login_mode = self.screen.intro_login_mode;

        let brand_header = column()
            .items_center()
            .gap(sp(6.))
            .child(icons::icon(icons::BRAND, 52., ch(ACCENT)))
            .child(
                div()
                    .text_3xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child("Lumenfin"),
            )
            .child(
                div()
                    .text_base()
                    .text_color(ca(FG_SECONDARY))
                    .child("Freedom to Stream"),
            );

        let mode_toggle = div()
            .w_full()
            .p(sp(4.))
            .rounded_full()
            .bg(c(BG_PRIMARY))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .gap(sp(4.))
            .child(
                div()
                    .id("intro-mode-login")
                    .flex_1()
                    .h(sp(34.))
                    .rounded_full()
                    .bg(if login_mode {
                        c(ACCENT)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if login_mode {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .cursor_pointer()
                    .child("Log in")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.screen.intro_login_mode = true;
                        cx.notify();
                    }))
                    .tip("Switch to Log in form"),
            )
            .child(
                div()
                    .id("intro-mode-signup")
                    .flex_1()
                    .h(sp(34.))
                    .rounded_full()
                    .bg(if !login_mode {
                        c(ACCENT)
                    } else {
                        ca(TRANSPARENT)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if !login_mode {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .cursor_pointer()
                    .child("Sign up")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.screen.intro_login_mode = false;
                        cx.notify();
                    }))
                    .tip("Switch to Sign up form"),
            );

        let email_form = column()
            .w_full()
            .gap(sp(10.))
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_SECONDARY))
                            .child("Email & Password"),
                    )
                    .child(not_implemented_badge()),
            )
            .child(
                div()
                    .h(sp(42.))
                    .px(sp(14.))
                    .rounded(sp(10.))
                    .bg(c(BG_PRIMARY))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .text_sm()
                    .text_color(ca(FG_TERTIARY))
                    .child("Email"),
            )
            .child(
                div()
                    .h(sp(42.))
                    .px(sp(14.))
                    .rounded(sp(10.))
                    .bg(c(BG_PRIMARY))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .text_sm()
                    .text_color(ca(FG_TERTIARY))
                    .child("Password"),
            )
            .child(
                div()
                    .id("intro-email-submit")
                    .w_full()
                    .h(sp(44.))
                    .rounded_full()
                    .bg(ca(SURFACE_HOVER))
                    .border_1()
                    .border_color(ca(BORDER_MEDIUM))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(if login_mode { "Log in" } else { "Sign up" })
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.show_not_implemented(
                            "Direct Email / Password Auth",
                            "Direct email and password sign-in is not yet implemented. Use Device Code linking below to connect your Stremio account.",
                        );
                        cx.notify();
                    }))
                    .tip(if login_mode {
                        "Log in with email and password (not yet implemented)"
                    } else {
                        "Sign up with email and password (not yet implemented)"
                    }),
            );

        let device_code_section = if self.data.account.is_some() {
            column()
                .w_full()
                .gap(sp(10.))
                .child(
                    row()
                        .gap(sp(8.))
                        .child(div().size(sp(8.)).rounded_full().bg(c(ACTION)))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child("Stremio account linked"),
                        ),
                )
                .child(
                    action_pill_btn(
                        "intro-linked-continue",
                        Some(icons::PLAY),
                        "Continue to Board",
                        cx,
                        |s, _| s.navigate(Page::Board),
                    )
                    .tip("Go to Board"),
                )
        } else if let Some(link) = self.link.clone() {
            let open_url = link.link.to_string();
            let finish_code = link.code.clone();
            column()
                .w_full()
                .gap(sp(10.))
                .child(
                    div()
                        .w_full()
                        .py(sp(10.))
                        .px(sp(14.))
                        .rounded(sp(10.))
                        .bg(c(BG_PRIMARY))
                        .border_1()
                        .border_color(c(ACCENT))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(muted("Device Code"))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child(link.code),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(sp(8.))
                        .child(
                            surface_pill_btn(
                                "intro-open-stremio",
                                Some(icons::EXTERNAL_LINK),
                                "Open Stremio",
                                cx,
                                move |_, cx| cx.open_url(&open_url),
                            )
                            .h(sp(44.))
                            .flex_1()
                            .tip("Open Stremio device linking page in browser"),
                        )
                        .child(
                            action_pill_btn(
                                "intro-finish-link",
                                Some(icons::CHECK),
                                if self.syncing { "Linking…" } else { "Finish" },
                                cx,
                                move |s, _| {
                                    s.finish_account_link(finish_code.clone());
                                },
                            )
                            .flex_1()
                            .tip("Complete Stremio account linking"),
                        ),
                )
        } else {
            column()
                .w_full()
                .gap(sp(10.))
                .child(muted(
                    "Link your Stremio account with a one-time device code to sync library and history.",
                ))
                .child(
                    accent_pill_btn(
                        "intro-begin-device-code",
                        Some(icons::LINK),
                        if self.syncing {
                            "Requesting code…"
                        } else {
                            "Link Stremio Account"
                        },
                        cx,
                        |s, _| {
                            s.begin_account_link();
                        },
                    )
                    .w_full()
                    .tip("Generate a Stremio device linking code"),
                )
        };

        let left_card = div()
            .w(sp(340.))
            .p(sp(24.))
            .rounded(sp(16.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(sp(14.))
            .child(mode_toggle)
            .child(email_form)
            .child(div().h(sp(1.)).w_full().bg(ca(BORDER_SUBTLE)))
            .child(
                row()
                    .gap(sp(8.))
                    .child(icons::icon(icons::LINK, 15., ch(ACCENT)))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child("Link Stremio Account (Device Code)"),
                    ),
            )
            .child(device_code_section);

        let right_card = div()
            .w(sp(340.))
            .p(sp(24.))
            .rounded(sp(16.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .justify_between()
            .gap(sp(12.))
            .child(
                column()
                    .w_full()
                    .gap(sp(12.))
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_SECONDARY))
                                    .child("Other sign-in options"),
                            )
                            .child(not_implemented_badge()),
                    )
                    .child(
                        div()
                            .id("intro-facebook-btn")
                            .w_full()
                            .h(sp(44.))
                            .px(sp(18.))
                            .rounded_full()
                            .bg(c(FACEBOOK_BLUE))
                            .opacity(0.6)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.75))
                            .child("Continue with Facebook")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.show_not_implemented(
                                    "Continue with Facebook",
                                    "Facebook OAuth sign-in is not yet implemented in Lumenfin. Use Device Code linking or Guest Login.",
                                );
                                cx.notify();
                            }))
                            .tip("Continue with Facebook (not yet implemented)"),
                    )
                    .child(
                        div()
                            .id("intro-apple-btn")
                            .w_full()
                            .h(sp(44.))
                            .px(sp(18.))
                            .rounded_full()
                            .bg(ca(SURFACE_HOVER))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .opacity(0.75)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_STRONG)))
                            .child("Continue with Apple")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.show_not_implemented(
                                    "Continue with Apple",
                                    "Apple OAuth sign-in is not yet implemented in Lumenfin. Use Device Code linking or Guest Login.",
                                );
                                cx.notify();
                            }))
                            .tip("Continue with Apple (not yet implemented)"),
                    ),
            )
            .child(
                column()
                    .w_full()
                    .gap(sp(12.))
                    .child(
                        row()
                            .my(sp(4.))
                            .gap(sp(10.))
                            .child(div().flex_1().h(sp(1.)).bg(ca(BORDER_SUBTLE)))
                            .child(muted("or"))
                            .child(div().flex_1().h(sp(1.)).bg(ca(BORDER_SUBTLE))),
                    )
                    .child(
                        div()
                            .id("intro-guest-btn")
                            .w_full()
                            .h(sp(44.))
                            .px(sp(18.))
                            .rounded_full()
                            .bg(ca(TRANSPARENT))
                            .border_1()
                            .border_color(ca(BORDER_MEDIUM))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child("Guest Login")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.navigate(Page::Board);
                                cx.notify();
                            }))
                            .tip("Continue without signing in"),
                    )
                    .child(
                        div()
                            .pt(sp(4.))
                            .text_center()
                            .child(muted("Use Lumenfin locally without an account.")),
                    ),
            );

        div().size_full().child(
            div()
                .id("intro-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .min_h_full()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(sp(28.))
                        .p(sp(32.))
                        .child(brand_header)
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_center()
                                .items_stretch()
                                .gap(sp(28.))
                                .child(left_card)
                                .child(right_card),
                        ),
                ),
        )
    }
}
