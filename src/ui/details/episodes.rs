use super::{
    HorizontalRailSpec, auto_scroll_target_index, focus_episode_index, format_release_date,
    nuvio_imdb_badge, season_label, wrap_horizontal_rail,
};
use crate::{
    ActiveInput, ArtTier, Dropdown, SeasonDisplayMode, Session,
    addon::Meta,
    details_enrichment::DetailsEnrichment,
    store::EpisodeWatchState,
    ui::{
        ArtViewportWindow, ArtWindowOverscan,
        components::{self, TooltipExt, art_cover_rounded_chain_loaded},
        icons,
        theme::*,
    },
};
use chrono::{Local, NaiveDate};
use gpui::{prelude::*, *};
use std::{collections::HashMap, sync::Arc, time::Duration};

const SEASON_HOVER_ANIM: Duration = Duration::from_millis(180);

struct EpisodeCardCtx<'a> {
    meta: &'a Arc<Meta>,
    enrichment: Option<&'a DetailsEnrichment>,
    watch_states: &'a HashMap<String, EpisodeWatchState>,
    completions: HashMap<String, u32>,
    active_video_id: &'a str,
    blur_unwatched: bool,
    today: NaiveDate,
}

fn select_season(s: &mut Session, sec: u32) {
    s.screen.season = sec;
    s.screen
        .details_episodes_scroll
        .set_offset(point(px(0.), px(0.)));
    s.screen.details_episodes_auto_scrolled_season = None;
}

fn season_actions(
    button: Stateful<Div>,
    meta_right: Arc<Meta>,
    sec: u32,
    cx: &Context<Session>,
) -> Stateful<Div> {
    button
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.toggle_season_watched((*meta_right).clone(), sec);
                cx.notify();
            }),
        )
        .on_click(cx.listener(move |s, _, _, cx| {
            select_season(s, sec);
            cx.notify();
        }))
        .tip(format!(
            "{} · Right-click to toggle season watched",
            season_label(sec)
        ))
}

impl Session {
    pub(super) fn render_details_series_section(
        &mut self,
        meta: Arc<Meta>,
        seasons: &[u32],
        current_season: u32,
        enrichment: Option<&DetailsEnrichment>,
        watch_states: &HashMap<String, EpisodeWatchState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mode = self.screen.details_season_mode;
        let utc_today = chrono::Utc::now().date_naive();
        let mut section = div().w_full().flex().flex_col().gap(sp(16.));

        if !seasons.is_empty() {
            let mode_label = match mode {
                SeasonDisplayMode::Posters => "Posters",
                SeasonDisplayMode::Chips => "List",
            };
            let seasons_header = components::row()
                .gap(sp(12.))
                .child(
                    div()
                        .text_size(sp(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child("Seasons"),
                )
                .child(
                    div()
                        .id("details-season-mode-toggle")
                        .h(sp(28.))
                        .px(sp(11.))
                        .rounded(sp(8.))
                        .bg(ca(ON_MEDIA_SURFACE_SUBTLE))
                        .border_1()
                        .border_color(ca(ON_MEDIA_BORDER))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(ON_MEDIA_FG_SOFT))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(ON_MEDIA_SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                        .child(mode_label)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.screen.details_season_mode = match s.screen.details_season_mode {
                                SeasonDisplayMode::Posters => SeasonDisplayMode::Chips,
                                SeasonDisplayMode::Chips => {
                                    s.screen.details_seasons_auto_scrolled = false;
                                    SeasonDisplayMode::Posters
                                }
                            };
                            cx.notify();
                        }))
                        .tip("Toggle between season posters and compact list"),
                );

            section = section.child(seasons_header);

            let selector = match mode {
                SeasonDisplayMode::Posters => self.render_season_posters_rail(
                    meta.clone(),
                    seasons,
                    current_season,
                    enrichment,
                    utc_today,
                    cx,
                ),
                SeasonDisplayMode::Chips => self.render_season_chips_row(
                    meta.clone(),
                    seasons,
                    current_season,
                    utc_today,
                    cx,
                ),
            };
            section = section.child(selector);
        }

        let show_ep_search = self.screen.details_episode_search_open
            || !self.screen.episode_search.is_empty()
            || self.active_input == ActiveInput::EpisodeSearch;
        if show_ep_search {
            section = section.child(self.render_episode_search_pill(cx));
        }

