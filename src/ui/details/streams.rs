use super::{
    stream_rows::{
        render_filtered_empty_state, render_stream_row, render_stream_skeleton,
        render_torbox_filter_pills,
    },
    streams_model::{StreamPanelInput, StreamPanelModel},
};
use crate::{
    Dropdown, Page, Session,
    addon::{Meta, StreamSource, Video},
    ui::{
        components::{self, TooltipExt},
        icons,
        theme::*,
    },
};
use gpui::{prelude::*, *};
use std::sync::Arc;

struct StreamsHeaderCtx<'a> {
    meta: Arc<Meta>,
    active_episode: Option<&'a Video>,
    is_series: bool,
    active_vid: &'a str,
    is_watched: bool,
}

impl Session {
    pub(super) fn render_details_streams_panel(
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
        let model = StreamPanelModel::build(StreamPanelInput {
            sources: &self.screen.sources,
            addon_filter: self.screen.details_addon_filter,
            torbox_only: self.screen.torbox_only,
            limit: self.screen.limit,
            meta_kind: &meta.kind,
            active_vid: &active_vid,
            history: &self.data.history,
            addons: &self.data.addons,
        });
        let is_watched = self
            .data
            .episode_watch_state(&meta.kind, &active_vid)
            .is_watched();

        let header = self.render_streams_header(
            StreamsHeaderCtx {
                meta: meta.clone(),
                active_episode,
                is_series,
                active_vid: &active_vid,
                is_watched,
            },
            &model,
            cx,
        );
        let body = self.render_streams_body(meta, active_vid, is_watched, &model, cx);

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

    fn render_streams_header(
        &self,
        ctx: StreamsHeaderCtx<'_>,
        model: &StreamPanelModel<'_>,
        cx: &Context<Self>,
    ) -> Div {
        let meta_watch = ctx.meta.clone();
        let active_vid_watch = ctx.active_vid.to_owned();
        let is_watched = ctx.is_watched;
        let watched_btn = div()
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
            });

        let panel_heading = if ctx.is_series {
            ctx.active_episode
                .map(|ep| format!("S{:02}E{:02} · {}", ep.season, ep.episode, ep.title))
                .unwrap_or_else(|| ctx.meta.name.clone())
        } else {
            "Streams".into()
        };

