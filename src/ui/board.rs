use crate::{
    ArtBucket, CINEMA, ContinueWatchingDismissScope, Page, Session, SettingsSection, Shelf,
    ui::{
        GridLayout, VirtualGridSlice, components::*, discover_library::kind_plural, icons,
        scroll_viewport_y, theme::*,
    },
};
use gpui::{prelude::*, *};

pub(crate) fn open_genre_in_discover(s: &mut Session, kind: &str, genre: String) {
    let target = s
        .catalogs()
        .find(|(_, c)| {
            c.kind == kind
                && c.required.iter().all(|r| r == "genre")
                && c.genres.iter().any(|g| g.eq_ignore_ascii_case(&genre))
        })
        .map(|(idx, cat)| {
            let exact = cat
                .genres
                .iter()
                .find(|g| g.eq_ignore_ascii_case(&genre))
                .cloned()
                .unwrap_or_else(|| genre.clone());
            (idx, cat.clone(), exact)
        });
    if let Some((addon_idx, cat, exact)) = target {
        s.discover(addon_idx, cat, exact);
    } else {
        s.input = genre;
        s.search();
    }
}

fn is_empty_result(shelf: &Shelf) -> bool {
    shelf.items.is_empty() && !shelf.loading && shelf.error.is_none()
}

struct CatalogRowLayout {
    cols: usize,
    skel_count: usize,
    item_cap: Option<usize>,
    card_width: f32,
}