        let episodes_carousel = self.render_details_episodes_carousel(
            meta,
            current_season,
            enrichment,
            watch_states,
            cx,
        );
        section.child(episodes_carousel)
    }

    fn render_season_posters_rail(
        &mut self,
        meta: Arc<Meta>,
        seasons: &[u32],
        current_season: u32,
        enrichment: Option<&DetailsEnrichment>,
        utc_today: NaiveDate,
        cx: &mut Context<Self>,
    ) -> Div {
        if !self.screen.details_seasons_auto_scrolled {
            self.screen.details_seasons_auto_scrolled = true;
            if let Some(selected_idx) = seasons.iter().position(|&s| s == current_season)
                && let Some(target_idx) = auto_scroll_target_index(selected_idx, seasons.len())
            {
                self.screen
                    .details_seasons_scroll
                    .scroll_to_item(target_idx);
                cx.notify();
            }
        }
        let scale = self.ui_scale_factor();
        let scroll_left = (-f32::from(self.screen.details_seasons_scroll.offset().x)).max(0.0);
        let measured_w = f32::from(self.screen.details_seasons_scroll.bounds().size.width);
        let viewport_w = if measured_w > 1.0 {
            measured_w
        } else {
            1200.0 * scale
        };
        let season_window = ArtViewportWindow::for_linear(
            seasons.len(),
            138.0 * scale,
            scroll_left,
            viewport_w,
            ArtWindowOverscan {
                before: 2,
                after: 4,
                keep_extra: 2,
            },
        );
        for idx in season_window.request_indices() {
            if let Some(&sec) = seasons.get(idx) {
                self.request_art_chain(
                    &[
                        meta.season_posters.get(&sec),
                        enrichment.and_then(|e| e.season_posters.get(&sec)),
                        meta.poster.as_ref(),
                        meta.background.as_ref(),
                    ],
                    ArtTier::Poster,
                );
            }
        }

        let hovered_season = self.screen.details_hovered_season;
        let mut posters_row = div()
            .id("details-seasons-scroll")
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.screen.details_seasons_scroll)
            .flex()
            .flex_row()
            .items_start()
            .gap(sp(14.))
            .pt(sp(6.))
            .pb(sp(4.));

        for (season_idx, &sec) in seasons.iter().enumerate() {
            let is_selected = sec == current_season;
            let is_hovered = hovered_season == Some(sec);
            let all_watched = self
                .data
                .season_watch_summary(&meta, sec, utc_today)
                .all_watched();

            let poster_art = if season_window.should_paint(season_idx) {
                art_cover_rounded_chain_loaded(
                    self,
                    &[
                        meta.season_posters.get(&sec),
                        enrichment.and_then(|e| e.season_posters.get(&sec)),
                        meta.poster.as_ref(),
                        meta.background.as_ref(),
                    ],
                    ArtTier::Poster,
                    9.,
                    Some((icons::TV, 26.)),
                )
            } else {
                div().size_full().rounded(sp(9.)).bg(c(CARD_BG))
            };

            let card_inner = div()
                .relative()
                .size_full()
                .rounded(sp(10.))
                .overflow_hidden()
                .bg(c(CARD_BG))
                .child(poster_art)
                .when(all_watched, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(sp(6.))
                            .right(sp(6.))
                            .size(sp(20.))
                            .rounded_full()
                            .bg(c(ACTION))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::CHECK, 11., cha(FG_PRIMARY))),
                    )
                });

            let base_frame = div()
                .w(sp(118.))
                .h(sp(176.))
                .mt(sp(6.))
                .rounded(sp(10.))
                .when(is_selected, |d| {
                    d.p(sp(2.)).border_2().border_color(c(ON_MEDIA_FG))
                })
                .when(!is_selected && is_hovered, |d| {
                    d.border_2().border_color(ca(ON_MEDIA_BORDER_HOVER))
                })
                .when(!is_selected && !is_hovered, |d| {
                    d.border_1().border_color(ca(ON_MEDIA_BORDER))
                })
                .when(is_hovered, |d| d.shadow(glass_shadow()))
                .child(card_inner);

            let poster_frame: AnyElement = if is_hovered {
                base_frame
                    .with_animation(
                        ("season-poster-hover", sec),
                        Animation::new(SEASON_HOVER_ANIM).with_easing(ease_out_quint()),
                        move |el, delta| {
                            el.w(sp(118.0 + 4.0 * delta))
                                .h(sp(176.0 + 6.0 * delta))
                                .mt(sp(6.0 - 5.0 * delta))
                        },
                    )
                    .into_any_element()
            } else {
                base_frame.into_any_element()
            };

            posters_row = posters_row.child(season_actions(
                div()
                    .id(("details-season-poster", sec))
                    .w(sp(124.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(8.))
                    .cursor_pointer()
                    .child(
                        div()
                            .w(sp(124.))
                            .h(sp(188.))
                            .flex()
                            .justify_center()
                            .items_start()
                            .child(poster_frame),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_center()
                            .text_xs()
                            .font_weight(if is_selected {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if is_selected {
                                ca(FG_PRIMARY)
                            } else {
                                ca(FG_TERTIARY)
                            })
                            .child(season_label(sec)),
                    )
                    .on_hover(cx.listener(move |s, hovered: &bool, _, cx| {
                        if *hovered {
                            if s.screen.details_hovered_season != Some(sec) {
                                s.screen.details_hovered_season = Some(sec);
                                cx.notify();
                            }
                        } else if s.screen.details_hovered_season == Some(sec) {
                            s.screen.details_hovered_season = None;
                            cx.notify();
                        }
                    })),
                meta.clone(),
                sec,
                cx,
            ));
        }

        wrap_horizontal_rail(
            posters_row,
            self.screen.details_seasons_scroll.clone(),
            HorizontalRailSpec {
                prev_id: "details-seasons-prev",
                next_id: "details-seasons-next",
                prev_tip: "Scroll seasons left",
                next_tip: "Scroll seasons right",
                arrow_top: 80.,
                item_count: seasons.len(),
                estimated_content_width: (seasons.len() as f32) * 138.0,
            },
            cx,
        )
    }

    fn render_season_chips_row(
        &self,
        meta: Arc<Meta>,
        seasons: &[u32],
        current_season: u32,
        utc_today: NaiveDate,
        cx: &Context<Self>,
    ) -> Div {
        let mut chips_row = components::row().flex_wrap().gap(sp(8.));
        for &sec in seasons {
            let is_selected = sec == current_season;
            let all_watched = self
                .data
                .season_watch_summary(&meta, sec, utc_today)
                .all_watched();
            chips_row = chips_row.child(season_actions(
                div()
                    .id(("details-season-chip", sec))
                    .h(sp(34.))
                    .px(sp(14.))
                    .rounded_full()
                    .border_1()
                    .when(is_selected, |d| {
                        d.bg(c(ON_MEDIA_CTA_BG))
                            .border_color(c(ON_MEDIA_CTA_BG))
                            .text_color(c(ON_MEDIA_CTA_FG))
                    })
                    .when(!is_selected, |d| {
                        d.bg(ca(ON_MEDIA_SURFACE_SUBTLE))
                            .border_color(ca(ON_MEDIA_BORDER))
                            .text_color(ca(FG_PRIMARY))
                            .hover(|s| s.bg(ca(ON_MEDIA_SURFACE_HOVER)))
                    })
                    .flex()
                    .items_center()
                    .gap(sp(6.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .child(season_label(sec))
                    .when(all_watched, |d| {
                        d.child(icons::icon(
                            icons::CHECK,
                            11.,
                            if is_selected {
                                ch(ON_MEDIA_CTA_FG)
                            } else {
                                ch(ACTION)
                            },
                        ))
                    }),
                meta.clone(),
                sec,
                cx,
            ));
        }
        chips_row
    }

    fn render_episode_search_pill(&self, cx: &Context<Self>) -> Stateful<Div> {
        let search_active = self.active_input == ActiveInput::EpisodeSearch;
        let search_text = self.screen.episode_search.clone();
        let has_search = !search_text.is_empty();
        div()
            .id("ep-search-box")
            .w(sp(320.))
            .max_w_full()
            .h(sp(36.))
            .px(sp(14.))
            .rounded_full()
            .bg(ca(ON_MEDIA_PILL_BG))
            .border_1()
            .border_color(if search_active {
                ca(BORDER_ACTIVE)
            } else {
                ca(BORDER_MEDIUM)
            })
            .flex()
            .items_center()
            .gap(sp(8.))
            .cursor_text()
            .child(icons::icon(icons::SEARCH, 14., cha(FG_SECONDARY)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(if has_search || search_active {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_TERTIARY)
                    })
                    .child(if !has_search {
                        if search_active {
                            "│".to_owned()
                        } else {
                            "Search episodes…".to_owned()
                        }
                    } else if search_active {
                        format!("{search_text}│")
                    } else {
                        search_text
                    }),
            )
            .child(
                div()
                    .id("ep-search-clear")
                    .size(sp(20.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(icons::CLOSE, 11., cha(FG_SECONDARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.screen.episode_search.clear();
                        s.screen.details_episode_search_open = false;
                        if s.active_input == ActiveInput::EpisodeSearch {
                            s.active_input = ActiveInput::None;
                        }
                        cx.notify();
                    }))
                    .tip("Close episode search"),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.dropdown = Dropdown::None;
                s.active_input = ActiveInput::EpisodeSearch;
                cx.notify();
            }))
    }

    fn render_details_episodes_carousel(
        &mut self,
        meta: Arc<Meta>,
        current_season: u32,
        enrichment: Option<&DetailsEnrichment>,
        watch_states: &HashMap<String, EpisodeWatchState>,
        cx: &mut Context<Self>,
    ) -> Div {
        if self.screen.pending > 0 && meta.videos.is_empty() {
            let mut skeletons = div().flex().flex_row().gap(sp(16.));
            for _ in 0..3 {
                skeletons = skeletons.child(
                    div()
                        .w(sp(384.))
                        .h(sp(236.))
                        .flex_shrink_0()
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE)),
                );
            }
            return div().w_full().overflow_hidden().child(skeletons);
        }

        let today = Local::now().date_naive();
        let query = self.screen.episode_search.trim().to_lowercase();
        let searching_all = !query.is_empty();
        let blur_unwatched = self.data.blur_unwatched;

        let episode_indices: Vec<usize> = meta
            .videos
            .iter()
            .enumerate()
            .filter(|(_, v)| {
                if searching_all {
                    let code = format!("s{:02}e{:02}", v.season, v.episode);
                    let short_code = format!("s{} e{}", v.season, v.episode);
                    v.title.to_lowercase().contains(&query)
                        || code.contains(&query)
                        || short_code.contains(&query)
                        || v.released
                            .as_deref()
                            .is_some_and(|r| r.to_lowercase().contains(&query))
                } else {
                    v.season == current_season
                }
            })
            .map(|(i, _)| i)
            .collect();

        if episode_indices.is_empty() {
            return self.render_episodes_empty_state(meta, searching_all, cx);
        }

        let episode_count = episode_indices.len();
        if !searching_all
            && self.screen.details_episodes_auto_scrolled_season != Some(current_season)
        {
            self.screen.details_episodes_auto_scrolled_season = Some(current_season);
            let resumable_video = self
                .data
                .history
                .iter()
                .find(|e| {
                    e.meta.id == meta.id
                        && e.meta.kind == meta.kind
                        && !e.watched
                        && (e.position > 0.0 || e.last_stream.is_some())
                })
                .map(|e| e.video_id.as_str());
            let focus_idx = focus_episode_index(
                &meta,
                &episode_indices,
                resumable_video,
                watch_states,
                today,
            );
            if let Some(target_idx) = auto_scroll_target_index(focus_idx, episode_count) {
                self.screen
                    .details_episodes_scroll
                    .scroll_to_item(target_idx);
                cx.notify();
            }
        }

        let scale = self.ui_scale_factor();
        let scroll_left = (-f32::from(self.screen.details_episodes_scroll.offset().x)).max(0.0);
        let measured_w = f32::from(self.screen.details_episodes_scroll.bounds().size.width);
        let viewport_w = if measured_w > 1.0 {
            measured_w
        } else {
            1200.0 * scale
        };
        let ep_window = ArtViewportWindow::for_linear(
            episode_count,
            376.0 * scale,
            scroll_left,
            viewport_w,
            ArtWindowOverscan {
                before: 2,
                after: 4,
                keep_extra: 2,
            },
        );
        for idx in ep_window.request_indices() {
            if let Some(&ep_idx) = episode_indices.get(idx) {
                let ep = &meta.videos[ep_idx];
                self.request_art_chain(
                    &[
                        ep.thumbnail.as_ref(),
                        meta.background.as_ref(),
                        meta.poster.as_ref(),
                    ],
                    ArtTier::Thumb,
                );
            }
        }

        let active_video_id = self.screen.video.clone();
        let card_ctx = EpisodeCardCtx {
            meta: &meta,
            enrichment,
            watch_states,
            completions: self
                .data
                .history
                .iter()
                .filter(|entry| entry.meta.kind == meta.kind && entry.meta.id == meta.id)
                .map(|entry| (entry.video_id.clone(), entry.completions()))
                .collect(),
            active_video_id: &active_video_id,
            blur_unwatched,
            today,
        };
        let mut scroll_track = div()
            .id(("details-ep-carousel", current_season))
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.screen.details_episodes_scroll)
            .flex()
            .flex_row()
            .gap(sp(16.))
            .py(sp(2.));

        for (idx, ep_idx) in episode_indices.into_iter().enumerate() {
            scroll_track = scroll_track.child(self.render_episode_card(
                idx,
                ep_idx,
                ep_window.should_paint(idx),
                &card_ctx,
                cx,
            ));
        }

        wrap_horizontal_rail(
            scroll_track,
            self.screen.details_episodes_scroll.clone(),
            HorizontalRailSpec {
                prev_id: "details-ep-prev",
                next_id: "details-ep-next",
                prev_tip: "Scroll episodes left",
                next_tip: "Scroll episodes right",
                arrow_top: 94.,
                item_count: episode_count,
                estimated_content_width: (episode_count as f32) * 376.0,
            },
            cx,
        )
    }

    fn render_episodes_empty_state(
        &self,
        meta: Arc<Meta>,
        searching_all: bool,
        cx: &Context<Self>,
    ) -> Div {
        if searching_all {
            return components::row()
                .py(sp(28.))
                .gap(sp(12.))
                .child(components::caption("No matching episodes found."))
                .child(components::surface_pill_btn(
                    "ep-search-empty-clear",
                    Some(icons::CLOSE),
                    "Clear search",
                    cx,
                    |s, _| {
                        s.screen.episode_search.clear();
                        s.screen.details_episode_search_open = false;
                    },
                ));
        }
        if !self.screen.errors.is_empty() {
            return components::row()
                .py(sp(20.))
                .gap(sp(12.))
                .child(components::caption(
                    self.screen.errors.first().cloned().unwrap_or_default(),
                ))
                .child(components::surface_pill_btn(
                    "details-episodes-err-retry",
                    Some(icons::REFRESH),
                    "Retry",
                    cx,
                    move |s, _| {
                        s.screen.errors.clear();
                        s.fetch_details_meta((*meta).clone());
                    },
                ));
        }
        div()
            .py(sp(24.))
            .child(components::caption("No episodes available."))
    }

    fn render_episode_card(
        &self,
        idx: usize,
        ep_idx: usize,
        load_art: bool,
        ctx: &EpisodeCardCtx<'_>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ep = &ctx.meta.videos[ep_idx];
        let watch_state = ctx
            .watch_states
            .get(&ep.id)
            .copied()
            .unwrap_or(EpisodeWatchState::Unwatched);
        let watched = watch_state.is_watched();
        let progress = watch_state.progress();
        let is_active = !ctx.active_video_id.is_empty() && ctx.active_video_id == ep.id;

        let upcoming = ep
            .released
            .as_deref()
            .and_then(crate::calendar::parse_ymd)
            .is_some_and(|d| d > ctx.today);
        let date_label = format_release_date(ep.released.as_deref());
        let runtime = ep.runtime.as_deref().or_else(|| {
            ctx.enrichment
                .and_then(|e| e.episode_runtimes.get(&(ep.season, ep.episode)))
                .map(String::as_str)
        });
        let ep_rating = ep.rating.as_deref().or_else(|| {
            ctx.enrichment
                .and_then(|e| e.episode_ratings.get(&(ep.season, ep.episode)))
                .map(String::as_str)
        });

        let thumb = if load_art {
            art_cover_rounded_chain_loaded(
                self,
                &[
                    ep.thumbnail.as_ref(),
                    ctx.meta.background.as_ref(),
                    ctx.meta.poster.as_ref(),
                ],
                ArtTier::Thumb,
                12.,
                Some((icons::TV, 28.)),
            )
        } else {
            div().size_full().rounded(sp(12.)).bg(c(CARD_BG))
        };

        let top_right_badge: Option<Div> = if upcoming {
            Some(
                div()
                    .absolute()
                    .top(sp(10.))
                    .right(sp(10.))
                    .px(sp(8.))
                    .py(sp(3.))
                    .rounded(sp(6.))
                    .bg(ca(ON_MEDIA_PILL_BG))
                    .border_1()
                    .border_color(ca(ON_MEDIA_BORDER))
                    .text_size(sp(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child("UNAVAILABLE"),
            )
        } else if watched {
            Some(
                div()
                    .absolute()
                    .top(sp(10.))
                    .right(sp(10.))
                    .size(sp(24.))
                    .rounded_full()
                    .bg(c(ACTION))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::CHECK, 13., cha(FG_PRIMARY))),
            )
        } else {
            None
        };

        let watches = ctx.completions.get(&ep.id).copied().unwrap_or_default();
        let mut code = format!("S{} E{}", ep.season, ep.episode);
        if watches > 0 {
            code.push_str(&format!("  ·  Watched {watches}×"));
        }
        let code_pill = div().flex().child(
            div()
                .px(sp(7.))
                .py(sp(2.))
                .rounded(sp(5.))
                .bg(ca(ON_MEDIA_PILL_BG))
                .border_1()
                .border_color(ca(ON_MEDIA_BORDER))
                .text_size(sp(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(ON_MEDIA_FG_STRONG))
                .child(code),
        );

        let footer_left = components::row()
            .gap(sp(10.))
            .when_some(runtime, |d, rt| {
                d.child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(ON_MEDIA_FG_SOFT))
                        .child(rt.to_owned()),
                )
            })
            .when_some(ep_rating, |d, rating| {
                d.child(nuvio_imdb_badge(rating, true))
            });

        let footer_row = components::row()
            .w_full()
            .pt(sp(3.))
            .justify_between()
            .gap(sp(8.))
            .child(footer_left)
            .when_some(date_label, |d, label| {
                d.child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(ON_MEDIA_FG_SOFT))
                        .whitespace_nowrap()
                        .child(label),
                )
            });

        let overlay_content = components::column()
            .absolute()
            .left(sp(14.))
            .right(sp(14.))
            .bottom(sp(if progress.is_some() { 13. } else { 11. }))
            .gap(sp(4.))
            .child(code_pill)
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_size(sp(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(ep.title.clone()),
            )
            .when_some(
                ep.description.as_ref().filter(|s| !s.trim().is_empty()),
                |d, desc| {
                    d.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(sp(12.5))
                            .line_height(relative(1.35))
                            .line_clamp(2)
                            .text_color(ca(ON_MEDIA_FG_SOFT))
                            .child(desc.clone()),
                    )
                },
            )
            .child(footer_row);

        let meta_click = ctx.meta.clone();
        let ep_id_click = ep.id.clone();
        let ep_season = ep.season;
        let meta_right = ctx.meta.clone();
        let ep_id_right = ep.id.clone();

        div()
            .id(("details-ep-card", idx))
            .relative()
            .w(sp(360.))
            .h(sp(228.))
            .flex_shrink_0()
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(ON_MEDIA_CARD_BG))
            .border_1()
            .border_color(if is_active {
                c(ON_MEDIA_FG)
            } else {
                ca(ON_MEDIA_BORDER)
            })
            .cursor_pointer()
            .hover(|s| s.border_color(ca(ON_MEDIA_BORDER_STRONG)))
            .child(thumb)
            .when(ctx.blur_unwatched && !watched, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(ca(OVERLAY_SCRIM))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_TERTIARY))
                                .child("Spoiler hidden"),
                        ),
                )
            })
            .child(div().absolute().inset_0().bg(details_episode_scrim()))
            .children(top_right_badge)
            .child(overlay_content)
            .when_some(progress, |d, pct| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(sp(3.))
                        .bg(ca(ON_MEDIA_SURFACE_STRONG))
                        .child(
                            div()
                                .h_full()
                                .w(relative(pct.clamp(0.03, 1.0)))
                                .bg(c(ON_MEDIA_FG)),
                        ),
                )
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_watched((*meta_right).clone(), ep_id_right.clone());
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.screen.season = ep_season;
                s.fetch_streams(meta_click.clone(), ep_id_click.clone());
                cx.notify();
            }))
            .tip(format!(
                "S{} E{} · {} (Right-click to toggle watched)",
                ep.season, ep.episode, ep.title
            ))
    }
}