        let mut header = components::column()
            .p(sp(18.))
            .pb(sp(10.))
            .gap(sp(10.))
            .child(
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
                                    tooltip: "Close streams".into(),
                                },
                                cx,
                                |s, _| s.clear_episode_streams(),
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(panel_heading),
                            ),
                    )
                    .child(watched_btn),
            );

        if model.providers.len() > 1 {
            header = header.child(self.render_streams_addon_filter(&model.providers, cx));
        }

        if (model.torbox_count > 0 && model.total_addon_sources > 1) || self.screen.torbox_only {
            header = header.child(render_torbox_filter_pills(
                self.screen.torbox_only,
                model.total_addon_sources,
                model.torbox_count,
                cx,
            ));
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

        header
    }

    fn render_streams_addon_filter(&self, providers: &[usize], cx: &Context<Self>) -> Div {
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
            let mut list =
                components::column()
                    .w_full()
                    .gap(sp(2.))
                    .child(components::dropdown_option(
                        "addon-opt-all",
                        "All Addons",
                        selected_filter.is_none(),
                        cx,
                        |s, _| s.screen.details_addon_filter = None,
                    ));
            for (i, (provider_idx, name)) in provider_names.into_iter().enumerate() {
                list = list.child(components::dropdown_option(
                    ("addon-opt", i),
                    name,
                    selected_filter == Some(provider_idx),
                    cx,
                    move |s, _| s.screen.details_addon_filter = Some(provider_idx),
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
            .children(dd_menu)
    }

    fn render_streams_body(
        &self,
        meta: Arc<Meta>,
        active_vid: String,
        is_watched: bool,
        model: &StreamPanelModel<'_>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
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
                body = body.child(render_stream_skeleton());
            }
        } else if self.screen.sources.is_empty() {
            body = body.child(self.render_streams_empty_state(meta.clone(), &active_vid, cx));
        } else if model.filtered.is_empty() {
            body = body.child(render_filtered_empty_state(cx));
        } else {
            let shown = model.shown();
            let mut row_idx = 0usize;
            for &provider in &model.group_order {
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
                    body = body.child(render_stream_row(
                        idx,
                        source_idx,
                        stream,
                        model.last_used_idx == Some(shown_idx),
                        is_watched,
                        cx,
                    ));
                }
            }

            if model.filtered.len() > self.screen.limit {
                let left = model.filtered.len() - self.screen.limit;
                body = body.child(
                    div().pt(sp(8.)).flex().justify_center().child(
                        components::surface_pill_btn(
                            "details-show-more-streams",
                            None,
                            format!("Show more streams ({left} left)"),
                            cx,
                            |s, _| s.screen.limit += 40,
                        )
                        .tip("Show more available streams"),
                    ),
                );
            }

            if let Some((cast_url, cast_stream_name)) = &model.top_direct {
                body = body.child(self.render_streams_cast_footer(
                    cast_url.clone(),
                    cast_stream_name,
                    cx,
                ));
            }
        }

        if !self.screen.errors.is_empty() {
            body = body.child(self.render_streams_errors_banner(meta, active_vid, cx));
        }

        body
    }

    fn render_streams_empty_state(
        &self,
        meta: Arc<Meta>,
        active_vid: &str,
        cx: &Context<Self>,
    ) -> Div {
        let is_local = meta.local.is_some();
        let has_errors = !self.screen.errors.is_empty();
        let has_stream_addon = self
            .data
            .addons
            .iter()
            .any(|a| a.supports("stream", &meta.kind, active_vid));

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

        let mut empty = components::column()
            .flex_1()
            .py(sp(48.))
            .px(sp(20.))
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
            let vid_retry = active_vid.to_owned();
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
                            move |s, _| s.fetch_streams(meta.clone(), vid_retry.clone()),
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

        empty
    }

    fn render_streams_cast_footer(
        &self,
        cast_url: StreamSource,
        cast_stream_name: &str,
        cx: &Context<Self>,
    ) -> Div {
        let mut cast_footer = components::column()
            .mt(sp(12.))
            .p(sp(12.))
            .rounded(sp(12.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .gap(sp(8.))
            .child(
                components::row()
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
                let source_owned = cast_url.clone();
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
                            let resolved = match &source_owned {
                                StreamSource::Direct(url) => url.clone(),
                                StreamSource::Torrent {
                                    info_hash,
                                    file_idx,
                                    trackers,
                                    file_filters,
                                } => {
                                    if let Some(eng) = s.engine.as_ref() {
                                        eng.url_for_torrent(
                                            info_hash,
                                            *file_idx,
                                            trackers,
                                            file_filters,
                                        )
                                    } else {
                                        let reason =
                                            s.engine_stats.error.clone().unwrap_or_else(|| {
                                                "Built-in streaming engine is still starting."
                                                    .into()
                                            });
                                        s.show_toast(reason);
                                        cx.notify();
                                        return;
                                    }
                                }
                                StreamSource::External(_) => return,
                            };
                            s.cast_to_device(dev_owned.clone(), resolved);
                            cx.notify();
                        }))
                        .tip(format!("Cast top stream to {}", device.name)),
                );
            }
            cast_footer = cast_footer.child(device_pills);
        }

        cast_footer
    }

    fn render_streams_errors_banner(
        &self,
        meta: Arc<Meta>,
        active_vid: String,
        cx: &Context<Self>,
    ) -> Div {
        let show_retry = meta.local.is_none()
            && self.screen.streams_pending == 0
            && !self.screen.sources.is_empty();
        components::column()
            .mt(sp(8.))
            .px(sp(12.))
            .py(sp(10.))
            .rounded(sp(10.))
            .bg(ca(WARNING_SOFT))
            .border_1()
            .border_color(ca(WARNING_BORDER))
            .gap(sp(8.))
            .child(
                components::column()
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
            )
            .when(show_retry, |d| {
                d.child(
                    div().flex().justify_end().child(
                        components::surface_pill_btn(
                            "details-streams-err-retry",
                            Some(icons::REFRESH),
                            "Retry",
                            cx,
                            move |s, _| s.fetch_streams(meta.clone(), active_vid.clone()),
                        )
                        .h(sp(32.))
                        .tip("Retry loading streams"),
                    ),
                )
            })
    }
}
