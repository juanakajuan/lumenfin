use crate::{
    Dropdown, Session, SettingsMenu,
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

pub(super) fn settings_page(title: &str, sections: impl IntoIterator<Item = Div>) -> Div {
    column()
        .w_full()
        .gap(sp(32.))
        .child(page_title(title.to_owned()))
        .children(sections)
}

pub(super) fn settings_group(title: &str, rows: Vec<AnyElement>) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .pb(sp(8.))
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .child(title.to_owned()),
        )
        .children(rows.into_iter().map(|item| {
            div()
                .w_full()
                .border_t_1()
                .border_color(ca(BORDER_SUBTLE))
                .child(item)
        }))
}

fn settings_label(title: &str, subtitle: Option<&str>, dimmed: bool) -> Div {
    column()
        .flex_1()
        .min_w(sp(180.))
        .gap(sp(2.))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(if dimmed { FG_SECONDARY } else { FG_PRIMARY }))
                .child(title.to_owned()),
        )
        .when_some(subtitle, |d, sub| {
            d.child(
                div()
                    .max_w(sp(520.))
                    .text_xs()
                    .text_color(ca(FG_SECONDARY))
                    .child(sub.to_owned()),
            )
        })
}

pub(super) fn settings_row_with_dimmed(
    title: &str,
    subtitle: Option<&str>,
    dimmed: bool,
    right: impl IntoElement,
) -> Div {
    div()
        .w_full()
        .min_h(sp(60.))
        .py(sp(10.))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(sp(12.))
        .child(settings_label(title, subtitle, dimmed))
        .child(div().flex_shrink_0().max_w_full().child(right))
}

pub(super) fn settings_row(title: &str, subtitle: Option<&str>, right: impl IntoElement) -> Div {
    settings_row_with_dimmed(title, subtitle, false, right)
}

pub(super) fn settings_stacked_row(
    title: &str,
    subtitle: Option<&str>,
    body: impl IntoElement,
) -> Div {
    column()
        .w_full()
        .py(sp(14.))
        .gap(sp(10.))
        .child(settings_label(title, subtitle, false))
        .child(body)
}

pub(super) fn settings_swatch_chip(
    id: impl Into<ElementId>,
    label: &'static str,
    fill: impl Into<Hsla>,
    active: bool,
    cx: &Context<Session>,
    on_click: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(32.))
        .px(sp(10.))
        .rounded_full()
        .bg(ca(if active { SURFACE_HOVER } else { TRANSPARENT }))
        .border_1()
        .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
        .flex()
        .items_center()
        .gap(sp(7.))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(ca(if active { FG_PRIMARY } else { FG_SECONDARY }))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
        .child(
            div()
                .size(sp(14.))
                .flex_shrink_0()
                .rounded_full()
                .bg(fill.into())
                .border_1()
                .border_color(ca(BORDER_MEDIUM)),
        )
        .child(label)
        .on_click(cx.listener(move |s, _, _, cx| {
            on_click(s, cx);
            cx.notify();
        }))
}

const SELECT_WIDTH: f32 = 184.0;
const SELECT_HEIGHT: f32 = 38.0;

pub(super) struct SelectOption {
    label: SharedString,
    tip: SharedString,
    selected: bool,
    action: SessionAction,
}

impl SelectOption {
    pub(super) fn new(
        label: impl Into<SharedString>,
        selected: bool,
        action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
    ) -> Self {
        let label = label.into();
        Self {
            tip: label.clone(),
            label,
            selected,
            action: Box::new(action),
        }
    }

    fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = tip.into();
        self
    }
}

pub(super) fn language_options(
    default_label: &'static str,
    selected: &str,
    apply: fn(&mut Session, &str),
) -> Vec<SelectOption> {
    LANGUAGES
        .into_iter()
        .map(|(code, label)| {
            SelectOption::new(
                if code.is_empty() {
                    default_label
                } else {
                    label
                },
                selected == code,
                move |s, _| apply(s, code),
            )
        })
        .collect()
}

impl Session {
    pub(super) fn settings_select(
        &self,
        menu: SettingsMenu,
        options: Vec<SelectOption>,
        cx: &Context<Self>,
    ) -> Div {
        let open = self.dropdown == Dropdown::Settings(menu);
        let current = options
            .iter()
            .find(|option| option.selected)
            .map_or_else(|| "Custom".into(), |option| option.label.clone());
        let picker = div().relative().child(
            dropdown_trigger(
                ("settings-select", menu as usize),
                current,
                SELECT_WIDTH,
                open,
                Dropdown::Settings(menu),
                cx,
            )
            .h(sp(SELECT_HEIGHT)),
        );
        if !open {
            return picker;
        }
        let menu_handle = self
            .smooth_scroll
            .area(format!("settings-select-menu-{}", menu as usize));
        let panel = menu_surface(SELECT_WIDTH)
            .id("settings-select-menu")
            .overflow_y_scroll()
            .track_scroll(&menu_handle)
            .flex()
            .flex_col()
            .gap(sp(2.))
            .on_click(|_, _, cx| cx.stop_propagation())
            .children(options.into_iter().enumerate().map(|(idx, option)| {
                let action = option.action;
                dropdown_option_with_tip(
                    ("settings-select-option", idx),
                    option.label,
                    option.tip,
                    option.selected,
                    cx,
                    action,
                )
                .flex_shrink_0()
            }));
        picker.child(div().absolute().top(sp(SELECT_HEIGHT + 6.)).left_0().child(
            deferred(anchored().snap_to_window_with_margin(px(12.)).child(panel)).with_priority(1),
        ))
    }

    pub(super) fn settings_enum_row<T: Copy + Eq + 'static>(
        &self,
        cfg: EnumRow<'_, T>,
        cx: &Context<Self>,
    ) -> Div {
        let on_select = cfg.on_select;
        let options = cfg
            .options
            .iter()
            .copied()
            .map(|option| {
                SelectOption::new((cfg.label)(option), cfg.selected == option, move |s, _| {
                    on_select(s, option)
                })
                .tip((cfg.description)(option))
            })
            .collect();
        settings_row(
            cfg.title,
            Some(cfg.subtitle),
            self.settings_select(cfg.menu, options, cx),
        )
    }
}

pub(super) struct EnumRow<'a, T: Copy + Eq + 'static> {
    pub(super) menu: SettingsMenu,
    pub(super) title: &'a str,
    pub(super) subtitle: &'a str,
    pub(super) options: &'static [T],
    pub(super) selected: T,
    pub(super) label: fn(T) -> &'static str,
    pub(super) description: fn(T) -> &'static str,
    pub(super) on_select: fn(&mut Session, T),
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

pub(super) fn disabled_pill(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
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
        .text_color(ca(FG_MUTED))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_default();
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_MUTED)));
    }
    d.child(label.into())
}

pub(super) fn shortcut_row(label: &str, keys: &[&str]) -> AnyElement {
    let mut caps = row().flex_wrap().gap(sp(6.));
    for k in keys {
        caps = caps.child(keycap(*k));
    }
    settings_row(label, None, caps).into_any_element()
}
