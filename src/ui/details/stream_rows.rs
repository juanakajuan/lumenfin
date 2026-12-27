use crate::{
    Session,
    addon::Stream,
    ui::{
        components::{self, TooltipExt},
        icons,
        theme::*,
    },
};
use gpui::{prelude::*, *};

pub(super) fn render_torbox_filter_pills(
    tb_only: bool,
    total_sources: usize,
    torbox_count: usize,
    cx: &Context<Session>,
) -> Div {
    let pill =
        |id: &'static str, label: String, active: bool, next_value: bool, tip: &'static str| {
            div()
                .id(id)
                .h(sp(30.))
                .px(sp(14.))
                .rounded_full()
                .bg(if active { c(ACCENT) } else { ca(SURFACE) })
                .flex()
                .items_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if active {
                    ca(FG_PRIMARY)
                } else {
                    ca(FG_SECONDARY)
                })
                .cursor_pointer()
                .hover(move |s| {
                    if active {
                        s.bg(c(ACCENT_HOVER))
                    } else {
                        s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                    }
                })
                .child(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.screen.torbox_only = next_value;
                    cx.notify();
                }))
                .tip(tip)
        };

    components::row()
        .w_full()
        .justify_between()
        .gap(sp(8.))
        .child(
            components::row()
                .gap(sp(8.))
                .child(pill(
                    "details-filter-all",
                    format!("All ({total_sources})"),
                    !tb_only,
                    false,
                    "Show streams from all providers",
                ))
                .child(pill(
                    "details-filter-torbox",
                    format!("TorBox ({torbox_count})"),
                    tb_only,
                    true,
                    "Show only TorBox cached streams",
                )),
        )
}

pub(super) fn render_stream_skeleton() -> Div {
    let bar = |w: f32, h: f32, bg: RgbaToken| div().w(sp(w)).h(sp(h)).rounded_full().bg(ca(bg));
    components::row()
        .w_full()
        .p(sp(14.))
        .rounded(sp(12.))
        .bg(ca(SURFACE))
        .justify_between()
        .gap(sp(14.))
        .child(
            components::column()
                .flex_1()
                .min_w_0()
                .gap(sp(8.))
                .child(bar(150., 13., SURFACE_STRONG))
                .child(bar(230., 10., SURFACE_HOVER))
                .child(bar(180., 10., SURFACE_HOVER)),
        )
        .child(
            div()
                .size(sp(38.))
                .flex_shrink_0()
                .rounded_full()
                .bg(ca(SURFACE_HOVER)),
        )
}

pub(super) fn render_filtered_empty_state(cx: &Context<Session>) -> Div {
    components::column()
        .py(sp(36.))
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
        )
}

fn stream_pill_badge(
    label: &'static str,
    bg: Rgba,
    fg: Hsla,
    weight: FontWeight,
    icon_bytes: Option<&'static [u8]>,
) -> Div {
    div()
        .px(sp(6.5))
        .py(sp(2.))
        .rounded_full()
        .bg(bg)
        .flex()
        .items_center()
        .gap(sp(4.))
        .whitespace_nowrap()
        .flex_shrink_0()
        .when_some(icon_bytes, |d, ic| d.child(icons::icon(ic, 10., fg)))
        .child(
            div()
                .text_xs()
                .font_weight(weight)
                .text_color(fg)
                .child(label),
        )
}

pub(super) fn render_stream_row(
    idx: usize,
    source_idx: usize,
    stream: &Stream,
    is_last_used: bool,
    is_watched: bool,
    cx: &Context<Session>,
) -> Stateful<Div> {
    let is_torbox = stream.is_torbox();
    let is_external = stream.is_external();
    let desc_lines: Vec<String> = stream
        .description
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();

    div()
        .id(("stream-row", idx))
        .w_full()
        .p(sp(14.))
        .rounded(sp(12.))
        .when(is_last_used, |d| {
            d.bg(ca(ACCENT_SOFT)).border_1().border_color(c(ACCENT))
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
            components::column()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .gap(sp(4.))
                .child(
                    components::row()
                        .w_full()
                        .min_w_0()
                        .flex_wrap()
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
                            d.child(stream_pill_badge(
                                "Watched",
                                c(ACTION),
                                ch(PURE_BLACK),
                                FontWeight::BOLD,
                                Some(icons::CHECK),
                            ))
                        })
                        .when(is_last_used && !is_watched, |d| {
                            d.child(stream_pill_badge(
                                "Last used",
                                ca(SURFACE_STRONG),
                                cha(FG_PRIMARY),
                                FontWeight::BOLD,
                                None,
                            ))
                        })
                        .when(is_torbox, |d| {
                            d.child(stream_pill_badge(
                                "TorBox",
                                ca(ACCENT_SOFT),
                                ch(ACCENT),
                                FontWeight::SEMIBOLD,
                                None,
                            ))
                        })
                        .when(is_external, |d| {
                            d.child(stream_pill_badge(
                                "External",
                                ca(SURFACE_HOVER),
                                cha(FG_TERTIARY),
                                FontWeight::MEDIUM,
                                None,
                            ))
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
                .id(("stream-row-play", idx))
                .size(sp(38.))
                .flex_shrink_0()
                .rounded_full()
                .bg(ca(SURFACE_STRONG))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(c(ACCENT)).border_color(c(ACCENT)))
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
            if let Some((prov, stream)) = s.screen.sources.get(source_idx).cloned() {
                if let Some(ext_url) = stream.external_url() {
                    cx.open_url(ext_url.as_str());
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
        })
}
