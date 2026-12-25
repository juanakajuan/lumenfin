use super::{kind_label, open_discover_series};
use crate::{
    ArtBucket, CardContextMenuTarget, ContinueWatchingDismissScope, Dropdown, LibrarySort, Page,
    Session, SettingsSection, WatchlistView,
    addon::Meta,
    store::{Data, LIST_FAVORITES, LIST_FOLLOWING, LIST_WATCH_LATER, StarRating},
    ui::{GridLayout, VirtualGridSlice, components::*, icons, scroll_viewport_y, theme::*},
};
use gpui::{prelude::*, *};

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
    AddLocalFiles,
    None,
}

struct WatchlistViewSpec {
    list_id: Option<String>,
    icon: &'static [u8],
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
                list_id: Some(LIST_WATCH_LATER.to_owned()),
                icon: icons::BOOKMARK_OUTLINE,
                empty_title: "Your Watch Later queue is empty".to_owned(),
                empty_subtitle: if data.sync_account.is_some() {
                    "Bookmark movies and series from Discover or any title page to queue them up for later.".to_owned()
                } else {
                    "Bookmark movies and series from Discover or sign in to Cloud Sync in Account Settings.".to_owned()
                },
                removed_toast: "Removed from Watch Later.".to_owned(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::AddLocalFiles,
            },
            WatchlistView::Following => Self {
                list_id: Some(LIST_FOLLOWING.to_owned()),
                icon: icons::CALENDAR_OUTLINE,
                empty_title: "Not following any series yet".to_owned(),
                empty_subtitle: "Follow TV series to track upcoming episodes on your Calendar. Series you start watching from Watch Later move here automatically.".to_owned(),
                removed_toast: "Unfollowed.".to_owned(),
                invalidates_calendar: true,
                toolbar_action: WatchlistToolbarAction::Calendar,
            },
            WatchlistView::Favorites => Self {
                list_id: Some(LIST_FAVORITES.to_owned()),
                icon: icons::HEART_OUTLINE,
                empty_title: "No favorites yet".to_owned(),
                empty_subtitle: "Save titles you love to Favorites from any title page using the Save to List button.".to_owned(),
                removed_toast: "Removed from Favorites.".to_owned(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::None,
            },
            WatchlistView::Watched => Self {
                list_id: None,
                icon: icons::CHECK,
                empty_title: "No watched titles yet".to_owned(),
                empty_subtitle: "Movies and series you finish watching or mark as watched will appear here.".to_owned(),
                removed_toast: String::new(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::WatchStats,
            },
            WatchlistView::Rated => Self {
                list_id: None,
                icon: icons::STAR_OUTLINE,
                empty_title: "Nothing rated yet".to_owned(),
                empty_subtitle: "Rate a movie or series from its title page, or when you finish watching it.".to_owned(),
                removed_toast: String::new(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::None,
            },
            WatchlistView::Custom(list_id) => {
                let list_name = data.custom_list_by_id(list_id).map(|l| l.name.as_str());
                let empty_name = list_name.unwrap_or("This list");
                let toast_name = list_name.unwrap_or("List");
                Self {
                    list_id: Some(list_id.clone()),
                    icon: icons::LIST_PLUS,
                    empty_title: format!("\"{empty_name}\" is empty"),
                    empty_subtitle: "Open any movie or series and use Save to List to add titles here.".to_owned(),
                    removed_toast: format!("Removed from {toast_name}."),
                    invalidates_calendar: false,
                    toolbar_action: WatchlistToolbarAction::CustomList(list_id.clone()),
                }
            }
            WatchlistView::LocalFiles => Self {
                list_id: None,
                icon: icons::FOLDER,
                empty_title: "No local files added".to_owned(),
                empty_subtitle: "Import video files from your computer to play them directly in Lumenfin.".to_owned(),
                removed_toast: "Removed from Local Files.".to_owned(),
                invalidates_calendar: false,
                toolbar_action: WatchlistToolbarAction::AddLocalFiles,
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

impl Session {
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
            .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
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
            .text_color(ca(if active { FG_PRIMARY } else { FG_SECONDARY }))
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
                cha(if active { FG_PRIMARY } else { FG_SECONDARY }),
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
                        ca(ON_MEDIA_SURFACE_HOVER)
                    } else {
                        ca(SURFACE_HOVER)
                    })
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(if active { FG_PRIMARY } else { FG_TERTIARY }))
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
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
        if continue_only {
            self.render_continue_watching(layout, content_height, cx)
        } else {
            self.render_watchlist_library(layout, content_height, cx)
        }
    }

    fn render_continue_watching(
        &mut self,
        layout: GridLayout,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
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

        let header = div()
            .py(sp(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(14.))
            .child(header_left.flex_1().min_w_0());

        let mut grid_scroll = div()
            .id(("library-grid", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.screen.page_scroll)
            .pt(sp(8.));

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

    fn render_watchlist_library(
        &mut self,
        layout: GridLayout,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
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
        let sort = self.screen.library_sort.resolve_for(&active_view);
        self.screen.library_sort = sort;

        let header =
            self.render_watchlist_header(&active_view, &spec, &kinds, watched_count, sort, cx);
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
            .track_scroll(&self.screen.page_scroll)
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
                spec.icon,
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
            let card_h = layout.card_width * 1.464 + 8.0 + 38.0;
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
                        watched: item.watched,
                        rating: item.rating,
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
            grid_scroll = grid_scroll.child(virtual_col);
        }

        library_page_shell(header, grid_scroll)
    }

    fn render_watchlist_header(
        &self,
        active_view: &WatchlistView,
        spec: &WatchlistViewSpec,
        kinds: &[String],
        watched_count: usize,
        effective_sort: LibrarySort,
        cx: &Context<Self>,
    ) -> Div {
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

        let mut switcher = row().flex_wrap().gap(sp(8.));
        for tab in &BUILTIN_WATCHLIST_TABS {
            let tab_view = (tab.view)();
            let is_active = *active_view == tab_view;
            switcher = switcher.child(
                Self::watchlist_switcher_pill(
                    tab.id,
                    Some(if is_active {
                        tab.active_icon
                    } else {
                        tab.inactive_icon
                    }),
                    tab.label,
                    self.data.list_item_count(tab.list_id),
                    is_active,
                    cx,
                    move |s, _| select_watchlist_view(s, tab_view.clone()),
                )
                .tip(tab.tooltip),
            );
        }

        switcher = switcher.child(
            Self::watchlist_switcher_pill(
                "wl-tab-watched",
                Some(icons::CHECK),
                "Watched",
                watched_count,
                *active_view == WatchlistView::Watched,
                cx,
                |s, _| select_watchlist_view(s, WatchlistView::Watched),
            )
            .tip("Movies and series you have finished watching"),
        );

        let rated_active = *active_view == WatchlistView::Rated;
        switcher = switcher.child(
            Self::watchlist_switcher_pill(
                "wl-tab-rated",
                Some(if rated_active {
                    icons::STAR
                } else {
                    icons::STAR_OUTLINE
                }),
                "Rated",
                self.data.rated_count(),
                rated_active,
                cx,
                |s, _| select_watchlist_view(s, WatchlistView::Rated),
            )
            .tip("Movies and series you have rated"),
        );

        for (idx, (list_id, list_name, count)) in custom_tabs.into_iter().enumerate() {
            let is_active = *active_view == WatchlistView::Custom(list_id.clone());
            let target_id = list_id;
            switcher = switcher.child(
                Self::watchlist_switcher_pill(
                    ("wl-tab-custom", idx),
                    None,
                    list_name.clone(),
                    count,
                    is_active,
                    cx,
                    move |s, _| select_watchlist_view(s, WatchlistView::Custom(target_id.clone())),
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
                    *active_view == WatchlistView::LocalFiles,
                    cx,
                    |s, _| select_watchlist_view(s, WatchlistView::LocalFiles),
                )
                .tip("Local video files imported on this device"),
            );
        }

        switcher = switcher.child(
            surface_pill_btn("wl-new-list", Some(icons::ADD), "New List", cx, |s, _| {
                s.open_create_list_modal(None)
            })
            .h(sp(38.))
            .tip("Create a new custom list"),
        );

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
                    |s, _| s.screen.library_type = None,
                ));
            for (idx, kind) in kinds.iter().enumerate() {
                let selected = self.screen.library_type.as_deref() == Some(kind.as_str());
                let k = kind.clone();
                list = list.child(dropdown_option(
                    ("library-type-opt", idx),
                    kind_label(kind),
                    selected,
                    cx,
                    move |s, _| s.screen.library_type = Some(k.clone()),
                ));
            }
            type_dropdown =
                type_dropdown.child(deferred(dropdown_panel(170.).child(list)).with_priority(1));
        }

        let mut sort_chips = row().flex_wrap().gap(sp(4.));
        for (idx, sort) in LibrarySort::available_for(active_view)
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
                    move |s, _| s.screen.library_sort = sort,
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

        let toolbar_right: Option<Div> = match &spec.toolbar_action {
            WatchlistToolbarAction::WatchStats => Some(row().child(surface_pill_btn(
                "wl-watch-stats",
                Some(icons::NETWORK_STATS),
                "Watch Stats",
                cx,
                |s, _| s.navigate(Page::WatchStats),
            ))),
            WatchlistToolbarAction::Calendar => Some(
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
            WatchlistToolbarAction::CustomList(list_id) => {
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
            WatchlistToolbarAction::AddLocalFiles => Some(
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
            WatchlistToolbarAction::None => None,
        };

        div()
            .py(sp(12.))
            .flex()
            .flex_col()
            .gap(sp(12.))
            .child(switcher)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(14.))
                    .child(toolbar_left)
                    .children(toolbar_right),
            )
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
                && !self
                    .data
                    .list_metas(list_id)
                    .iter()
                    .any(|(m, _)| m.kind == wanted)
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
                                |s, _| open_discover_series(s),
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
                | WatchlistView::Rated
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
                    if *active_view == WatchlistView::WatchLater && self.data.sync_account.is_none()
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
}
