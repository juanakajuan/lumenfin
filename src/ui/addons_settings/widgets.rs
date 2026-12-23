use crate::{
    ActiveInput, Dropdown, Session,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

pub(super) const LANGUAGES: [(&str, &str); 7] = [
    ("", "Default"),
    ("eng", "English"),
    ("spa", "Spanish"),
    ("fra", "French"),
    ("deu", "German"),
    ("jpn", "Japanese"),
    ("por", "Portuguese"),
];

pub(super) fn language_label(code: &str) -> &'static str {
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or("Default", |(_, label)| *label)
}

pub(super) fn settings_page_header(title: &'static str, subtitle: &'static str) -> Div {
    column()
        .gap(sp(4.))
        .child(heading(title))
        .child(caption(subtitle))
}

pub(super) fn settings_group(title: &str, rows: Vec<AnyElement>) -> Div {
    let mut card = div()
        .w_full()
        .rounded(sp(16.))
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .overflow_hidden()
        .flex()
        .flex_col();
    for (idx, item) in rows.into_iter().enumerate() {
        card = card.child(
            div()
                .w_full()
                .when(idx > 0, |d| d.border_t_1().border_color(ca(BORDER_SUBTLE)))
                .child(item),
        );
    }
    column()
        .w_full()
        .gap(sp(10.))
        .child(
            div()
                .px(sp(4.))
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .child(title.to_owned()),
        )
        .child(card)
}

pub(super) fn settings_row_with_dimmed(
    title: &str,
    subtitle: Option<&str>,
    dimmed: bool,
    right: impl IntoElement,
) -> Div {
    let mut left = column().flex_1().min_w(sp(180.)).gap(sp(2.)).child(
        div()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(ca(if dimmed { FG_SECONDARY } else { FG_PRIMARY }))
            .child(title.to_owned()),
    );
    if let Some(sub) = subtitle {
        left = left.child(
            div()
                .text_xs()
                .text_color(ca(if dimmed { FG_MUTED } else { FG_TERTIARY }))
                .child(sub.to_owned()),
        );
    }
    div()
        .w_full()
        .min_h(sp(58.))
        .px(sp(18.))
        .py(sp(12.))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(sp(12.))
        .child(left)
        .child(div().flex_shrink_0().max_w_full().child(right))
}

pub(super) fn settings_row(title: &str, subtitle: Option<&str>, right: impl IntoElement) -> Div {
    settings_row_with_dimmed(title, subtitle, false, right)
}

pub(super) fn settings_stacked_row(
    title: &str,
    subtitle: Option<&str>,
    dimmed: bool,
    right: Option<AnyElement>,
    body: impl IntoElement,
) -> Div {
    let mut left = column().flex_1().min_w_0().gap(sp(2.)).child(
        div()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(ca(if dimmed { FG_SECONDARY } else { FG_PRIMARY }))
            .child(title.to_owned()),
    );
    if let Some(sub) = subtitle {
        left = left.child(
            div()
                .text_xs()
                .text_color(ca(if dimmed { FG_MUTED } else { FG_TERTIARY }))
                .child(sub.to_owned()),
        );
    }
    let mut header = row()
        .w_full()
        .flex_wrap()
        .justify_between()
        .gap(sp(12.))
        .child(left);
    if let Some(right_el) = right {
        header = header.child(div().flex_shrink_0().child(right_el));
    }
    column()
        .w_full()
        .px(sp(18.))
        .py(sp(14.))
        .gap(sp(10.))
        .child(header)
        .child(body)
}

pub(super) fn settings_option_pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    dimmed: bool,
    cx: &Context<Session>,
    on_click: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(32.))
        .px(sp(12.))
        .rounded_full()
        .bg(if active {
            if dimmed { ca(ACCENT_SOFT) } else { c(ACCENT) }
        } else {
            c(CARD_BG)
        })
        .border_1()
        .border_color(if active {
            if dimmed { ca(ACCENT_BORDER) } else { c(ACCENT) }
        } else {
            ca(BORDER_SUBTLE)
        })
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if dimmed {
            ca(if active { FG_SECONDARY } else { FG_TERTIARY })
        } else {
            ca(if active { FG_PRIMARY } else { FG_SECONDARY })
        })
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |s| {
            if active {
                if dimmed {
                    s.bg(ca(ACCENT_SOFT))
                } else {
                    s.bg(c(ACCENT_HOVER)).border_color(c(ACCENT_HOVER))
                }
            } else {
                s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
            }
        })
        .child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            on_click(s, cx);
            cx.notify();
        }))
}

pub(super) struct EnumPillRow<'a, T: Copy + Eq + 'static> {
    pub(super) id_prefix: &'static str,
    pub(super) title: &'a str,
    pub(super) subtitle: &'a str,
    pub(super) tip_prefix: &'static str,
    pub(super) options: &'static [T],
    pub(super) selected: T,
    pub(super) label: fn(T) -> &'static str,
    pub(super) description: fn(T) -> &'static str,
    pub(super) on_select: fn(&mut Session, T),
}

pub(super) fn settings_enum_pill_row<T: Copy + Eq + 'static>(
    cfg: EnumPillRow<'_, T>,
    cx: &Context<Session>,
) -> Div {
    let mut pills = div().w_full().flex().flex_wrap().gap(sp(6.));
    for (idx, option) in cfg.options.iter().copied().enumerate() {
        let label = (cfg.label)(option);
        let description = (cfg.description)(option);
        let on_select = cfg.on_select;
        pills = pills.child(
            settings_option_pill(
                (cfg.id_prefix, idx),
                label,
                cfg.selected == option,
                false,
                cx,
                move |s, _| on_select(s, option),
            )
            .tip(format!("{}: {label} — {description}", cfg.tip_prefix)),
        );
    }
    settings_stacked_row(cfg.title, Some(cfg.subtitle), false, None, pills)
}

