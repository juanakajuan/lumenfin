pub mod cards;
pub mod primitives;
pub mod profile;
pub mod watch_actions;

pub use crate::media_id::cmp_ignore_case;
pub(crate) use cards::continue_watching_episode_info;
pub use cards::{
    CardOptions, POSTER_FOOTER_HEIGHT, art_cover_rounded_chain_in,
    art_cover_rounded_chain_loaded_in, contained_logo, meta_caption,
};
pub use primitives::{
    CircleIconButton, IconHalf, InlineSearchBox, InputFieldProps, accent_pill_btn, circle_icon_btn,
    danger_pill_btn, disabled_pill_btn, dropdown_option, dropdown_option_with_tip, dropdown_panel,
    dropdown_scroll_panel, dropdown_trigger, filter_chip, form_input_field, imdb_badge,
    inline_search_box, joined_icon_pill, keycap, menu_surface, nav_list_row, quiet_btn,
    status_badge, surface_pill_btn, watched_badge,
};
pub use profile::{pin_dots_display, pin_keypad, profile_avatar_circle};
pub(crate) use watch_actions::BoardHistoryCache;
pub use watch_actions::HistoryIndex;

use crate::{
    Session,
    ui::{icons, theme::*},
};
use gpui::{prelude::*, *};
use std::{rc::Rc, time::Duration};

pub type SessionAction = Box<dyn Fn(&mut Session, &mut Context<Session>) + 'static>;

const TOOLTIP_DELAY: Duration = Duration::from_millis(750);
const TOOLTIP_ANIM_DURATION: Duration = Duration::from_millis(180);

pub struct Tooltip {
    text: SharedString,
    shortcut: Option<SharedString>,
}

impl Tooltip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            shortcut: None,
        }
    }

    pub fn with_shortcut(text: impl Into<SharedString>, shortcut: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            shortcut: Some(shortcut.into()),
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut inner = div()
            .px(sp(11.))
            .py(sp(7.))
            .max_w(sp(300.))
            .rounded(sp(10.))
            .bg(glass_tooltip_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow())
            .flex()
            .items_center()
            .gap(sp(8.))
            .child(
                div()
                    .min_w_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .child(self.text.clone()),
            );

        if let Some(shortcut) = &self.shortcut {
            inner = inner.child(
                div()
                    .px(sp(5.))
                    .py(sp(1.))
                    .rounded(sp(4.))
                    .bg(ca(SURFACE_HOVER))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .text_size(sp(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_SECONDARY))
                    .whitespace_nowrap()
                    .flex_shrink_0()
                    .child(shortcut.clone()),
            );
        }

        div().pl(sp(10.)).pt(sp(14.)).child(inner).with_animation(
            "tooltip-enter",
            Animation::new(TOOLTIP_ANIM_DURATION).with_easing(ease_out_quint()),
            |el, delta| {
                let top_offset = 14.0 + (1.0 - delta) * 5.0;
                el.opacity(delta).pt(sp(top_offset))
            },
        )
    }
}

pub trait TooltipExt: StatefulInteractiveElement + Sized {
    fn tip(self, text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        self.tooltip_show_delay(TOOLTIP_DELAY)
            .tooltip(move |_, cx| {
                let text = text.clone();
                cx.new(|_| Tooltip::new(text)).into()
            })
    }

    fn tip_with_shortcut(
        self,
        text: impl Into<SharedString>,
        shortcut: impl Into<SharedString>,
    ) -> Self {
        let text: SharedString = text.into();
        let shortcut: SharedString = shortcut.into();
        self.tooltip_show_delay(TOOLTIP_DELAY)
            .tooltip(move |_, cx| {
                let text = text.clone();
                let shortcut = shortcut.clone();
                cx.new(|_| Tooltip::with_shortcut(text, shortcut)).into()
            })
    }
}

impl<E: StatefulInteractiveElement + Sized> TooltipExt for E {}

pub const SHORTCUTS_GENERAL: &[(&str, &[&str])] = &[
    ("Search", &["Ctrl", "K"]),
    ("Quick Search", &["0"]),
    ("Board", &["1"]),
    ("Discover", &["2"]),
    ("Watchlist", &["3"]),
    ("Calendar", &["4"]),
    ("Add-ons", &["5"]),
    ("Settings", &["6"]),
    ("Navigate Back", &["Esc", "Backspace", "Mouse 4"]),
    ("Navigate Forward", &["Alt+→", "Mouse 5"]),
    ("Toggle Fullscreen", &["F"]),
    ("Paste URL / Text", &["Ctrl", "V"]),
    ("Zoom In / Out / Reset", &["Ctrl", "+ / - / 0"]),
    ("Keyboard Shortcuts", &["Ctrl", "/"]),
];

