use crate::{
    ActiveInput, ContinueWatchingDismissScope, Dropdown, LibrarySort, Page, Session,
    SettingsSection, WatchlistView,
    addon::{Catalog, Meta},
    calendar::{self, CalendarEpisode},
    downloads::{DownloadKind, DownloadStatus, DownloadsFilter, format_bytes},
    i18n::{TextKey, tr},
    profiles::{LockReason, ProfileLockState},
    store::{LIST_FAVORITES, LIST_FOLLOWING, LIST_WATCH_LATER, display_path_with_tilde},
    ui::{
        GridLayout,
        board::{art_cover_rounded_chain, open_genre_in_discover},
        components::*,
        icons,
        theme::*,
    },
};
use chrono::{Datelike, Local, NaiveDate};
use gpui::{prelude::*, *};

const CALENDAR_ROW_MIN_H: f32 = 100.0;
const CALENDAR_GRID_GAP: f32 = 4.0;
const CALENDAR_RIGHT_PANEL_W: f32 = 380.0;
const CALENDAR_PAGE_PAD_X: f32 = 56.0;
const CALENDAR_COLUMN_GAP: f32 = 20.0;
const CALENDAR_VERTICAL_CHROME: f32 = 116.0;
const CALENDAR_POSTER_MIN_H: f32 = 42.0;
const CALENDAR_POSTER_MAX_H: f32 = 126.0;
const CALENDAR_OVERFLOW_PILL_W: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct CalendarPosterLayout {
    shown: usize,
    width: f32,
    height: f32,
    radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CalendarCellMetrics {
    cell_padding: f32,
    cell_gap: f32,
    cell_inner_width: f32,
    max_poster_height: f32,
    poster_gap: f32,
}

impl CalendarCellMetrics {
    fn compute(content_width: f32, content_height: f32, week_rows: usize) -> Self {
        let rows = week_rows.max(1) as f32;
        let left_w =
            (content_width - CALENDAR_PAGE_PAD_X - CALENDAR_COLUMN_GAP - CALENDAR_RIGHT_PANEL_W)
                .max(0.0);
        let cell_w = ((left_w - 6.0 * CALENDAR_GRID_GAP) / 7.0).max(64.0);
        let grid_h = (content_height - CALENDAR_VERTICAL_CHROME).max(0.0);
        let row_h = ((grid_h - (rows - 1.0) * CALENDAR_GRID_GAP) / rows).max(CALENDAR_ROW_MIN_H);

        let spacious = row_h >= 120.0;
        let cell_padding = if spacious { 8.0 } else { 6.0 };
        let cell_gap = if spacious { 6.0 } else { 5.0 };
        let poster_gap = if spacious { 6.0 } else { 4.0 };
        let cell_inner_width = (cell_w - 2.0 * cell_padding - 4.0).max(32.0);
        let chrome_h = 2.0 * cell_padding + 4.0 + 24.0 + 6.0 + 2.0 * cell_gap + 4.0;
        let max_poster_height =
            (row_h - chrome_h).clamp(CALENDAR_POSTER_MIN_H, CALENDAR_POSTER_MAX_H);

        Self {
            cell_padding,
            cell_gap,
            cell_inner_width,
            max_poster_height,
            poster_gap,
        }
    }

    fn poster_dims(self, avail_w_each: f32) -> (f32, f32, f32) {
        let max_h = self.max_poster_height.floor().max(CALENDAR_POSTER_MIN_H);
        let width = (max_h * (2.0 / 3.0)).min(avail_w_each).floor().max(28.0);
        let height = (width * 1.5).round().clamp(CALENDAR_POSTER_MIN_H, max_h);
        let radius = if height >= 72.0 { 8.0 } else { 6.0 };
        (width, height, radius)
    }

    fn multi_poster_layout(self, episode_count: usize) -> CalendarPosterLayout {
        if episode_count == 0 {
            return CalendarPosterLayout {
                shown: 0,
                width: 28.0,
                height: CALENDAR_POSTER_MIN_H,
                radius: 6.0,
            };
        }
        if episode_count <= 3 {
            let count_f = episode_count as f32;
            let avail_each = (self.cell_inner_width - (count_f - 1.0) * self.poster_gap) / count_f;
            if avail_each >= 28.0 {
                let (width, height, radius) = self.poster_dims(avail_each);
                return CalendarPosterLayout {
                    shown: episode_count,
                    width,
                    height,
                    radius,
                };
            }
        }
        for shown in (1..=episode_count.min(3)).rev() {
            let shown_f = shown as f32;
            let avail_each =
                (self.cell_inner_width - CALENDAR_OVERFLOW_PILL_W - shown_f * self.poster_gap)
                    / shown_f;
            if avail_each >= 28.0 {
                let (width, height, radius) = self.poster_dims(avail_each);
                return CalendarPosterLayout {
                    shown,
                    width,
                    height,
                    radius,
                };
            }
        }
        let (width, height, radius) = self.poster_dims(28.0);
        CalendarPosterLayout {
            shown: 1,
            width,
            height,
            radius,
        }
    }
}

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
    watched: bool,
    progress: Option<f32>,
}

