use crate::{
    ArtTier, Page, Session,
    store::{TitleStats, WatchSort, WatchStats},
    ui::{
        ArtViewportWindow, ArtWindowOverscan, components::*, discover_library::kind_label, icons,
        theme::*,
    },
};
use gpui::{prelude::*, *};
use num_traits::ToPrimitive;

fn watch_time(ms: u64) -> String {
    let minutes = ms / 60_000;
    match minutes {
        0 if ms > 0 => "<1m".into(),
        0..60 => format!("{minutes}m"),
        _ if minutes.is_multiple_of(60) => format!("{}h", minutes / 60),
        _ => format!("{}h {}m", minutes / 60, minutes % 60),
    }
}

fn count(n: u64, noun: &str) -> String {
    match (n, noun) {
        (1, _) => format!("1 {noun}"),
        (_, "rewatch") => format!("{n} rewatches"),
        (_, "episode rewatch") => format!("{n} episode rewatches"),
        _ => format!("{n} {noun}s"),
    }
}

fn history_summary(stats: &TitleStats) -> String {
    let mut parts = Vec::new();
    if stats.completions == 0 {
        parts.push("In progress".to_owned());
    } else if stats.episodic {
        parts.push(count(stats.completions, "episode play"));
        if stats.rewatches > 0 {
            parts.push(count(stats.rewatches, "episode rewatch"));
        }
    } else {
        parts.push(format!("Watched {}×", stats.completions));
        if stats.rewatches > 0 {
            parts.push(count(stats.rewatches, "rewatch"));
        }
    }
    parts.join("  ·  ")
}

pub(super) fn detail_summary(stats: &TitleStats) -> String {
    let mut parts = vec![history_summary(stats)];
    if let Some(runs) = stats.series_runs.filter(|&n| n > 0) {
        parts.push(count(u64::from(runs), "full run"));
    }
    if stats.time_ms > 0 {
        parts.push(format!("{} watched", watch_time(stats.time_ms)));
    }
    parts.join("  ·  ")
}

fn panel() -> Div {
    column()
        .p(sp(18.))
        .rounded(sp(16.))
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
}

fn breakdown(heading: &'static str, values: &[(&str, u64)], max: u64) -> Div {
    let mut panel = panel()
        .flex_1()
        .min_w_0()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(heading));
    if values.is_empty() {
        return panel.child(caption(
            "Genre data will appear as title details become available.",
        ));
    }
    for &(label, time) in values {
        let ratio = time.to_f32().unwrap_or_default() / max.max(1).to_f32().unwrap_or(1.);
        panel = panel.child(
            row()
                .gap(sp(14.))
                .child(caption(label.to_owned()).truncate().w(relative(0.32)))
                .child(
                    div()
                        .flex_1()
                        .h(sp(6.))
                        .rounded_full()
                        .bg(ca(SURFACE_STRONG))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(ca(FG_PRIMARY))
                                .w(relative(ratio)),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .w(sp(84.))
                        .text_right()
                        .child(watch_time(time)),
                ),
        );
    }
    panel
}

