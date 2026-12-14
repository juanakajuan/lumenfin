use crate::{
    Dropdown, Session,
    addon::Meta,
    store::Entry,
    ui::{icons, theme::*},
};
use gpui::{prelude::*, *};

pub fn row() -> Div {
    div().flex().items_center().gap(sp(8.))
}

pub fn column() -> Div {
    div().flex().flex_col().gap(sp(12.))
}

pub fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .text_color(ca(FG_SECONDARY))
        .child(text.into())
}

pub fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .text_color(ca(FG_TERTIARY))
        .child(text.into())
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_xl()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .child(text.into())
}

pub fn clock(seconds: f64) -> String {
    let secs = std::time::Duration::try_from_secs_f64(seconds.max(0.))
        .unwrap_or_default()
        .as_secs();
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

pub fn not_implemented_badge() -> Div {
    div()
        .px(sp(8.))
        .py(sp(3.))
        .rounded_full()
        .bg(ca(WARNING_SOFT))
        .border_1()
        .border_color(ca(0xdc971866))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(WARNING))
        .whitespace_nowrap()
        .child("Not yet implemented")
}

pub fn not_implemented_banner(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> Div {
    row()
        .w_full()
        .p(sp(16.))
        .gap(sp(14.))
        .rounded(sp(12.))
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .child(icons::icon(icons::WARNING, 20., ch(WARNING)))
        .child(
            column()
                .flex_1()
                .min_w_0()
                .gap(sp(4.))
                .child(
                    row()
                        .gap(sp(10.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(title.into()),
                        )
                        .child(not_implemented_badge()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(ca(FG_SECONDARY))
                        .child(detail.into()),
                ),
        )
}

pub fn imdb_badge(rating: &str) -> Div {
    row()
        .gap(sp(8.))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .child(rating.to_owned()),
        )
        .child(
            div()
                .px(sp(6.))
                .py(sp(2.))
                .rounded(sp(4.))
                .bg(c(IMDB_GOLD))
                .text_xs()
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(c(PURE_BLACK))
                .child("IMDb"),
        )
}

pub fn keycap(text: impl Into<SharedString>) -> Div {
    div()
        .h(sp(28.))
        .min_w(sp(28.))
        .px(sp(9.))
        .rounded(sp(6.))
        .bg(ca(SURFACE_HOVER))
        .border_1()
        .border_color(ca(BORDER_MEDIUM))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .child(text.into())
}

pub fn surface_pill_btn(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(40.))
        .px(sp(16.))
        .rounded_full()
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(ca(FG_PRIMARY))
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)));
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_PRIMARY)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn accent_pill_btn(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(48.))
        .px(sp(24.))
        .rounded_full()
        .bg(c(ACCENT))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(10.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .cursor_pointer()
        .hover(|s| s.bg(c(ACCENT_HOVER)));
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 18., cha(FG_PRIMARY)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn action_pill_btn(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(44.))
        .px(sp(20.))
        .rounded_full()
        .bg(c(ACTION))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(ca(FG_PRIMARY))
        .cursor_pointer()
        .hover(|s| s.bg(c(ACTION_HOVER)));
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_PRIMARY)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn circle_icon_btn(
    id: impl Into<ElementId>,
    diameter: f32,
    icon_bytes: &'static [u8],
    icon_size: f32,
    active: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(sp(diameter))
        .rounded_full()
        .bg(if active {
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
            icon_bytes,
            icon_size,
            if active { ch(ACCENT) } else { cha(FG_PRIMARY) },
        ))
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn chip_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(38.))
        .px(sp(18.))
        .rounded_full()
        .bg(if active { c(ACCENT) } else { ca(TRANSPARENT) })
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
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
                s.bg(ca(SURFACE)).text_color(ca(FG_PRIMARY))
            }
        })
        .child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(sp(46.))
        .h(sp(26.))
        .p(sp(3.))
        .rounded_full()
        .bg(if checked {
            c(ACTION)
        } else {
            ca(SURFACE_STRONG)
        })
        .flex()
        .items_center()
        .when(checked, |d| d.justify_end())
        .cursor_pointer()
        .child(div().size(sp(20.)).rounded_full().bg(ca(FG_PRIMARY)))
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn dropdown_trigger(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    width: f32,
    open: bool,
    target: Dropdown,
    cx: &Context<Session>,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(sp(width))
        .h(sp(42.))
        .px(sp(16.))
        .rounded_full()
        .bg(if open { ca(SURFACE_HOVER) } else { ca(SURFACE) })
        .border_1()
        .border_color(if open {
            ca(BORDER_MEDIUM)
        } else {
            ca(BORDER_SUBTLE)
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(sp(8.))
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_PRIMARY))
                .child(label.into()),
        )
        .child(icons::icon(icons::CARET_DOWN, 16., cha(FG_SECONDARY)))
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            if s.dropdown == target {
                s.dropdown = Dropdown::None;
            } else {
                s.dropdown = target.clone();
            }
            cx.notify();
        }))
}