impl Session {
    pub fn render_board(
        &mut self,
        cols: usize,
        card_width: f32,
        cw_cols: usize,
        cw_width: f32,
        hero_width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut scroll = div()
            .id(("board-scroll", self.generation))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(self.smooth_scroll.tracked(&self.screen.page_scroll))
            .flex()
            .flex_col();

        let has_spotlight_items = self.data.show_spotlight
            && self
                .screen
                .shelves
                .first()
                .is_some_and(|s| !s.items.is_empty());

        let first_loading = self.data.show_spotlight
            && (self.screen.shelves.first().is_some_and(|s| s.loading)
                || (self.screen.shelves.is_empty() && self.installing));

        let has_spotlight = if has_spotlight_items {
            scroll = scroll.child(self.render_spotlight_hero_slot(hero_width, cx));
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
            rows_body.mt(sp(-24.))
        } else if self.data.show_spotlight {
            rows_body.pt(sp(88.))
        } else {
            rows_body.pt(sp(16.))
        };

        if self.server_online == Some(false) && !self.data.dismissed_server_warning {
            rows_body = rows_body.child(self.render_server_warning(cx));
        }

        let has_continue_watching = self.ensure_board_history_cache().has_continue_watching();
        if has_continue_watching {
            rows_body = rows_body.child(self.render_continue_watching_row(cw_cols, cw_width, cx));
        }

        let mut missing_art = Vec::new();
        for shelf in &self.screen.shelves {
            for item in shelf.items.iter().take(cols) {
                if let Some(url) = self.next_art_to_request_in(
                    &[item.poster.as_ref(), item.background.as_ref()],
                    ArtBucket::Poster,
                ) {
                    missing_art.push(url.to_owned());
                }
            }
        }
        for url in missing_art {
            self.request_art_in(&url, ArtBucket::Poster);
        }

        let shelf_count = self.screen.shelves.len();
        if shelf_count == 0 && !self.installing {
            rows_body = rows_body.child(empty_state(
                "No catalogs installed",
                "Add a catalog to browse movies and series here.",
                [
                    accent_pill_btn(
                        "board-install-cinemeta",
                        None,
                        "Install Cinemeta",
                        cx,
                        |s, _| s.install(CINEMA.into(), true),
                    )
                    .tip("The official movie and series catalog")
                    .into_any_element(),
                    surface_pill_btn("board-open-addons", None, "Browse add-ons", cx, |s, _| {
                        s.navigate(Page::Addons)
                    })
                    .h(sp(44.))
                    .into_any_element(),
                ],
            ));
        } else if shelf_count == 0 && self.installing {
            let skel_count = cols.max(2);
            for row_idx in 0..2usize {
                let mut strip = div()
                    .id(("board-init-skel", row_idx))
                    .w_full()
                    .overflow_hidden()
                    .grid()
                    .grid_cols(cols as u16)
                    .gap(sp(16.))
                    .pb(sp(8.));
                for _ in 0..skel_count {
                    strip = strip.child(skeleton_card(card_width));
                }
                rows_body = rows_body.child(
                    column()
                        .w_full()
                        .gap(sp(14.))
                        .child(div().w(sp(200.)).h(sp(24.)).rounded(sp(8.)).bg(ca(SURFACE)))
                        .child(strip),
                );
            }
        } else {
            let skel_count = cols.max(2);
            self.ensure_board_history_cache();
            for i in 0..shelf_count {
                rows_body = rows_body.child(self.render_catalog_row(
                    "board",
                    i,
                    None,
                    CatalogRowLayout {
                        cols,
                        skel_count,
                        item_cap: Some(cols),
                        card_width,
                    },
                    cx,
                ));
            }
        }

        div().size_full().child(scroll.child(rows_body))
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
                            .flex_1()
                            .min_w_0()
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
                    .child(
                        surface_pill_btn(
                            "server-warn-settings",
                            Some(icons::SETTINGS_OUTLINE),
                            "Open Settings",
                            cx,
                            |s, _| {
                                s.navigate(Page::Settings);
                                s.screen.settings_section = SettingsSection::Streaming;
                            },
                        )
                        .tip("Open Streaming settings to inspect or retry engine"),
                    )
                    .child(
                        surface_pill_btn(
                            "server-warn-dismiss",
                            Some(icons::CLOSE),
                            "Dismiss",
                            cx,
                            |s, _| {
                                s.data.dismissed_server_warning = true;
                                s.save();
                            },
                        )
                        .tip("Dismiss streaming engine warning"),
                    ),
            )
    }

    pub(super) fn request_continue_watching_art(&mut self, entry_indices: &[usize]) {
        let mut missing_art = Vec::new();
        for &hist_idx in entry_indices {
            let entry = &self.data.history[hist_idx];
            let meta = self.data.resolve_entry_meta(entry);
            let (_, _, ep_thumb) = continue_watching_episode_info(meta, &entry.video_id);
            if let Some(url) = self.next_art_to_request_in(
                &[
                    ep_thumb,
                    meta.background.as_ref().or(entry.meta.background.as_ref()),
                    meta.poster.as_ref().or(entry.meta.poster.as_ref()),
                ],
                ArtBucket::LandscapeThumb,
            ) {
                missing_art.push(url.to_owned());
            }
        }
        for url in missing_art {
            self.request_art_in(&url, ArtBucket::LandscapeThumb);
        }
    }

    fn render_continue_watching_row(
        &mut self,
        cw_cols: usize,
        cw_width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let entry_indices: Vec<usize> = self
            .ensure_board_history_cache()
            .continue_watching_indices
            .iter()
            .copied()
            .take(cw_cols)
            .collect();

        self.hydrate_continue_watching_entries_if_needed(&entry_indices);
        self.request_continue_watching_art(&entry_indices);

        let header = row()
            .w_full()
            .justify_between()
            .gap(sp(12.))
            .child(heading("Continue Watching").flex_1().min_w_0().truncate())
            .child(
                quiet_btn(
                    "cw-see-all",
                    "See all",
                    Some(icons::CHEVRON_FORWARD),
                    cx,
                    |s, _| s.navigate(Page::ContinueWatching),
                )
                .mr(sp(-12.)),
            );

        let mut strip = div()
            .id("cw-row")
            .w_full()
            .overflow_hidden()
            .grid()
            .grid_cols(cw_cols as u16)
            .gap(sp(14.))
            .pb(sp(6.));

        for (idx, hist_idx) in entry_indices.into_iter().enumerate() {
            let entry = &self.data.history[hist_idx];
            strip = strip.child(self.continue_watching_card(
                ("board-cw-card", idx),
                entry,
                cw_width,
                ContinueWatchingDismissScope::Title,
                cx,
            ));
        }

        column().w_full().gap(sp(14.)).child(header).child(strip)
    }

    fn render_catalog_row(
        &self,
        prefix: &'static str,
        shelf_idx: usize,
        history_index: Option<&HistoryIndex<'_>>,
        layout: CatalogRowLayout,
        cx: &Context<Self>,
    ) -> Div {
        let shelf = &self.screen.shelves[shelf_idx];
        let CatalogRowLayout {
            cols,
            skel_count,
            item_cap,
            card_width,
        } = layout;
        let addon_idx = shelf.addon;
        let catalog_for_click = shelf.catalog.clone();
        let title = &shelf.catalog.name;
        let kind = kind_plural(&shelf.catalog.kind);

        let names_kind = title
            .to_lowercase()
            .contains(&shelf.catalog.kind.to_lowercase());

        let action_btn: Option<AnyElement> = if prefix == "search" {
            if shelf.more && !shelf.loading && !shelf.items.is_empty() {
                Some(
                    quiet_btn(
                        SharedString::from(format!("{prefix}-load-more-{shelf_idx}")),
                        "Load more",
                        None,
                        cx,
                        move |s, _| s.load(shelf_idx),
                    )
                    .into_any_element(),
                )
            } else if shelf.more && shelf.loading && !shelf.items.is_empty() {
                Some(
                    caption("Loading…")
                        .px(sp(12.))
                        .flex_shrink_0()
                        .into_any_element(),
                )
            } else {
                None
            }
        } else {
            Some(
                quiet_btn(
                    SharedString::from(format!("{prefix}-see-all-{shelf_idx}")),
                    "See all",
                    Some(icons::CHEVRON_FORWARD),
                    cx,
                    move |s, _| s.discover(addon_idx, catalog_for_click.clone(), String::new()),
                )
                .into_any_element(),
            )
        };

        let header = row()
            .w_full()
            .justify_between()
            .gap(sp(12.))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .child(heading(title.clone()).min_w_0().truncate())
                    .when(!names_kind, |d| {
                        d.child(
                            heading(kind)
                                .flex_shrink_0()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(ca(FG_SECONDARY)),
                        )
                    }),
            )
            .children(action_btn.map(|btn| div().flex_shrink_0().mr(sp(-12.)).child(btn)));

        let body: AnyElement = if shelf.loading && shelf.items.is_empty() {
            let mut strip = div()
                .id(SharedString::from(format!("{prefix}-skel-{shelf_idx}")))
                .w_full()
                .overflow_hidden()
                .grid()
                .grid_cols(cols as u16)
                .gap(sp(16.))
                .pb(sp(8.));
            for _ in 0..skel_count {
                strip = strip.child(skeleton_card(card_width));
            }
            strip.into_any_element()
        } else if let Some(ref err) = shelf.error
            && shelf.items.is_empty()
        {
            row()
                .w_full()
                .justify_between()
                .gap(sp(12.))
                .p(sp(16.))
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
                        .child(caption(err.clone()).flex_1().min_w_0().truncate()),
                )
                .child(
                    surface_pill_btn(
                        SharedString::from(format!("{prefix}-retry-{shelf_idx}")),
                        Some(icons::REFRESH),
                        "Retry",
                        cx,
                        move |s, _| s.load(shelf_idx),
                    )
                    .flex_shrink_0()
                    .tip("Retry loading this catalog"),
                )
                .into_any_element()
        } else if shelf.items.is_empty() {
            caption("This catalog has no titles right now.").into_any_element()
        } else {
            let mut strip = div()
                .id(SharedString::from(format!("{prefix}-shelf-{shelf_idx}")))
                .w_full()
                .overflow_hidden()
                .grid()
                .grid_cols(cols as u16)
                .gap(sp(16.))
                .pb(sp(8.));
            let limit = item_cap.unwrap_or(shelf.items.len());
            for (j, item) in shelf.items.iter().take(limit).enumerate() {
                let watched = match history_index {
                    Some(index) => index.is_meta_watched(item),
                    None => self
                        .board_history_cache
                        .as_ref()
                        .is_some_and(|cache| cache.is_meta_watched(item)),
                };
                strip = strip.child(self.poster_card(
                    SharedString::from(format!("{prefix}-card-{shelf_idx}-{j}")),
                    item,
                    CardOptions {
                        width: card_width,
                        watched,
                        caption: meta_caption(item, false),
                        ..Default::default()
                    },
                    cx,
                    move |s, _| {
                        if let Some(meta) = s
                            .screen
                            .shelves
                            .get(shelf_idx)
                            .and_then(|sh| sh.items.get(j))
                            .cloned()
                        {
                            s.details(meta);
                        }
                    },
                    None,
                ));
            }
            if shelf.loading {
                for _ in 0..2 {
                    strip = strip.child(skeleton_card(card_width));
                }
            }
            if let Some(ref err) = shelf.error {
                column()
                    .w_full()
                    .gap(sp(10.))
                    .child(strip)
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .gap(sp(12.))
                            .p(sp(12.))
                            .rounded(sp(12.))
                            .bg(ca(SURFACE))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .child(
                                row()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(sp(10.))
                                    .child(icons::icon(icons::WARNING, 16., ch(WARNING)))
                                    .child(caption(err.clone()).flex_1().min_w_0().truncate()),
                            )
                            .child(
                                surface_pill_btn(
                                    SharedString::from(format!("{prefix}-more-retry-{shelf_idx}")),
                                    Some(icons::REFRESH),
                                    "Retry",
                                    cx,
                                    move |s, _| s.load(shelf_idx),
                                )
                                .flex_shrink_0()
                                .tip("Retry loading more items"),
                            ),
                    )
                    .into_any_element()
            } else {
                strip.into_any_element()
            }
        };

        column().w_full().gap(sp(14.)).child(header).child(body)
    }

    pub fn render_search(
        &mut self,
        layout: GridLayout,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let mut scroll = div()
            .id(("search-scroll", self.generation))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(self.smooth_scroll.tracked(&self.screen.page_scroll))
            .px(sp(32.))
            .pb(sp(56.));

        if !self.screen.query.is_empty() {
            scroll = scroll.child(self.render_search_results(layout, content_height, cx));
        } else if self.dropdown != crate::Dropdown::SearchDropdown {
            scroll = scroll.child(empty_state(
                "Search by title, actor or director",
                "You can also paste a video or add-on link.",
                [
                    surface_pill_btn("search-discover", None, "Open Discover", cx, |s, _| {
                        s.navigate(Page::Discover)
                    })
                    .into_any_element(),
                ],
            ));
        }

        div().size_full().child(scroll)
    }

    fn render_search_results(
        &mut self,
        layout: GridLayout,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let mut results = div().w_full().pt(sp(16.)).flex().flex_col().gap(sp(28.));

        let (scroll_y, viewport_h) = scroll_viewport_y(
            &self.screen.page_scroll,
            self.ui_scale_factor(),
            content_height,
        );
        let card_h = layout.card_width * 1.464 + 8.0 + POSTER_FOOTER_HEIGHT;
        let row_stride = card_h + 16.0;
        let mut shelf_y = 16.0f32;
        let mut missing_art = Vec::new();
        for shelf in &self.screen.shelves {
            if is_empty_result(shelf) {
                continue;
            }
            let rows = shelf.items.len().div_ceil(layout.cols.max(1));
            let shelf_h = 48.0 + (rows as f32) * row_stride;
            let shelf_end_y = shelf_y + shelf_h;
            if shelf_end_y >= scroll_y - row_stride * 2.0
                && shelf_y <= scroll_y + viewport_h + row_stride * 2.0
            {
                let local_scroll = (scroll_y - (shelf_y + 48.0)).max(0.0);
                let slice = VirtualGridSlice::compute(
                    shelf.items.len(),
                    layout.cols,
                    card_h,
                    16.0,
                    local_scroll,
                    viewport_h,
                    2,
                );
                for item in &shelf.items[slice.start_index..slice.end_index] {
                    if let Some(url) = self.next_art_to_request_in(
                        &[item.poster.as_ref(), item.background.as_ref()],
                        ArtBucket::Poster,
                    ) {
                        missing_art.push(url.to_owned());
                    }
                }
            }
            shelf_y = shelf_end_y + 28.0;
        }
        for url in missing_art {
            self.request_art_in(&url, ArtBucket::Poster);
        }

        let shelf_count = self.screen.shelves.len();
        if shelf_count == 0 {
            results = results.child(empty_state(
                "No searchable add-ons installed",
                "Install Cinemeta or another catalog add-on with search support.",
                [
                    accent_pill_btn("search-open-addons", None, "Open Add-ons", cx, |s, _| {
                        s.navigate(Page::Addons)
                    })
                    .into_any_element(),
                ],
            ));
        } else if self.screen.shelves.iter().all(is_empty_result) {
            results = results.child(empty_state(
                format!("Nothing found for \"{}\"", self.screen.query),
                "Check the spelling, or search for an actor or director.",
                [],
            ));
        } else {
            let skel_count = layout.cols.max(6);
            let history_index = HistoryIndex::build(&self.data);
            for i in 0..shelf_count {
                if is_empty_result(&self.screen.shelves[i]) {
                    continue;
                }
                results = results.child(self.render_catalog_row(
                    "search",
                    i,
                    Some(&history_index),
                    CatalogRowLayout {
                        cols: layout.cols,
                        skel_count,
                        item_cap: None,
                        card_width: layout.card_width,
                    },
                    cx,
                ));
            }
        }

        results
    }
}
