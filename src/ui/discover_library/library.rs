use super::{calendar::relative_date_label, kind_plural, open_discover_series};
use crate::{
    ArtBucket, CardContextMenuTarget, ContinueWatchingDismissScope, Dropdown, LibrarySort, Page,
    Session, WatchlistView,
    addon::Meta,
    calendar::parse_ymd,
    store::{Data, LIST_FAVORITES, LIST_FOLLOWING, LIST_WATCH_LATER, StarRating},
    ui::{GridLayout, VirtualGridSlice, components::*, icons, scroll_viewport_y, theme::*},
};
use chrono::{Local, NaiveDate};
use gpui::{prelude::*, *};

const PAGE_PAD_X: f32 = 28.0;
const RAIL_WIDTH: f32 = 208.0;
const RAIL_GAP: f32 = 32.0;
const RAIL_MIN_CONTENT_WIDTH: f32 = 960.0;
const GRID_BOTTOM_PAD: f32 = 32.0;
const SORT_WIDTH: f32 = 164.0;

#[derive(Clone, Copy)]
enum ListNavLayout {
    Rail,
    Wrap,
}

#[derive(Clone, Copy)]
pub struct LibraryLayout {
    nav: ListNavLayout,
    grid: GridLayout,
}

impl LibraryLayout {
    pub fn compute(content_width: f32) -> Self {
        let (nav, reserved) = if content_width >= RAIL_MIN_CONTENT_WIDTH {
            (ListNavLayout::Rail, RAIL_WIDTH + RAIL_GAP)
        } else {
            (ListNavLayout::Wrap, 0.0)
        };
        let avail = content_width - 2.0 * PAGE_PAD_X - reserved;
        Self {
            nav,
            grid: GridLayout::compute(avail, 162.0, 16.0, 2, 24, 110.0),
        }
    }
}

struct ListNavItem {
    id: ElementId,
    icon: &'static [u8],
    label: SharedString,
    count: usize,
    view: WatchlistView,
    tooltip: SharedString,
}

struct LibraryRow {
    orig_idx: usize,
    last_hist: Option<usize>,
    watched: bool,
    progress: Option<f32>,
    rating: Option<StarRating>,
}

enum WatchlistToolbarAction {
    Calendar,
    WatchStats,
    CustomList(String),
    None,
}

struct WatchlistViewSpec {
    title: String,
    list_id: Option<String>,
    empty_title: String,
    empty_subtitle: String,
    removed_toast: String,
    invalidates_calendar: bool,
    toolbar_action: WatchlistToolbarAction,
}

