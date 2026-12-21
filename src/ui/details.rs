use crate::{
    ActiveInput, Dropdown, Modal, Page, Session,
    addon::{Meta, Stream, Video},
    i18n::{TextKey, tr},
    store::{EpisodeWatchState, TitleRating},
    ui::{
        board::{art_cover_rounded_chain, episode_code, open_genre_in_discover},
        components::{self, TooltipExt},
        icons,
        theme::*,
    },
};
use chrono::Local;
use gpui::{prelude::*, *};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

fn season_label(season: u32) -> String {
    if season == 0 {
        "Specials".into()
    } else {
        format!("Season {season}")
    }
}

fn remaining_mins(position: f64, duration: f64) -> Option<u64> {
    if duration > position {
        Some(((duration - position) / 60.0).ceil().max(1.0) as u64)
    } else {
        None
    }
}

impl Session {
    pub fn render_details(&mut self, cx: &Context<Self>) -> Div {
        let Some(meta) = self.screen.title.clone() else {
            return div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(components::caption("No title selected."));
        };

        let is_series = meta.kind == "series" || !meta.videos.is_empty();
        let show_streams = !is_series || !self.screen.video.is_empty();
        let active_episode = if !meta.videos.is_empty() && !self.screen.video.is_empty() {
            meta.videos
                .iter()
                .find(|v| v.id == self.screen.video)
                .cloned()
        } else {
            None
        };

        let backdrop = self.art_cover_chain(&[meta.background.as_ref(), meta.poster.as_ref()]);
        let hero_col = self.render_details_hero(meta.clone(), active_episode.as_ref(), cx);
        let right_panel = if show_streams {
            self.render_details_streams_panel(meta, active_episode.as_ref(), cx)
        } else {
            self.render_details_episodes_panel(meta, cx)
        };

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(backdrop)
                    .child(div().absolute().inset_0().bg(ca(THUMB_SCRIM)))
                    .child(div().absolute().inset_0().bg(scrim_left()))
                    .child(div().absolute().inset_0().bg(scrim_bottom()))
                    .child(div().absolute().inset_0().bg(scrim_top())),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .pt(sp(76.))
                    .px(sp(36.))
                    .pb(sp(28.))
                    .gap(sp(32.))
                    .child(hero_col)
                    .child(right_panel),
            )
    }

    fn render_details_hero(
        &mut self,
        meta: Arc<Meta>,
        active_episode: Option<&Video>,
        cx: &Context<Self>,
    ) -> Div {
        let episode_mode = active_episode.is_some();
        let active_vid = if self.screen.video.is_empty() {
            meta.video_id().to_owned()
        } else {
            self.screen.video.clone()
        };

        let in_library = self.is_in_library(&meta);
        let series_overview = self.screen.video.is_empty() && !meta.videos.is_empty();
        let series_loading_episodes =
            self.screen.video.is_empty() && meta.kind == "series" && meta.videos.is_empty();
        let is_watched = if series_overview || series_loading_episodes {
            self.is_meta_watched(&meta)
        } else {
            self.is_video_watched(&meta.kind, &active_vid)
        };
        let expanded = self.screen.description_expanded;

        let resumable: Option<(String, f64, Option<u64>)> = if episode_mode {
            self.data
                .history
                .iter()
                .find(|e| {
                    e.meta.kind == meta.kind
                        && e.video_id == active_vid
                        && !e.watched
                        && (e.position > 0.0 || e.last_stream.is_some())
                })
                .map(|e| {
                    (
                        e.video_id.clone(),
                        e.position,
                        remaining_mins(e.position, e.duration),
                    )
                })
        } else {
            self.data
                .history
                .iter()
                .find(|e| {
                    e.meta.id == meta.id
                        && e.meta.kind == meta.kind
                        && !e.watched
                        && (e.position > 0.0 || e.last_stream.is_some())
                })
                .map(|e| {
                    (
                        e.video_id.clone(),
                        e.position,
                        remaining_mins(e.position, e.duration),
                    )
                })
        };

        let logo_img = meta.logo.as_ref().and_then(|url| {
            self.request_art(url);
            self.loaded_art(url).cloned()
        });
        let logo_node = if let Some(image) = logo_img {
            div()
                .w_full()
                .max_w(sp(420.))
                .pt(sp(4.))
                .flex()
                .items_center()
                .child(components::contained_logo(image, Some(sp(420.)), sp(92.)))
        } else {
            div()
                .pt(sp(8.))
                .text_3xl()
                .font_weight(FontWeight::BOLD)
                .text_color(ca(FG_PRIMARY))
                .child(meta.name.clone())
        };

        let mut top_block = div().flex().flex_col().gap(sp(16.)).child(logo_node);

        if let Some(ep) = active_episode {
            let ep_watch_state = self.data.episode_watch_state(&meta.kind, &ep.id);
            let ep_watched = ep_watch_state.is_watched();
            let blur_ep_spoiler = self.data.blur_unwatched && !ep_watched;
            let still = art_cover_rounded_chain(
                self,
                &[
                    ep.thumbnail.as_ref(),
                    meta.background.as_ref(),
                    meta.poster.as_ref(),
                ],
                12.,
                Some((icons::TV, 34.)),
            );
            top_block = top_block
                .child(
                    div()
                        .relative()
                        .w(sp(280.))
                        .h(sp(158.))
                        .rounded(sp(12.))
                        .overflow_hidden()
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .child(still)
                        .when(blur_ep_spoiler, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(sp(12.))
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
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(sp(4.))
                        .child(
                            components::row()
                                .gap(sp(8.))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(ca(FG_TERTIARY))
                                        .child(format!("S{:02} · E{:02}", ep.season, ep.episode)),
                                )
                                .when(ep_watched, |d| d.child(components::watched_badge()))
                                .when_some(ep_watch_state.percent(), |d, pct| {
                                    d.child(
                                        div()
                                            .px(sp(7.))
                                            .py(sp(2.))
                                            .rounded_full()
                                            .bg(ca(SURFACE_STRONG))
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ca(FG_SECONDARY))
                                            .whitespace_nowrap()
                                            .flex_shrink_0()
                                            .child(format!("{pct}%")),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(ep.title.clone()),
                        ),
                );
        }

        let year_text = if let Some(ep) = active_episode {
            ep.released
                .as_deref()
                .map(|r| r.chars().take(10).collect::<String>())
                .filter(|s| !s.is_empty())
                .or_else(|| meta.year.clone())
        } else {
            meta.year.clone()
        };

        let mut facts = div().flex().flex_wrap().items_center().gap(sp(24.));
        if let Some(year) = year_text {
            facts = facts.child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(year),
            );
        }
        if let Some(runtime) = meta.runtime.as_ref() {
            facts = facts.child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(runtime.clone()),
            );
        }
        if !episode_mode && let Some(rating) = meta.rating.as_deref() {
            facts = facts.child(components::imdb_badge(rating));
        }
        if episode_mode && let Some((_, _, Some(mins))) = resumable.as_ref() {
            facts = facts.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(ACTION))
                    .child(format!("{mins} min left")),
            );
        }

        let synopsis_text = active_episode
            .and_then(|ep| ep.description.as_deref())
            .or(meta.description.as_deref())
            .map(str::to_owned);

        let synopsis_node = synopsis_text.map(|desc| {
            div()
                .id("details-description")
                .max_w(sp(560.))
                .text_sm()
                .text_color(ca(FG_SECONDARY))
                .cursor_pointer()
                .when(!expanded, |d| d.line_clamp(3))
                .child(desc)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.screen.description_expanded = !s.screen.description_expanded;
                    cx.notify();
                }))
                .tip(if expanded {
                    "Collapse description"
                } else {
                    "Expand description"
                })
        });

        let mut metadata_rows = div().flex().flex_col().gap(sp(12.));
        if !episode_mode {
            if !meta.genres.is_empty() {
                let kind = meta.kind.clone();
                metadata_rows = metadata_rows.child(components::metadata_pill_group(
                    "details-genre",
                    "GENRES",
                    &meta.genres,
                    8,
                    cx,
                    move |s, genre, _| open_genre_in_discover(s, &kind, genre),
                ));
            }
            if !meta.cast.is_empty() {
                metadata_rows = metadata_rows.child(components::metadata_pill_group(
                    "details-cast",
                    "CAST",
                    &meta.cast,
                    8,
                    cx,
                    |s, name, _| {
                        s.input = name;
                        s.search();
                    },
                ));
            }
            if !meta.directors.is_empty() {
                metadata_rows = metadata_rows.child(components::metadata_pill_group(
                    "details-director",
                    "DIRECTORS",
                    &meta.directors,
                    6,
                    cx,
                    |s, name, _| {
                        s.input = name;
                        s.search();
                    },
                ));
            }
            if let Some(awards) = meta.awards.as_ref() {
                metadata_rows = metadata_rows.child(
                    components::column()
                        .gap(sp(4.))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(ca(FG_TERTIARY))
                                .child("AWARDS"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(ca(FG_SECONDARY))
                                .child(awards.clone()),
                        ),
                );
            }
        }

        let mut actions = div()
            .mt(sp(4.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(sp(10.));

        if meta.local.is_some() {
            let label = match resumable.as_ref().filter(|(_, pos, _)| *pos > 0.0) {
                Some((_, _, Some(mins))) => format!("Resume · {mins} min left"),
                Some(_) => "Resume".into(),
                None => "Play file".into(),
            };
            let meta_local = meta.clone();
            let vid_local = active_vid.clone();
            let is_resuming_local = resumable.as_ref().is_some_and(|(_, pos, _)| *pos > 0.0);
            actions = actions.child(
                components::action_pill_btn(
                    "details-play-local",
                    Some(icons::PLAY),
                    label,
                    cx,
                    move |s, _| s.fetch_streams(meta_local.clone(), vid_local.clone()),
                )
                .tip(if is_resuming_local {
                    "Resume local file playback"
                } else {
                    "Play local media file"
                }),
            );
        } else if let Some((resume_vid, _, resume_mins)) = resumable {
            let ep_prefix = episode_code(&meta, &resume_vid);
            let label = match (ep_prefix, resume_mins) {
                (Some(code), Some(mins)) => format!("Resume {code} · {mins} min left"),
                (Some(code), None) => format!("Resume {code}"),
                (None, Some(mins)) => format!("Resume · {mins} min left"),
                (None, None) => "Resume".into(),
            };
            let meta_resume = meta.clone();
            actions = actions.child(
                components::action_pill_btn(
                    "details-resume",
                    Some(icons::PLAY),
                    label,
                    cx,
                    move |s, _| s.resume(meta_resume.clone(), resume_vid.clone()),
                )
                .tip("Resume from last saved position"),
            );
        }

        if let Some(trailer) = meta.trailer.clone() {
            actions = actions.child(
                components::surface_pill_btn(
                    "details-trailer",
                    Some(icons::TRAILER),
                    "Trailer",
                    cx,
                    move |_, cx| cx.open_url(trailer.as_str()),
                )
                .h(sp(44.))
                .tip("Watch trailer in browser"),
            );
        }

        let meta_lib = meta.clone();
        let meta_watch = meta.clone();
        let active_vid_watch = active_vid.clone();
        let watched_tip = if series_overview || series_loading_episodes {
            if is_watched {
                "Mark Series as Unwatched"
            } else {
                "Mark Series as Watched"
            }
        } else if is_watched {
            "Mark as Unwatched"
        } else {
            "Mark as Watched"
        };
        actions = actions.child(components::joined_icon_pill(
            components::IconHalf::new(
                "details-library-btn",
                if in_library {
                    icons::LIBRARY
                } else {
                    icons::LIBRARY_OUTLINE
                },
                in_library,
                if in_library {
                    "Remove from Library"
                } else {
                    "Add to Library"
                },
                move |s, _| s.toggle_library((*meta_lib).clone()),
            ),
            components::IconHalf::new(
                "details-watched-btn",
                icons::EYE,
                is_watched,
                watched_tip,
                move |s, _| {
                    if series_overview {
                        s.toggle_series_watched((*meta_watch).clone());
                    } else if !series_loading_episodes {
                        s.toggle_watched((*meta_watch).clone(), active_vid_watch.clone());
                    }
                },
            ),
            cx,
        ));

        let rating = self.data.title_rating(&meta.kind, &meta.id);
        let is_liked = rating == Some(TitleRating::Liked);
        let is_loved = rating == Some(TitleRating::Loved);
        let like_kind = meta.kind.clone();
        let like_id = meta.id.clone();
        let love_kind = meta.kind.clone();
        let love_id = meta.id.clone();
        actions = actions.child(
            div()
                .h(sp(44.))
                .px(sp(4.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(if rating.is_some() {
                    ca(BORDER_MEDIUM)
                } else {
                    ca(BORDER_SUBTLE)
                })
                .flex()
                .items_center()
                .gap(sp(2.))
                .flex_shrink_0()
                .child(
                    div()
                        .id("details-like-btn")
                        .w(sp(40.))
                        .h(sp(36.))
                        .rounded_full()
                        .bg(if is_liked {
                            ca(ACCENT_SOFT)
                        } else {
                            ca(TRANSPARENT)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(
                            icons::THUMBS_UP,
                            17.,
                            if is_liked {
                                ch(ACCENT)
                            } else {
                                cha(FG_SECONDARY)
                            },
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.toggle_title_rating(
                                like_kind.clone(),
                                like_id.clone(),
                                TitleRating::Liked,
                            );
                            cx.notify();
                        }))
                        .tip(if is_liked {
                            "Remove Like"
                        } else {
                            tr(TextKey::DetailsLike)
                        }),
                )
                .child(div().w(sp(1.)).h(sp(20.)).bg(ca(BORDER_SUBTLE)))
                .child(
                    div()
                        .id("details-love-btn")
                        .w(sp(40.))
                        .h(sp(36.))
                        .rounded_full()
                        .bg(if is_loved {
                            ca(DANGER_SOFT)
                        } else {
                            ca(TRANSPARENT)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(
                            icons::HEART,
                            17.,
                            if is_loved {
                                ch(DANGER)
                            } else {
                                cha(FG_SECONDARY)
                            },
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.toggle_title_rating(
                                love_kind.clone(),
                                love_id.clone(),
                                TitleRating::Loved,
                            );
                            cx.notify();
                        }))
                        .tip(if is_loved {
                            "Remove Love"
                        } else {
                            tr(TextKey::DetailsLove)
                        }),
                ),
        );

        if meta.local.is_none() {
            let share_title = meta.name.clone();
            let share_url = format!("https://www.strem.io/s/{}/{}", meta.kind, meta.id);
            actions = actions.child(components::circle_icon_btn(
                "details-share-btn",
                components::CircleIconButton {
                    diameter: 44.,
                    icon: icons::SHARE,
                    icon_size: 18.,
                    active: false,
                    tooltip: "Share link".into(),
                },
                cx,
                move |s, _| {
                    s.open_modal(Modal::Share {
                        title: share_title.clone(),
                        url: share_url.clone(),
                    });
                },
            ));
        }

        let bottom_stack = div()
            .flex()
            .flex_col()
            .gap(sp(12.))
            .child(facts)
            .children(synopsis_node)
            .when(!episode_mode, |d| d.child(metadata_rows))
            .child(actions);

        div().flex_1().min_w_0().h_full().child(
            div()
                .id(("details-hero", self.generation))
                .size_full()
                .overflow_y_scroll()
                .pr(sp(16.))
                .child(
                    div()
                        .min_h_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .gap(sp(14.))
                        .child(top_block)
                        .child(bottom_stack),
                ),
        )
    }

    fn render_details_streams_panel(
        &self,
        meta: Arc<Meta>,
        active_episode: Option<&Video>,
        cx: &Context<Self>,
    ) -> Div {
        let is_series = meta.kind == "series" || !meta.videos.is_empty();
        let active_vid = if self.screen.video.is_empty() {
            meta.video_id().to_owned()
        } else {
            self.screen.video.clone()
        };

        let addon_filtered_sources: Vec<&Stream> = self
            .screen
            .sources
            .iter()
            .filter(|(provider, _)| {
                self.screen
                    .details_addon_filter
                    .is_none_or(|wanted| *provider == wanted)
            })
            .map(|(_, s)| s)
            .collect();
        let total_sources = addon_filtered_sources.len();
        let torbox_count = addon_filtered_sources
            .iter()
            .filter(|s| s.is_torbox())
            .count();

        let mut providers: Vec<usize> = Vec::new();
        for (provider, _) in &self.screen.sources {
            if !providers.contains(provider) {
                providers.push(*provider);
            }
        }

        let watch_state = self.data.episode_watch_state(&meta.kind, &active_vid);
        let is_watched = watch_state.is_watched();
        let meta_watch = meta.clone();
        let active_vid_watch = active_vid.clone();
        let mut watched_btn = Some(
            div()
                .id("details-streams-watched-btn")
                .h(sp(30.))
                .px(sp(10.))
                .rounded_full()
                .border_1()
                .when(is_watched, |d| {
                    d.bg(ca(ACTION_SOFT))
                        .border_color(ca(ACTION_BORDER))
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                })
                .when(!is_watched, |d| {
                    d.bg(ca(SURFACE))
                        .border_color(ca(BORDER_MEDIUM))
                        .hover(|s| s.bg(ca(ACTION_SOFT)).border_color(c(ACTION)))
                })
                .flex()
                .items_center()
                .gap(sp(5.))
                .whitespace_nowrap()
                .flex_shrink_0()
                .cursor_pointer()
                .child(icons::icon(
                    icons::CHECK,
                    12.,
                    if is_watched {
                        ch(ACTION)
                    } else {
                        cha(FG_SECONDARY)
                    },
                ))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if is_watched {
                            c(ACTION)
                        } else {
                            ca(FG_SECONDARY)
                        })
                        .child(if is_watched {
                            "Watched"
                        } else {
                            "Mark watched"
                        }),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_watched((*meta_watch).clone(), active_vid_watch.clone());
                    cx.notify();
                }))
                .tip(if is_watched {
                    "Mark as unwatched"
                } else {
                    "Mark as watched"
                }),
        );

        let mut header = div().p(sp(18.)).pb(sp(10.)).flex().flex_col().gap(sp(10.));

        if is_series {
            let ep_heading = active_episode
                .map(|ep| format!("S{:02}E{:02} · {}", ep.season, ep.episode, ep.title))
                .unwrap_or_else(|| meta.name.clone());
            header = header.child(
                components::row()
                    .w_full()
                    .justify_between()
                    .gap(sp(10.))
                    .child(
                        components::row()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(10.))
                            .child(components::circle_icon_btn(
                                "details-back-episodes",
                                components::CircleIconButton {
                                    diameter: 34.,
                                    icon: icons::CHEVRON_BACK,
                                    icon_size: 16.,
                                    active: false,
                                    tooltip: "Back to episodes".into(),
                                },
                                cx,
                                |s, _| {
                                    s.clear_episode_streams();
                                },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(ep_heading),
                            ),
                    )
                    .children(watched_btn.take()),
            );
        }

        if providers.len() > 1 {
            let addon_dd_open = self.dropdown == Dropdown::DetailsAddon;
            let current_label = self
                .screen
                .details_addon_filter
                .and_then(|p| self.data.addons.get(p).map(|a| a.name.clone()))
                .unwrap_or_else(|| "All Addons".into());

            let provider_names: Vec<(usize, String)> = providers
                .iter()
                .map(|&p| {
                    let name = self
                        .data
                        .addons
                        .get(p)
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|| format!("Add-on {}", p + 1));
                    (p, name)
                })
                .collect();

            let selected_filter = self.screen.details_addon_filter;
            let dd_menu = addon_dd_open.then(|| {
                let mut list = div().w_full().flex().flex_col().gap(sp(2.)).child(
                    components::dropdown_option(
                        "addon-opt-all",
                        "All Addons",
                        selected_filter.is_none(),
                        cx,
                        |s, _| {
                            s.screen.details_addon_filter = None;
                        },
                    ),
                );
                for (i, (provider_idx, name)) in provider_names.into_iter().enumerate() {
                    list = list.child(components::dropdown_option(
                        ("addon-opt", i),
                        name,
                        selected_filter == Some(provider_idx),
                        cx,
                        move |s, _| {
                            s.screen.details_addon_filter = Some(provider_idx);
                        },
                    ));
                }
                deferred(
                    components::dropdown_scroll_panel("details-addon-dd-list", 380.)
                        .top(sp(46.))
                        .w_full()
                        .right_0()
                        .child(list),
                )
                .with_priority(1)
            });

            header = header.child(
                div()
                    .relative()
                    .w_full()
                    .child(
                        components::dropdown_trigger(
                            "details-addon-dd",
                            current_label,
                            380.,
                            addon_dd_open,
                            Dropdown::DetailsAddon,
                            cx,
                        )
                        .w_full()
                        .h(sp(40.))
                        .tip("Filter streams by add-on"),
                    )
                    .children(dd_menu),
            );
        }

        if (torbox_count > 0 && total_sources > 1) || self.screen.torbox_only {
            let tb_only = self.screen.torbox_only;
            let filter_pills = components::row()
                .gap(sp(8.))
                .child(
                    div()
                        .id("details-filter-all")
                        .h(sp(30.))
                        .px(sp(14.))
                        .rounded_full()
                        .bg(if !tb_only { c(ACCENT) } else { ca(SURFACE) })
                        .flex()
                        .items_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if !tb_only {
                            ca(FG_PRIMARY)
                        } else {
                            ca(FG_SECONDARY)
                        })
                        .cursor_pointer()
                        .hover(move |s| {
                            if !tb_only {
                                s.bg(c(ACCENT_HOVER))
                            } else {
                                s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                            }
                        })
                        .child(format!("All ({total_sources})"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.screen.torbox_only = false;
                            cx.notify();
                        }))
                        .tip("Show streams from all providers"),
                )
                .child(
                    div()
                        .id("details-filter-torbox")
                        .h(sp(30.))
                        .px(sp(14.))
                        .rounded_full()
                        .bg(if tb_only { c(ACCENT) } else { ca(SURFACE) })
                        .flex()
                        .items_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if tb_only {
                            ca(FG_PRIMARY)
                        } else {
                            ca(FG_SECONDARY)
                        })
                        .cursor_pointer()
                        .hover(move |s| {
                            if tb_only {
                                s.bg(c(ACCENT_HOVER))
                            } else {
                                s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                            }
                        })
                        .child(format!("TorBox ({torbox_count})"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.screen.torbox_only = true;
                            cx.notify();
                        }))
                        .tip("Show only TorBox cached streams"),
                );
            header = header.child(
                components::row()
                    .w_full()
                    .justify_between()
                    .gap(sp(8.))
                    .child(filter_pills)
                    .children((!is_series).then(|| watched_btn.take()).flatten()),
            );
        } else if !is_series {
            header = header.child(
                components::row()
                    .w_full()
                    .justify_between()
                    .gap(sp(8.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child("Streams"),
                    )
                    .children(watched_btn.take()),
            );
        }

        if self.screen.streams_pending > 0
            || self.screen.pending > 0
            || self.screen.waiting_subs > 0
        {
            header = header.child(
                div()
                    .w_full()
                    .h(sp(2.))
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .overflow_hidden()
                    .child(div().h_full().w(relative(0.45)).bg(c(ACCENT))),
            );
        }

        if self.screen.waiting_subs > 0 && self.screen.selected.is_some() {
            header = header.child(
                components::surface_pill_btn(
                    "details-skip-subs",
                    Some(icons::PLAY),
                    "Play without waiting for subtitles",
                    cx,
                    |s, _| {
                        s.screen.waiting_subs = 0;
                        s.start_selected();
                    },
                )
                .tip("Start playback immediately without waiting for subtitles"),
            );
        }

        let mut body = div()
            .id(("details-streams", self.streams_generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(sp(12.))
            .pb(sp(20.))
            .flex()
            .flex_col()
            .gap(sp(6.));

        if (self.screen.streams_pending > 0 || self.screen.pending > 0)
            && self.screen.sources.is_empty()
        {
            for _ in 0..5 {
                body = body.child(
                    div()
                        .w_full()
                        .p(sp(14.))
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(sp(14.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(sp(8.))
                                .child(
                                    div()
                                        .w(sp(150.))
                                        .h(sp(13.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_STRONG)),
                                )
                                .child(
                                    div()
                                        .w(sp(230.))
                                        .h(sp(10.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER)),
                                )
                                .child(
                                    div()
                                        .w(sp(180.))
                                        .h(sp(10.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER)),
                                ),
                        )
                        .child(
                            div()
                                .size(sp(38.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(ca(SURFACE_HOVER)),
                        ),
                );
            }
        } else if self.screen.sources.is_empty() {
            let is_local = meta.local.is_some();
            let has_errors = !self.screen.errors.is_empty();
            let has_stream_addon = self
                .data
                .addons
                .iter()
                .any(|a| a.supports("stream", &meta.kind, &active_vid));

            let (empty_title, empty_detail) = if is_local {
                (
                    "Local media file",
                    "Use Play or Resume on the left to watch directly from disk.",
                )
            } else if has_errors {
                (
                    "Could not load streams",
                    "One or more stream add-ons returned an error. Try again or inspect your add-ons.",
                )
            } else if !has_stream_addon {
                (
                    "No stream add-ons installed",
                    "Install a stream add-on to play this title.",
                )
            } else {
                (
                    "No streams found",
                    "Your installed add-ons returned no streams for this title.",
                )
            };

            let mut empty = div()
                .flex_1()
                .py(sp(48.))
                .px(sp(20.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(sp(12.))
                .child(icons::icon(
                    if is_local {
                        icons::PLAY
                    } else if has_errors {
                        icons::WARNING
                    } else {
                        icons::ADDONS
                    },
                    36.,
                    if has_errors && !is_local {
                        ch(WARNING)
                    } else {
                        cha(FG_TERTIARY)
                    },
                ))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .text_center()
                        .child(empty_title),
                )
                .child(div().text_center().child(components::caption(empty_detail)));

            if !is_local {
                let meta_retry = meta.clone();
                let vid_retry = active_vid.clone();
                empty = empty.child(
                    components::row()
                        .pt(sp(4.))
                        .flex_wrap()
                        .justify_center()
                        .gap(sp(10.))
                        .child(
                            components::surface_pill_btn(
                                "details-retry-streams",
                                Some(icons::REFRESH),
                                "Retry",
                                cx,
                                move |s, _| s.fetch_streams(meta_retry.clone(), vid_retry.clone()),
                            )
                            .tip("Retry loading streams"),
                        )
                        .child(
                            components::surface_pill_btn(
                                "details-install-addons",
                                Some(icons::ADDONS),
                                if has_stream_addon {
                                    "Manage Addons"
                                } else {
                                    "Install Addons"
                                },
                                cx,
                                |s, _| s.navigate(Page::Addons),
                            )
                            .tip(if has_stream_addon {
                                "Open Add-ons manager"
                            } else {
                                "Browse and install stream add-ons"
                            }),
                        ),
                );
            }

            body = body.child(empty);
        } else {
            let filtered: Vec<(usize, usize, &Stream)> = self
                .screen
                .sources
                .iter()
                .enumerate()
                .filter(|(_, (provider, stream))| {
                    self.screen
                        .details_addon_filter
                        .is_none_or(|wanted| *provider == wanted)
                        && (!self.screen.torbox_only || stream.is_torbox())
                })
                .map(|(source_idx, (p, s))| (source_idx, *p, s))
                .collect();

            if filtered.is_empty() {
                body = body.child(
                    div()
                        .py(sp(36.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(sp(12.))
                        .child(components::caption("No streams match the active filter."))
                        .child(
                            components::surface_pill_btn(
                                "details-clear-stream-filters",
                                None,
                                "Show all streams",
                                cx,
                                |s, _| {
                                    s.screen.details_addon_filter = None;
                                    s.screen.torbox_only = false;
                                },
                            )
                            .tip("Clear active stream filters"),
                        ),
                );
            } else {
                let total_filtered = filtered.len();
                let shown = &filtered[..total_filtered.min(self.screen.limit)];
                let shown_pairs: Vec<(usize, &Stream)> =
                    shown.iter().map(|&(_, p, s)| (p, s)).collect();
                let last_used_idx = self
                    .data
                    .history
                    .iter()
                    .find(|e| {
                        e.meta.kind == meta.kind
                            && e.video_id == active_vid
                            && e.last_stream.is_some()
                    })
                    .and_then(|e| e.last_stream.as_ref())
                    .and_then(|saved| saved.find_match_index(&shown_pairs, &self.data.addons));
                let top_direct: Option<(url::Url, String)> = filtered
                    .iter()
                    .find(|(_, _, s)| !s.external)
                    .map(|(_, _, s)| {
                        let label = if !s.name.trim().is_empty() {
                            s.name.clone()
                        } else if !s.label.trim().is_empty() {
                            s.label.clone()
                        } else {
                            "Top stream".into()
                        };
                        (s.url.clone(), label)
                    });

                let mut group_order: Vec<usize> = Vec::new();
                for &(_, provider, _) in shown {
                    if !group_order.contains(&provider) {
                        group_order.push(provider);
                    }
                }

                let mut row_idx: usize = 0;
                for provider in group_order {
                    let provider_title = self
                        .data
                        .addons
                        .get(provider)
                        .map(|a| a.name.to_uppercase())
                        .unwrap_or_else(|| "STREAMS".into());

                    body = body.child(
                        div()
                            .px(sp(12.))
                            .pt(sp(8.))
                            .pb(sp(4.))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child(provider_title),
                    );

                    for (shown_idx, &(source_idx, _, stream)) in shown
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, p, _))| *p == provider)
                    {
                        let idx = row_idx;
                        row_idx += 1;

                        let is_last_used = last_used_idx == Some(shown_idx);
                        let is_torbox = stream.is_torbox();
                        let is_external = stream.external;
                        let desc_lines: Vec<String> = stream
                            .description
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(str::to_owned)
                            .collect();

                        body = body.child(
                            div()
                                .id(("stream-row", idx))
                                .w_full()
                                .p(sp(14.))
                                .rounded(sp(12.))
                                .when(is_last_used, |d| {
                                    d.bg(ca(ACTION_SOFT)).border_1().border_color(c(ACTION))
                                })
                                .when(!is_last_used, |d| {
                                    d.bg(ca(SURFACE)).border_1().border_color(ca(BORDER_SUBTLE))
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(sp(14.))
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .flex_col()
                                        .gap(sp(4.))
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(sp(6.))
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(ca(FG_PRIMARY))
                                                        .child(stream.name.clone()),
                                                )
                                                .when(is_last_used && is_watched, |d| {
                                                    d.child(
                                                        div()
                                                            .px(sp(7.))
                                                            .py(sp(2.))
                                                            .rounded_full()
                                                            .bg(c(ACTION))
                                                            .flex()
                                                            .items_center()
                                                            .gap(sp(4.))
                                                            .whitespace_nowrap()
                                                            .flex_shrink_0()
                                                            .child(icons::icon(
                                                                icons::CHECK,
                                                                10.,
                                                                ch(PURE_BLACK),
                                                            ))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(c(PURE_BLACK))
                                                                    .child("Watched"),
                                                            ),
                                                    )
                                                })
                                                .when(is_last_used && !is_watched, |d| {
                                                    d.child(
                                                        div()
                                                            .px(sp(7.))
                                                            .py(sp(2.))
                                                            .rounded_full()
                                                            .bg(c(ACTION))
                                                            .text_xs()
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(c(PURE_BLACK))
                                                            .child("Last used"),
                                                    )
                                                })
                                                .when(is_torbox, |d| {
                                                    d.child(
                                                        div()
                                                            .px(sp(6.))
                                                            .py(sp(2.))
                                                            .rounded_full()
                                                            .bg(ca(ACCENT_SOFT))
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(c(ACCENT))
                                                            .child("TorBox"),
                                                    )
                                                })
                                                .when(is_external, |d| {
                                                    d.child(
                                                        div()
                                                            .px(sp(6.))
                                                            .py(sp(2.))
                                                            .rounded_full()
                                                            .bg(ca(SURFACE_HOVER))
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(ca(FG_TERTIARY))
                                                            .child("External"),
                                                    )
                                                }),
                                        )
                                        .children(desc_lines.into_iter().map(|line| {
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .text_xs()
                                                .text_color(ca(FG_SECONDARY))
                                                .child(line)
                                        })),
                                )
                                .child(
                                    div()
                                        .size(sp(38.))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .bg(ca(SURFACE_STRONG))
                                        .border_1()
                                        .border_color(ca(BORDER_SUBTLE))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(c(ACTION)).border_color(c(ACTION)))
                                        .child(icons::icon(
                                            if is_external {
                                                icons::EXTERNAL_LINK
                                            } else {
                                                icons::PLAY
                                            },
                                            15.,
                                            cha(FG_PRIMARY),
                                        )),
                                )
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if let Some((prov, stream)) =
                                        s.screen.sources.get(source_idx).cloned()
                                    {
                                        if stream.external {
                                            cx.open_url(stream.url.as_str());
                                        } else {
                                            s.select_stream(prov, stream);
                                            cx.notify();
                                        }
                                    }
                                }))
                                .tip(if is_external {
                                    "Open external stream in browser"
                                } else {
                                    "Play this stream"
                                }),
                        );
                    }
                }

                if total_filtered > self.screen.limit {
                    let left = total_filtered - self.screen.limit;
                    body = body.child(
                        div().pt(sp(8.)).flex().justify_center().child(
                            components::surface_pill_btn(
                                "details-show-more-streams",
                                None,
                                format!("Show more streams ({left} left)"),
                                cx,
                                |s, _| {
                                    s.screen.limit += 40;
                                },
                            )
                            .tip("Show more available streams"),
                        ),
                    );
                }

                if let Some((cast_url, cast_stream_name)) = top_direct {
                    let mut cast_footer = div()
                        .mt(sp(12.))
                        .p(sp(12.))
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .flex()
                        .flex_col()
                        .gap(sp(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(sp(8.))
                                .child(
                                    components::row()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(sp(8.))
                                        .child(icons::icon(icons::CAST, 15., cha(FG_SECONDARY)))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(ca(FG_SECONDARY))
                                                .child("Cast to Device (DLNA)"),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("details-find-cast")
                                        .h(sp(28.))
                                        .px(sp(12.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER))
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ca(FG_PRIMARY))
                                        .whitespace_nowrap()
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                        .child("Find Cast Devices")
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.discover_cast_devices();
                                            cx.notify();
                                        }))
                                        .tip("Scan local network for DLNA cast devices"),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(ca(FG_TERTIARY))
                                .child(format!("Stream: {cast_stream_name}")),
                        );

                    if !self.screen.devices.is_empty() {
                        let mut device_pills = div().flex().flex_wrap().gap(sp(6.));
                        for (d_idx, device) in self.screen.devices.iter().enumerate() {
                            let dev_owned = device.clone();
                            let url_owned = cast_url.clone();
                            device_pills = device_pills.child(
                                div()
                                    .id(("cast-device", d_idx))
                                    .h(sp(30.))
                                    .px(sp(12.))
                                    .rounded_full()
                                    .bg(ca(SURFACE_HOVER))
                                    .border_1()
                                    .border_color(ca(BORDER_SUBTLE))
                                    .flex()
                                    .items_center()
                                    .gap(sp(6.))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ca(FG_PRIMARY))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(ACTION)))
                                    .child(icons::icon(icons::CAST, 13., cha(FG_PRIMARY)))
                                    .child(device.name.clone())
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        let resolved =
                                            if crate::engine::is_local_torrent_url(&url_owned) {
                                                if let Some(eng) = s.engine.as_ref() {
                                                    eng.resolve_playback_url(&url_owned)
                                                } else {
                                                    let reason = s
                                                        .engine_stats
                                                        .error
                                                        .clone()
                                                        .unwrap_or_else(|| {
                                                            "Built-in streaming engine is still starting."
                                                                .into()
                                                        });
                                                    s.show_toast(reason);
                                                    cx.notify();
                                                    return;
                                                }
                                            } else {
                                                url_owned.clone()
                                            };
                                        s.cast_to_device(dev_owned.clone(), resolved);
                                        cx.notify();
                                    }))
                                    .tip(format!("Cast top stream to {}", device.name)),
                            );
                        }
                        cast_footer = cast_footer.child(device_pills);
                    }

                    body = body.child(cast_footer);
                }
            }
        }

        if !self.screen.errors.is_empty() {
            let meta_retry = meta.clone();
            let vid_retry = active_vid;
            let show_retry = meta.local.is_none()
                && self.screen.streams_pending == 0
                && !self.screen.sources.is_empty();
            body = body.child(
                div()
                    .mt(sp(8.))
                    .px(sp(12.))
                    .py(sp(10.))
                    .rounded(sp(10.))
                    .bg(ca(WARNING_SOFT))
                    .border_1()
                    .border_color(ca(WARNING_BORDER))
                    .flex()
                    .flex_col()
                    .gap(sp(8.))
                    .child(div().flex().flex_col().gap(sp(4.)).children(
                        self.screen.errors.iter().map(|err| {
                            components::row()
                                .gap(sp(6.))
                                .child(icons::icon(icons::WARNING, 13., ch(WARNING)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(c(WARNING))
                                        .child(err.clone()),
                                )
                        }),
                    ))
                    .when(show_retry, |d| {
                        d.child(
                            div().flex().justify_end().child(
                                components::surface_pill_btn(
                                    "details-streams-err-retry",
                                    Some(icons::REFRESH),
                                    "Retry",
                                    cx,
                                    move |s, _| {
                                        s.fetch_streams(meta_retry.clone(), vid_retry.clone());
                                    },
                                )
                                .h(sp(32.))
                                .tip("Retry loading streams"),
                            ),
                        )
                    }),
            );
        }

        div()
            .w(sp(420.))
            .flex_shrink_0()
            .h_full()
            .rounded(sp(24.))
            .bg(glass_panel_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(body)
    }

    fn render_details_episodes_panel(&mut self, meta: Arc<Meta>, cx: &Context<Self>) -> Div {
        let mut seasons: Vec<u32> = meta
            .videos
            .iter()
            .map(|v| v.season)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if seasons.first() == Some(&0) && seasons.len() > 1 {
            seasons.remove(0);
            seasons.push(0);
        }

        let current_season = if seasons.contains(&self.screen.season) {
            self.screen.season
        } else {
            seasons.first().copied().unwrap_or(self.screen.season)
        };
        let cur_pos = seasons.iter().position(|&s| s == current_season);
        let prev_season = cur_pos.and_then(|i| i.checked_sub(1)).map(|i| seasons[i]);
        let next_season = cur_pos.and_then(|i| seasons.get(i + 1).copied());

        let prev_btn: AnyElement = if let Some(prev) = prev_season {
            components::circle_icon_btn(
                "details-season-prev",
                components::CircleIconButton {
                    diameter: 40.,
                    icon: icons::CHEVRON_BACK,
                    icon_size: 16.,
                    active: false,
                    tooltip: format!("Previous: {}", season_label(prev)).into(),
                },
                cx,
                move |s, _| {
                    s.screen.season = prev;
                    s.dropdown = Dropdown::None;
                },
            )
            .flex_shrink_0()
            .into_any_element()
        } else {
            div()
                .size(sp(40.))
                .flex_shrink_0()
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icons::CHEVRON_BACK, 16., cha(FG_MUTED)))
                .into_any_element()
        };

        let next_btn: AnyElement = if let Some(next) = next_season {
            components::circle_icon_btn(
                "details-season-next",
                components::CircleIconButton {
                    diameter: 40.,
                    icon: icons::CHEVRON_FORWARD,
                    icon_size: 16.,
                    active: false,
                    tooltip: format!("Next: {}", season_label(next)).into(),
                },
                cx,
                move |s, _| {
                    s.screen.season = next;
                    s.dropdown = Dropdown::None;
                },
            )
            .flex_shrink_0()
            .into_any_element()
        } else {
            div()
                .size(sp(40.))
                .flex_shrink_0()
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icons::CHEVRON_FORWARD, 16., cha(FG_MUTED)))
                .into_any_element()
        };

        let utc_today = chrono::Utc::now().date_naive();
        let watch_states: HashMap<String, EpisodeWatchState> = self
            .data
            .episode_watch_states(&meta.kind)
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        let season_summary = self
            .data
            .season_watch_summary(&meta, current_season, utc_today);

        let season_dd_open = self.dropdown == Dropdown::DetailsSeason;
        let season_dd_menu = season_dd_open.then(|| {
            let list = div().w_full().flex().flex_col().gap(sp(2.)).children(
                seasons.iter().enumerate().map(|(i, &sec)| {
                    let summary = self.data.season_watch_summary(&meta, sec, utc_today);
                    let base = season_label(sec);
                    let label = if summary.all_watched() {
                        format!("{base} · Watched")
                    } else if summary.watched > 0 {
                        format!("{base} · {}/{}", summary.watched, summary.total)
                    } else {
                        base
                    };
                    components::dropdown_option(
                        ("season-opt", i),
                        label,
                        sec == current_season,
                        cx,
                        move |s, _| {
                            s.screen.season = sec;
                        },
                    )
                }),
            );
            deferred(
                components::dropdown_scroll_panel("details-season-dd-list", 290.)
                    .top(sp(46.))
                    .w_full()
                    .right_0()
                    .child(list),
            )
            .with_priority(1)
        });

        let season_picker = components::row()
            .w_full()
            .justify_between()
            .gap(sp(8.))
            .child(prev_btn)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(
                        components::dropdown_trigger(
                            "details-season-dd",
                            season_label(current_season),
                            290.,
                            season_dd_open,
                            Dropdown::DetailsSeason,
                            cx,
                        )
                        .w_full()
                        .h(sp(40.))
                        .tip("Select season"),
                    )
                    .children(season_dd_menu),
            )
            .child(next_btn);

        let search_active = self.active_input == ActiveInput::EpisodeSearch;
        let search_text = self.screen.episode_search.clone();
        let has_search = !search_text.is_empty();
        let search_box = div()
            .id("ep-search-box")
            .w_full()
            .h(sp(38.))
            .px(sp(14.))
            .rounded_full()
            .bg(ca(SURFACE))
            .border_1()
            .border_color(if search_active {
                ca(BORDER_ACTIVE)
            } else {
                ca(BORDER_SUBTLE)
            })
            .flex()
            .items_center()
            .gap(sp(10.))
            .cursor_text()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(icons::icon(icons::SEARCH, 15., cha(FG_SECONDARY)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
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
            .when(has_search, |d| {
                d.child(
                    div()
                        .id("ep-search-clear")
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
                            s.screen.episode_search.clear();
                            cx.notify();
                        }))
                        .tip("Clear episode search"),
                )
            })
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.dropdown = Dropdown::None;
                s.active_input = ActiveInput::EpisodeSearch;
                cx.notify();
            }))
            .tip("Filter episodes by title, code, or date");

        let notif_enabled = self
            .data
            .episode_notifications_enabled(&meta.kind, &meta.id);
        let notif_meta = meta.clone();
        let notif_row = div()
            .id("details-episode-notif-toggle")
            .flex()
            .items_center()
            .justify_between()
            .px(sp(10.))
            .py(sp(7.))
            .rounded(sp(10.))
            .bg(if notif_enabled {
                ca(ACCENT_SOFT)
            } else {
                ca(SURFACE)
            })
            .border_1()
            .border_color(if notif_enabled {
                ca(ACCENT_BORDER)
            } else {
                ca(BORDER_SUBTLE)
            })
            .gap(sp(8.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(
                components::row()
                    .gap(sp(8.))
                    .child(icons::icon(
                        icons::CALENDAR,
                        14.,
                        if notif_enabled {
                            ch(ACCENT)
                        } else {
                            cha(FG_SECONDARY)
                        },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if notif_enabled {
                                ca(FG_PRIMARY)
                            } else {
                                ca(FG_SECONDARY)
                            })
                            .child(tr(TextKey::DetailsEpisodeNotifications)),
                    ),
            )
            .child(components::status_badge(
                if notif_enabled { "On" } else { "Off" },
                if notif_enabled { ACTION_SOFT } else { SURFACE },
                if notif_enabled {
                    ACTION_BORDER
                } else {
                    BORDER_SUBTLE
                },
                if notif_enabled {
                    ch(ACTION)
                } else {
                    cha(FG_TERTIARY)
                },
            ))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.toggle_episode_notifications((*notif_meta).clone());
                cx.notify();
            }))
            .tip(if notif_enabled {
                "Disable new episode alerts for this series"
            } else {
                "Notify when new episodes air for this series"
            });

        let mut header = div().p(sp(16.)).pb(sp(10.)).flex().flex_col().gap(sp(10.));
        if !seasons.is_empty() {
            header = header.child(season_picker).child(search_box);
            if season_summary.total > 0 && !has_search {
                let all_watched = season_summary.all_watched();
                let meta_season = meta.clone();
                let summary_label: AnyElement = if all_watched {
                    components::row()
                        .gap(sp(6.))
                        .child(icons::icon(icons::CHECK, 12., ch(ACTION)))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(ACTION))
                                .child(format!("All {} watched", season_summary.total)),
                        )
                        .into_any_element()
                } else {
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(FG_SECONDARY))
                        .child(format!(
                            "{} / {} watched",
                            season_summary.watched, season_summary.total
                        ))
                        .into_any_element()
                };
                let season_watch_btn = div()
                    .id("details-season-watch-all")
                    .h(sp(28.))
                    .px(sp(10.))
                    .rounded_full()
                    .border_1()
                    .when(all_watched, |d| {
                        d.bg(ca(SURFACE))
                            .border_color(ca(BORDER_MEDIUM))
                            .text_color(ca(FG_SECONDARY))
                            .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                    })
                    .when(!all_watched, |d| {
                        d.bg(ca(ACTION_SOFT))
                            .border_color(ca(ACTION_BORDER))
                            .text_color(c(ACTION))
                            .hover(|s| s.bg(ca(ACTION_BORDER)).border_color(c(ACTION)))
                    })
                    .flex()
                    .items_center()
                    .gap(sp(5.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .when(!all_watched, |d| {
                        d.child(icons::icon(icons::CHECK, 11., ch(ACTION)))
                    })
                    .child(if all_watched {
                        "Mark season unwatched"
                    } else {
                        "Mark season watched"
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.toggle_season_watched((*meta_season).clone(), current_season);
                        cx.notify();
                    }))
                    .tip(if all_watched {
                        "Mark all released episodes in this season as unwatched"
                    } else {
                        "Mark all released episodes in this season as watched"
                    });
                header = header.child(
                    components::row()
                        .w_full()
                        .justify_between()
                        .px(sp(6.))
                        .gap(sp(8.))
                        .child(summary_label)
                        .child(season_watch_btn),
                );
            }
        } else {
            header = header.child(
                div()
                    .px(sp(6.))
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child("Episodes"),
            );
        }
        header = header.child(notif_row);

        let mut body = div()
            .id(SharedString::from(format!(
                "details-episodes-{}-{}",
                self.generation, current_season
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(sp(10.))
            .pb(sp(20.))
            .flex()
            .flex_col()
            .gap(sp(4.));

        if self.screen.pending > 0 {
            for _ in 0..6 {
                body = body.child(
                    div()
                        .w_full()
                        .p(sp(10.))
                        .rounded(sp(12.))
                        .flex()
                        .items_center()
                        .gap(sp(12.))
                        .child(
                            div()
                                .w(sp(126.))
                                .h(sp(71.))
                                .flex_shrink_0()
                                .rounded(sp(8.))
                                .bg(ca(SURFACE_HOVER)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(sp(8.))
                                .child(
                                    div()
                                        .w(sp(170.))
                                        .h(sp(13.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_STRONG)),
                                )
                                .child(
                                    div()
                                        .w(sp(90.))
                                        .h(sp(10.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER)),
                                ),
                        ),
                );
            }
        } else {
            let today = Local::now().format("%Y-%m-%d").to_string();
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
                        v.title.to_lowercase().contains(&query)
                            || code.contains(&query)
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
                if searching_all {
                    body = body.child(
                        div()
                            .py(sp(40.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(sp(12.))
                            .child(components::caption("No matching episodes found."))
                            .child(
                                components::surface_pill_btn(
                                    "ep-search-empty-clear",
                                    Some(icons::CLOSE),
                                    "Clear search",
                                    cx,
                                    |s, _| {
                                        s.screen.episode_search.clear();
                                    },
                                )
                                .tip("Clear episode search"),
                            ),
                    );
                } else if self.screen.errors.is_empty() {
                    body = body.child(
                        div()
                            .py(sp(40.))
                            .flex()
                            .justify_center()
                            .child(components::caption("No episodes found.")),
                    );
                }
            } else {
                for (idx, ep_idx) in episode_indices.into_iter().enumerate() {
                    let ep = &meta.videos[ep_idx];
                    let watch_state = watch_states
                        .get(&ep.id)
                        .copied()
                        .unwrap_or(EpisodeWatchState::Unwatched);
                    let watched = watch_state.is_watched();
                    let progress = watch_state.progress();

                    let date_str = ep
                        .released
                        .as_deref()
                        .map(|r| r.chars().take(10).collect::<String>())
                        .filter(|s| !s.is_empty());
                    let upcoming = date_str
                        .as_deref()
                        .is_some_and(|d| d.len() == 10 && d > today.as_str());
                    let date_display = date_str.unwrap_or_else(|| "TBA".into());

                    let thumb_img = art_cover_rounded_chain(
                        self,
                        &[
                            ep.thumbnail.as_ref(),
                            meta.background.as_ref(),
                            meta.poster.as_ref(),
                        ],
                        8.,
                        Some((icons::TV, 22.)),
                    );

                    let blur_spoiler = blur_unwatched && !watched;
                    let mut thumb = div()
                        .w(sp(126.))
                        .h(sp(71.))
                        .flex_shrink_0()
                        .rounded(sp(8.))
                        .overflow_hidden()
                        .relative()
                        .bg(c(CARD_BG))
                        .child(thumb_img);

                    if blur_spoiler {
                        thumb = thumb.child(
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
                                        .child("Spoiler hidden"),
                                ),
                        );
                    }

                    if watched {
                        thumb = thumb
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(sp(8.))
                                    .bg(ca(THUMB_SCRIM)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(sp(6.))
                                    .right(sp(6.))
                                    .size(sp(22.))
                                    .rounded_full()
                                    .bg(c(ACTION))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icons::icon(icons::CHECK, 12., cha(FG_PRIMARY))),
                            );
                    }

                    if let Some(pct) = progress {
                        thumb = thumb.child(
                            div()
                                .absolute()
                                .left(sp(6.))
                                .right(sp(6.))
                                .bottom(sp(6.))
                                .h(sp(4.))
                                .rounded_full()
                                .bg(ca(PROGRESS_TRACK))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(pct.clamp(0.03, 1.0)))
                                        .bg(c(ACCENT)),
                                ),
                        );
                    }

                    let meta_ep = meta.clone();
                    let ep_id = ep.id.clone();
                    let ep_season = ep.season;
                    let meta_ep_watch = meta.clone();
                    let ep_id_watch = ep.id.clone();
                    let ep_title = if searching_all {
                        format!("S{:02}E{:02} · {}", ep.season, ep.episode, ep.title)
                    } else {
                        format!("{}. {}", ep.episode, ep.title)
                    };

                    let mut meta_line = components::row().flex_wrap().gap(sp(6.)).child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_TERTIARY))
                            .child(date_display),
                    );
                    if watched {
                        meta_line = meta_line.child(components::watched_badge());
                    } else if let Some(pct) = watch_state.percent() {
                        let label = match watch_state.remaining_mins() {
                            Some(mins) => format!("{pct}% · {mins}m left"),
                            None => format!("{pct}%"),
                        };
                        meta_line = meta_line.child(
                            div()
                                .px(sp(7.))
                                .py(sp(2.))
                                .rounded_full()
                                .bg(ca(SURFACE_STRONG))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_SECONDARY))
                                .whitespace_nowrap()
                                .flex_shrink_0()
                                .child(label),
                        );
                    } else if upcoming {
                        meta_line = meta_line.child(components::status_badge(
                            "UPCOMING",
                            WARNING_SOFT,
                            WARNING_BORDER,
                            ch(NOTICE),
                        ));
                    }

                    let info_col = div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(sp(4.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .line_clamp(2)
                                .text_color(if watched {
                                    ca(FG_SECONDARY)
                                } else {
                                    ca(FG_PRIMARY)
                                })
                                .child(ep_title),
                        )
                        .child(meta_line);

                    let watch_btn = div()
                        .id(("ep-watch", idx))
                        .size(sp(30.))
                        .flex_shrink_0()
                        .rounded_full()
                        .border_1()
                        .when(watched, |d| {
                            d.bg(c(ACTION))
                                .border_color(c(ACTION))
                                .hover(|s| s.bg(c(ACTION_HOVER)).border_color(c(ACTION_HOVER)))
                        })
                        .when(!watched, |d| {
                            d.bg(ca(SURFACE))
                                .border_color(ca(BORDER_MEDIUM))
                                .hover(|s| s.bg(ca(ACTION_SOFT)).border_color(c(ACTION)))
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icons::icon(
                            icons::CHECK,
                            14.,
                            if watched {
                                cha(FG_PRIMARY)
                            } else {
                                cha(FG_SECONDARY)
                            },
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.toggle_watched((*meta_ep_watch).clone(), ep_id_watch.clone());
                            cx.notify();
                        }))
                        .tip(if watched {
                            "Mark episode as unwatched"
                        } else {
                            "Mark episode as watched"
                        });

                    body = body.child(
                        div()
                            .id(("ep-row", idx))
                            .w_full()
                            .p(sp(10.))
                            .rounded(sp(12.))
                            .border_1()
                            .when(watched, |d| {
                                d.bg(ca(SURFACE)).border_color(ca(ACTION_BORDER))
                            })
                            .when(!watched, |d| d.border_color(ca(TRANSPARENT)))
                            .flex()
                            .items_center()
                            .gap(sp(12.))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(thumb)
                            .child(info_col)
                            .child(watch_btn)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.screen.season = ep_season;
                                s.fetch_streams(meta_ep.clone(), ep_id.clone());
                                cx.notify();
                            }))
                            .tip(format!(
                                "View streams for S{:02}E{:02}",
                                ep.season, ep.episode
                            )),
                    );
                }
            }

            if !self.screen.errors.is_empty() {
                let meta_retry = meta.clone();
                body = body.child(
                    div()
                        .mt(sp(8.))
                        .px(sp(12.))
                        .py(sp(10.))
                        .rounded(sp(10.))
                        .bg(ca(WARNING_SOFT))
                        .border_1()
                        .border_color(ca(WARNING_BORDER))
                        .flex()
                        .flex_col()
                        .gap(sp(8.))
                        .child(div().flex().flex_col().gap(sp(4.)).children(
                            self.screen.errors.iter().map(|err| {
                                components::row()
                                    .gap(sp(6.))
                                    .child(icons::icon(icons::WARNING, 13., ch(WARNING)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(c(WARNING))
                                            .child(err.clone()),
                                    )
                            }),
                        ))
                        .child(
                            div().flex().justify_end().child(
                                components::surface_pill_btn(
                                    "details-episodes-err-retry",
                                    Some(icons::REFRESH),
                                    "Retry",
                                    cx,
                                    move |s, _| {
                                        s.screen.errors.clear();
                                        s.fetch_details_meta((*meta_retry).clone());
                                    },
                                )
                                .h(sp(32.))
                                .tip("Retry loading episode list"),
                            ),
                        ),
                );
            }
        }

        div()
            .w(sp(420.))
            .flex_shrink_0()
            .h_full()
            .rounded(sp(24.))
            .bg(glass_panel_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(body)
    }
}
