use gpui::{
    Background, BoxShadow, Hsla, Rems, Rgba, linear_color_stop, linear_gradient, point, px, rems,
    rgb, rgba,
};

pub const BASE_REM_PX: f32 = 16.0;

#[inline]
pub fn sp(pixels: f32) -> Rems {
    rems(pixels / BASE_REM_PX)
}

pub const BG_PRIMARY: u32 = 0x0b0b0b;
pub const CARD_BG: u32 = 0x161616;
pub const PURE_BLACK: u32 = 0x000000;

pub const SURFACE: u32 = 0xffffff12;
pub const SURFACE_HOVER: u32 = 0xffffff21;
pub const SURFACE_STRONG: u32 = 0xffffff30;
pub const BORDER_SUBTLE: u32 = 0xffffff1a;
pub const BORDER_MEDIUM: u32 = 0xffffff2c;
pub const BORDER_GLASS: u32 = 0xffffff33;
pub const BORDER_ACTIVE: u32 = 0xffffffe6;
pub const OVERLAY_PANEL: u32 = 0x101014bf;
pub const OVERLAY_BADGE: u32 = 0x0b0b0ba8;
pub const OVERLAY_PLAY: u32 = 0x0b0b0b80;
pub const OVERLAY_SCRIM: u32 = 0x0b0b0bd6;
pub const THUMB_SCRIM: u32 = 0x00000066;
pub const CELL_EMPTY_BG: u32 = 0xffffff06;
pub const PROGRESS_TRACK: u32 = 0xffffff4d;
pub const MODAL_BACKDROP: u32 = 0x00000080;
pub const TRANSPARENT: u32 = 0x00000000;

pub const FG_PRIMARY: u32 = 0xffffffeb;
pub const FG_SECONDARY: u32 = 0xffffffa6;
pub const FG_TERTIARY: u32 = 0xffffff73;
pub const FG_MUTED: u32 = 0xffffff4d;

pub const ACCENT: u32 = 0x7b5bf5;
pub const ACCENT_HOVER: u32 = 0x8f74f8;
pub const ACCENT_SOFT: u32 = 0x7b5bf52e;
pub const ACCENT_BORDER: u32 = 0x7b5bf566;
pub const ACTION: u32 = 0x22b365;
pub const ACTION_HOVER: u32 = 0x2bc773;
pub const ACTION_SOFT: u32 = 0x22b36529;
pub const ACTION_BORDER: u32 = 0x22b36566;
pub const NOTICE: u32 = 0xf6c700;
pub const NOTICE_FG: u32 = 0x0b0b0b;
pub const IMDB_GOLD: u32 = 0xf5c518;
pub const WARNING: u32 = 0xdc9718;
pub const WARNING_SOFT: u32 = 0xdc971824;
pub const WARNING_BORDER: u32 = 0xdc971866;
pub const DANGER: u32 = 0xdc2626;
pub const DANGER_SOFT: u32 = 0xdc262624;
pub const DANGER_BORDER: u32 = 0xdc262666;
pub const FACEBOOK_BLUE: u32 = 0x1877f1;
pub const REDDIT_ORANGE: u32 = 0xff4500;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

pub fn ca(hex: u32) -> Rgba {
    rgba(hex)
}

pub fn ch(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn cha(hex: u32) -> Hsla {
    rgba(hex).into()
}

// EXTERNAL(gpui-0.3 WindowBackgroundAppearance::Blurred): Wayland/X11 compositor blur renders only through translucent background alpha.
pub fn page_bg() -> Background {
    linear_gradient(
        41.0,
        linear_color_stop(cha(0x0b0b0bd6), 0.0),
        linear_color_stop(cha(0x131317de), 1.0),
    )
}

pub fn glass_nav_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x24242ac2), 0.0),
        linear_color_stop(cha(0x131317b8), 1.0),
    )
}

pub fn glass_panel_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x1e1e24cc), 0.0),
        linear_color_stop(cha(0x101014c2), 1.0),
    )
}

pub fn glass_modal_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x202026db), 0.0),
        linear_color_stop(cha(0x131317d4), 1.0),
    )
}

pub fn glass_tooltip_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x24242af7), 0.0),
        linear_color_stop(cha(0x121216f5), 1.0),
    )
}

pub fn glass_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: cha(0x00000066),
            offset: point(px(0.), px(8.)),
            blur_radius: px(22.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: cha(0x00000040),
            offset: point(px(0.), px(2.)),
            blur_radius: px(6.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: cha(0xffffff24),
            offset: point(px(0.), px(1.)),
            blur_radius: px(1.),
            spread_radius: px(0.),
            inset: true,
        },
    ]
}

pub fn glass_shadow_lg() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: cha(0x00000080),
            offset: point(px(0.), px(14.)),
            blur_radius: px(34.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: cha(0x0000004d),
            offset: point(px(0.), px(4.)),
            blur_radius: px(10.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: cha(0xffffff24),
            offset: point(px(0.), px(1.)),
            blur_radius: px(1.),
            spread_radius: px(0.),
            inset: true,
        },
    ]
}

pub fn scrim_bottom() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x0b0b0bd9), 0.0),
        linear_color_stop(cha(0x0b0b0b00), 0.58),
    )
}

pub fn scrim_top() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x0b0b0ba6), 0.0),
        linear_color_stop(cha(0x0b0b0b00), 0.28),
    )
}

pub fn player_scrim_bottom() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x000000cc), 0.0),
        linear_color_stop(cha(0x00000000), 1.0),
    )
}

pub fn player_scrim_top() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x000000d9), 0.0),
        linear_color_stop(cha(0x00000000), 1.0),
    )
}

pub fn cw_card_scrim() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x000000eb), 0.0),
        linear_color_stop(cha(0x00000000), 0.68),
    )
}

pub fn details_scrim_left() -> Background {
    linear_gradient(
        90.0,
        linear_color_stop(cha(0x090b10e6), 0.0),
        linear_color_stop(cha(0x090b1000), 0.74),
    )
}

pub fn details_scrim_bottom() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x090b10eb), 0.0),
        linear_color_stop(cha(0x090b1000), 0.56),
    )
}

pub fn details_episode_scrim() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x06080df5), 0.0),
        linear_color_stop(cha(0x06080d00), 0.82),
    )
}