impl WatchlistViewSpec {
    fn for_view(view: &WatchlistView, data: &Data) -> Self {
        match view {
            WatchlistView::WatchLater => Self {
                title: "Watch Later".to_owned(),
                list_id: Some(LIST_WATCH_LATER.to_owned()),
                empty_title: "Your Watch Later queue is empty".to_owned(),
                empty_subtitle: "Bookmark a movie or series to watch it later.".to_owned(),
                removed_toast: "Removed from Watch Later.".to_owned(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::None,
            },
            WatchlistView::Following => Self {
                title: "Following".to_owned(),
                list_id: Some(LIST_FOLLOWING.to_owned()),
                empty_title: "Not following any series yet".to_owned(),
                empty_subtitle: "Follow a series to see new episodes on your calendar.".to_owned(),
                removed_toast: "Unfollowed.".to_owned(),
                invalidates_calendar: true,
                toolbar_action: WatchlistToolbarAction::Calendar,
            },
            WatchlistView::Favorites => Self {
                title: "Favorites".to_owned(),
                list_id: Some(LIST_FAVORITES.to_owned()),
                empty_title: "No favorites yet".to_owned(),
                empty_subtitle: "Choose Favorites in Save to List on a title page.".to_owned(),
                removed_toast: "Removed from Favorites.".to_owned(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::None,
            },
            WatchlistView::Watched => Self {
                title: "Watched".to_owned(),
                list_id: None,
                empty_title: "No watched titles yet".to_owned(),
                empty_subtitle:
                    "Movies and series you finish watching or mark as watched will appear here."
                        .to_owned(),
                removed_toast: String::new(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::WatchStats,
            },
            WatchlistView::Rated => Self {
                title: "Rated".to_owned(),
                list_id: None,
                empty_title: "Nothing rated yet".to_owned(),
                empty_subtitle:
                    "Rate a movie or series from its title page, or when you finish watching it."
                        .to_owned(),
                removed_toast: String::new(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::None,
            },
            WatchlistView::Custom(list_id) => {
                let list_name = data.custom_list_by_id(list_id).map(|l| l.name.as_str());
                let empty_name = list_name.unwrap_or("This list");
                let toast_name = list_name.unwrap_or("List");
                Self {
                    title: list_name.unwrap_or("List").to_owned(),
                    list_id: Some(list_id.clone()),
                    empty_title: format!("\"{empty_name}\" is empty"),
                    empty_subtitle:
                        "Open any movie or series and use Save to List to add titles here."
                            .to_owned(),
                    removed_toast: format!("Removed from {toast_name}."),
                    invalidates_calendar: false,
                    toolbar_action: WatchlistToolbarAction::CustomList(list_id.clone()),
                }
            }
            WatchlistView::LocalFiles => Self {
                title: "Local Files".to_owned(),
                list_id: None,
                empty_title: "No local files added".to_owned(),
                empty_subtitle:
                    "Import video files from your computer to play them directly in Lumenfin."
                        .to_owned(),
                removed_toast: "Removed from Local Files.".to_owned(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::None,
            },
        }
    }
}

struct BuiltinTabSpec {
    id: &'static str,
    list_id: &'static str,
    label: &'static str,
    tooltip: &'static str,
    active_icon: &'static [u8],
    inactive_icon: &'static [u8],
    view: fn() -> WatchlistView,
}

const BUILTIN_WATCHLIST_TABS: [BuiltinTabSpec; 3] = [
    BuiltinTabSpec {
        id: "wl-tab-watch-later",
        list_id: LIST_WATCH_LATER,
        label: "Watch Later",
        tooltip: "Movies and series queued to watch later",
        active_icon: icons::BOOKMARK,
        inactive_icon: icons::BOOKMARK_OUTLINE,
        view: || WatchlistView::WatchLater,
    },
    BuiltinTabSpec {
        id: "wl-tab-following",
        list_id: LIST_FOLLOWING,
        label: "Following",
        tooltip: "Followed TV series tracked on your Calendar",
        active_icon: icons::CALENDAR,
        inactive_icon: icons::CALENDAR_OUTLINE,
        view: || WatchlistView::Following,
    },
    BuiltinTabSpec {
        id: "wl-tab-favorites",
        list_id: LIST_FAVORITES,
        label: "Favorites",
        tooltip: "Your favorite movies and series",
        active_icon: icons::HEART,
        inactive_icon: icons::HEART_OUTLINE,
        view: || WatchlistView::Favorites,
    },
];

fn select_watchlist_view(s: &mut Session, view: WatchlistView) {
    s.screen.library_sort = s.screen.library_sort.resolve_for(&view);
    s.screen.watchlist_view = view;
    s.screen.library_type = None;
    s.dropdown = Dropdown::None;
    s.card_context_menu = None;
}

fn library_page_shell(header: Div, grid_scroll: Stateful<Div>) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .px(sp(28.))
        .pb(sp(40.))
        .child(header)
        .child(grid_scroll)
}

fn list_nav_row(
    id: impl Into<ElementId>,
    icon: &'static [u8],
    active: bool,
    layout: ListNavLayout,
) -> Stateful<Div> {
    nav_list_row(id, icon, active).when(matches!(layout, ListNavLayout::Rail), |d| d.w_full())
}

fn next_episode_label(meta: &Meta, today: NaiveDate) -> Option<String> {
    meta.videos
        .iter()
        .filter_map(|v| Some((v.released.as_deref().and_then(parse_ymd)?, v)))
        .filter(|(date, _)| *date >= today)
        .min_by_key(|(date, v)| (*date, v.season, v.episode))
        .map(|(date, v)| {
            format!(
                "{} · S{:02}E{:02}",
                relative_date_label(date, today),
                v.season,
                v.episode
            )
        })
}

fn library_card_caption(
    meta: &Meta,
    view: &WatchlistView,
    show_kind: bool,
    today: NaiveDate,
) -> SharedString {
    if *view == WatchlistView::Following
        && let Some(next) = next_episode_label(meta, today)
    {
        return next.into();
    }
    meta_caption(meta, show_kind)
}

impl Session {
    fn list_nav_item(
        item: ListNavItem,
        active: bool,
        layout: ListNavLayout,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let view = item.view;
        list_nav_row(item.id, item.icon, active, layout)
            .child(
                div()
                    .min_w_0()
                    .max_w(sp(200.))
                    .truncate()
                    .when(matches!(layout, ListNavLayout::Rail), |d| d.flex_1())
                    .child(item.label),
            )
            .when(item.count > 0, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(ca(FG_SECONDARY))
                        .child(item.count.to_string()),
                )
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                select_watchlist_view(s, view.clone());
                cx.notify();
            }))
            .tip(item.tooltip)
    }

    fn list_nav_action(
        id: &'static str,
        icon: &'static [u8],
        label: &'static str,
        tooltip: &'static str,
        layout: ListNavLayout,
        cx: &Context<Self>,
        action: impl Fn(&mut Session, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        list_nav_row(id, icon, false, layout)
            .child(label)
            .on_click(cx.listener(move |s, _, _, cx| {
                action(s, cx);
                cx.notify();
            }))
            .tip(tooltip)
    }

    pub fn render_continue_watching(
        &mut self,
        layout: GridLayout,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let header = div()
            .pt(sp(12.))
            .pb(sp(12.))
            .child(page_title("Continue Watching"));

        let mut grid_scroll = div()
            .id(("library-grid", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(self.smooth_scroll.tracked(&self.screen.page_scroll))
            .pt(sp(8.));

        let entry_indices: Vec<usize> = self
            .data
            .history
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.watched)
            .map(|(i, _)| i)
            .collect();

        self.hydrate_continue_watching_entries_if_needed(&entry_indices);

        if entry_indices.is_empty() {
            grid_scroll = grid_scroll.child(self.render_library_empty(
                "Nothing in Continue Watching".into(),
                "Resume unfinished movies and episodes here.".into(),
                false,
                &WatchlistView::WatchLater,
                cx,
            ));
        } else {
            let (scroll_y, viewport_h) = scroll_viewport_y(
                &self.screen.page_scroll,
                self.ui_scale_factor(),
                content_height,
            );
            let card_h = layout.card_width * 0.5625;
            let slice = VirtualGridSlice::compute(
                entry_indices.len(),
                layout.cols,
                card_h,
                14.0,
                scroll_y,
                viewport_h,
                2,
            );
            let visible_indices = &entry_indices[slice.start_index..slice.end_index];
            self.request_continue_watching_art(visible_indices);

            let mut grid = div()
                .w_full()
                .grid()
                .grid_cols(layout.cols as u16)
                .gap(sp(14.));
            for (offset, &hist_idx) in visible_indices.iter().enumerate() {
                let idx = slice.start_index + offset;
                let entry = &self.data.history[hist_idx];
                grid = grid.child(self.continue_watching_card(
                    ("cw-card", idx),
                    entry,
                    layout.card_width,
                    ContinueWatchingDismissScope::Episode,
                    cx,
                ));
            }
            let mut virtual_col = div().w_full().flex().flex_col();
            if slice.top_spacer > 0.0 {
                virtual_col = virtual_col.child(div().w_full().h(sp(slice.top_spacer)));
            }
            virtual_col = virtual_col.child(grid);
            if slice.bottom_spacer > 0.0 {
                virtual_col = virtual_col.child(div().w_full().h(sp(slice.bottom_spacer)));
            }
            grid_scroll = grid_scroll.child(virtual_col);
        }

        library_page_shell(header, grid_scroll)
    }

    pub fn render_watchlist_library(
        &mut self,
        page_layout: LibraryLayout,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let layout = page_layout.grid;
        let active_view = self.active_watchlist_view();
        self.screen.watchlist_view = active_view.clone();
        if active_view == WatchlistView::Watched {
            self.hydrate_watched_meta_if_needed();
        }
        let spec = WatchlistViewSpec::for_view(&active_view, &self.data);

        let history_index = HistoryIndex::build(&self.data);

        let view_metas: Vec<Meta> = match &active_view {
            WatchlistView::Watched => history_index.watched_metas(&self.data),
            WatchlistView::Rated => self
                .data
                .rated_metas()
                .into_iter()
                .map(|(m, _)| m)
                .collect(),
            WatchlistView::LocalFiles => self.data.local_files.clone(),
            _ => spec
                .list_id
                .as_deref()
                .map(|list_id| {
                    self.data
                        .list_metas(list_id)
                        .into_iter()
                        .map(|(m, _)| m)
                        .collect()
                })
                .unwrap_or_default(),
        };

        let watched_count = if active_view == WatchlistView::Watched {
            view_metas.len()
        } else {
            history_index.watched_count(&self.data)
        };
        let mut kinds: Vec<(String, usize)> = Vec::new();
        for m in &view_metas {
            match kinds.iter_mut().find(|(kind, _)| *kind == m.kind) {
                Some((_, count)) => *count += 1,
                None => kinds.push((m.kind.clone(), 1)),
            }
        }
        if let Some(wanted) = self.screen.library_type.as_deref()
            && !kinds.iter().any(|(kind, _)| kind == wanted)
        {
            self.screen.library_type = None;
        }
        let sort = self.screen.library_sort.resolve_for(&active_view);
        self.screen.library_sort = sort;

        let list_nav = self.render_list_nav(&active_view, watched_count, page_layout.nav, cx);
        let header =
            self.render_watchlist_header(&active_view, &spec, &kinds, view_metas.len(), sort, cx);
        let show_kind = kinds.len() > 1 && self.screen.library_type.is_none();
        let type_filter = self.screen.library_type.clone();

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
                    rating: self.data.rating(&m.kind, &m.id),
                }
            })
            .collect();
        drop(history_index);

        match sort {
            LibrarySort::LastWatched if active_view == WatchlistView::Watched => {}
            LibrarySort::Name => items.sort_by(|a, b| {
                cmp_ignore_case(&view_metas[a.orig_idx].name, &view_metas[b.orig_idx].name)
                    .then_with(|| a.orig_idx.cmp(&b.orig_idx))
            }),
            LibrarySort::NameReverse => items.sort_by(|a, b| {
                cmp_ignore_case(&view_metas[b.orig_idx].name, &view_metas[a.orig_idx].name)
                    .then_with(|| a.orig_idx.cmp(&b.orig_idx))
            }),
            LibrarySort::NotWatched => {
                items.retain(|it| !it.watched);
            }
            LibrarySort::LastWatched | LibrarySort::Watched => {
                if sort == LibrarySort::Watched {
                    items.retain(|it| it.watched);
                }
                items.sort_by_key(|it| {
                    (
                        it.last_hist.is_none(),
                        it.last_hist.unwrap_or(usize::MAX),
                        it.orig_idx,
                    )
                });
            }
            LibrarySort::HighestRated => {
                items.sort_by_key(|it| (std::cmp::Reverse(it.rating), it.orig_idx));
            }
            LibrarySort::LastAdded | LibrarySort::LastRated => {}
        }

        let mut grid_scroll = div()
            .id(("library-grid", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(self.smooth_scroll.tracked(&self.screen.page_scroll))
            .pt(sp(8.));

        if items.is_empty() {
            let filtered_empty = !view_metas.is_empty()
                && (self.screen.library_type.is_some() || sort.is_watch_filter());
            let (title, subtitle) = if filtered_empty {
                if active_view == WatchlistView::Watched {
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
                }
            } else {
                (spec.empty_title, spec.empty_subtitle)
            };
            grid_scroll = grid_scroll.child(self.render_library_empty(
                title,
                subtitle,
                filtered_empty,
                &active_view,
                cx,
            ));
        } else {
            let (scroll_y, viewport_h) = scroll_viewport_y(
                &self.screen.page_scroll,
                self.ui_scale_factor(),
                content_height,
            );
            let card_h = layout.card_width * 1.464 + 8.0 + POSTER_FOOTER_HEIGHT;
            let slice = VirtualGridSlice::compute(
                items.len(),
                layout.cols,
                card_h,
                16.0,
                scroll_y,
                viewport_h,
                2,
            );
            let visible_items = &items[slice.start_index..slice.end_index];
            let mut missing_art = Vec::new();
            for item in visible_items {
                let m = &view_metas[item.orig_idx];
                if let Some(url) = self.next_art_to_request_in(
                    &[m.poster.as_ref(), m.background.as_ref()],
                    ArtBucket::Poster,
                ) {
                    missing_art.push(url.to_owned());
                }
            }
            for url in missing_art {
                self.request_art_in(&url, ArtBucket::Poster);
            }

            let today = Local::now().date_naive();
            let mut grid = div()
                .w_full()
                .grid()
                .grid_cols(layout.cols as u16)
                .gap(sp(16.));
            for (offset, item) in visible_items.iter().enumerate() {
                let idx = slice.start_index + offset;
                let meta = &view_metas[item.orig_idx];
                let click_meta = meta.clone();
                let context_menu =
                    (!matches!(active_view, WatchlistView::Watched | WatchlistView::Rated)).then(
                        || CardContextMenuTarget::Watchlist {
                            meta: Box::new(meta.clone()),
                            view: active_view.clone(),
                        },
                    );
                grid = grid.child(self.poster_card(
                    ("lib-card", idx),
                    meta,
                    CardOptions {
                        width: layout.card_width,
                        progress: item.progress,
                        watched: item.watched && active_view != WatchlistView::Watched,
                        rating: item.rating,
                        caption: library_card_caption(meta, &active_view, show_kind, today),
                        ..Default::default()
                    },
                    cx,
                    move |s, _| s.details(click_meta.clone()),
                    context_menu,
                ));
            }
            let mut virtual_col = div().w_full().flex().flex_col();
            if slice.top_spacer > 0.0 {
                virtual_col = virtual_col.child(div().w_full().h(sp(slice.top_spacer)));
            }
            virtual_col = virtual_col.child(grid);
            if slice.bottom_spacer > 0.0 {
                virtual_col = virtual_col.child(div().w_full().h(sp(slice.bottom_spacer)));
            }
            grid_scroll = grid_scroll
                .child(virtual_col.child(div().w_full().flex_shrink_0().h(sp(GRID_BOTTOM_PAD))));
        }

        let content = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(grid_scroll);
        let page = div()
            .size_full()
            .px(sp(PAGE_PAD_X))
            .pt(sp(12.))
            .flex()
            .child(list_nav);
        match page_layout.nav {
            ListNavLayout::Rail => page.gap(sp(RAIL_GAP)),
            ListNavLayout::Wrap => page.flex_col().gap(sp(12.)),
        }
        .child(content)
    }

    fn render_list_nav(
        &self,
        active_view: &WatchlistView,
        watched_count: usize,
        layout: ListNavLayout,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let is_active = |view: &WatchlistView| active_view == view;
        let saved = BUILTIN_WATCHLIST_TABS
            .iter()
            .map(|tab| {
                let view = (tab.view)();
                ListNavItem {
                    id: tab.id.into(),
                    icon: if is_active(&view) {
                        tab.active_icon
                    } else {
                        tab.inactive_icon
                    },
                    label: tab.label.into(),
                    count: self.data.list_item_count(tab.list_id),
                    view,
                    tooltip: tab.tooltip.into(),
                }
            })
            .collect();
        let derived = vec![
            ListNavItem {
                id: "wl-tab-watched".into(),
                icon: icons::CHECK,
                label: "Watched".into(),
                count: watched_count,
                view: WatchlistView::Watched,
                tooltip: "Movies and series you have finished watching".into(),
            },
            ListNavItem {
                id: "wl-tab-rated".into(),
                icon: if is_active(&WatchlistView::Rated) {
                    icons::STAR
                } else {
                    icons::STAR_OUTLINE
                },
                label: "Rated".into(),
                count: self.data.rated_count(),
                view: WatchlistView::Rated,
                tooltip: "Movies and series you have rated".into(),
            },
        ];
        let mut own: Vec<ListNavItem> = self
            .data
            .active_custom_lists()
            .into_iter()
            .enumerate()
            .map(|(idx, list)| ListNavItem {
                id: ("wl-tab-custom", idx).into(),
                icon: icons::LIBRARY_OUTLINE,
                label: list.name.clone().into(),
                count: self.data.list_item_count(&list.id),
                view: WatchlistView::Custom(list.id.clone()),
                tooltip: format!("Open \"{}\" list", list.name).into(),
            })
            .collect();
        if !self.data.local_files.is_empty() {
            own.push(ListNavItem {
                id: "wl-tab-local-files".into(),
                icon: icons::FOLDER,
                label: "Local Files".into(),
                count: self.data.local_files.len(),
                view: WatchlistView::LocalFiles,
                tooltip: "Local video files imported on this device".into(),
            });
        }

        let nav_handle = self.smooth_scroll.area("library-list-nav");
        let nav = div().id("library-list-nav").flex_shrink_0().flex();
        let mut nav = match layout {
            ListNavLayout::Rail => nav
                .w(sp(RAIL_WIDTH))
                .h_full()
                .pb(sp(24.))
                .flex_col()
                .gap(sp(18.))
                .overflow_y_scroll()
                .track_scroll(&nav_handle),
            ListNavLayout::Wrap => nav.w_full().flex_wrap().gap(sp(4.)),
        };
        let group = || {
            let group = div().flex().flex_shrink_0().gap(sp(4.));
            match layout {
                ListNavLayout::Rail => group.w_full().flex_col(),
                ListNavLayout::Wrap => group.max_w_full().flex_wrap(),
            }
        };
        let groups: [Vec<ListNavItem>; 3] = [saved, derived, own];
        for items in groups.into_iter().filter(|items| !items.is_empty()) {
            nav = nav.child(group().children(items.into_iter().map(|item| {
                let active = is_active(&item.view);
                Self::list_nav_item(item, active, layout, cx)
            })));
        }
        nav.child(
            group()
                .child(Self::list_nav_action(
                    "wl-new-list",
                    icons::ADD,
                    "New list",
                    "Create a new custom list",
                    layout,
                    cx,
                    |s, _| s.open_create_list_modal(None),
                ))
                .child(Self::list_nav_action(
                    "library-add-local",
                    icons::FOLDER,
                    "Add local files",
                    "Import local video files",
                    layout,
                    cx,
                    |s, cx| s.open_files(cx),
                )),
        )
    }

    fn render_watchlist_header(
        &self,
        active_view: &WatchlistView,
        spec: &WatchlistViewSpec,
        kinds: &[(String, usize)],
        total: usize,
        effective_sort: LibrarySort,
        cx: &Context<Self>,
    ) -> Div {
        let mut header = div()
            .w_full()
            .min_h(sp(40.))
            .pb(sp(12.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(sp(8.))
            .child(page_title(spec.title.clone()).max_w(sp(360.)).pr(sp(12.)));

        if kinds.len() > 1 {
            header = header.child(filter_chip(
                "library-type-all",
                "All",
                Some(total),
                self.screen.library_type.is_none(),
                cx,
                |s, _| s.screen.library_type = None,
            ));
            for (idx, (kind, count)) in kinds.iter().enumerate() {
                let target = kind.clone();
                header = header.child(filter_chip(
                    ("library-type-opt", idx),
                    kind_plural(kind),
                    Some(*count),
                    self.screen.library_type.as_deref() == Some(kind.as_str()),
                    cx,
                    move |s, _| s.screen.library_type = Some(target.clone()),
                ));
            }
        }
        header = header.child(div().flex_1());

        header = match &spec.toolbar_action {
            WatchlistToolbarAction::WatchStats => header.child(surface_pill_btn(
                "wl-watch-stats",
                Some(icons::NETWORK_STATS),
                "Watch Stats",
                cx,
                |s, _| s.navigate(Page::WatchStats),
            )),
            WatchlistToolbarAction::Calendar => header.child(
                surface_pill_btn(
                    "wl-open-calendar",
                    Some(icons::CALENDAR_OUTLINE),
                    "Calendar",
                    cx,
                    |s, _| s.navigate(Page::Calendar),
                )
                .tip("Open release Calendar for followed series"),
            ),
            WatchlistToolbarAction::CustomList(list_id) => {
                let rename_id = list_id.clone();
                let delete_id = list_id.clone();
                header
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
                    )
            }
            WatchlistToolbarAction::None => header,
        };

        header.when(!kinds.is_empty(), |d| {
            d.child(self.render_library_sort(active_view, effective_sort, cx))
        })
    }

    fn render_library_sort(
        &self,
        active_view: &WatchlistView,
        effective_sort: LibrarySort,
        cx: &Context<Self>,
    ) -> Div {
        let open = self.dropdown == Dropdown::LibrarySort;
        let picker = div().relative().flex_shrink_0().child(
            dropdown_trigger(
                "library-sort-trigger",
                effective_sort.label(),
                SORT_WIDTH,
                open,
                Dropdown::LibrarySort,
                cx,
            )
            .h(sp(40.))
            .tip("Sort and filter this list"),
        );
        if !open {
            return picker;
        }
        let mut options = div().flex().flex_col().gap(sp(2.));
        for (idx, sort) in LibrarySort::available_for(active_view)
            .iter()
            .copied()
            .enumerate()
        {
            options = options.child(dropdown_option(
                ("library-sort-opt", idx),
                sort.label(),
                effective_sort == sort,
                cx,
                move |s, _| s.screen.library_sort = sort,
            ));
        }
        picker.child(deferred(dropdown_panel(SORT_WIDTH).child(options)).with_priority(1))
    }

    pub fn remove_from_watchlist_view(&mut self, view: &WatchlistView, kind: &str, id: &str) {
        self.card_context_menu = None;
        if matches!(view, WatchlistView::Watched | WatchlistView::Rated) {
            return;
        }
        let spec = WatchlistViewSpec::for_view(view, &self.data);
        if let Some(list_id) = spec.list_id.as_deref() {
            let now = chrono::Utc::now().timestamp_millis();
            self.data.remove_from_list(list_id, kind, id, now);
            if spec.invalidates_calendar {
                self.calendar_fetched = false;
            }
            if let Some(wanted) = self.screen.library_type.as_deref()
                && !self.data.list_has_kind(list_id, wanted)
            {
                self.screen.library_type = None;
            }
            self.save();
            self.sync_lists_now();
        } else {
            self.data.remove_local_file(kind, id);
            if self.data.local_files.is_empty() {
                self.screen.watchlist_view = WatchlistView::WatchLater;
                self.screen.library_type = None;
            }
            self.save();
        }
        self.show_toast(spec.removed_toast);
    }

    fn render_library_empty(
        &self,
        title: String,
        subtitle: String,
        filtered_empty: bool,
        active_view: &WatchlistView,
        cx: &Context<Self>,
    ) -> Div {
        let mut actions: Vec<AnyElement> = Vec::new();
        if filtered_empty {
            actions.push(
                accent_pill_btn("empty-show-all", None, "Show all", cx, |s, _| {
                    s.screen.library_type = None;
                    if s.screen.library_sort.is_watch_filter() {
                        s.screen.library_sort = LibrarySort::LastAdded;
                    }
                })
                .tip("Clear active filters and show all titles in this list")
                .into_any_element(),
            );
        } else {
            match active_view {
                WatchlistView::Following => {
                    actions.push(
                        accent_pill_btn(
                            "empty-discover-series",
                            Some(icons::DISCOVER_OUTLINE),
                            "Discover Series",
                            cx,
                            |s, _| open_discover_series(s),
                        )
                        .tip("Browse TV series in Discover")
                        .into_any_element(),
                    );
                    actions.push(
                        surface_pill_btn(
                            "empty-open-calendar",
                            Some(icons::CALENDAR_OUTLINE),
                            "Open Calendar",
                            cx,
                            |s, _| s.navigate(Page::Calendar),
                        )
                        .h(sp(44.))
                        .tip("Open release Calendar")
                        .into_any_element(),
                    );
                }
                WatchlistView::LocalFiles => {
                    actions.push(
                        accent_pill_btn(
                            "empty-add-local",
                            Some(icons::ADD),
                            "Add local files",
                            cx,
                            |s, cx| s.open_files(cx),
                        )
                        .tip("Import local video files")
                        .into_any_element(),
                    );
                }
                WatchlistView::WatchLater
                | WatchlistView::Favorites
                | WatchlistView::Watched
                | WatchlistView::Rated
                | WatchlistView::Custom(_) => {
                    actions.push(
                        accent_pill_btn(
                            "empty-open-discover",
                            Some(icons::DISCOVER_OUTLINE),
                            "Open Discover",
                            cx,
                            |s, _| s.navigate(Page::Discover),
                        )
                        .tip("Browse catalogs in Discover")
                        .into_any_element(),
                    );
                }
            }
        }

        empty_state(title, subtitle, actions)
    }
}
