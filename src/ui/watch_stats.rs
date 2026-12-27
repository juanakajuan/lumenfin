use crate::{
    Page, Session,
    store::{TitleStats, WatchSort},
    ui::{components::*, discover_library::kind_label, icons, theme::*},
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
    parts.join(", ")
}

pub(super) fn detail_summary(stats: &TitleStats) -> String {
    let mut parts = vec![history_summary(stats)];
    if let Some(runs) = stats.series_runs.filter(|&n| n > 0) {
        parts.push(count(u64::from(runs), "full run"));
    }
    if stats.time_ms > 0 {
        parts.push(format!("{} watched", watch_time(stats.time_ms)));
    }
    parts.join(", ")
}

fn breakdown<S: AsRef<str>>(title: &'static str, values: &[(S, u64)], max: u64) -> Div {
    let bars = values
        .iter()
        .filter(|(_, time)| *time > 0)
        .map(|(label, time)| {
            let ratio = time.to_f32().unwrap_or_default() / max.max(1).to_f32().unwrap_or(1.);
            row()
                .gap(sp(14.))
                .child(
                    caption(label.as_ref().to_owned())
                        .truncate()
                        .flex_shrink_0()
                        .w(sp(96.)),
                )
                .child(
                    div()
                        .flex_1()
                        .h(sp(8.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(ca(SURFACE))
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
                        .flex_shrink_0()
                        .w(sp(72.))
                        .text_right()
                        .child(watch_time(*time)),
                )
        });
    column()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .children(bars)
}

impl Session {
    pub(super) fn render_watch_stats(&mut self, width: f32, cx: &Context<Self>) -> Div {
        self.hydrate_watched_meta_if_needed();
        let sort = self.screen.watch_sort;
        let stats = self.cached_watch_stats(sort);
        let mut body = column()
            .w_full()
            .gap(sp(32.))
            .pt(sp(12.))
            .pb(sp(60.))
            .child(page_title("Watch Stats"));
        if stats.titles.is_empty() {
            return body.child(empty_state(
                "No watch history yet",
                "Start a movie or episode to see your stats here.",
                [
                    accent_pill_btn("stats-discover", None, "Open Discover", cx, |s, _| {
                        s.navigate(Page::Discover)
                    })
                    .into_any_element(),
                ],
            ));
        }
        let summary = column()
            .gap(sp(4.))
            .child(
                div()
                    .text_lg()
                    .text_color(ca(FG_PRIMARY))
                    .child(format!(
                        "{} watched across {} and {}.",
                        watch_time(stats.total_ms),
                        count(stats.movies, "finished movie"),
                        count(stats.episodes, "episode"),
                    )),
            )
            .child(caption(format!(
                "{} this month, {} this year. Rewatches and unfinished titles count toward the total; older history counts only its latest play by month and year.",
                watch_time(stats.periods.month_ms),
                watch_time(stats.periods.year_ms),
            )).max_w(sp(640.)));
        let charts = div()
            .flex()
            .gap(sp(48.))
            .when(width < 760., |d| d.flex_col().gap(sp(28.)))
            .child(breakdown("Time by type", &stats.kinds, stats.total_ms))
            .when(!stats.genres.is_empty(), |d| {
                d.child(breakdown("Top genres", &stats.genres, stats.total_ms))
            });
        let controls = row().gap(sp(4.)).flex_wrap().children(
            [
                (WatchSort::MostRewatched, "Most rewatched"),
                (WatchSort::MostTimeWatched, "Most time"),
            ]
            .into_iter()
            .enumerate()
            .map(|(idx, (order, label))| {
                filter_chip(
                    ("watch-sort", idx),
                    label,
                    None,
                    sort == order,
                    cx,
                    move |s, _| s.screen.watch_sort = order,
                )
            }),
        );
        body = body.child(summary).child(charts).child(
            row()
                .flex_wrap()
                .gap(sp(16.))
                .child(heading("Watch history"))
                .child(controls),
        );
        let mut history = column().gap(sp(4.));
        let mut missing_art = Vec::new();
        for (idx, (meta, title)) in stats.titles.iter().take(self.screen.limit).enumerate() {
            let candidates = [meta.poster.as_ref(), meta.background.as_ref()];
            if let Some(url) = self.next_art_to_request_in(&candidates, crate::ArtBucket::Poster) {
                missing_art.push(url.to_owned());
            }
            let art = art_cover_rounded_chain_loaded_in(
                self,
                &candidates,
                crate::ArtBucket::Poster,
                6.,
                Some((icons::PLAY, 16.)),
            );
            let target = meta.clone();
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
                        .py(sp(8.))
                        .rounded(sp(12.))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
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
                                        "{} · {}",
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
            self.request_art_in(&url, crate::ArtBucket::Poster);
        }
        div().size_full().px(sp(28.)).child(
            div()
                .id("watch-stats-scroll")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(self.smooth_scroll.tracked(&self.screen.page_scroll))
                .child(body.child(history)),
        )
    }
}