pub const SHORTCUTS_PLAYER: &[(&str, &[&str])] = &[
    ("Play / Pause", &["Space"]),
    ("Seek Backward / Forward", &["←", "→"]),
    ("Fine Seek (Half Step)", &["Shift", "← / →"]),
    ("Skip Intro / Recap", &["Enter"]),
    ("Volume Up / Down", &["↑", "↓"]),
    ("Mute / Unmute", &["M"]),
    ("Picture-in-Picture", &["P"]),
    ("Toggle Fullscreen", &["F"]),
    ("Audio Menu", &["A"]),
    ("Subtitles Menu", &["S"]),
    ("Cycle Subtitles", &["J", "C"]),
    ("Subtitle Delay - / +", &["G", "H"]),
    ("Subtitle Scale - / +", &["-", "="]),
    ("Playback Speed Menu", &["R"]),
    ("Playback Speed - / +", &["[", "]"]),
    ("Episode Drawer (Series)", &["I"]),
    ("Debug Telemetry", &["D"]),
    ("Close Menu / Exit Player", &["Esc", "Q"]),
];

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

pub fn page_title(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_2xl()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .child(text.into())
}

pub fn empty_state(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    actions: impl IntoIterator<Item = AnyElement>,
) -> Div {
    div()
        .w_full()
        .py(sp(64.))
        .flex()
        .items_center()
        .justify_center()
        .child(
            column()
                .max_w(sp(460.))
                .w_full()
                .items_center()
                .gap(sp(12.))
                .child(heading(title).text_center())
                .child(caption(subtitle).text_center())
                .child(
                    row()
                        .pt(sp(6.))
                        .flex_wrap()
                        .justify_center()
                        .gap(sp(10.))
                        .children(actions),
                ),
        )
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

pub fn inline_error_banner(message: &str) -> Div {
    row()
        .w_full()
        .px(sp(12.))
        .py(sp(10.))
        .rounded(sp(10.))
        .bg(ca(DANGER_SOFT))
        .border_1()
        .border_color(ca(DANGER_BORDER))
        .gap(sp(8.))
        .child(icons::icon(icons::WARNING, 15., ch(DANGER)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(ca(FG_PRIMARY))
                .child(message.to_owned()),
        )
}

pub fn toast_banner_pill(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    cx: &Context<Session>,
    on_dismiss: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(sp(18.))
        .py(sp(10.))
        .max_w(relative(0.85))
        .rounded_full()
        .bg(glass_modal_bg())
        .border_1()
        .border_color(ca(BORDER_GLASS))
        .shadow(glass_shadow())
        .occlude()
        .flex()
        .items_center()
        .gap(sp(10.))
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)))
        .child(
            div()
                .size(sp(8.))
                .flex_shrink_0()
                .rounded_full()
                .bg(c(ACCENT)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_PRIMARY))
                .child(text.into()),
        )
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            on_dismiss(s, cx);
            cx.notify();
        }))
        .tip("Click to dismiss")
}

pub fn skeleton_card(width: f32) -> Div {
    let height = width * 1.464;
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(sp(8.))
        .child(
            div()
                .w_full()
                .h(sp(height))
                .rounded(sp(12.))
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE)),
        )
        .child(
            div()
                .w_full()
                .h(sp(38.))
                .px(sp(2.))
                .pt(sp(4.))
                .flex()
                .flex_col()
                .gap(sp(6.))
                .child(
                    div()
                        .w(relative(0.82))
                        .h(sp(10.))
                        .rounded_full()
                        .bg(ca(SURFACE_HOVER)),
                )
                .child(
                    div()
                        .w(relative(0.54))
                        .h(sp(10.))
                        .rounded_full()
                        .bg(ca(SURFACE)),
                ),
        )
}

pub fn metadata_links(
    prefix: &'static str,
    label: &'static str,
    items: &[String],
    limit: usize,
    cx: &Context<Session>,
    on_click: impl Fn(&mut Session, String, &mut Context<Session>) + 'static,
) -> Div {
    let cb = Rc::new(on_click);
    let shown = items.len().min(limit);
    let mut links = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .gap_x(sp(5.))
        .gap_y(sp(2.));
    for (idx, item) in items.iter().take(limit).enumerate() {
        let value = item.clone();
        let cb_item = Rc::clone(&cb);
        let separator = if idx + 1 < shown { "," } else { "" };
        links = links.child(
            div()
                .id((prefix, idx))
                .text_sm()
                .text_color(ca(FG_PRIMARY))
                .cursor_pointer()
                .hover(|s| s.underline())
                .child(format!("{item}{separator}"))
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    cb_item(s, value.clone(), cx);
                    cx.notify();
                }))
                .tip(format!("Search {item}")),
        );
    }
    row()
        .items_start()
        .gap(sp(12.))
        .child(caption(label).w(sp(64.)).flex_shrink_0())
        .child(links)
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
            c(ACCENT)
        } else {
            ca(SURFACE_STRONG)
        })
        .flex()
        .items_center()
        .when(checked, |d| d.justify_end())
        .cursor_pointer()
        .hover(move |s| {
            if checked {
                s.bg(c(ACCENT_HOVER))
            } else {
                s.bg(ca(BORDER_MEDIUM))
            }
        })
        .child(div().size(sp(20.)).rounded_full().bg(c(ON_MEDIA_FG)))
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}
