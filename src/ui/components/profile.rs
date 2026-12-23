use super::{SessionAction, row};
use crate::{
    Session,
    profiles::ProfileAvatarColor,
    ui::{icons, theme::*},
};
use gpui::{prelude::*, *};

pub fn profile_avatar_circle(
    color: ProfileAvatarColor,
    diameter: f32,
    icon_size: f32,
    has_pin: bool,
    active_ring: bool,
) -> Div {
    let badge_size = (diameter * 0.34).clamp(16., 28.);
    let lock_icon_size = (badge_size * 0.56).clamp(10., 15.);
    div()
        .relative()
        .size(sp(diameter))
        .flex_shrink_0()
        .rounded_full()
        .bg(c(color.hex()))
        .border_2()
        .border_color(if active_ring {
            ca(FG_PRIMARY)
        } else {
            ca(BORDER_GLASS)
        })
        .flex()
        .items_center()
        .justify_center()
        .child(icons::icon(icons::PERSON, icon_size, cha(FG_PRIMARY)))
        .when(has_pin, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom(sp(-2.))
                    .right(sp(-2.))
                    .size(sp(badge_size))
                    .rounded_full()
                    .bg(c(BG_PRIMARY))
                    .border_1()
                    .border_color(ca(BORDER_MEDIUM))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::LOCK, lock_icon_size, cha(FG_PRIMARY))),
            )
        })
}

pub fn pin_dots_display(entered_len: usize, focused: bool, has_error: bool) -> Div {
    let mut dots = row().justify_center().gap(sp(10.));
    for idx in 0..4usize {
        let filled = idx < entered_len;
        let active_slot = focused && idx == entered_len;
        dots = dots.child(
            div()
                .size(sp(44.))
                .rounded(sp(12.))
                .bg(if filled {
                    ca(SURFACE_HOVER)
                } else {
                    ca(SURFACE)
                })
                .border_1()
                .border_color(if has_error {
                    c(DANGER)
                } else if active_slot {
                    c(ACCENT)
                } else if filled {
                    ca(BORDER_MEDIUM)
                } else {
                    ca(BORDER_SUBTLE)
                })
                .flex()
                .items_center()
                .justify_center()
                .when(filled, |d| {
                    d.child(div().size(sp(12.)).rounded_full().bg(ca(FG_PRIMARY)))
                }),
        );
    }
    dots
}

pub fn pin_keypad(
    id_prefix: &'static str,
    cx: &Context<Session>,
    on_digit: fn(&mut Session, char),
    on_clear: fn(&mut Session),
    on_backspace: fn(&mut Session),
) -> Div {
    let make_key =
        |suffix: &'static str, label: &'static str, action: SessionAction| -> Stateful<Div> {
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "{id_prefix}-{suffix}"
                ))))
                .h(sp(46.))
                .rounded(sp(12.))
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)).border_color(ca(BORDER_MEDIUM)))
                .child(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    action(s, cx);
                    cx.notify();
                }))
        };

    let mut grid = div().w(sp(234.)).grid().grid_cols(3).gap(sp(8.));
    for (suffix, digit) in [
        ("1", '1'),
        ("2", '2'),
        ("3", '3'),
        ("4", '4'),
        ("5", '5'),
        ("6", '6'),
        ("7", '7'),
        ("8", '8'),
        ("9", '9'),
    ] {
        grid = grid.child(make_key(
            suffix,
            suffix,
            Box::new(move |s, _| on_digit(s, digit)),
        ));
    }
    grid.child(make_key("clear", "Clear", Box::new(move |s, _| on_clear(s))).text_xs())
        .child(make_key("0", "0", Box::new(move |s, _| on_digit(s, '0'))))
        .child(make_key("back", "⌫", Box::new(move |s, _| on_backspace(s))))
}