impl Session {
    pub fn render_discover(&mut self, layout: GridLayout, cx: &Context<Self>) -> Div {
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
                if let Some(url) =
                    self.next_art_to_request(&[meta.poster.as_ref(), meta.background.as_ref()])
                {
                    missing_art.push(url.to_owned());
                }
            }
        }
        for url in missing_art {
            self.request_art(&url);
        }

        let history_index = HistoryIndex::build(&self.data);
        let mut grid = div()
            .w_full()
            .grid()
            .grid_cols(layout.cols as u16)
            .gap(sp(16.));
        if let Some(shelf) = self.screen.shelves.first() {
            for (idx, meta) in shelf.items.iter().enumerate() {
                let selected = idx == selected_idx;
                let watched = history_index.is_meta_watched(meta);
                let card = self.poster_card(
                    ("discover-card", idx),
                    meta,
                    CardOptions {
                        width: layout.card_width,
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
            let skeleton_count = (layout.cols * 2).clamp(8, 16);
            for _ in 0..skeleton_count {
                grid = grid.child(skeleton_card(layout.card_width));
            }
        }

        let mut scroll_body = div()
            .id(("discover-grid", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.screen.page_scroll)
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

        let in_watch_later = self.is_in_watch_later(&m);
        let video_id = m.video_id().to_owned();
        let watched = self.is_meta_watched(&m);
        let can_toggle_watched = !(m.kind == "series" && m.videos.is_empty());

        let header_art = div()
            .relative()
            .w_full()
            .h(sp(112.))
            .flex_shrink_0()
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .child(art_cover_rounded_chain(
                self,
                &[m.background.as_ref(), m.poster.as_ref()],
                12.,
                None,
            ))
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

        let m_wl = m.clone();
        let m_watch = m.clone();
        let m_show = m;
        let wl_icon = if in_watch_later {
            icons::BOOKMARK
        } else {
            icons::BOOKMARK_OUTLINE
        };
        let wl_tip = if in_watch_later {
            "Remove from Watch Later"
        } else {
            "Add to Watch Later"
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
                    "discover-preview-wl",
                    wl_icon,
                    in_watch_later,
                    wl_tip,
                    move |s, _| s.toggle_watch_later(m_wl.clone()),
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
                    .id("discover-preview-wl")
                    .relative()
                    .size(sp(44.))
                    .rounded_full()
                    .bg(if in_watch_later {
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
                        wl_icon,
                        18.,
                        if in_watch_later {
                            ch(NOTICE)
                        } else {
                            cha(FG_PRIMARY)
                        },
                    ))
                    .when(in_watch_later, |d| {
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
                        s.toggle_watch_later(m_wl.clone());
                        cx.notify();
                    }))
                    .tip(wl_tip),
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

    fn watchlist_switcher_pill(
        id: impl Into<ElementId>,
        icon_bytes: Option<&'static [u8]>,
        label: impl Into<SharedString>,
        count: usize,
        active: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Session, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let mut pill = div()
            .id(id)
            .h(sp(38.))
            .px(sp(14.))
            .rounded_full()
            .bg(if active { c(ACCENT) } else { ca(SURFACE) })
            .border_1()
            .border_color(if active {
                c(ACCENT)
            } else {
                ca(BORDER_SUBTLE)
            })
            .flex()
            .items_center()
            .justify_center()
            .gap(sp(8.))
            .text_sm()
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if active {
                ca(FG_PRIMARY)
            } else {
                ca(FG_SECONDARY)
            })
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |s| {
                if active {
                    s.bg(c(ACCENT_HOVER))
                } else {
                    s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                }
            });

        if let Some(ic) = icon_bytes {
            pill = pill.child(icons::icon(
                ic,
                16.,
                if active {
                    cha(FG_PRIMARY)
                } else {
                    cha(FG_SECONDARY)
                },
            ));
        }

        pill = pill.child(label.into());

        if count > 0 {
            pill = pill.child(
                div()
                    .px(sp(6.))
                    .py(sp(1.))
                    .rounded_full()
                    .bg(if active {
                        ca(0xffffff26)
                    } else {
                        ca(SURFACE_HOVER)
                    })
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if active {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_TERTIARY)
                    })
                    .child(count.to_string()),
            );
        }

        pill.on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
    }

    pub fn render_library(
        &mut self,
        continue_only: bool,
        layout: GridLayout,
        cx: &Context<Self>,
    ) -> Div {
        let active_view = if continue_only {
            WatchlistView::WatchLater
        } else {
            let resolved = self.active_watchlist_view();
            self.screen.watchlist_view = resolved.clone();
            resolved
        };

        if !continue_only && active_view == WatchlistView::Watched {
            self.hydrate_watched_meta_if_needed();
        }

        let history_index = (!continue_only).then(|| HistoryIndex::build(&self.data));
        let watched_metas: Vec<Meta> = history_index
            .as_ref()
            .map(|idx| idx.watched_metas(&self.data))
            .unwrap_or_default();
        let watched_count = watched_metas.len();

        let view_metas: Vec<Meta> = if continue_only {
            Vec::new()
        } else {
            match &active_view {
                WatchlistView::WatchLater => self
                    .data
                    .list_metas(LIST_WATCH_LATER)
                    .into_iter()
                    .map(|(m, _)| m)
                    .collect(),
                WatchlistView::Following => self
                    .data
                    .list_metas(LIST_FOLLOWING)
                    .into_iter()
                    .map(|(m, _)| m)
                    .collect(),
                WatchlistView::Favorites => self
                    .data
                    .list_metas(LIST_FAVORITES)
                    .into_iter()
                    .map(|(m, _)| m)
                    .collect(),
                WatchlistView::Watched => watched_metas,
                WatchlistView::Custom(list_id) => self
                    .data
                    .list_metas(list_id)
                    .into_iter()
                    .map(|(m, _)| m)
                    .collect(),
                WatchlistView::LocalFiles => self.data.local_files.clone(),
            }
        };

        let header = if continue_only {
            let header_left = row()
                .flex_wrap()
                .gap(sp(16.))
                .child(heading("Continue Watching"))
                .child(
                    surface_pill_btn(
                        "cw-go-watchlist",
                        Some(icons::BOOKMARK_OUTLINE),
                        "Go to Watchlist",
                        cx,
                        |s, _| s.navigate(Page::Library),
                    )
                    .tip("View your Watchlist and lists"),
                );

            div()
                .py(sp(12.))
                .flex()
                .items_center()
                .justify_between()
                .gap(sp(14.))
                .child(header_left.flex_1().min_w_0())
        } else {
            let wl_count = self.data.list_item_count(LIST_WATCH_LATER);
            let fol_count = self.data.list_item_count(LIST_FOLLOWING);
            let fav_count = self.data.list_item_count(LIST_FAVORITES);
            let local_count = self.data.local_files.len();
            let custom_tabs: Vec<(String, String, usize)> = self
                .data
                .active_custom_lists()
                .into_iter()
                .map(|list| {
                    (
                        list.id.clone(),
                        list.name.clone(),
                        self.data.list_item_count(&list.id),
                    )
                })
                .collect();

            let wl_active = active_view == WatchlistView::WatchLater;
            let fol_active = active_view == WatchlistView::Following;
            let fav_active = active_view == WatchlistView::Favorites;
            let watched_active = active_view == WatchlistView::Watched;
            let local_active = active_view == WatchlistView::LocalFiles;

            let mut switcher = row()
                .flex_wrap()
                .gap(sp(8.))
                .child(
                    Self::watchlist_switcher_pill(
                        "wl-tab-watch-later",
                        Some(if wl_active {
                            icons::BOOKMARK
                        } else {
                            icons::BOOKMARK_OUTLINE
                        }),
                        "Watch Later",
                        wl_count,
                        wl_active,
                        cx,
                        |s, _| {
                            s.screen.watchlist_view = WatchlistView::WatchLater;
                            s.screen.library_sort = s
                                .screen
                                .library_sort
                                .resolve_for(&WatchlistView::WatchLater);
                            s.screen.library_type = None;
                            s.dropdown = Dropdown::None;
                        },
                    )
                    .tip("Movies and series queued to watch later"),
                )
                .child(
                    Self::watchlist_switcher_pill(
                        "wl-tab-following",
                        Some(if fol_active {
                            icons::CALENDAR
                        } else {
                            icons::CALENDAR_OUTLINE
                        }),
                        "Following",
                        fol_count,
                        fol_active,
                        cx,
                        |s, _| {
                            s.screen.watchlist_view = WatchlistView::Following;
                            s.screen.library_type = None;
                            s.dropdown = Dropdown::None;
                        },
                    )
                    .tip("Followed TV series tracked on your Calendar"),
                )
                .child(
                    Self::watchlist_switcher_pill(
                        "wl-tab-favorites",
                        Some(if fav_active {
                            icons::HEART
                        } else {
                            icons::HEART_OUTLINE
                        }),
                        "Favorites",
                        fav_count,
                        fav_active,
                        cx,
                        |s, _| {
                            s.screen.watchlist_view = WatchlistView::Favorites;
                            s.screen.library_type = None;
                            s.dropdown = Dropdown::None;
                        },
                    )
                    .tip("Your favorite movies and series"),
                )
                .child(
                    Self::watchlist_switcher_pill(
                        "wl-tab-watched",
                        Some(icons::CHECK),
                        "Watched",
                        watched_count,
                        watched_active,
                        cx,
                        |s, _| {
                            s.screen.watchlist_view = WatchlistView::Watched;
                            s.screen.library_sort = s
                                .screen
                                .library_sort
                                .resolve_for(&WatchlistView::Watched);
                            s.screen.library_type = None;
                            s.dropdown = Dropdown::None;
                        },
                    )
                    .tip("Movies and series you have finished watching"),
                );

            for (idx, (list_id, list_name, count)) in custom_tabs.into_iter().enumerate() {
                let is_active = active_view == WatchlistView::Custom(list_id.clone());
                let target_id = list_id.clone();
                switcher = switcher.child(
                    Self::watchlist_switcher_pill(
                        ("wl-tab-custom", idx),
                        None,
                        list_name.clone(),
                        count,
                        is_active,
                        cx,
                        move |s, _| {
                            s.screen.watchlist_view = WatchlistView::Custom(target_id.clone());
                            s.screen.library_type = None;
                            s.dropdown = Dropdown::None;
                        },
                    )
                    .tip(format!("Open \"{list_name}\" list")),
                );
            }

            if local_count > 0 {
                switcher = switcher.child(
                    Self::watchlist_switcher_pill(
                        "wl-tab-local-files",
                        Some(icons::FOLDER),
                        "Local Files",
                        local_count,
                        local_active,
                        cx,
                        |s, _| {
                            s.screen.watchlist_view = WatchlistView::LocalFiles;
                            s.screen.library_type = None;
                            s.dropdown = Dropdown::None;
                        },
                    )
                    .tip("Local video files imported on this device"),
                );
            }

            switcher = switcher.child(
                surface_pill_btn(
                    "wl-new-list",
                    Some(icons::ADD),
                    "New List",
                    cx,
                    |s, _| s.open_create_list_modal(None),
                )
                .h(sp(38.))
                .tip("Create a new custom list"),
            );

            let mut kinds: Vec<String> = Vec::new();
            for m in &view_metas {
                if !kinds.contains(&m.kind) {
                    kinds.push(m.kind.clone());
                }
            }
            if let Some(wanted) = self.screen.library_type.as_deref()
                && !kinds.iter().any(|k| k == wanted)
            {
                self.screen.library_type = None;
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
                .tip("Filter by content type"),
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

            let effective_sort = self.screen.library_sort.resolve_for(&active_view);
            self.screen.library_sort = effective_sort;
            let mut sort_chips = row().flex_wrap().gap(sp(4.));
            for (idx, sort) in LibrarySort::available_for(&active_view)
                .iter()
                .copied()
                .enumerate()
            {
                sort_chips = sort_chips.child(
                    chip_btn(
                        ("library-sort-chip", idx),
                        sort.label(),
                        effective_sort == sort,
                        cx,
                        move |s, _| {
                            s.screen.library_sort = sort;
                        },
                    )
                    .h(sp(40.))
                    .tip(if sort.is_watch_filter() {
                        format!("Filter by {}", sort.label())
                    } else {
                        format!("Sort by {}", sort.label())
                    }),
                );
            }

            let toolbar_left = row()
                .flex_1()
                .min_w_0()
                .flex_wrap()
                .gap(sp(10.))
                .child(type_dropdown)
                .child(sort_chips);

            let toolbar_right: Option<Div> = match &active_view {
                WatchlistView::Following => Some(
                    row().flex_shrink_0().gap(sp(8.)).child(
                        surface_pill_btn(
                            "wl-open-calendar",
                            Some(icons::CALENDAR_OUTLINE),
                            "Calendar",
                            cx,
                            |s, _| s.navigate(Page::Calendar),
                        )
                        .tip("Open release Calendar for followed series"),
                    ),
                ),
                WatchlistView::Custom(list_id) => {
                    let rename_id = list_id.clone();
                    let delete_id = list_id.clone();
                    Some(
                        row()
                            .flex_shrink_0()
                            .gap(sp(8.))
                            .child(
                                surface_pill_btn(
                                    "wl-rename-list",
                                    Some(icons::EDIT),
                                    "Rename",
                                    cx,
                                    move |s, _| s.open_rename_list_modal(rename_id.clone()),
                                )
                                .tip("Rename this custom list"),
                            )
                            .child(
                                surface_pill_btn(
                                    "wl-delete-list",
                                    Some(icons::TRASH),
                                    "Delete",
                                    cx,
                                    move |s, _| s.open_delete_list_modal(delete_id.clone()),
                                )
                                .tip("Delete this custom list"),
                            ),
                    )
                }
                WatchlistView::WatchLater | WatchlistView::LocalFiles => Some(
                    row().flex_shrink_0().gap(sp(8.)).child(
                        surface_pill_btn(
                            "library-add-local",
                            Some(icons::ADD),
                            "Add local files",
                            cx,
                            |s, cx| s.open_files(cx),
                        )
                        .tip("Import local video files"),
                    ),
                ),
                WatchlistView::Favorites | WatchlistView::Watched => None,
            };

            let toolbar = div()
                .flex()
                .items_center()
                .justify_between()
                .gap(sp(14.))
                .child(toolbar_left)
                .children(toolbar_right);

            div()
                .py(sp(12.))
                .flex()
                .flex_col()
                .gap(sp(12.))
                .child(switcher)
                .child(toolbar)
        };

        let mut grid_scroll = div()
            .id(("library-grid", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.screen.page_scroll)
            .pt(sp(8.));

        if continue_only {
            self.hydrate_continue_watching_meta_if_needed();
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
                    "Nothing in Continue Watching".into(),
                    "Movies and episodes you start playing will appear here so you can pick up right where you left off.".into(),
                    false,
                    &WatchlistView::WatchLater,
                    cx,
                ));
            } else {
                let mut missing_art = Vec::new();
                for &hist_idx in &entry_indices {
                    let entry = &self.data.history[hist_idx];
                    let (_, _, ep_thumb) =
                        continue_watching_episode_info(&entry.meta, &entry.video_id);
                    if let Some(url) = self.next_art_to_request(&[
                        ep_thumb,
                        entry.meta.background.as_ref(),
                        entry.meta.poster.as_ref(),
                    ]) {
                        missing_art.push(url.to_owned());
                    }
                }
                for url in missing_art {
                    self.request_art(&url);
                }

                let mut grid = div()
                    .w_full()
                    .grid()
                    .grid_cols(layout.cols as u16)
                    .gap(sp(14.));
                for (idx, hist_idx) in entry_indices.into_iter().enumerate() {
                    let entry = &self.data.history[hist_idx];
                    let card = self.continue_watching_card(
                        ("cw-card", idx),
                        entry,
                        layout.card_width,
                        ContinueWatchingDismissScope::Episode,
                        cx,
                    );
                    grid = grid.child(card);
                }
                grid_scroll = grid_scroll.child(grid);
            }
        } else {
            let type_filter = self.screen.library_type.clone();
            let sort = self.screen.library_sort.resolve_for(&active_view);

            let mut missing_art = Vec::new();
            for m in &view_metas {
                if type_filter.as_deref().is_none_or(|wanted| m.kind == wanted)
                    && let Some(url) =
                        self.next_art_to_request(&[m.poster.as_ref(), m.background.as_ref()])
                {
                    missing_art.push(url.to_owned());
                }
            }

            let history_index = history_index.expect("history index initialized");
            let mut items: Vec<LibraryRow> = view_metas
                .iter()
                .enumerate()
                .filter(|(_, m)| type_filter.as_deref().is_none_or(|wanted| m.kind == wanted))
                .map(|(orig_idx, m)| {
                    let agg = history_index.title_agg(&m.kind, &m.id);
                    let watched = active_view == WatchlistView::Watched
                        || (agg.progress.is_none() && history_index.is_meta_watched(m));
                    LibraryRow {
                        orig_idx,
                        last_hist: agg.last_hist,
                        watched,
                        progress: agg.progress,
                    }
                })
                .collect();
            drop(history_index);
            for url in missing_art {
                self.request_art(&url);
            }

            match sort {
                LibrarySort::LastWatched => {
                    if active_view == WatchlistView::Watched {
                        items.sort_by_key(|it| it.orig_idx);
                    } else {
                        items.sort_by_key(|it| {
                            (
                                it.last_hist.is_none(),
                                it.last_hist.unwrap_or(usize::MAX),
                                it.orig_idx,
                            )
                        });
                    }
                }
                LibrarySort::Name => {
                    items.sort_by(|a, b| {
                        cmp_ignore_case(
                            &view_metas[a.orig_idx].name,
                            &view_metas[b.orig_idx].name,
                        )
                        .then_with(|| a.orig_idx.cmp(&b.orig_idx))
                    });
                }
                LibrarySort::NameReverse => {
                    items.sort_by(|a, b| {
                        cmp_ignore_case(
                            &view_metas[b.orig_idx].name,
                            &view_metas[a.orig_idx].name,
                        )
                        .then_with(|| a.orig_idx.cmp(&b.orig_idx))
                    });
                }
                LibrarySort::NotWatched => {
                    items.retain(|it| !it.watched);
                }
                LibrarySort::Watched => {
                    items.retain(|it| it.watched);
                    items.sort_by_key(|it| {
                        (
                            it.last_hist.is_none(),
                            it.last_hist.unwrap_or(usize::MAX),
                            it.orig_idx,
                        )
                    });
                }
                LibrarySort::LastAdded => {}
            }

            if items.is_empty() {
                let filtered_empty = !view_metas.is_empty()
                    && (self.screen.library_type.is_some() || sort.is_watch_filter());
                let (icon_bytes, title, subtitle) = if filtered_empty {
                    let ic = match &active_view {
                        WatchlistView::WatchLater => icons::BOOKMARK_OUTLINE,
                        WatchlistView::Following => icons::CALENDAR_OUTLINE,
                        WatchlistView::Favorites => icons::HEART_OUTLINE,
                        WatchlistView::Watched => icons::CHECK,
                        WatchlistView::Custom(_) => icons::LIST_PLUS,
                        WatchlistView::LocalFiles => icons::FOLDER,
                    };
                    let (empty_title, empty_subtitle) = if active_view == WatchlistView::Watched {
                        (
                            "No matching titles".to_owned(),
                            "No watched titles match the active type filter.".to_owned(),
                        )
                    } else {
                        match sort {
                            LibrarySort::Watched => (
                                "No watched titles".to_owned(),
                                if self.screen.library_type.is_some() {
                                    "No watched titles in this list match the active type filter."
                                        .to_owned()
                                } else {
                                    "No titles in this list are marked as watched yet.".to_owned()
                                },
                            ),
                            LibrarySort::NotWatched => (
                                "No unwatched titles".to_owned(),
                                if self.screen.library_type.is_some() {
                                    "No unwatched titles in this list match the active type filter."
                                        .to_owned()
                                } else {
                                    "Every title in this list is already watched.".to_owned()
                                },
                            ),
                            _ => (
                                "No matching titles".to_owned(),
                                "No titles in this list match the active type filter.".to_owned(),
                            ),
                        }
                    };
                    (ic, empty_title, empty_subtitle)
                } else {
                    match &active_view {
                        WatchlistView::WatchLater => (
                            icons::BOOKMARK_OUTLINE,
                            "Your Watch Later queue is empty".to_owned(),
                            if self.data.sync_account.is_some() {
                                "Bookmark movies and series from Discover or any title page to queue them up for later.".to_owned()
                            } else {
                                "Bookmark movies and series from Discover or sign in to Cloud Sync in Account Settings.".to_owned()
                            },
                        ),
                        WatchlistView::Following => (
                            icons::CALENDAR_OUTLINE,
                            "Not following any series yet".to_owned(),
                            "Follow TV series to track upcoming episodes on your Calendar. Series you start watching from Watch Later move here automatically.".to_owned(),
                        ),
                        WatchlistView::Favorites => (
                            icons::HEART_OUTLINE,
                            "No favorites yet".to_owned(),
                            "Save titles you love to Favorites from any title page using the Save to List button.".to_owned(),
                        ),
                        WatchlistView::Watched => (
                            icons::CHECK,
                            "No watched titles yet".to_owned(),
                            "Movies and series you finish watching or mark as watched will appear here.".to_owned(),
                        ),
                        WatchlistView::Custom(list_id) => {
                            let list_name = self
                                .data
                                .custom_list_by_id(list_id)
                                .map_or("This list", |l| l.name.as_str());
                            (
                                icons::LIST_PLUS,
                                format!("\"{list_name}\" is empty"),
                                "Open any movie or series and use Save to List to add titles here."
                                    .to_owned(),
                            )
                        }
                        WatchlistView::LocalFiles => (
                            icons::FOLDER,
                            "No local files added".to_owned(),
                            "Import video files from your computer to play them directly in Lumenfin.".to_owned(),
                        ),
                    }
                };
                grid_scroll = grid_scroll.child(self.render_library_empty(
                    icon_bytes,
                    title,
                    subtitle,
                    filtered_empty,
                    &active_view,
                    cx,
                ));
            } else {
                let mut grid = div()
                    .w_full()
                    .grid()
                    .grid_cols(layout.cols as u16)
                    .gap(sp(16.));
                for (idx, item) in items.into_iter().enumerate() {
                    let meta = &view_metas[item.orig_idx];
                    let click_meta = meta.clone();
                    let dismiss_id = meta.id.clone();
                    let dismiss_kind = meta.kind.clone();
                    let dismiss_view = active_view.clone();
                    let show_dismiss = active_view != WatchlistView::Watched;
                    let on_dismiss: Option<SessionAction> = if show_dismiss {
                        Some(Box::new(move |s, _| {
                            let now = chrono::Utc::now().timestamp_millis();
                            match &dismiss_view {
                                WatchlistView::LocalFiles => {
                                    s.data.remove_local_file(&dismiss_kind, &dismiss_id);
                                    if s.data.local_files.is_empty() {
                                        s.screen.watchlist_view = WatchlistView::WatchLater;
                                        s.screen.library_type = None;
                                    }
                                    s.save();
                                    s.show_toast("Removed from Local Files.");
                                }
                                WatchlistView::WatchLater => {
                                    s.data.remove_from_list(
                                        LIST_WATCH_LATER,
                                        &dismiss_kind,
                                        &dismiss_id,
                                        now,
                                    );
                                    if let Some(wanted) = s.screen.library_type.as_deref()
                                        && !s
                                            .data
                                            .list_metas(LIST_WATCH_LATER)
                                            .iter()
                                            .any(|(m, _)| m.kind == wanted)
                                    {
                                        s.screen.library_type = None;
                                    }
                                    s.save();
                                    s.sync_lists_now();
                                    s.show_toast("Removed from Watch Later.");
                                }
                                WatchlistView::Following => {
                                    s.data.remove_from_list(
                                        LIST_FOLLOWING,
                                        &dismiss_kind,
                                        &dismiss_id,
                                        now,
                                    );
                                    s.calendar_fetched = false;
                                    if let Some(wanted) = s.screen.library_type.as_deref()
                                        && !s
                                            .data
                                            .list_metas(LIST_FOLLOWING)
                                            .iter()
                                            .any(|(m, _)| m.kind == wanted)
                                    {
                                        s.screen.library_type = None;
                                    }
                                    s.save();
                                    s.sync_lists_now();
                                    s.show_toast("Unfollowed.");
                                }
                                WatchlistView::Favorites => {
                                    s.data.remove_from_list(
                                        LIST_FAVORITES,
                                        &dismiss_kind,
                                        &dismiss_id,
                                        now,
                                    );
                                    if let Some(wanted) = s.screen.library_type.as_deref()
                                        && !s
                                            .data
                                            .list_metas(LIST_FAVORITES)
                                            .iter()
                                            .any(|(m, _)| m.kind == wanted)
                                    {
                                        s.screen.library_type = None;
                                    }
                                    s.save();
                                    s.sync_lists_now();
                                    s.show_toast("Removed from Favorites.");
                                }
                                WatchlistView::Watched => {}
                                WatchlistView::Custom(list_id) => {
                                    let list_name = s
                                        .data
                                        .custom_list_by_id(list_id)
                                        .map(|l| l.name.clone())
                                        .unwrap_or_else(|| "List".to_owned());
                                    s.data.remove_from_list(
                                        list_id,
                                        &dismiss_kind,
                                        &dismiss_id,
                                        now,
                                    );
                                    if let Some(wanted) = s.screen.library_type.as_deref()
                                        && !s
                                            .data
                                            .list_metas(list_id)
                                            .iter()
                                            .any(|(m, _)| m.kind == wanted)
                                    {
                                        s.screen.library_type = None;
                                    }
                                    s.save();
                                    s.sync_lists_now();
                                    s.show_toast(format!("Removed from {list_name}."));
                                }
                            }
                        }))
                    } else {
                        None
                    };
                    let card = self.poster_card(
                        ("lib-card", idx),
                        meta,
                        CardOptions {
                            width: layout.card_width,
                            progress: item.progress,
                            watched: item.watched,
                            show_dismiss,
                            ..Default::default()
                        },
                        cx,
                        move |s, _| {
                            s.details(click_meta.clone());
                        },
                        on_dismiss,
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
        title: String,
        subtitle: String,
        filtered_empty: bool,
        active_view: &WatchlistView,
        cx: &Context<Self>,
    ) -> Div {
        let mut actions = row().pt(sp(6.)).flex_wrap().justify_center().gap(sp(10.));
        if filtered_empty {
            actions = actions.child(
                accent_pill_btn("empty-show-all", None, "Show all", cx, |s, _| {
                    s.screen.library_type = None;
                    if s.screen.library_sort.is_watch_filter() {
                        s.screen.library_sort = LibrarySort::LastAdded;
                    }
                })
                .tip("Clear active filters and show all titles in this list"),
            );
        } else {
            match active_view {
                WatchlistView::Following => {
                    actions = actions
                        .child(
                            accent_pill_btn(
                                "empty-discover-series",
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
                                        .or_else(|| {
                                            s.catalogs().find(|(_, c)| c.kind == "series")
                                        })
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
                        )
                        .child(
                            surface_pill_btn(
                                "empty-open-calendar",
                                Some(icons::CALENDAR_OUTLINE),
                                "Open Calendar",
                                cx,
                                |s, _| s.navigate(Page::Calendar),
                            )
                            .h(sp(44.))
                            .tip("Open release Calendar"),
                        );
                }
                WatchlistView::LocalFiles => {
                    actions = actions.child(
                        accent_pill_btn(
                            "empty-add-local",
                            Some(icons::ADD),
                            "Add local files",
                            cx,
                            |s, cx| s.open_files(cx),
                        )
                        .tip("Import local video files"),
                    );
                }
                WatchlistView::WatchLater
                | WatchlistView::Favorites
                | WatchlistView::Watched
                | WatchlistView::Custom(_) => {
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
                    if *active_view == WatchlistView::WatchLater
                        && self.data.sync_account.is_none()
                    {
                        actions = actions.child(
                            surface_pill_btn(
                                "empty-open-sync-account",
                                Some(icons::LINK),
                                "Account Settings",
                                cx,
                                |s, _| {
                                    s.navigate(Page::Settings);
                                    s.screen.settings_section = SettingsSection::Account;
                                },
                            )
                            .h(sp(44.))
                            .tip("Sign in to Cloud Sync to sync your lists"),
                        );
                    }
                }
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

    pub fn render_calendar(
        &mut self,
        content_width: f32,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let year = self.screen.calendar_year;
        let month = self.screen.calendar_month.clamp(1, 12);
        let total_days = days_in_month(year, month);
        let selected_day = self.screen.calendar_selected_day.clamp(1, total_days);
        let today = Local::now().date_naive();

        let first_date = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(today);
        let leading_blanks = first_date.weekday().num_days_from_monday() as usize;

        let selected_date = NaiveDate::from_ymd_opt(year, month, selected_day);
        let calendar_series = self.data.calendar_series();
        let has_library_series = !calendar_series.is_empty();
        let episodes_by_day =
            calendar::collect_month_episodes(&calendar_series, &self.data.history, year, month);
        let (upcoming_all, recent_all) = calendar::collect_upcoming_and_recent(
            &calendar_series,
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
            .tip("Refresh release schedules for followed and in-progress series")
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

        let mut weekday_header = div()
            .w_full()
            .grid()
            .grid_cols(7)
            .gap(sp(CALENDAR_GRID_GAP));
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

        let used_cells = leading_blanks + total_days as usize;
        let trailing_blanks = (7 - (used_cells % 7)) % 7;
        let total_cells = used_cells + trailing_blanks;
        let week_rows = (total_cells / 7).max(1);
        let metrics = CalendarCellMetrics::compute(content_width, content_height, week_rows);

        let mut cells: Vec<AnyElement> = Vec::with_capacity(total_cells);
        for _ in 0..leading_blanks {
            cells.push(
                div()
                    .h_full()
                    .rounded(sp(10.))
                    .bg(ca(CELL_EMPTY_BG))
                    .into_any_element(),
            );
        }

        for day in 1..=total_days {
            let is_selected = day == selected_day;
            let is_today = year == today.year() && month == today.month() && day == today.day();
            let cell_date = NaiveDate::from_ymd_opt(year, month, day).unwrap_or(today);
            let day_eps = episodes_by_day.get(&day);
            let single_ep = day_eps.and_then(|eps| (eps.len() == 1).then(|| &eps[0]));
            let ep_count = day_eps.map_or(0, Vec::len);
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

            if let Some(ep) = single_ep {
                let is_future = ep.released > today;
                let (dot_color, pill_bg, pill_fg) = if ep.watched {
                    (c(ACTION), rgba(0x0b1610cc), c(ACTION))
                } else if is_future {
                    (c(NOTICE), rgba(0x1f1908cc), c(NOTICE))
                } else {
                    (c(ACCENT), rgba(0x141024cc), c(ACCENT))
                };
                let blur_spoiler = self.data.blur_unwatched && !ep.watched;
                let art_candidates: [&Option<String>; 3] = if blur_spoiler {
                    [&ep.meta.background, &ep.meta.poster, &None]
                } else {
                    [&ep.meta.background, &ep.thumbnail, &ep.meta.poster]
                };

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
                        .text_color(rgba(0xffffffff))
                        .child(day.to_string())
                } else {
                    div()
                        .h(sp(24.))
                        .px(sp(6.))
                        .rounded_full()
                        .bg(rgba(0x00000088))
                        .flex()
                        .items_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xffffffff))
                        .child(day.to_string())
                };

                let top_row = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(day_badge)
                    .child(
                        div()
                            .px(sp(6.))
                            .py(sp(1.))
                            .rounded_full()
                            .bg(pill_bg)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(pill_fg)
                            .child(format!("S{:02}E{:02}", ep.season, ep.episode)),
                    );

                let bottom_info = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(sp(5.))
                    .child(
                        div()
                            .size(sp(6.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(dot_color),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(0xffffffff))
                            .truncate()
                            .child(ep.meta.name.clone()),
                    );

                cells.push(
                    div()
                        .id(("cal-day", day))
                        .relative()
                        .h_full()
                        .rounded(sp(10.))
                        .overflow_hidden()
                        .bg(c(CARD_BG))
                        .border_2()
                        .border_color(if is_selected {
                            ca(BORDER_ACTIVE)
                        } else {
                            ca(TRANSPARENT)
                        })
                        .cursor_pointer()
                        .hover(|s| {
                            s.border_color(if is_selected {
                                ca(BORDER_ACTIVE)
                            } else {
                                ca(BORDER_MEDIUM)
                            })
                        })
                        .child(div().absolute().inset_0().child(art_cover_rounded_chain(
                            self,
                            &[
                                art_candidates[0].as_ref(),
                                art_candidates[1].as_ref(),
                                art_candidates[2].as_ref(),
                            ],
                            8.,
                            None,
                        )))
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .h(sp(42.))
                                .bg(player_scrim_top()),
                        )
                        .child(div().absolute().inset_0().bg(cw_card_scrim()))
                        .child(
                            div()
                                .relative()
                                .size_full()
                                .p(sp(metrics.cell_padding))
                                .flex()
                                .flex_col()
                                .justify_between()
                                .child(top_row)
                                .child(bottom_info),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.screen.calendar_selected_day = day;
                            cx.notify();
                        }))
                        .tip(day_tip)
                        .into_any_element(),
                );
                continue;
            }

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

            let mut posters_row = row().gap(sp(metrics.poster_gap));
            let mut dots_row = row().gap(sp(4.));

            if let Some(eps) = day_eps {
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

                let layout = metrics.multi_poster_layout(eps.len());
                for ep in eps.iter().take(layout.shown) {
                    posters_row = posters_row.child(
                        div()
                            .w(sp(layout.width))
                            .h(sp(layout.height))
                            .flex_shrink_0()
                            .rounded(sp(layout.radius))
                            .overflow_hidden()
                            .bg(c(CARD_BG))
                            .child(art_cover_rounded_chain(
                                self,
                                &[ep.meta.poster.as_ref(), ep.meta.background.as_ref()],
                                layout.radius,
                                None,
                            )),
                    );
                }
                if eps.len() > layout.shown {
                    posters_row = posters_row.child(
                        div()
                            .px(sp(5.))
                            .py(sp(2.))
                            .rounded(sp(4.))
                            .bg(ca(ACCENT_SOFT))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .whitespace_nowrap()
                            .child(format!("+{}", eps.len() - layout.shown)),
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

            cells.push(
                div()
                    .id(("cal-day", day))
                    .h_full()
                    .p(sp(metrics.cell_padding))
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
                    .gap(sp(metrics.cell_gap))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(day_header)
                    .child(posters_row)
                    .child(dots_row)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.screen.calendar_selected_day = day;
                        cx.notify();
                    }))
                    .tip(day_tip)
                    .into_any_element(),
            );
        }

        for _ in 0..trailing_blanks {
            cells.push(
                div()
                    .h_full()
                    .rounded(sp(10.))
                    .bg(ca(CELL_EMPTY_BG))
                    .into_any_element(),
            );
        }

        let mut day_grid = div()
            .w_full()
            .min_h_full()
            .flex()
            .flex_col()
            .gap(sp(CALENDAR_GRID_GAP));
        let mut cell_iter = cells.into_iter();
        for _ in 0..week_rows {
            let mut week_row = div()
                .w_full()
                .flex_1()
                .min_h(sp(CALENDAR_ROW_MIN_H))
                .grid()
                .grid_cols(7)
                .gap(sp(CALENDAR_GRID_GAP));
            for cell in cell_iter.by_ref().take(7) {
                week_row = week_row.child(cell);
            }
            day_grid = day_grid.child(week_row);
        }

        let left_col = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(sp(14.))
            .child(top_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(sp(6.))
                    .child(weekday_header)
                    .child(
                        div()
                            .id(("cal-grid-scroll", self.generation))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.screen.page_scroll)
                            .child(day_grid),
                    ),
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
                            .child("No followed or active series"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .text_center()
                            .child(
                                "Follow TV series or start watching one in Continue Watching to populate your release calendar.",
                            ),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .justify_center()
                            .gap(sp(8.))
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
                                            .or_else(|| {
                                                s.catalogs().find(|(_, c)| c.kind == "series")
                                            })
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
                            )
                            .child(
                                surface_pill_btn(
                                    "cal-open-watchlist",
                                    Some(icons::BOOKMARK_OUTLINE),
                                    "Open Watchlist",
                                    cx,
                                    |s, _| {
                                        s.navigate(Page::Library);
                                        s.screen.watchlist_view = WatchlistView::Following;
                                    },
                                )
                                .h(sp(44.))
                                .tip("Open your Watchlist and followed series"),
                            ),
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
            .child(art_cover_rounded_chain(
                self,
                &[
                    ep.thumbnail.as_ref(),
                    ep.meta.background.as_ref(),
                    ep.meta.poster.as_ref(),
                ],
                8.,
                Some((icons::TV, 18.)),
            ))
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
        let current_filter = self.screen.downloads_filter;
        let query = self.screen.downloads_search.clone();
        let search_focused = self.active_input == ActiveInput::DownloadsSearch;

        let mut chips = row().flex_wrap().gap(sp(6.));
        for (idx, filter) in DownloadsFilter::ALL.into_iter().enumerate() {
            let active = filter == current_filter;
            let count = self
                .data
                .downloads
                .iter()
                .filter(|item| filter.matches(item))
                .count();
            let base_label = match filter {
                DownloadsFilter::All => tr(TextKey::DownloadsAll),
                DownloadsFilter::InProgress => tr(TextKey::DownloadsInProgress),
                DownloadsFilter::Completed => tr(TextKey::DownloadsCompleted),
            };
            let label = if count > 0 {
                format!("{base_label} ({count})")
            } else {
                base_label.to_owned()
            };
            chips = chips.child(
                div()
                    .id(("downloads-filter", idx))
                    .h(sp(38.))
                    .px(sp(16.))
                    .rounded_full()
                    .bg(if active { c(ACCENT) } else { ca(SURFACE) })
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                    .flex()
                    .items_center()
                    .text_sm()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.bg(c(ACCENT_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                        }
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.screen.downloads_filter = filter;
                        cx.notify();
                    }))
                    .child(label),
            );
        }

        let search_box = div()
            .id("downloads-search-input")
            .w(sp(280.))
            .h(sp(40.))
            .px(sp(14.))
            .rounded_full()
            .bg(ca(SURFACE))
            .border_1()
            .border_color(if search_focused {
                ca(BORDER_ACTIVE)
            } else {
                ca(BORDER_SUBTLE)
            })
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(8.))
            .cursor_text()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.active_input = ActiveInput::DownloadsSearch;
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(if query.is_empty() {
                        ca(FG_TERTIARY)
                    } else {
                        ca(FG_PRIMARY)
                    })
                    .child(if query.is_empty() {
                        tr(TextKey::DownloadsSearchPlaceholder).to_owned()
                    } else if search_focused {
                        format!("{query}|")
                    } else {
                        query.clone()
                    }),
            )
            .child(if !query.is_empty() {
                div()
                    .id("downloads-search-clear")
                    .size(sp(22.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(icons::CLOSE, 12., cha(FG_SECONDARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.screen.downloads_search.clear();
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                icons::icon(icons::SEARCH, 16., cha(FG_TERTIARY)).into_any_element()
            })
            .tip(tr(TextKey::DownloadsSearchPlaceholder));

        let header = div()
            .w_full()
            .py(sp(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(14.))
            .child(chips)
            .child(search_box);

        let filtered: Vec<_> = self
            .data
            .downloads
            .iter()
            .filter(|item| current_filter.matches(item) && item.matches_query(&query))
            .cloned()
            .collect();

        let body: AnyElement = if filtered.is_empty() {
            let empty_title = if self.data.downloads.is_empty() {
                "No downloads yet"
            } else {
                "No matching downloads"
            };
            let empty_detail = if self.data.downloads.is_empty() {
                "Use Options → Download Video or Download Subtitles during playback to save files to Downloads/Lumenfin."
            } else {
                "Try switching the filter or clearing your search query."
            };
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    column()
                        .max_w(sp(540.))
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
                                .size(sp(72.))
                                .rounded_full()
                                .bg(ca(SURFACE_HOVER))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icons::icon(icons::DOWNLOAD, 38., cha(FG_SECONDARY))),
                        )
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(empty_title),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(ca(FG_SECONDARY))
                                .text_center()
                                .child(empty_detail),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .justify_center()
                                .gap(sp(12.))
                                .child(
                                    accent_pill_btn(
                                        "downloads-add-local",
                                        Some(icons::ADD),
                                        tr(TextKey::DownloadsAddLocal),
                                        cx,
                                        |s, cx| s.open_files(cx),
                                    )
                                    .tip("Import local video files into Watchlist"),
                                )
                                .child(
                                    surface_pill_btn(
                                        "downloads-go-library",
                                        Some(icons::BOOKMARK_OUTLINE),
                                        tr(TextKey::DownloadsOpenLibrary),
                                        cx,
                                        |s, _| s.navigate(Page::Library),
                                    )
                                    .h(sp(44.))
                                    .tip("Open Watchlist"),
                                ),
                        ),
                )
                .into_any_element()
        } else {
            let mut list = div()
                .id("downloads-list")
                .flex_1()
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&self.screen.page_scroll)
                .flex()
                .flex_col()
                .gap(sp(10.));

            for (idx, item) in filtered.into_iter().enumerate() {
                let id_play = item.id.clone();
                let id_folder = item.id.clone();
                let id_cancel = item.id.clone();
                let id_retry = item.id.clone();
                let id_remove = item.id.clone();
                let id_delete = item.id.clone();
                let is_video = item.kind == DownloadKind::Video;
                let progress = item.progress_fraction();
                let size_text = match item.total_bytes {
                    Some(total) if total > 0 => {
                        let pct = ((item.bytes_downloaded as f64 / total as f64) * 100.0)
                            .clamp(0.0, 100.0);
                        format!(
                            "{} / {} ({:.0}%)",
                            format_bytes(item.bytes_downloaded),
                            format_bytes(total),
                            pct
                        )
                    }
                    _ if item.bytes_downloaded > 0 => format_bytes(item.bytes_downloaded),
                    _ => "Starting…".to_owned(),
                };
                let (status_badge_el, err_line) = match &item.status {
                    DownloadStatus::InProgress => (
                        status_badge("Downloading", ACCENT_SOFT, ACCENT_BORDER, ch(ACCENT)),
                        None,
                    ),
                    DownloadStatus::Completed => (
                        status_badge("Completed", ACTION_SOFT, ACTION_BORDER, ch(ACTION)),
                        None,
                    ),
                    DownloadStatus::Cancelled => (
                        status_badge("Cancelled", WARNING_SOFT, WARNING_BORDER, ch(WARNING)),
                        None,
                    ),
                    DownloadStatus::Failed(err) => (
                        status_badge("Failed", DANGER_SOFT, DANGER_BORDER, ch(DANGER)),
                        Some(err.clone()),
                    ),
                };

                let mut actions = row().flex_shrink_0().gap(sp(6.));
                match &item.status {
                    DownloadStatus::InProgress => {
                        actions = actions.child(
                            surface_pill_btn(
                                ("dl-cancel", idx),
                                Some(icons::CLOSE),
                                "Cancel",
                                cx,
                                move |s, _| s.cancel_download(&id_cancel),
                            )
                            .h(sp(34.)),
                        );
                    }
                    DownloadStatus::Completed => {
                        if is_video {
                            actions = actions.child(
                                accent_pill_btn(
                                    ("dl-play", idx),
                                    Some(icons::PLAY),
                                    "Play",
                                    cx,
                                    move |s, _| s.play_downloaded_item(&id_play),
                                )
                                .h(sp(34.)),
                            );
                        }
                        actions = actions
                            .child(
                                surface_pill_btn(
                                    ("dl-folder", idx),
                                    Some(icons::EXTERNAL_LINK),
                                    "Folder",
                                    cx,
                                    move |s, _| s.reveal_download(&id_folder),
                                )
                                .h(sp(34.)),
                            )
                            .child(
                                surface_pill_btn(
                                    ("dl-delete", idx),
                                    Some(icons::CLOSE),
                                    "Delete",
                                    cx,
                                    move |s, _| s.remove_download(&id_delete, true),
                                )
                                .h(sp(34.))
                                .tip("Delete file from disk and remove entry"),
                            );
                    }
                    DownloadStatus::Failed(_) | DownloadStatus::Cancelled => {
                        actions = actions
                            .child(
                                accent_pill_btn(
                                    ("dl-retry", idx),
                                    Some(icons::REFRESH),
                                    "Retry",
                                    cx,
                                    move |s, _| s.retry_download(&id_retry),
                                )
                                .h(sp(34.)),
                            )
                            .child(
                                surface_pill_btn(
                                    ("dl-remove", idx),
                                    Some(icons::CLOSE),
                                    "Remove",
                                    cx,
                                    move |s, _| s.remove_download(&id_remove, false),
                                )
                                .h(sp(34.)),
                            );
                    }
                }

                let card = div()
                    .id(("download-card", idx))
                    .w_full()
                    .p(sp(16.))
                    .rounded(sp(14.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(16.))
                    .child(
                        row()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(14.))
                            .child(
                                div()
                                    .size(sp(48.))
                                    .flex_shrink_0()
                                    .rounded(sp(10.))
                                    .bg(ca(SURFACE_HOVER))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icons::icon(
                                        if is_video {
                                            icons::PLAY
                                        } else {
                                            icons::SUBTITLES
                                        },
                                        22.,
                                        ch(ACCENT),
                                    )),
                            )
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(sp(5.))
                                    .child(
                                        row()
                                            .gap(sp(8.))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(ca(FG_PRIMARY))
                                                    .truncate()
                                                    .child(item.title.clone()),
                                            )
                                            .child(status_badge(
                                                item.kind.label(),
                                                SURFACE_HOVER,
                                                BORDER_SUBTLE,
                                                cha(FG_SECONDARY),
                                            ))
                                            .child(status_badge_el),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(ca(FG_SECONDARY))
                                            .truncate()
                                            .child(format!(
                                                "{size_text} · {}",
                                                display_path_with_tilde(&item.file_path)
                                            )),
                                    )
                                    .when_some(err_line, |d, err| {
                                        d.child(
                                            div()
                                                .text_xs()
                                                .text_color(c(DANGER))
                                                .truncate()
                                                .child(err),
                                        )
                                    })
                                    .when(matches!(item.status, DownloadStatus::InProgress), |d| {
                                        let pct = progress.unwrap_or(0.15);
                                        d.child(
                                            div()
                                                .w_full()
                                                .max_w(sp(360.))
                                                .h(sp(4.))
                                                .rounded_full()
                                                .bg(ca(PROGRESS_TRACK))
                                                .overflow_hidden()
                                                .child(
                                                    div().h_full().w(relative(pct)).bg(c(ACCENT)),
                                                ),
                                        )
                                    }),
                            ),
                    )
                    .child(actions);

                list = list.child(card);
            }

            list.into_any_element()
        };

        div()
            .size_full()
            .px(sp(28.))
            .pb(sp(32.))
            .flex()
            .flex_col()
            .gap(sp(16.))
            .child(header)
            .child(body)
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
}

