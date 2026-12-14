use crate::{
    ActiveInput, Dropdown, Message, Modal, Page, Session,
    addon::{Meta, Stream, Video},
    server,
    ui::{components, icons, theme::*},
};
use chrono::Local;
use gpui::{prelude::*, *};
use std::{collections::BTreeSet, sync::Arc};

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

fn meta_tag_row(label: &'static str, items: &[String]) -> Option<Div> {
    if items.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .items_start()
            .gap(sp(12.))
            .child(
                div()
                    .w(sp(90.))
                    .flex_shrink_0()
                    .pt(sp(6.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap(sp(8.))
                    .children(items.iter().map(|tag| {
                        div()
                            .h(sp(30.))
                            .px(sp(14.))
                            .rounded_full()
                            .bg(ca(SURFACE))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_PRIMARY))
                            .child(tag.clone())
                    })),
            ),
    )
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

        let has_episodes = !meta.videos.is_empty();
        let show_streams = !has_episodes || !self.screen.video.is_empty();
        let active_episode = if has_episodes && !self.screen.video.is_empty() {
            meta.videos
                .iter()
                .find(|v| v.id == self.screen.video)
                .cloned()
        } else {
            None
        };

        let backdrop = self.art_cover(meta.background.as_ref().or(meta.poster.as_ref()));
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
                    .child(div().absolute().inset_0().bg(ca(0x0b0b0b40)))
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
        let is_watched = self.is_watched(&active_vid);
        let expanded = self.screen.description_expanded;

        let resumable: Option<(String, Option<u64>)> = if episode_mode {
            self.data
                .history
                .iter()
                .find(|e| {
                    e.video_id == active_vid
                        && !e.watched
                        && (e.position > 0.0 || e.last_stream.is_some())
                })
                .map(|e| (e.video_id.clone(), remaining_mins(e.position, e.duration)))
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
                .map(|e| (e.video_id.clone(), remaining_mins(e.position, e.duration)))
        };

        // Top block: Logo (or display title) + optional Episode Mode still & heading
        let logo_node = if meta.logo.is_some() {
            div()
                .w_full()
                .max_w(sp(420.))
                .h(sp(110.))
                .pt(sp(8.))
                .child(self.art_contain(meta.logo.as_ref()))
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
            let still = if ep.thumbnail.is_some() {
                self.art_cover(ep.thumbnail.as_ref())
            } else {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(c(CARD_BG))
                    .child(icons::icon(icons::TV, 34., cha(FG_MUTED)))
            };
            top_block = top_block
                .child(
                    div()
                        .w(sp(280.))
                        .h(sp(158.))
                        .rounded(sp(12.))
                        .overflow_hidden()
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .child(still),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(sp(4.))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_TERTIARY))
                                .child(format!("S{:02} · E{:02}", ep.season, ep.episode)),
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

        // 1. Facts row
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
        if episode_mode && let Some((_, Some(mins))) = resumable.as_ref() {
            facts = facts.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(ACTION))
                    .child(format!("{mins} min left")),
            );
        }

        // 2. Synopsis description (click to expand/collapse)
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
        });

        // 3. Structured metadata rows (Meta mode only)
        let mut metadata_rows = div().flex().flex_col().gap(sp(12.));
        if !episode_mode {
            if let Some(row) = meta_tag_row("GENRES", &meta.genres) {
                metadata_rows = metadata_rows.child(row);
            }
            let cast_slice = &meta.cast[..meta.cast.len().min(8)];
            if let Some(row) = meta_tag_row("CAST", cast_slice) {
                metadata_rows = metadata_rows.child(row);
            }
            if let Some(row) = meta_tag_row("DIRECTORS", &meta.directors) {
                metadata_rows = metadata_rows.child(row);
            }
            if let Some(awards) = meta.awards.as_ref() {
                metadata_rows = metadata_rows.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(sp(12.))
                        .child(
                            div()
                                .w(sp(90.))
                                .flex_shrink_0()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_TERTIARY))
                                .child("AWARDS"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(ca(FG_SECONDARY))
                                .child(awards.clone()),
                        ),
                );
            }
        }

        // 4. Bottom action bar
        let mut actions = div()
            .mt(sp(8.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(sp(12.));

        // Resume / Play file green pill
        if meta.local.is_some() {
            let meta_local = meta.clone();
            let vid_local = active_vid.clone();
            actions = actions.child(components::action_pill_btn(
                "details-play-local",
                Some(icons::PLAY),
                "Play file",
                cx,
                move |s, _| s.fetch_streams(meta_local.clone(), vid_local.clone()),
            ));
        } else if let Some((resume_vid, resume_mins)) = resumable {
            let label = match resume_mins {
                Some(mins) => format!("Resume · {mins} min left"),
                None => "Resume".into(),
            };
            let meta_resume = meta.clone();
            actions = actions.child(components::action_pill_btn(
                "details-resume",
                Some(icons::PLAY),
                label,
                cx,
                move |s, _| s.resume(meta_resume.clone(), resume_vid.clone()),
            ));
        }

        // Trailer frosted pill
        if let Some(trailer) = meta.trailer.clone() {
            actions = actions.child(
                div()
                    .id("details-trailer")
                    .h(sp(46.))
                    .px(sp(20.))
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .gap(sp(10.))
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(icons::TRAILER, 18., cha(FG_PRIMARY)))
                    .child("Trailer")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.open_url(trailer.as_str());
                    })),
            );
        }

        // Group 1 joined frosted pill: Library + Watched
        let meta_lib = meta.clone();
        let meta_watch = meta.clone();
        let active_vid_watch = active_vid.clone();
        actions = actions.child(
            div()
                .h(sp(46.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .overflow_hidden()
                .child(
                    div()
                        .id("details-library-btn")
                        .relative()
                        .size(sp(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(
                            if in_library {
                                icons::LIBRARY
                            } else {
                                icons::LIBRARY_OUTLINE
                            },
                            18.,
                            cha(FG_PRIMARY),
                        ))
                        .when(in_library, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(sp(10.))
                                    .right(sp(10.))
                                    .size(sp(7.))
                                    .rounded_full()
                                    .bg(c(NOTICE)),
                            )
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.toggle_library((*meta_lib).clone());
                            cx.notify();
                        })),
                )
                .child(div().w(sp(1.)).h(sp(22.)).bg(ca(BORDER_SUBTLE)))
                .child(
                    div()
                        .id("details-watched-btn")
                        .relative()
                        .size(sp(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::EYE, 18., cha(FG_PRIMARY)))
                        .when(is_watched, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(sp(10.))
                                    .right(sp(10.))
                                    .size(sp(7.))
                                    .rounded_full()
                                    .bg(c(NOTICE)),
                            )
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.toggle_watched((*meta_watch).clone(), active_vid_watch.clone());
                            cx.notify();
                        })),
                ),
        );

        // Group 2 joined frosted pill: Like & Love (Not yet implemented)
        actions = actions.child(
            div()
                .h(sp(46.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .overflow_hidden()
                .child(
                    div()
                        .id("details-like-btn")
                        .size(sp(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::THUMBS_UP, 18., cha(FG_PRIMARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_not_implemented(
                                "Title Ratings (Like / Love)",
                                "Community Like/Love ratings sync with Stremio accounts and are not yet implemented.",
                            );
                            cx.notify();
                        })),
                )
                .child(div().w(sp(1.)).h(sp(22.)).bg(ca(BORDER_SUBTLE)))
                .child(
                    div()
                        .id("details-love-btn")
                        .size(sp(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::HEART, 18., cha(FG_PRIMARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_not_implemented(
                                "Title Ratings (Like / Love)",
                                "Community Like/Love ratings sync with Stremio accounts and are not yet implemented.",
                            );
                            cx.notify();
                        })),
                ),
        );

        // Share circle button
        let share_title = meta.name.clone();
        let share_url = format!("https://www.strem.io/s/{}/{}", meta.kind, meta.id);
        actions = actions.child(
            div()
                .id("details-share-btn")
                .size(sp(46.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                .child(icons::icon(icons::SHARE, 18., cha(FG_PRIMARY)))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.modal = Modal::Share {
                        title: share_title.clone(),
                        url: share_url.clone(),
                    };
                    cx.notify();
                })),
        );

        let bottom_stack = div()
            .flex()
            .flex_col()
            .gap(sp(16.))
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
                        .justify_between()
                        .gap(sp(24.))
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
        let is_series = !meta.videos.is_empty();
        let total_sources = self.screen.sources.len();
        let torbox_count = self
            .screen
            .sources
            .iter()
            .filter(|(_, s)| s.is_torbox())
            .count();

        let mut providers: Vec<usize> = Vec::new();
        for (provider, _) in &self.screen.sources {
            if !providers.contains(provider) {
                providers.push(*provider);
            }
        }

        // Panel Header
        let mut header = div().p(sp(18.)).pb(sp(10.)).flex().flex_col().gap(sp(10.));

        if is_series {
            let ep_heading = active_episode
                .map(|ep| format!("S{:02}E{:02} · {}", ep.season, ep.episode, ep.title))
                .unwrap_or_else(|| meta.name.clone());
            header = header.child(
                components::row()
                    .w_full()
                    .gap(sp(10.))
                    .child(components::circle_icon_btn(
                        "details-back-episodes",
                        34.,
                        icons::CHEVRON_BACK,
                        16.,
                        false,
                        cx,
                        |s, _| {
                            s.screen.video.clear();
                            s.screen.sources.clear();
                            s.screen.errors.clear();
                            s.screen.details_addon_filter = None;
                            s.screen.torbox_only = false;
                            s.dropdown = Dropdown::None;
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
            );
        }

        // Addon dropdown (when multiple stream addons returned results)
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
                let mut list = div()
                    .id("details-addon-dd-list")
                    .max_h(sp(280.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(sp(2.))
                    .child(components::dropdown_option(
                        "addon-opt-all",
                        "All Addons",
                        selected_filter.is_none(),
                        cx,
                        |s, _| {
                            s.screen.details_addon_filter = None;
                        },
                    ));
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
                deferred(components::dropdown_panel(380.).child(list))
            });

            header = header.child(
                div()
                    .relative()
                    .w_full()
                    .child(components::dropdown_trigger(
                        "details-addon-dd",
                        current_label,
                        380.,
                        addon_dd_open,
                        Dropdown::DetailsAddon,
                        cx,
                    ))
                    .children(dd_menu),
            );
        }

        // TorBox 1-click pill toggle row
        if torbox_count > 0 && total_sources > 1 {
            let tb_only = self.screen.torbox_only;
            header = header.child(
                components::row()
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
                            })),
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
                            })),
                    ),
            );
        }

        // Subtle 2px loading bar
        if self.screen.streams_pending > 0 || self.screen.waiting_subs > 0 {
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

        // Compact skip-subtitles button when waiting on subtitle addons
        if self.screen.waiting_subs > 0 && self.screen.selected.is_some() {
            header = header.child(components::surface_pill_btn(
                "details-skip-subs",
                Some(icons::PLAY),
                "Play without waiting for subtitles",
                cx,
                |s, _| {
                    s.screen.waiting_subs = 0;
                    s.start_selected();
                },
            ));
        }

        // Panel Body
        let mut body = div()
            .id(("details-streams", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(sp(12.))
            .pb(sp(20.))
            .flex()
            .flex_col()
            .gap(sp(6.));

        if self.screen.streams_pending > 0 && self.screen.sources.is_empty() {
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
                    if is_local { icons::PLAY } else { icons::ADDONS },
                    36.,
                    cha(FG_TERTIARY),
                ))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child(if is_local {
                            "Local media file"
                        } else {
                            "No streams found"
                        }),
                )
                .child(components::caption(if is_local {
                    "Ready to play directly from disk."
                } else {
                    "Install stream add-ons to play this title."
                }));

            if is_local {
                let meta_local = meta.clone();
                let local_vid = meta.video_id().to_owned();
                empty = empty.child(components::action_pill_btn(
                    "details-play-local-empty",
                    Some(icons::PLAY),
                    "Play file",
                    cx,
                    move |s, _| s.fetch_streams(meta_local.clone(), local_vid.clone()),
                ));
            } else {
                empty = empty.child(components::surface_pill_btn(
                    "details-install-addons",
                    Some(icons::ADDONS),
                    "Install Addons",
                    cx,
                    |s, _| s.navigate(Page::Addons),
                ));
            }

            body = body.child(empty);
        } else {
            let filtered: Vec<(usize, &Stream)> = self
                .screen
                .sources
                .iter()
                .filter(|(provider, stream)| {
                    self.screen
                        .details_addon_filter
                        .is_none_or(|wanted| *provider == wanted)
                        && (!self.screen.torbox_only || stream.is_torbox())
                })
                .map(|(p, s)| (*p, s))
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
                        .child(components::surface_pill_btn(
                            "details-clear-stream-filters",
                            None,
                            "Show all streams",
                            cx,
                            |s, _| {
                                s.screen.details_addon_filter = None;
                                s.screen.torbox_only = false;
                            },
                        )),
                );
            } else {
                let total_filtered = filtered.len();
                let shown = &filtered[..total_filtered.min(self.screen.limit)];
                let active_vid = if self.screen.video.is_empty() {
                    meta.video_id().to_owned()
                } else {
                    self.screen.video.clone()
                };
                let last_used_idx = self
                    .data
                    .history
                    .iter()
                    .find(|e| e.video_id == active_vid && e.last_stream.is_some())
                    .and_then(|e| e.last_stream.as_ref())
                    .and_then(|saved| saved.find_match_index(shown, &self.data.addons));
                let top_direct_url = filtered
                    .iter()
                    .find(|(_, s)| !s.external)
                    .map(|(_, s)| s.url.clone());

                let mut group_order: Vec<usize> = Vec::new();
                for (provider, _) in shown {
                    if !group_order.contains(provider) {
                        group_order.push(*provider);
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

                    for (shown_idx, (_, stream)) in shown
                        .iter()
                        .enumerate()
                        .filter(|(_, (p, _))| *p == provider)
                    {
                        let idx = row_idx;
                        row_idx += 1;

                        let is_last_used = last_used_idx == Some(shown_idx);
                        let is_torbox = stream.is_torbox();
                        let is_external = stream.external;
                        let stream_owned = (*stream).clone();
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
                                    d.border_b_1().border_color(ca(BORDER_SUBTLE))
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
                                        .flex()
                                        .flex_col()
                                        .gap(sp(4.))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(sp(6.))
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(ca(FG_PRIMARY))
                                                        .child(stream.name.clone()),
                                                )
                                                .when(is_last_used, |d| {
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
                                            div().text_xs().text_color(ca(FG_SECONDARY)).child(line)
                                        })),
                                )
                                .child(
                                    div()
                                        .size(sp(38.))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(c(ACTION)))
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
                                    if stream_owned.external {
                                        cx.open_url(stream_owned.url.as_str());
                                    } else {
                                        s.select_stream(provider, stream_owned.clone());
                                        cx.notify();
                                    }
                                })),
                        );
                    }
                }

                // Show more streams button
                if total_filtered > self.screen.limit {
                    let left = total_filtered - self.screen.limit;
                    body = body.child(div().pt(sp(8.)).flex().justify_center().child(
                        components::surface_pill_btn(
                            "details-show-more-streams",
                            None,
                            format!("Show more streams ({left} left)"),
                            cx,
                            |s, _| {
                                s.screen.limit += 40;
                            },
                        ),
                    ));
                }

                // Cast via Stremio Service footer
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
                                    .gap(sp(8.))
                                    .child(icons::icon(icons::CAST, 15., cha(FG_SECONDARY)))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ca(FG_SECONDARY))
                                            .child("Cast via Stremio Service"),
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
                                    .cursor_pointer()
                                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                    .child("Find Cast Devices")
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        let g = s.generation;
                                        s.task(move || Message::Devices(g, server::devices()));
                                        cx.notify();
                                    })),
                            ),
                    );

                if !self.screen.devices.is_empty()
                    && let Some(cast_url) = top_direct_url
                {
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
                                    let g = s.generation;
                                    let d = dev_owned.clone();
                                    let u = url_owned.clone();
                                    s.task(move || Message::Cast(g, server::cast(&d, &u)));
                                    cx.notify();
                                })),
                        );
                    }
                    cast_footer = cast_footer.child(device_pills);
                }

                body = body.child(cast_footer);
            }
        }

        // Subtle warning captions for any stream/subtitle errors
        if !self.screen.errors.is_empty() {
            body = body.child(
                div()
                    .mt(sp(8.))
                    .px(sp(12.))
                    .py(sp(8.))
                    .rounded(sp(10.))
                    .bg(ca(WARNING_SOFT))
                    .flex()
                    .flex_col()
                    .gap(sp(4.))
                    .children(self.screen.errors.iter().map(|err| {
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
                    })),
            );
        }

        div()
            .w(sp(420.))
            .flex_shrink_0()
            .h_full()
            .rounded(sp(24.))
            .bg(ca(OVERLAY_PANEL))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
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
                38.,
                icons::CHEVRON_BACK,
                16.,
                false,
                cx,
                move |s, _| {
                    s.screen.season = prev;
                    s.dropdown = Dropdown::None;
                },
            )
            .into_any_element()
        } else {
            div()
                .size(sp(38.))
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
                38.,
                icons::CHEVRON_FORWARD,
                16.,
                false,
                cx,
                move |s, _| {
                    s.screen.season = next;
                    s.dropdown = Dropdown::None;
                },
            )
            .into_any_element()
        } else {
            div()
                .size(sp(38.))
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

        let season_dd_open = self.dropdown == Dropdown::DetailsSeason;
        let season_dd_menu = season_dd_open.then(|| {
            let list = div()
                .id("details-season-dd-list")
                .max_h(sp(280.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(sp(2.))
                .children(seasons.iter().enumerate().map(|(i, &sec)| {
                    components::dropdown_option(
                        ("season-opt", i),
                        season_label(sec),
                        sec == current_season,
                        cx,
                        move |s, _| {
                            s.screen.season = sec;
                        },
                    )
                }));
            deferred(components::dropdown_panel(290.).child(list))
        });

        let season_picker = components::row()
            .w_full()
            .justify_between()
            .gap(sp(8.))
            .child(prev_btn)
            .child(
                div()
                    .relative()
                    .child(components::dropdown_trigger(
                        "details-season-dd",
                        season_label(current_season),
                        290.,
                        season_dd_open,
                        Dropdown::DetailsSeason,
                        cx,
                    ))
                    .children(season_dd_menu),
            )
            .child(next_btn);

        // Episode search input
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
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(icons::icon(icons::SEARCH, 15., cha(FG_SECONDARY)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(if has_search {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_TERTIARY)
                    })
                    .child(if has_search {
                        search_text
                    } else {
                        "Search episodes…".into()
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
                        })),
                )
            })
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.dropdown = Dropdown::None;
                s.active_input = ActiveInput::EpisodeSearch;
                cx.notify();
            }));

        // Episode notifications toggle row
        let notif_row = div()
            .flex()
            .items_center()
            .justify_between()
            .px(sp(6.))
            .gap(sp(8.))
            .child(
                components::row()
                    .gap(sp(8.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_SECONDARY))
                            .child("Episode Notifications"),
                    )
                    .child(components::not_implemented_badge()),
            )
            .child(components::toggle_switch(
                "details-ep-notifs",
                false,
                cx,
                |s, _| {
                    s.show_not_implemented(
                        "Episode Notifications",
                        "New-episode alerts require Stremio account notifications and are not yet implemented.",
                    );
                },
            ));

        let header = div()
            .p(sp(16.))
            .pb(sp(10.))
            .flex()
            .flex_col()
            .gap(sp(10.))
            .child(season_picker)
            .child(search_box)
            .child(notif_row);

        // Panel Body
        let mut body = div()
            .id(("details-episodes", self.generation))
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
            let blur_unwatched = self.data.blur_unwatched;

            let episodes: Vec<Video> = meta
                .videos
                .iter()
                .filter(|v| {
                    v.season == current_season
                        && (query.is_empty()
                            || v.title.to_lowercase().contains(&query)
                            || v.released
                                .as_deref()
                                .is_some_and(|r| r.to_lowercase().contains(&query)))
                })
                .cloned()
                .collect();

            if episodes.is_empty() {
                body = body.child(
                    div()
                        .py(sp(40.))
                        .flex()
                        .justify_center()
                        .child(components::caption("No episodes found.")),
                );
            } else {
                for (idx, ep) in episodes.into_iter().enumerate() {
                    let watched = self.is_watched(&ep.id);
                    let progress = self
                        .data
                        .history
                        .iter()
                        .find(|e| {
                            e.video_id == ep.id
                                && !e.watched
                                && e.duration > 0.0
                                && e.position > 0.0
                        })
                        .map(|e| (e.position / e.duration) as f32);

                    let date_str = ep
                        .released
                        .as_deref()
                        .map(|r| r.chars().take(10).collect::<String>())
                        .filter(|s| !s.is_empty());
                    let upcoming = date_str
                        .as_deref()
                        .is_some_and(|d| d.len() == 10 && d > today.as_str());
                    let date_display = date_str.unwrap_or_else(|| "TBA".into());

                    let thumb_img = if ep.thumbnail.is_some() {
                        self.art_cover(ep.thumbnail.as_ref())
                    } else {
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(c(CARD_BG))
                            .child(icons::icon(icons::TV, 22., cha(FG_MUTED)))
                    };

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
                                .bg(ca(0x0b0b0be6))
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
                        thumb = thumb.child(
                            div()
                                .absolute()
                                .top(sp(6.))
                                .right(sp(6.))
                                .size(sp(20.))
                                .rounded_full()
                                .bg(c(NOTICE))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icons::icon(icons::CHECK, 11., ch(NOTICE_FG))),
                        );
                    }

                    if let Some(pct) = progress {
                        thumb = thumb.child(
                            div()
                                .absolute()
                                .left(sp(6.))
                                .right(sp(6.))
                                .bottom(sp(6.))
                                .h(sp(3.))
                                .rounded_full()
                                .bg(ca(0xffffff4d))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(pct.clamp(0.03, 1.0)))
                                        .bg(ca(FG_PRIMARY)),
                                ),
                        );
                    }

                    let meta_ep = meta.clone();
                    let ep_id = ep.id.clone();
                    let meta_ep_watch = meta.clone();
                    let ep_id_watch = ep.id.clone();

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
                                    ca(FG_TERTIARY)
                                } else {
                                    ca(FG_PRIMARY)
                                })
                                .child(format!("{}. {}", ep.episode, ep.title)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(sp(8.))
                                .child(
                                    components::row()
                                        .gap(sp(8.))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(ca(FG_TERTIARY))
                                                .child(date_display),
                                        )
                                        .when(upcoming, |d| {
                                            d.child(
                                                div()
                                                    .px(sp(6.))
                                                    .py(sp(1.))
                                                    .rounded_full()
                                                    .bg(ca(ACTION_SOFT))
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(ACTION))
                                                    .child("UPCOMING"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .id(("ep-watch", idx))
                                        .size(sp(26.))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                        .child(icons::icon(
                                            icons::EYE,
                                            14.,
                                            if watched {
                                                ch(NOTICE)
                                            } else {
                                                cha(FG_TERTIARY)
                                            },
                                        ))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.toggle_watched(
                                                (*meta_ep_watch).clone(),
                                                ep_id_watch.clone(),
                                            );
                                            cx.notify();
                                        })),
                                ),
                        );

                    body = body.child(
                        div()
                            .id(("ep-row", idx))
                            .w_full()
                            .p(sp(10.))
                            .rounded(sp(12.))
                            .flex()
                            .items_center()
                            .gap(sp(12.))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(thumb)
                            .child(info_col)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.fetch_streams(meta_ep.clone(), ep_id.clone());
                                cx.notify();
                            })),
                    );
                }
            }
        }

        div()
            .w(sp(420.))
            .flex_shrink_0()
            .h_full()
            .rounded(sp(24.))
            .bg(ca(OVERLAY_PANEL))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(body)
    }
}
