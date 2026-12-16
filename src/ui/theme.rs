use gpui::{Background, Hsla, Rems, Rgba, linear_color_stop, linear_gradient, rems, rgb, rgba};

/// Design pixels expressed in `rems` (16px = 1rem at 100% zoom) so
/// `window.set_rem_size(px(16.0 * zoom))` scales every box, icon, radius, and gap with text.
#[inline]
pub fn sp(pixels: f32) -> Rems {
    rems(pixels / 16.0)
}

// Pure monochrome dark background and surface tokens (per user requirement)
pub const BG_PRIMARY: u32 = 0x0b0b0b;
pub const BG_SECONDARY: u32 = 0x121212;
pub const MODAL_BG: u32 = 0x151515;
pub const CARD_BG: u32 = 0x161616;
pub const PURE_BLACK: u32 = 0x000000;

// Translucent monochrome overlays and borders
pub const SURFACE: u32 = 0xffffff0f; // rgba(255,255,255,0.06)
pub const SURFACE_HOVER: u32 = 0xffffff1c; // rgba(255,255,255,0.11)
pub const SURFACE_STRONG: u32 = 0xffffff29; // rgba(255,255,255,0.16)
pub const BORDER_SUBTLE: u32 = 0xffffff14; // rgba(255,255,255,0.08)
pub const BORDER_MEDIUM: u32 = 0xffffff28; // rgba(255,255,255,0.16)
pub const BORDER_ACTIVE: u32 = 0xffffffe6; // rgba(255,255,255,0.90)
pub const OVERLAY_PANEL: u32 = 0x0d0d0dd6; // frosted charcoal floating panel
pub const OVERLAY_NAV: u32 = 0x141414cc; // frosted monochrome floating pill nav
pub const OVERLAY_BADGE: u32 = 0x0b0b0bb8;
pub const OVERLAY_PLAY: u32 = 0x0b0b0b88;
pub const OVERLAY_SCRIM: u32 = 0x0b0b0be6;
pub const THUMB_SCRIM: u32 = 0x00000066;
pub const CELL_EMPTY_BG: u32 = 0xffffff05;
pub const PROGRESS_TRACK: u32 = 0xffffff4d;
pub const MODAL_BACKDROP: u32 = 0x00000099; // rgba(0,0,0,0.60)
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

/// Subtle monochrome page backdrop gradient matching Stremio's 41deg depth without purple tint.
pub fn page_bg() -> Background {
    linear_gradient(
        41.0,
        linear_color_stop(ch(BG_PRIMARY), 0.0),
        linear_color_stop(ch(BG_SECONDARY), 1.0),
    )
}

/// Left-to-right hero scrim over full-bleed backdrop artwork.
pub fn scrim_left() -> Background {
    linear_gradient(
        90.0,
        linear_color_stop(cha(0x0b0b0bf2), 0.0),
        linear_color_stop(cha(0x0b0b0b00), 0.72),
    )
}

/// Bottom-up hero scrim fading seamlessly into monochrome page background.
pub fn scrim_bottom() -> Background {
    linear_gradient(
        0.0,
        linear_color_stop(cha(0x0b0b0bff), 0.0),
        linear_color_stop(cha(0x0b0b0b00), 0.55),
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