#[cfg(test)]
mod tests {
    use super::{CALENDAR_POSTER_MAX_H, CALENDAR_POSTER_MIN_H, CalendarCellMetrics};

    #[test]
    fn calendar_cell_metrics_scales_posters_down_as_episode_count_grows() {
        let compact = CalendarCellMetrics::compute(1280.0, 620.0, 6);
        let compact_two = compact.multi_poster_layout(2);
        assert_eq!(compact_two.height, CALENDAR_POSTER_MIN_H);
        assert!(compact_two.width >= 28.0);

        let hd = CalendarCellMetrics::compute(1920.0, 1080.0 - 76.0, 5);
        let two = hd.multi_poster_layout(2);
        let three = hd.multi_poster_layout(3);
        let five = hd.multi_poster_layout(5);
        assert_eq!(two.shown, 2);
        assert_eq!(three.shown, 3);
        assert!(two.width >= three.width);
        assert!(three.width >= five.width);
        assert!(two.height > 80.0 && two.height <= CALENDAR_POSTER_MAX_H);

        let qhd = CalendarCellMetrics::compute(2560.0, 1440.0 - 76.0, 5);
        assert_eq!(qhd.multi_poster_layout(2).height, CALENDAR_POSTER_MAX_H);
    }

    #[test]
    fn calendar_multi_poster_layout_never_overflows_cell_inner_width() {
        for &(w, h, rows) in &[
            (1024.0, 640.0, 6),
            (1280.0, 820.0 - 76.0, 5),
            (1920.0, 1080.0 - 76.0, 5),
            (2560.0, 1440.0 - 76.0, 5),
        ] {
            let m = CalendarCellMetrics::compute(w, h, rows);
            for count in 2..=6 {
                let layout = m.multi_poster_layout(count);
                assert!(layout.shown >= 1 && layout.shown <= count);
                if layout.shown == count {
                    let used = layout.shown as f32 * layout.width
                        + (layout.shown - 1) as f32 * m.poster_gap;
                    assert!(
                        used <= m.cell_inner_width + 0.5,
                        "overflow for ({w}x{h}, rows={rows}, count={count}): used={used} > inner={}",
                        m.cell_inner_width
                    );
                } else if layout.shown > 1 {
                    let used = layout.shown as f32 * layout.width
                        + layout.shown as f32 * m.poster_gap
                        + 32.0;
                    assert!(
                        used <= m.cell_inner_width + 0.5,
                        "overflow+pill for ({w}x{h}, rows={rows}, count={count}): used={used} > inner={}",
                        m.cell_inner_width
                    );
                }
            }
        }
    }
}