pub fn dropdown_option(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(40.))
        .px(sp(14.))
        .rounded(sp(8.))
        .flex()
        .items_center()
        .justify_between()
        .gap(sp(10.))
        .text_sm()
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(if selected {
            ca(FG_PRIMARY)
        } else {
            ca(FG_SECONDARY)
        })
        .bg(if selected {
            ca(SURFACE)
        } else {
            ca(TRANSPARENT)
        })
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
        .when(selected, |d| {
            d.child(div().size(sp(8.)).rounded_full().bg(c(ACTION)))
        })
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.dropdown = Dropdown::None;
            action(s, cx);
            cx.notify();
        }))
}

pub fn dropdown_panel(width: f32) -> Div {
    div()
        .absolute()
        .top(sp(48.))
        .left_0()
        .w(sp(width))
        .max_h(sp(300.))
        .overflow_hidden()
        .p(sp(6.))
        .rounded(sp(12.))
        .bg(c(MODAL_BG))
        .border_1()
        .border_color(ca(BORDER_MEDIUM))
        .shadow_lg()
}

pub type SessionAction = Box<dyn Fn(&mut Session, &mut Context<Session>) + 'static>;

pub struct CardOptions {
    pub width: f32,
    pub landscape: bool,
    pub selected: bool,
    pub progress: Option<f32>,
    pub watched: bool,
    pub show_dismiss: bool,
    pub show_play_overlay: bool,
}

impl Default for CardOptions {
    fn default() -> Self {
        Self {
            width: 162.,
            landscape: false,
            selected: false,
            progress: None,
            watched: false,
            show_dismiss: false,
            show_play_overlay: false,
        }
    }
}