pub(super) struct StepperConfig {
    pub(super) dec_id: ElementId,
    pub(super) inc_id: ElementId,
    pub(super) dec_tip: SharedString,
    pub(super) inc_tip: SharedString,
    pub(super) value: SharedString,
    pub(super) at_min: bool,
    pub(super) at_max: bool,
    pub(super) on_dec: SessionAction,
    pub(super) on_inc: SessionAction,
}

fn stepper_button(
    id: ElementId,
    glyph: &'static str,
    tip: SharedString,
    disabled: bool,
    on_click: SessionAction,
    cx: &Context<Session>,
) -> Stateful<Div> {
    let btn = div()
        .id(id)
        .size(sp(32.))
        .flex_shrink_0()
        .rounded_full()
        .bg(if disabled { ca(SURFACE) } else { c(CARD_BG) })
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(ca(if disabled { FG_MUTED } else { FG_PRIMARY }))
        .child(glyph)
        .tip(tip);
    if disabled {
        btn.cursor_default()
    } else {
        btn.cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .on_click(cx.listener(move |s, _, _, cx| {
                on_click(s, cx);
                cx.notify();
            }))
    }
}

pub(super) fn settings_stepper(cfg: StepperConfig, cx: &Context<Session>) -> Div {
    row()
        .flex_shrink_0()
        .gap(sp(6.))
        .child(stepper_button(
            cfg.dec_id,
            "−",
            cfg.dec_tip,
            cfg.at_min,
            cfg.on_dec,
            cx,
        ))
        .child(
            div()
                .h(sp(32.))
                .min_w(sp(56.))
                .px(sp(10.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .whitespace_nowrap()
                .child(cfg.value),
        )
        .child(stepper_button(
            cfg.inc_id,
            "+",
            cfg.inc_tip,
            cfg.at_max,
            cfg.on_inc,
            cx,
        ))
}

pub(super) fn settings_readout_pill(label: impl Into<SharedString>, accent: bool) -> Div {
    div()
        .px(sp(10.))
        .py(sp(3.))
        .rounded_full()
        .bg(ca(if accent { ACCENT_SOFT } else { SURFACE_HOVER }))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .whitespace_nowrap()
        .flex_shrink_0()
        .child(label.into())
}

#[derive(Clone, Copy)]
pub(super) struct DisabledPillStyle {
    bg: RgbaToken,
    border: RgbaToken,
    fg: RgbaToken,
    bold: bool,
}

impl DisabledPillStyle {
    pub(super) const SURFACE: Self = Self {
        bg: SURFACE,
        border: BORDER_SUBTLE,
        fg: FG_MUTED,
        bold: false,
    };

    pub(super) const fn tinted(bg: RgbaToken, border: RgbaToken) -> Self {
        Self {
            bg,
            border,
            fg: FG_TERTIARY,
            bold: true,
        }
    }
}

pub(super) fn disabled_pill(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    style: DisabledPillStyle,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(40.))
        .px(sp(16.))
        .rounded_full()
        .bg(ca(style.bg))
        .border_1()
        .border_color(ca(style.border))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(if style.bold {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(ca(style.fg))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_default();
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(style.fg)));
    }
    d.child(label.into())
}

pub(super) struct InlineSearchBox<'a> {
    pub(super) id: &'static str,
    pub(super) clear_id: &'static str,
    pub(super) value: &'a str,
    pub(super) placeholder: &'static str,
    pub(super) tip: &'static str,
    pub(super) clear_tip: &'static str,
    pub(super) target: ActiveInput,
    pub(super) focused: bool,
    pub(super) on_clear: fn(&mut Session),
}

pub(super) fn inline_search_box(cfg: InlineSearchBox<'_>, cx: &Context<Session>) -> Stateful<Div> {
    let target = cfg.target;
    let on_clear = cfg.on_clear;
    let display = if cfg.value.is_empty() {
        if cfg.focused {
            "│".to_owned()
        } else {
            cfg.placeholder.to_owned()
        }
    } else if cfg.focused {
        format!("{}│", cfg.value)
    } else {
        cfg.value.to_owned()
    };

    div()
        .id(cfg.id)
        .h(sp(42.))
        .px(sp(14.))
        .rounded_full()
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(if cfg.focused {
            BORDER_ACTIVE
        } else {
            BORDER_SUBTLE
        }))
        .flex()
        .items_center()
        .gap(sp(8.))
        .cursor_text()
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.active_input = target;
            s.dropdown = Dropdown::None;
            cx.notify();
        }))
        .tip(cfg.tip)
        .child(icons::icon(icons::SEARCH, 16., cha(FG_SECONDARY)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(ca(if cfg.value.is_empty() {
                    FG_TERTIARY
                } else {
                    FG_PRIMARY
                }))
                .child(display),
        )
        .when(!cfg.value.is_empty(), |d| {
            d.child(
                div()
                    .id(cfg.clear_id)
                    .size(sp(22.))
                    .flex_shrink_0()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(icons::CLOSE, 13., cha(FG_SECONDARY)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        on_clear(s);
                        s.active_input = ActiveInput::None;
                        cx.notify();
                    }))
                    .tip(cfg.clear_tip),
            )
        })
}

pub(super) fn shortcut_row(label: &str, keys: &[&str]) -> AnyElement {
    let mut caps = row().flex_wrap().gap(sp(6.));
    for k in keys {
        caps = caps.child(keycap(*k));
    }
    settings_row(label, None, caps).into_any_element()
}
