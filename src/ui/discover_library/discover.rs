use super::kind_label;
use crate::{
    ArtBucket, Dropdown, Session,
    addon::{Catalog, Meta},
    ui::{
        GridLayout, VirtualGridSlice, board::open_genre_in_discover, components::*, icons,
        scroll_viewport_y, smooth_scroll::SmoothHandle, theme::*,
    },
};
use gpui::{prelude::*, *};

fn discover_dropdown_list(id: &'static str, handle: &SmoothHandle) -> Stateful<Div> {
    div()
        .id(id)
        .max_h(sp(284.))
        .overflow_y_scroll()
        .track_scroll(handle)
        .flex()
        .flex_col()
        .gap(sp(2.))
        .on_click(|_, _, cx| cx.stop_propagation())
}

impl Session {
    pub fn render_discover(
        &mut self,
        layout: GridLayout,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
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

        let filter_bar = self.render_discover_filters(
            &all_catalogs,
            &types,
            &current_type,
            &matching_catalogs,
            active_addon,
            active_catalog,
            &current_genre,
            cx,
        );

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

        let (scroll_y, viewport_h) = scroll_viewport_y(
            &self.screen.page_scroll,
            self.ui_scale_factor(),
            content_height,
        );
        let card_h = layout.card_width * 1.464 + 8.0 + 38.0;
        let slice = VirtualGridSlice::compute(
            item_count,
            layout.cols,
            card_h,
            16.0,
            scroll_y,
            viewport_h,
            2,
        );

        let mut missing_art = Vec::new();
        if let Some(shelf) = self.screen.shelves.first() {
            for meta in &shelf.items[slice.start_index..slice.end_index] {
                if let Some(url) = self.next_art_to_request_in(
                    &[meta.poster.as_ref(), meta.background.as_ref()],
                    ArtBucket::Poster,
                ) {
                    missing_art.push(url.to_owned());
                }
            }
        }
        for url in missing_art {
            self.request_art_in(&url, ArtBucket::Poster);
        }

        let history_index = HistoryIndex::build(&self.data);
        let mut grid = div()
            .w_full()
            .grid()
            .grid_cols(layout.cols as u16)
            .gap(sp(16.));
        if let Some(shelf) = self.screen.shelves.first() {
            for (offset, meta) in shelf.items[slice.start_index..slice.end_index]
                .iter()
                .enumerate()
            {
                let idx = slice.start_index + offset;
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

        let mut grid_block = div().w_full().flex().flex_col();
        if slice.top_spacer > 0.0 {
            grid_block = grid_block.child(div().w_full().h(sp(slice.top_spacer)));
        }
        if slice.start_index < slice.end_index || (loading && item_count == 0) {
            if loading && item_count == 0 {
                let skeleton_count = (layout.cols * 2).clamp(8, 16);
                for _ in 0..skeleton_count {
                    grid = grid.child(skeleton_card(layout.card_width));
                }
            }
            grid_block = grid_block.child(grid);
        }
        if slice.bottom_spacer > 0.0 {
            grid_block = grid_block.child(div().w_full().h(sp(slice.bottom_spacer)));
        }
        if loading && item_count > 0 {
            let skeleton_count = (layout.cols * 2).clamp(8, 16);
            let mut skel_grid = div()
                .w_full()
                .pt(sp(16.))
                .grid()
                .grid_cols(layout.cols as u16)
                .gap(sp(16.));
            for _ in 0..skeleton_count {
                skel_grid = skel_grid.child(skeleton_card(layout.card_width));
            }
            grid_block = grid_block.child(skel_grid);
        }

        let mut scroll_body = div()
            .id(("discover-grid", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(self.smooth_scroll.tracked(&self.screen.page_scroll))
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
            scroll_body = scroll_body.child(grid_block);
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
        let selected_watched = selected_meta
            .as_ref()
            .is_some_and(|m| history_index.is_meta_watched(m));
        drop(history_index);
        let right_panel =
            self.render_discover_preview(selected_meta, selected_idx, selected_watched, cx);

        div().size_full().flex().child(left_col).child(right_panel)
    }

    #[expect(clippy::too_many_arguments, reason = "Internal filter bar view helper")]
    fn render_discover_filters(
        &self,
        all_catalogs: &[(usize, Catalog)],
        types: &[String],
        current_type: &str,
        matching_catalogs: &[(usize, Catalog)],
        active_addon: Option<usize>,
        active_catalog: Option<Catalog>,
        current_genre: &str,
        cx: &Context<Self>,
    ) -> Div {
        let type_open = self.dropdown == Dropdown::DiscoverType;
        let mut type_dropdown = div().relative().child(
            dropdown_trigger(
                "discover-type-trigger",
                kind_label(current_type),
                170.,
                type_open,
                Dropdown::DiscoverType,
                cx,
            )
            .tip("Select content type"),
        );
        if type_open {
            let discover_type_list_handle = self.smooth_scroll.area("discover-type-list");
            let mut list = discover_dropdown_list("discover-type-list", &discover_type_list_handle);
            for (idx, kind) in types.iter().enumerate() {
                let target_cat = all_catalogs.iter().find(|(_, c)| c.kind == *kind).cloned();
                let selected = kind == current_type;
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
            let discover_catalog_list_handle = self.smooth_scroll.area("discover-catalog-list");
            let mut list = discover_dropdown_list("discover-catalog-list", &discover_catalog_list_handle);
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
                        format!("{} ({addon_name})", cat.name)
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
            current_genre.to_owned()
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
            let discover_genre_list_handle = self.smooth_scroll.area("discover-genre-list");
            let mut list = discover_dropdown_list("discover-genre-list", &discover_genre_list_handle);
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
                let selected = current_genre == g;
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
            .flex_wrap()
            .flex_shrink_0()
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
        filter_bar
    }

    fn render_discover_preview(
        &mut self,
        meta: Option<Meta>,
        selected_idx: usize,
        watched: bool,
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
                    .p(sp(24.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(sp(12.))
                    .child(caption("Select a title to preview")),
            );
        };

        let in_watch_later = self.is_in_watch_later(&m);
        let video_id = m.video_id().to_owned();
        let can_toggle_watched = !(m.kind == "series" && m.videos.is_empty());

        let header_art = div()
            .relative()
            .w_full()
            .h(sp(112.))
            .flex_shrink_0()
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .child(art_cover_rounded_chain_in(
                self,
                &[m.background.as_ref(), m.poster.as_ref()],
                ArtBucket::LandscapeThumb,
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
                "Genres",
                &m.genres,
                6,
                cx,
                move |s, genre, _| open_genre_in_discover(s, &kind, genre),
            ));
        }
        if !m.cast.is_empty() {
            details_content = details_content.child(metadata_pill_group(
                "discover-cast",
                "Cast",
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
                "Directors",
                &m.directors,
                4,
                cx,
                |s, name, _| {
                    s.input = name;
                    s.search();
                },
            ));
        }

        let preview_handle = self.smooth_scroll.area(format!(
            "discover-preview-{}-{}",
            self.generation, selected_idx
        ));
        let details_scroll = div()
            .id(SharedString::from(format!(
                "discover-preview-{}-{}",
                self.generation, selected_idx
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&preview_handle)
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
}