impl Session {
    pub fn art_cover(&mut self, url: Option<&String>) -> Div {
        let mut node = div().size_full().bg(c(CARD_BG)).overflow_hidden();
        if let Some(url) = url {
            if !self.art.contains_key(url) {
                self.art.insert(url.clone(), None);
                let _ = self.art_tx.try_send(url.clone());
            }
            if let Some(Some(image)) = self.art.get(url) {
                node = node.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover));
            }
        }
        node
    }

    pub fn art_contain(&mut self, url: Option<&String>) -> Div {
        let mut node = div().size_full().overflow_hidden();
        if let Some(url) = url {
            if !self.art.contains_key(url) {
                self.art.insert(url.clone(), None);
                let _ = self.art_tx.try_send(url.clone());
            }
            if let Some(Some(image)) = self.art.get(url) {
                node = node.child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                );
            }
        }
        node
    }

    pub fn is_in_library(&self, m: &Meta) -> bool {
        self.data
            .library
            .iter()
            .any(|v| v.id == m.id && v.kind == m.kind)
    }

    pub fn is_watched(&self, video_id: &str) -> bool {
        self.data
            .history
            .iter()
            .any(|e| e.video_id == video_id && e.watched)
    }

    pub fn toggle_library(&mut self, meta: Meta) {
        if self.is_in_library(&meta) {
            self.data
                .library
                .retain(|v| v.kind != meta.kind || v.id != meta.id);
            self.show_toast("Removed from Library.");
        } else {
            self.data.library.insert(0, meta);
            self.show_toast("Added to Library.");
        }
        self.save();
    }

    pub fn toggle_watched(&mut self, meta: Meta, video_id: String) {
        if self.is_watched(&video_id) {
            self.data.history.retain(|e| e.video_id != video_id);
            self.show_toast("Marked as unwatched.");
        } else {
            self.data.record(Entry {
                meta,
                video_id,
                position: 0.,
                duration: 0.,
                watched: true,
                last_stream: None,
            });
            self.show_toast("Marked as watched.");
        }
        self.save();
    }

    pub fn poster_card(
        &mut self,
        id: impl Into<ElementId>,
        meta: Meta,
        opts: CardOptions,
        cx: &Context<Self>,
        on_click: impl Fn(&mut Session, &mut Context<Self>) + 'static,
        on_dismiss: Option<SessionAction>,
    ) -> Stateful<Div> {
        let height = if opts.landscape {
            opts.width * 0.5625
        } else {
            opts.width * 1.464
        };
        let art_url = if opts.landscape {
            meta.background.as_ref().or(meta.poster.as_ref())
        } else {
            meta.poster.as_ref().or(meta.background.as_ref())
        };
        let mut poster = div()
            .relative()
            .w(sp(opts.width))
            .h(sp(height))
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .border_2()
            .border_color(if opts.selected {
                ca(BORDER_ACTIVE)
            } else {
                ca(TRANSPARENT)
            })
            .hover(|s| s.border_color(ca(BORDER_ACTIVE)))
            .child(self.art_cover(art_url));

        if opts.watched {
            poster = poster.child(
                div()
                    .absolute()
                    .top(sp(8.))
                    .left(sp(8.))
                    .size(sp(24.))
                    .rounded_full()
                    .bg(c(NOTICE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::CHECK, 13., ch(NOTICE_FG))),
            );
        }

        if opts.show_dismiss
            && let Some(dismiss_fn) = on_dismiss
        {
            poster = poster.child(
                div()
                    .id(SharedString::from(format!("dismiss-{}", meta.id)))
                    .absolute()
                    .top(sp(8.))
                    .right(sp(8.))
                    .size(sp(26.))
                    .rounded_full()
                    .bg(ca(0x0b0b0bb8))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(c(DANGER)))
                    .child(icons::icon(icons::CLOSE, 13., cha(FG_PRIMARY)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        dismiss_fn(s, cx);
                        cx.notify();
                    })),
            );
        }

        if opts.show_play_overlay {
            poster = poster.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(sp(48.))
                            .rounded_full()
                            .bg(ca(0x0b0b0b88))
                            .border_2()
                            .border_color(ca(FG_PRIMARY))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(c(ACTION)).border_color(c(ACTION)))
                            .child(icons::icon(icons::PLAY, 22., cha(FG_PRIMARY))),
                    ),
            );
        }

        if let Some(progress) = opts.progress {
            let pct = progress.clamp(0.02, 1.0);
            poster = poster.child(
                div()
                    .absolute()
                    .left(sp(10.))
                    .right(sp(10.))
                    .bottom(sp(10.))
                    .h(sp(5.))
                    .rounded_full()
                    .bg(ca(0xffffff4d))
                    .overflow_hidden()
                    .child(div().h_full().w(relative(pct)).bg(ca(FG_PRIMARY))),
            );
        }

        div()
            .id(id)
            .w(sp(opts.width))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(sp(8.))
            .cursor_pointer()
            .child(poster)
            .child(
                div()
                    .w_full()
                    .h(sp(38.))
                    .px(sp(4.))
                    .flex()
                    .items_start()
                    .justify_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .line_clamp(2)
                            .child(meta.name),
                    ),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                on_click(s, cx);
                cx.notify();
            }))
    }
}
