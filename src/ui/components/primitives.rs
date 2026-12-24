use super::{SessionAction, TooltipExt, column, row};
use crate::{
    ActiveInput, Dropdown, Session,
    ui::{icons, theme::*},
};
use gpui::{prelude::*, *};

pub fn status_badge(
    label: impl Into<SharedString>,
    bg: impl IntoRgba,
    border: impl IntoRgba,
    fg: Hsla,
) -> Div {
    div()
        .px(sp(8.))
        .py(sp(3.))
        .rounded_full()
        .bg(ca(bg))
        .border_1()
        .border_color(ca(border))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .flex_shrink_0()
        .child(label.into())
}

pub fn watched_badge() -> Div {
    div()
        .px(sp(7.))
        .py(sp(2.))
        .rounded_full()
        .bg(ca(ACTION_SOFT))
        .border_1()
        .border_color(ca(ACTION_BORDER))
        .flex()
        .items_center()
        .gap(sp(4.))
        .whitespace_nowrap()
        .flex_shrink_0()
        .child(icons::icon(icons::CHECK, 10., ch(ACTION)))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(ACTION))
                .child("Watched"),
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

fn solid_pill_btn(
    id: impl Into<ElementId>,
    bg: RgbToken,
    hover_bg: RgbToken,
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
        .bg(c(bg))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover_bg)));
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_PRIMARY)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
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
        .whitespace_nowrap()
        .flex_shrink_0()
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
    solid_pill_btn(id, ACCENT, ACCENT_HOVER, icon_bytes, label, cx, action)
}

pub fn action_pill_btn(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    solid_pill_btn(id, ACTION, ACTION_HOVER, icon_bytes, label, cx, action)
}

pub fn danger_pill_btn(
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
        .bg(ca(DANGER_SOFT))
        .border_1()
        .border_color(ca(DANGER_BORDER))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(DANGER))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(|s| {
            s.bg(c(DANGER))
                .border_color(c(DANGER))
                .text_color(ca(FG_PRIMARY))
        });
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., ch(DANGER)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn disabled_pill_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(42.))
        .px(sp(18.))
        .rounded_full()
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_MUTED))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_default()
        .child(label.into())
}

pub struct InputFieldProps<'a> {
    pub id: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub value: &'a str,
    pub masked: bool,
    pub target: ActiveInput,
}

pub fn form_input_field(props: InputFieldProps<'_>, focused: bool, cx: &Context<Session>) -> Div {
    let display = if props.value.is_empty() {
        if focused {
            "│".to_owned()
        } else {
            props.placeholder.to_owned()
        }
    } else {
        let shown = if props.masked {
            "•".repeat(props.value.chars().count())
        } else {
            props.value.to_owned()
        };
        if focused {
            format!("{shown}│")
        } else {
            shown
        }
    };
    let target = props.target;
    column()
        .w_full()
        .gap(sp(6.))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_SECONDARY))
                .child(props.label),
        )
        .child(
            div()
                .id(props.id)
                .w_full()
                .h(sp(40.))
                .px(sp(14.))
                .rounded(sp(10.))
                .bg(ca(SURFACE_HOVER))
                .border_1()
                .border_color(if focused {
                    c(ACCENT)
                } else {
                    ca(BORDER_SUBTLE)
                })
                .flex()
                .items_center()
                .cursor_text()
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.active_input = target;
                    s.dropdown = Dropdown::None;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(if props.value.is_empty() {
                            ca(FG_TERTIARY)
                        } else {
                            ca(FG_PRIMARY)
                        })
                        .child(display),
                ),
        )
}

pub struct IconHalf {
    pub id: ElementId,
    pub icon: &'static [u8],
    pub active: bool,
    pub tooltip: SharedString,
    pub action: SessionAction,
}

impl IconHalf {
    pub fn new(
        id: impl Into<ElementId>,
        icon: &'static [u8],
        active: bool,
        tooltip: impl Into<SharedString>,
        action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            active,
            tooltip: tooltip.into(),
            action: Box::new(action),
        }
    }
}

pub fn joined_icon_pill(left: IconHalf, right: IconHalf, cx: &Context<Session>) -> Div {
    let render_half = |item: IconHalf| -> Stateful<Div> {
        let cb = item.action;
        div()
            .id(item.id)
            .relative()
            .w(sp(42.))
            .h(sp(36.))
            .rounded_full()
            .bg(if item.active {
                ca(SURFACE_HOVER)
            } else {
                ca(TRANSPARENT)
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_STRONG)))
            .child(icons::icon(
                item.icon,
                18.,
                if item.active {
                    ch(NOTICE)
                } else {
                    cha(FG_PRIMARY)
                },
            ))
            .when(item.active, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(sp(5.))
                        .right(sp(6.))
                        .size(sp(7.))
                        .rounded_full()
                        .bg(c(NOTICE)),
                )
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                cb(s, cx);
                cx.notify();
            }))
            .tip(item.tooltip)
    };

    div()
        .h(sp(44.))
        .px(sp(4.))
        .rounded_full()
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .gap(sp(2.))
        .flex_shrink_0()
        .child(render_half(left))
        .child(div().w(sp(1.)).h(sp(20.)).bg(ca(BORDER_SUBTLE)))
        .child(render_half(right))
}

pub struct CircleIconButton {
    pub diameter: f32,
    pub icon: &'static [u8],
    pub icon_size: f32,
    pub active: bool,
    pub tooltip: SharedString,
}

pub fn circle_icon_btn(
    id: impl Into<ElementId>,
    opts: CircleIconButton,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(sp(opts.diameter))
        .rounded_full()
        .bg(if opts.active {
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
            opts.icon,
            opts.icon_size,
            if opts.active {
                ch(ACCENT)
            } else {
                cha(FG_PRIMARY)
            },
        ))
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
        .tip(opts.tooltip)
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
        .max_w_full()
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
            s.active_input = ActiveInput::None;
            s.card_context_menu = None;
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
    let label: SharedString = label.into();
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
        .child(div().flex_1().min_w_0().truncate().child(label.clone()))
        .when(selected, |d| {
            d.child(div().size(sp(8.)).rounded_full().bg(c(ACTION)))
        })
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.dropdown = Dropdown::None;
            action(s, cx);
            cx.notify();
        }))
        .tip(label)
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
        .bg(glass_modal_bg())
        .border_1()
        .border_color(ca(BORDER_GLASS))
        .shadow(glass_shadow_lg())
        .occlude()
}

pub fn dropdown_scroll_panel(id: impl Into<ElementId>, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top(sp(48.))
        .left_0()
        .w(sp(width))
        .max_h(sp(300.))
        .overflow_y_scroll()
        .p(sp(6.))
        .rounded(sp(12.))
        .bg(glass_modal_bg())
        .border_1()
        .border_color(ca(BORDER_GLASS))
        .shadow(glass_shadow_lg())
        .occlude()
        .on_click(|_, _, cx| cx.stop_propagation())
}
