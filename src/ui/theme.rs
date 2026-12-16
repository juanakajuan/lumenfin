use gpui::{
    Background, BoxShadow, Hsla, Rems, Rgba, linear_color_stop, linear_gradient, point, px, rems,
    rgb, rgba,
};

/// Design pixels expressed in `rems` (16px = 1rem at 100% zoom) so
/// `window.set_rem_size(px(16.0 * zoom))` scales every box, icon, radius, and gap with text.
#[inline]
pub fn sp(pixels: f32) -> Rems {
    rems(pixels / 16.0)
}

// Pure monochrome dark background and surface tokens (per user requirement)
pub const BG_PRIMARY: u32 = 0x0b0b0b;
pub const CARD_BG: u32 = 0x161616;
pub const PURE_BLACK: u32 = 0x000000;

// Translucent monochrome overlays and borders
pub const SURFACE: u32 = 0xffffff12; // rgba(255,255,255,0.07)
pub const SURFACE_HOVER: u32 = 0xffffff21; // rgba(255,255,255,0.13)
pub const SURFACE_STRONG: u32 = 0xffffff30; // rgba(255,255,255,0.19)
pub const BORDER_SUBTLE: u32 = 0xffffff1a; // rgba(255,255,255,0.10)
pub const BORDER_MEDIUM: u32 = 0xffffff2c; // rgba(255,255,255,0.17)
pub const BORDER_GLASS: u32 = 0xffffff33; // rgba(255,255,255,0.20) specular glass edge
pub const BORDER_ACTIVE: u32 = 0xffffffe6; // rgba(255,255,255,0.90)
pub const OVERLAY_PANEL: u32 = 0x101014bf; // translucent frosted charcoal floating panel
pub const OVERLAY_BADGE: u32 = 0x0b0b0ba8;
pub const OVERLAY_PLAY: u32 = 0x0b0b0b80;
pub const OVERLAY_SCRIM: u32 = 0x0b0b0bd6;
pub const THUMB_SCRIM: u32 = 0x00000066;
pub const CELL_EMPTY_BG: u32 = 0xffffff06;
pub const PROGRESS_TRACK: u32 = 0xffffff4d;
pub const MODAL_BACKDROP: u32 = 0x00000080; // rgba(0,0,0,0.50)
pub const TRANSPARENT: u32 = 0x00000000;

// Foreground monochrome text hierarchy
pub const FG_PRIMARY: u32 = 0xffffffeb; // 92% white
pub const FG_SECONDARY: u32 = 0xffffffa6; // 65% white
pub const FG_TERTIARY: u32 = 0xffffff73; // 45% white
pub const FG_MUTED: u32 = 0xffffff4d; // 30% white

// Authentic Stremio v6.2.0 accent & semantic colors
pub const ACCENT: u32 = 0x7b5bf5; // Stremio signature purple
pub const ACCENT_HOVER: u32 = 0x8f74f8;
pub const ACCENT_SOFT: u32 = 0x7b5bf52e;
pub const ACCENT_BORDER: u32 = 0x7b5bf566;
pub const ACTION: u32 = 0x22b365; // Stremio green Play / Install
pub const ACTION_HOVER: u32 = 0x2bc773;
pub const ACTION_SOFT: u32 = 0x22b36529;
pub const ACTION_BORDER: u32 = 0x22b36566;
pub const NOTICE: u32 = 0xf6c700; // Stremio yellow watched badge / notice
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

/// Translucent monochrome page backdrop so Wayland/X11 compositor blur shines through.
pub fn page_bg() -> Background {
    linear_gradient(
        41.0,
        linear_color_stop(cha(0x0b0b0bd6), 0.0),
        linear_color_stop(cha(0x131317de), 1.0),
    )
}

/// Frosted glass gradient for floating navigation pills and bars.
pub fn glass_nav_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x24242ac2), 0.0),
        linear_color_stop(cha(0x131317b8), 1.0),
    )
}

/// Frosted glass gradient for floating panels, menus, and popups.
pub fn glass_panel_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x1e1e24cc), 0.0),
        linear_color_stop(cha(0x101014c2), 1.0),
    )
}

/// Frosted glass gradient for dialogs and dropdown surfaces.
pub fn glass_modal_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x202026db), 0.0),
        linear_color_stop(cha(0x131317d4), 1.0),
    )
}

/// Translucent frosted glass gradient for hover tooltips.
pub fn glass_tooltip_bg() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x24242ac9), 0.0),
        linear_color_stop(cha(0x121216bf), 1.0),
    )
}

/// Soft diffused shadow with a subtle inner top sheen for floating glass pills and tooltips.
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

/// Deeper diffused shadow with a subtle inner top sheen for modals, menus, and drawers.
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

/// Left-to-right hero scrim over full-bleed backdrop artwork.
pub fn scrim_left() -> Background {
    linear_gradient(
        90.0,
        linear_color_stop(cha(0x0b0b0be6), 0.0),
        linear_color_stop(cha(0x0b0b0b00), 0.72),
    )
}

/// Bottom-up hero scrim fading seamlessly into translucent monochrome page background.
pub fn scrim_bottom() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x0b0b0bd9), 0.0),
        linear_color_stop(cha(0x0b0b0b00), 0.58),
    )
}

/// Top-down subtle scrim ensuring floating nav legibility over bright artwork.
pub fn scrim_top() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x0b0b0ba6), 0.0),
        linear_color_stop(cha(0x0b0b0b00), 0.28),
    )
}

/// Player bottom HUD gradient scrim.
pub fn player_scrim_bottom() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x000000cc), 0.0),
        linear_color_stop(cha(0x00000000), 1.0),
    )
}

/// Player top HUD gradient scrim.
pub fn player_scrim_top() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(cha(0x000000d9), 0.0),
        linear_color_stop(cha(0x00000000), 1.0),
    )
}

/// Bottom-up scrim over landscape Continue Watching preview thumbnails.
pub fn cw_card_scrim() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x000000eb), 0.0),
        linear_color_stop(cha(0x00000000), 0.68),
    )
}