impl Session {
    pub(super) fn render_watch_stats(&mut self, width: f32, cx: &Context<Self>) -> Div {
        self.hydrate_watched_meta_if_needed();
        let sort = self.screen.watch_sort;
        let stats = WatchStats::build(&self.data, chrono::Local::now(), sort);
        let mut body = column()
            .w_full()
            .gap(sp(20.))
            .pt(sp(12.))
            .pb(sp(60.))
            .child(
                row()
                    .gap(sp(14.))
                    .child(heading("Watch Stats"))
                    .child(caption(self.data.active_profile().name.clone()).truncate()),
            );
        if stats.titles.is_empty() {
            return body.items_center().child(
                column()
                    .items_center()
                    .pt(sp(72.))
                    .child(icons::icon(icons::NETWORK_STATS, 40., cha(FG_SECONDARY)))
                    .child(heading("No watch history yet"))
                    .child(caption("Start a movie or episode to see your stats here."))
                    .child(surface_pill_btn(
                        "stats-discover",
                        Some(icons::DISCOVER_OUTLINE),
                        "Open Discover",
                        cx,
                        |s, _| s.navigate(Page::Discover),
                    )),
            );
        }
        let mut metrics = row().items_stretch().flex_wrap().gap(sp(12.));
        for (label, value) in [
            ("All time", watch_time(stats.total_ms)),
            ("This month", watch_time(stats.periods.month_ms)),
            ("This year", watch_time(stats.periods.year_ms)),
            ("Movies completed", stats.movies.to_string()),
            ("Episodes watched", stats.episodes.to_string()),
        ] {
            metrics = metrics.child(
                panel()
                    .flex_1()
                    .min_w(sp(if width < 900. {
                        ((width - 84.) / 3.).max(158.)
                    } else {
                        158.
                    }))
                    .gap(sp(6.))
                    .child(caption(label))
                    .child(
                        div()
                            .text_size(sp(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(value),
                    ),
            );
        }
        let charts = div()
            .flex()
            .gap(sp(12.))
            .when(width < 760., |d| d.flex_col())
            .child(breakdown("Time by type", &stats.kinds, stats.total_ms))
            .child(breakdown("Top genres", &stats.genres, stats.total_ms));
        let mut controls = row().gap(sp(4.)).flex_wrap();
        for (idx, (order, label)) in [
            (WatchSort::MostRewatched, "Most Rewatched"),
            (WatchSort::MostTimeWatched, "Most Time Watched"),
        ]
        .into_iter()
        .enumerate()
        {
            controls = controls.child(chip_btn(
                ("watch-sort", idx),
                label,
                sort == order,
                cx,
                move |s, _| s.screen.watch_sort = order,
            ));
        }
        body = body.child(metrics).child(charts)
            .child(caption("Estimates include rewatches and current progress. For older history, only the latest play counts toward month and year totals."))
            .child(row().flex_wrap().justify_between().child(heading("Watch history")).child(controls));
        let shown_count = stats.titles.len().min(self.screen.limit);
        let scale = self.ui_scale_factor();
        let scroll_top = (-f32::from(self.screen.page_scroll.offset().y)).max(0.0);
        let measured_h = f32::from(self.screen.page_scroll.bounds().size.height);
        let viewport_h = if measured_h > 1.0 {
            measured_h
        } else {
            900.0 * scale
        };
        let list_scroll = (scroll_top - 420.0 * scale).max(0.0);
        let art_window = ArtViewportWindow::for_linear(
            shown_count,
            78.0 * scale,
            list_scroll,
            viewport_h,
            ArtWindowOverscan {
                before: 4,
                after: 10,
                keep_extra: 4,
            },
        );
        let mut missing_art = Vec::new();
        for idx in art_window.request_indices() {
            if let Some((meta, _)) = stats.titles.get(idx) {
                let candidates = [meta.poster.as_ref(), meta.background.as_ref()];
                if let Some(url) = self.next_art_to_request(&candidates, ArtTier::Poster) {
                    missing_art.push(url.to_owned());
                }
            }
        }
        let mut history = column().gap(sp(4.));
        for (idx, (meta, title)) in stats.titles.iter().take(self.screen.limit).enumerate() {
            let candidates = [meta.poster.as_ref(), meta.background.as_ref()];
            let art = if art_window.should_paint(idx) {
                art_cover_rounded_chain_loaded(
                    self,
                    &candidates,
                    ArtTier::Poster,
                    6.,
                    Some((icons::PLAY, 16.)),
                )
            } else {
                div().size_full().rounded(sp(6.)).bg(c(CARD_BG))
            };
            let target = (*meta).clone();
            let name = if meta.name.trim().is_empty() {
                &meta.id
            } else {
                &meta.name
            };
            history =
                history.child(
                    row()
                        .id(("watch-history", idx))
                        .gap(sp(14.))
                        .p(sp(10.))
                        .rounded(sp(12.))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(muted((idx + 1).to_string()).w(sp(26.)).text_center())
                        .child(div().w(sp(38.)).h(sp(54.)).flex_shrink_0().child(art))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap(sp(4.))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(name.clone()),
                                )
                                .child(
                                    caption(format!(
                                        "{}  ·  {}",
                                        kind_label(&meta.kind),
                                        history_summary(title)
                                    ))
                                    .truncate(),
                                ),
                        )
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(
                            if title.time_ms > 0 {
                                watch_time(title.time_ms)
                            } else {
                                "—".into()
                            },
                        ))
                        .child(icons::icon(icons::CHEVRON_FORWARD, 14., cha(FG_TERTIARY)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.details(target.clone());
                            cx.notify();
                        })),
                );
        }
        if stats.titles.len() > self.screen.limit {
            history = history.child(surface_pill_btn(
                "stats-more",
                None,
                "Show more",
                cx,
                |s, _| s.screen.limit += 40,
            ));
        }
        for url in missing_art {
            self.request_art(&url, ArtTier::Poster);
        }
        div().size_full().px(sp(28.)).child(
            div()
                .id("watch-stats-scroll")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.screen.page_scroll)
                .child(body.child(history)),
        )
    }
}
