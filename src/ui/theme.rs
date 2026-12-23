use gpui::{
    Background, BoxShadow, Hsla, Rems, Rgba, linear_color_stop, linear_gradient, point, px, rems,
    rgb, rgba,
};
use std::sync::atomic::{AtomicU8, Ordering};

pub const BASE_REM_PX: f32 = 16.0;

#[inline]
pub fn sp(pixels: f32) -> Rems {
    rems(pixels / BASE_REM_PX)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeId {
    #[default]
    Monochrome,
    Blueberry,
    Night,
    Ocean,
    Lime,
    Vulcano,
    Paper,
}

impl ThemeId {
    pub const ALL: [Self; 7] = [
        Self::Monochrome,
        Self::Blueberry,
        Self::Night,
        Self::Ocean,
        Self::Lime,
        Self::Vulcano,
        Self::Paper,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Monochrome => "monochrome",
            Self::Blueberry => "blueberry",
            Self::Night => "night",
            Self::Ocean => "ocean",
            Self::Lime => "lime",
            Self::Vulcano => "vulcano",
            Self::Paper => "paper",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Monochrome => "Monochrome",
            Self::Blueberry => "Blueberry",
            Self::Night => "Night",
            Self::Ocean => "Ocean",
            Self::Lime => "Lime",
            Self::Vulcano => "Vulcano",
            Self::Paper => "Paper",
        }
    }

    pub fn swatch(self) -> u32 {
        match self {
            Self::Monochrome => 0x1a1a1a,
            Self::Blueberry => 0x261d4a,
            Self::Night => 0x111827,
            Self::Ocean => 0x0e2f44,
            Self::Lime => 0x1c311e,
            Self::Vulcano => 0x3b1818,
            Self::Paper => 0xd4d4d8,
        }
    }

    pub fn is_light(self) -> bool {
        matches!(self, Self::Paper)
    }

    pub fn from_id(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "blueberry" => Self::Blueberry,
            "night" => Self::Night,
            "ocean" => Self::Ocean,
            "lime" => Self::Lime,
            "vulcano" => Self::Vulcano,
            "paper" => Self::Paper,
            _ => Self::Monochrome,
        }
    }

    fn index(self) -> u8 {
        match self {
            Self::Monochrome => 0,
            Self::Blueberry => 1,
            Self::Night => 2,
            Self::Ocean => 3,
            Self::Lime => 4,
            Self::Vulcano => 5,
            Self::Paper => 6,
        }
    }

    fn from_index(idx: u8) -> Self {
        match idx {
            1 => Self::Blueberry,
            2 => Self::Night,
            3 => Self::Ocean,
            4 => Self::Lime,
            5 => Self::Vulcano,
            6 => Self::Paper,
            _ => Self::Monochrome,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub bg_primary: u32,
    pub card_bg: u32,
    pub surface: u32,
    pub surface_hover: u32,
    pub surface_strong: u32,
    pub border_subtle: u32,
    pub border_medium: u32,
    pub border_glass: u32,
    pub border_active: u32,
    pub overlay_panel: u32,
    pub overlay_badge: u32,
    pub overlay_scrim: u32,
    pub cell_empty_bg: u32,
    pub progress_track: u32,
    pub fg_primary: u32,
    pub fg_secondary: u32,
    pub fg_tertiary: u32,
    pub fg_muted: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub accent_soft: u32,
    pub accent_border: u32,
    pub page_bg_start: u32,
    pub page_bg_end: u32,
    pub glass_nav_start: u32,
    pub glass_nav_end: u32,
    pub glass_panel_start: u32,
    pub glass_panel_end: u32,
    pub glass_modal_start: u32,
    pub glass_modal_end: u32,
    pub glass_tooltip_start: u32,
    pub glass_tooltip_end: u32,
    pub scrim_rgb: u32,
}

const PALETTES: [ThemePalette; 7] = [
    ThemePalette {
        bg_primary: 0x0b0b0b,
        card_bg: 0x161616,
        surface: 0xffffff12,
        surface_hover: 0xffffff21,
        surface_strong: 0xffffff30,
        border_subtle: 0xffffff1a,
        border_medium: 0xffffff2c,
        border_glass: 0xffffff33,
        border_active: 0xffffffe6,
        overlay_panel: 0x101014bf,
        overlay_badge: 0x0b0b0ba8,
        overlay_scrim: 0x0b0b0bd6,
        cell_empty_bg: 0xffffff06,
        progress_track: 0xffffff4d,
        fg_primary: 0xffffffeb,
        fg_secondary: 0xffffffa6,
        fg_tertiary: 0xffffff73,
        fg_muted: 0xffffff4d,
        accent: 0x7b5bf5,
        accent_hover: 0x8f74f8,
        accent_soft: 0x7b5bf52e,
        accent_border: 0x7b5bf566,
        page_bg_start: 0x0b0b0bd6,
        page_bg_end: 0x131317de,
        glass_nav_start: 0x24242ac2,
        glass_nav_end: 0x131317b8,
        glass_panel_start: 0x1e1e24cc,
        glass_panel_end: 0x101014c2,
        glass_modal_start: 0x202026db,
        glass_modal_end: 0x131317d4,
        glass_tooltip_start: 0x24242af7,
        glass_tooltip_end: 0x121216f5,
        scrim_rgb: 0x0b0b0b,
    },
    ThemePalette {
        bg_primary: 0x100d21,
        card_bg: 0x1a1536,
        surface: 0xd9ccff14,
        surface_hover: 0xd9ccff24,
        surface_strong: 0xd9ccff36,
        border_subtle: 0xd9ccff1f,
        border_medium: 0xd9ccff33,
        border_glass: 0xd9ccff3b,
        border_active: 0xf4f0ffe6,
        overlay_panel: 0x15102cc4,
        overlay_badge: 0x100d21b0,
        overlay_scrim: 0x100d21d8,
        cell_empty_bg: 0xd9ccff08,
        progress_track: 0xd9ccff4d,
        fg_primary: 0xf5f2ffeb,
        fg_secondary: 0xe2dbffa8,
        fg_tertiary: 0xc9beff78,
        fg_muted: 0xb6a8ff52,
        accent: 0x9b7bff,
        accent_hover: 0xb096ff,
        accent_soft: 0x9b7bff30,
        accent_border: 0x9b7bff6e,
        page_bg_start: 0x100d21d8,
        page_bg_end: 0x1c153ae0,
        glass_nav_start: 0x29204cc4,
        glass_nav_end: 0x171230ba,
        glass_panel_start: 0x231b42cc,
        glass_panel_end: 0x15102cc4,
        glass_modal_start: 0x271e49dd,
        glass_modal_end: 0x16112fd6,
        glass_tooltip_start: 0x2a214ef7,
        glass_tooltip_end: 0x15102cf5,
        scrim_rgb: 0x100d21,
    },
    ThemePalette {
        bg_primary: 0x0b1120,
        card_bg: 0x131d33,
        surface: 0xc8dcff14,
        surface_hover: 0xc8dcff24,
        surface_strong: 0xc8dcff34,
        border_subtle: 0xc8dcff1c,
        border_medium: 0xc8dcff30,
        border_glass: 0xc8dcff38,
        border_active: 0xeef5ffe6,
        overlay_panel: 0x0f172ac4,
        overlay_badge: 0x0b1120b0,
        overlay_scrim: 0x0b1120d8,
        cell_empty_bg: 0xc8dcff08,
        progress_track: 0xc8dcff4d,
        fg_primary: 0xf1f5f9eb,
        fg_secondary: 0xcbd5e1ad,
        fg_tertiary: 0x94a3b885,
        fg_muted: 0x64748b66,
        accent: 0x3b82f6,
        accent_hover: 0x60a5fa,
        accent_soft: 0x3b82f62e,
        accent_border: 0x3b82f66b,
        page_bg_start: 0x0b1120d8,
        page_bg_end: 0x131e36e0,
        glass_nav_start: 0x1d2b45c4,
        glass_nav_end: 0x10182bba,
        glass_panel_start: 0x18243bcc,
        glass_panel_end: 0x0f172ac4,
        glass_modal_start: 0x1b2842dd,
        glass_modal_end: 0x0f172ad6,
        glass_tooltip_start: 0x1e2c48f7,
        glass_tooltip_end: 0x0f172af5,
        scrim_rgb: 0x0b1120,
    },
    ThemePalette {
        bg_primary: 0x071923,
        card_bg: 0x0e2736,
        surface: 0xbaf2ff14,
        surface_hover: 0xbaf2ff24,
        surface_strong: 0xbaf2ff34,
        border_subtle: 0xbaf2ff1c,
        border_medium: 0xbaf2ff30,
        border_glass: 0xbaf2ff38,
        border_active: 0xebfcffe6,
        overlay_panel: 0x0a202dc4,
        overlay_badge: 0x071923b0,
        overlay_scrim: 0x071923d8,
        cell_empty_bg: 0xbaf2ff08,
        progress_track: 0xbaf2ff4d,
        fg_primary: 0xecfeffeb,
        fg_secondary: 0xbbe8f2a8,
        fg_tertiary: 0x8ad0df78,
        fg_muted: 0x63afc252,
        accent: 0x14b8a6,
        accent_hover: 0x2dd4bf,
        accent_soft: 0x14b8a62e,
        accent_border: 0x14b8a66b,
        page_bg_start: 0x071923d8,
        page_bg_end: 0x0e2a3be0,
        glass_nav_start: 0x153a4dc4,
        glass_nav_end: 0x0a212eba,
        glass_panel_start: 0x123244cc,
        glass_panel_end: 0x0a202dc4,
        glass_modal_start: 0x14384bdd,
        glass_modal_end: 0x0a212ed6,
        glass_tooltip_start: 0x163d52f7,
        glass_tooltip_end: 0x0a202df5,
        scrim_rgb: 0x071923,
    },
    ThemePalette {
        bg_primary: 0x0b160d,
        card_bg: 0x142417,
        surface: 0xcfffd614,
        surface_hover: 0xcfffd624,
        surface_strong: 0xcfffd634,
        border_subtle: 0xcfffd61c,
        border_medium: 0xcfffd630,
        border_glass: 0xcfffd638,
        border_active: 0xf2fff4e6,
        overlay_panel: 0x101f13c4,
        overlay_badge: 0x0b160db0,
        overlay_scrim: 0x0b160dd8,
        cell_empty_bg: 0xcfffd608,
        progress_track: 0xcfffd64d,
        fg_primary: 0xf2fdf4eb,
        fg_secondary: 0xc4e8cba8,
        fg_tertiary: 0x94c99e7a,
        fg_muted: 0x6ca37754,
        accent: 0x65a30d,
        accent_hover: 0x84cc16,
        accent_soft: 0x65a30d30,
        accent_border: 0x65a30d6b,
        page_bg_start: 0x0b160dd8,
        page_bg_end: 0x142918e0,
        glass_nav_start: 0x1e3822c4,
        glass_nav_end: 0x102013ba,
        glass_panel_start: 0x1a301ecc,
        glass_panel_end: 0x101f13c4,
        glass_modal_start: 0x1d3621dd,
        glass_modal_end: 0x102013d6,
        glass_tooltip_start: 0x203b25f7,
        glass_tooltip_end: 0x101f13f5,
        scrim_rgb: 0x0b160d,
    },
    ThemePalette {
        bg_primary: 0x180b0b,
        card_bg: 0x281313,
        surface: 0xffd1c914,
        surface_hover: 0xffd1c924,
        surface_strong: 0xffd1c934,
        border_subtle: 0xffd1c91c,
        border_medium: 0xffd1c930,
        border_glass: 0xffd1c938,
        border_active: 0xfff3f0e6,
        overlay_panel: 0x221010c4,
        overlay_badge: 0x180b0bb0,
        overlay_scrim: 0x180b0bd8,
        cell_empty_bg: 0xffd1c908,
        progress_track: 0xffd1c94d,
        fg_primary: 0xfff5f3eb,
        fg_secondary: 0xf2c8c2a8,
        fg_tertiary: 0xdba0987a,
        fg_muted: 0xb57a7254,
        accent: 0xea580c,
        accent_hover: 0xf97316,
        accent_soft: 0xea580c30,
        accent_border: 0xea580c6e,
        page_bg_start: 0x180b0bd8,
        page_bg_end: 0x2b1414e0,
        glass_nav_start: 0x3d1c1cc4,
        glass_nav_end: 0x210f0fba,
        glass_panel_start: 0x351818cc,
        glass_panel_end: 0x221010c4,
        glass_modal_start: 0x3a1b1bdd,
        glass_modal_end: 0x221010d6,
        glass_tooltip_start: 0x401d1df7,
        glass_tooltip_end: 0x221010f5,
        scrim_rgb: 0x180b0b,
    },
    ThemePalette {
        bg_primary: 0xf1f1f4,
        card_bg: 0xffffff,
        surface: 0x1414180f,
        surface_hover: 0x1414181a,
        surface_strong: 0x14141828,
        border_subtle: 0x14141818,
        border_medium: 0x1414182b,
        border_glass: 0x14141826,
        border_active: 0x141418d9,
        overlay_panel: 0xf6f6f9e8,
        overlay_badge: 0x141418bd,
        overlay_scrim: 0xf1f1f4e0,
        cell_empty_bg: 0x14141808,
        progress_track: 0x14141838,
        fg_primary: 0x141418eb,
        fg_secondary: 0x141418a8,
        fg_tertiary: 0x14141878,
        fg_muted: 0x14141852,
        accent: 0x6246ea,
        accent_hover: 0x745af2,
        accent_soft: 0x6246ea24,
        accent_border: 0x6246ea5c,
        page_bg_start: 0xf3f3f6eb,
        page_bg_end: 0xe9e9eff0,
        glass_nav_start: 0xffffffde,
        glass_nav_end: 0xf1f1f6d6,
        glass_panel_start: 0xffffffe8,
        glass_panel_end: 0xf4f4f8e0,
        glass_modal_start: 0xfffffff2,
        glass_modal_end: 0xf4f4f8eb,
        glass_tooltip_start: 0xfffffff7,
        glass_tooltip_end: 0xf2f2f7f5,
        scrim_rgb: 0xf1f1f4,
    },
];

static ACTIVE_THEME: AtomicU8 = AtomicU8::new(0);

pub fn set_active_theme(theme: ThemeId) {
    ACTIVE_THEME.store(theme.index(), Ordering::Relaxed);
}

pub fn set_active_theme_id(raw: &str) -> ThemeId {
    let theme = ThemeId::from_id(raw);
    set_active_theme(theme);
    theme
}

pub fn active_theme() -> ThemeId {
    ThemeId::from_index(ACTIVE_THEME.load(Ordering::Relaxed))
}

pub fn active_palette() -> &'static ThemePalette {
    &PALETTES[usize::from(active_theme().index())]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RgbToken {
    BgPrimary,
    CardBg,
    PureBlack,
    Accent,
    AccentHover,
    Action,
    ActionHover,
    Notice,
    NoticeFg,
    ImdbGold,
    Warning,
    Danger,
    FacebookBlue,
    RedditOrange,
    OnMediaFg,
    OnMediaCtaBg,
    OnMediaCtaFg,
    OnMediaCtaHover,
    OnMediaCardBg,
    OnMediaAvatarBg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RgbaToken {
    Surface,
    SurfaceHover,
    SurfaceStrong,
    BorderSubtle,
    BorderMedium,
    BorderGlass,
    BorderActive,
    OverlayPanel,
    OverlayBadge,
    OverlayScrim,
    ThumbScrim,
    CellEmptyBg,
    ProgressTrack,
    ModalBackdrop,
    Transparent,
    FgPrimary,
    FgSecondary,
    FgTertiary,
    FgMuted,
    AccentSoft,
    AccentBorder,
    ActionSoft,
    ActionBorder,
    NoticeBorder,
    NoticeGlow,
    WarningSoft,
    WarningBorder,
    DangerSoft,
    DangerBorder,
    OnMediaFgStrong,
    OnMediaFgSoft,
    OnMediaFgMuted,
    OnMediaFgSubtle,
    OnMediaSurfaceSubtle,
    OnMediaSurface,
    OnMediaSurfaceHover,
    OnMediaSurfaceStrong,
    OnMediaDivider,
    OnMediaBorder,
    OnMediaBorderMedium,
    OnMediaBorderStrong,
    OnMediaBorderHover,
    OnMediaScrim,
    OnMediaHoverScrim,
    OnMediaPillBg,
    OnMediaPillHover,
    OnMediaBadgeBg,
    OnMediaProgressTrack,
    CalendarWatchedPillBg,
    CalendarUpcomingPillBg,
    CalendarAiredPillBg,
}

impl RgbToken {
    pub fn resolve(self) -> u32 {
        let p = active_palette();
        match self {
            Self::BgPrimary => p.bg_primary,
            Self::CardBg => p.card_bg,
            Self::PureBlack => 0x000000,
            Self::Accent => p.accent,
            Self::AccentHover => p.accent_hover,
            Self::Action => 0x22b365,
            Self::ActionHover => 0x2bc773,
            Self::Notice => 0xf6c700,
            Self::NoticeFg => 0x0b0b0b,
            Self::ImdbGold => 0xf5c518,
            Self::Warning => 0xdc9718,
            Self::Danger => 0xdc2626,
            Self::FacebookBlue => 0x1877f1,
            Self::RedditOrange => 0xff4500,
            Self::OnMediaFg | Self::OnMediaCtaBg => 0xffffff,
            Self::OnMediaCtaFg => 0x0b0c10,
            Self::OnMediaCtaHover => 0xe6e8ee,
            Self::OnMediaCardBg => 0x161820,
            Self::OnMediaAvatarBg => 0x1c1f28,
        }
    }
}

impl RgbaToken {
    pub fn resolve(self) -> u32 {
        let p = active_palette();
        match self {
            Self::Surface => p.surface,
            Self::SurfaceHover => p.surface_hover,
            Self::SurfaceStrong => p.surface_strong,
            Self::BorderSubtle => p.border_subtle,
            Self::BorderMedium => p.border_medium,
            Self::BorderGlass => p.border_glass,
            Self::BorderActive => p.border_active,
            Self::OverlayPanel => p.overlay_panel,
            Self::OverlayBadge => p.overlay_badge,
            Self::OverlayScrim => p.overlay_scrim,
            Self::ThumbScrim => 0x00000066,
            Self::CellEmptyBg => p.cell_empty_bg,
            Self::ProgressTrack => p.progress_track,
            Self::ModalBackdrop => 0x00000080,
            Self::Transparent => 0x00000000,
            Self::FgPrimary => p.fg_primary,
            Self::FgSecondary => p.fg_secondary,
            Self::FgTertiary => p.fg_tertiary,
            Self::FgMuted => p.fg_muted,
            Self::AccentSoft => p.accent_soft,
            Self::AccentBorder => p.accent_border,
            Self::ActionSoft => 0x22b36529,
            Self::ActionBorder => 0x22b36566,
            Self::NoticeBorder => 0x00000047,
            Self::NoticeGlow => 0xf6c700a6,
            Self::WarningSoft => 0xdc971824,
            Self::WarningBorder => 0xdc971866,
            Self::DangerSoft => 0xdc262624,
            Self::DangerBorder => 0xdc262666,
            Self::OnMediaFgStrong => 0xffffffe6,
            Self::OnMediaFgSoft => 0xffffffcc,
            Self::OnMediaFgMuted => 0xffffffa0,
            Self::OnMediaFgSubtle => 0xffffff66,
            Self::OnMediaSurfaceSubtle => 0xffffff14,
            Self::OnMediaSurface => 0xffffff1a,
            Self::OnMediaSurfaceHover => 0xffffff2c,
            Self::OnMediaSurfaceStrong => 0xffffff30,
            Self::OnMediaDivider => 0xffffff14,
            Self::OnMediaBorder => 0xffffff24,
            Self::OnMediaBorderMedium => 0xffffff44,
            Self::OnMediaBorderStrong => 0xffffff66,
            Self::OnMediaBorderHover => 0xffffffaa,
            Self::OnMediaScrim => 0x090b106e,
            Self::OnMediaHoverScrim => 0x00000038,
            Self::OnMediaPillBg => 0x0b0d12cc,
            Self::OnMediaPillHover => 0x1b1e28eb,
            Self::OnMediaBadgeBg => 0x00000088,
            Self::OnMediaProgressTrack => 0xffffff3d,
            Self::CalendarWatchedPillBg => 0x0b1610cc,
            Self::CalendarUpcomingPillBg => 0x1f1908cc,
            Self::CalendarAiredPillBg => 0x141024cc,
        }
    }
}

pub trait IntoRgb: Copy {
    fn into_rgb_u32(self) -> u32;
}

impl IntoRgb for u32 {
    fn into_rgb_u32(self) -> u32 {
        self
    }
}

impl IntoRgb for RgbToken {
    fn into_rgb_u32(self) -> u32 {
        self.resolve()
    }
}

pub trait IntoRgba: Copy {
    fn into_rgba_u32(self) -> u32;
}

impl IntoRgba for u32 {
    fn into_rgba_u32(self) -> u32 {
        self
    }
}

impl IntoRgba for RgbaToken {
    fn into_rgba_u32(self) -> u32 {
        self.resolve()
    }
}

pub const BG_PRIMARY: RgbToken = RgbToken::BgPrimary;
pub const CARD_BG: RgbToken = RgbToken::CardBg;
pub const PURE_BLACK: RgbToken = RgbToken::PureBlack;

pub const SURFACE: RgbaToken = RgbaToken::Surface;
pub const SURFACE_HOVER: RgbaToken = RgbaToken::SurfaceHover;
pub const SURFACE_STRONG: RgbaToken = RgbaToken::SurfaceStrong;
pub const BORDER_SUBTLE: RgbaToken = RgbaToken::BorderSubtle;
pub const BORDER_MEDIUM: RgbaToken = RgbaToken::BorderMedium;
pub const BORDER_GLASS: RgbaToken = RgbaToken::BorderGlass;
pub const BORDER_ACTIVE: RgbaToken = RgbaToken::BorderActive;
pub const OVERLAY_PANEL: RgbaToken = RgbaToken::OverlayPanel;
pub const OVERLAY_BADGE: RgbaToken = RgbaToken::OverlayBadge;
pub const OVERLAY_SCRIM: RgbaToken = RgbaToken::OverlayScrim;
pub const THUMB_SCRIM: RgbaToken = RgbaToken::ThumbScrim;
pub const CELL_EMPTY_BG: RgbaToken = RgbaToken::CellEmptyBg;
pub const PROGRESS_TRACK: RgbaToken = RgbaToken::ProgressTrack;
pub const MODAL_BACKDROP: RgbaToken = RgbaToken::ModalBackdrop;
pub const TRANSPARENT: RgbaToken = RgbaToken::Transparent;

pub const FG_PRIMARY: RgbaToken = RgbaToken::FgPrimary;
pub const FG_SECONDARY: RgbaToken = RgbaToken::FgSecondary;
pub const FG_TERTIARY: RgbaToken = RgbaToken::FgTertiary;
pub const FG_MUTED: RgbaToken = RgbaToken::FgMuted;

pub const ACCENT: RgbToken = RgbToken::Accent;
pub const ACCENT_HOVER: RgbToken = RgbToken::AccentHover;
pub const ACCENT_SOFT: RgbaToken = RgbaToken::AccentSoft;
pub const ACCENT_BORDER: RgbaToken = RgbaToken::AccentBorder;
pub const ACTION: RgbToken = RgbToken::Action;
pub const ACTION_HOVER: RgbToken = RgbToken::ActionHover;
pub const ACTION_SOFT: RgbaToken = RgbaToken::ActionSoft;
pub const ACTION_BORDER: RgbaToken = RgbaToken::ActionBorder;
pub const NOTICE: RgbToken = RgbToken::Notice;
pub const NOTICE_FG: RgbToken = RgbToken::NoticeFg;
pub const NOTICE_BORDER: RgbaToken = RgbaToken::NoticeBorder;
pub const NOTICE_GLOW: RgbaToken = RgbaToken::NoticeGlow;
pub const IMDB_GOLD: RgbToken = RgbToken::ImdbGold;
pub const WARNING: RgbToken = RgbToken::Warning;
pub const WARNING_SOFT: RgbaToken = RgbaToken::WarningSoft;
pub const WARNING_BORDER: RgbaToken = RgbaToken::WarningBorder;
pub const DANGER: RgbToken = RgbToken::Danger;
pub const DANGER_SOFT: RgbaToken = RgbaToken::DangerSoft;
pub const DANGER_BORDER: RgbaToken = RgbaToken::DangerBorder;
pub const FACEBOOK_BLUE: RgbToken = RgbToken::FacebookBlue;
pub const REDDIT_ORANGE: RgbToken = RgbToken::RedditOrange;

pub const ON_MEDIA_FG: RgbToken = RgbToken::OnMediaFg;
pub const ON_MEDIA_CTA_BG: RgbToken = RgbToken::OnMediaCtaBg;
pub const ON_MEDIA_CTA_FG: RgbToken = RgbToken::OnMediaCtaFg;
pub const ON_MEDIA_CTA_HOVER: RgbToken = RgbToken::OnMediaCtaHover;
pub const ON_MEDIA_CARD_BG: RgbToken = RgbToken::OnMediaCardBg;
pub const ON_MEDIA_AVATAR_BG: RgbToken = RgbToken::OnMediaAvatarBg;
pub const ON_MEDIA_FG_STRONG: RgbaToken = RgbaToken::OnMediaFgStrong;
pub const ON_MEDIA_FG_SOFT: RgbaToken = RgbaToken::OnMediaFgSoft;
pub const ON_MEDIA_FG_MUTED: RgbaToken = RgbaToken::OnMediaFgMuted;
pub const ON_MEDIA_FG_SUBTLE: RgbaToken = RgbaToken::OnMediaFgSubtle;
pub const ON_MEDIA_SURFACE_SUBTLE: RgbaToken = RgbaToken::OnMediaSurfaceSubtle;
pub const ON_MEDIA_SURFACE: RgbaToken = RgbaToken::OnMediaSurface;
pub const ON_MEDIA_SURFACE_HOVER: RgbaToken = RgbaToken::OnMediaSurfaceHover;
pub const ON_MEDIA_SURFACE_STRONG: RgbaToken = RgbaToken::OnMediaSurfaceStrong;
pub const ON_MEDIA_DIVIDER: RgbaToken = RgbaToken::OnMediaDivider;
pub const ON_MEDIA_BORDER: RgbaToken = RgbaToken::OnMediaBorder;
pub const ON_MEDIA_BORDER_MEDIUM: RgbaToken = RgbaToken::OnMediaBorderMedium;
pub const ON_MEDIA_BORDER_STRONG: RgbaToken = RgbaToken::OnMediaBorderStrong;
pub const ON_MEDIA_BORDER_HOVER: RgbaToken = RgbaToken::OnMediaBorderHover;
pub const ON_MEDIA_SCRIM: RgbaToken = RgbaToken::OnMediaScrim;
pub const ON_MEDIA_HOVER_SCRIM: RgbaToken = RgbaToken::OnMediaHoverScrim;
pub const ON_MEDIA_PILL_BG: RgbaToken = RgbaToken::OnMediaPillBg;
pub const ON_MEDIA_PILL_HOVER: RgbaToken = RgbaToken::OnMediaPillHover;
pub const ON_MEDIA_BADGE_BG: RgbaToken = RgbaToken::OnMediaBadgeBg;
pub const ON_MEDIA_PROGRESS_TRACK: RgbaToken = RgbaToken::OnMediaProgressTrack;
pub const CALENDAR_WATCHED_PILL_BG: RgbaToken = RgbaToken::CalendarWatchedPillBg;
pub const CALENDAR_UPCOMING_PILL_BG: RgbaToken = RgbaToken::CalendarUpcomingPillBg;
pub const CALENDAR_AIRED_PILL_BG: RgbaToken = RgbaToken::CalendarAiredPillBg;

pub fn c(color: impl IntoRgb) -> Rgba {
    rgb(color.into_rgb_u32())
}

pub fn ca(color: impl IntoRgba) -> Rgba {
    rgba(color.into_rgba_u32())
}

pub fn ch(color: impl IntoRgb) -> Hsla {
    rgb(color.into_rgb_u32()).into()
}

pub fn cha(color: impl IntoRgba) -> Hsla {
    rgba(color.into_rgba_u32()).into()
}

// EXTERNAL(gpui-0.3 WindowBackgroundAppearance::Blurred): Wayland/X11 compositor blur renders only through translucent background alpha.
pub fn page_bg() -> Background {
    let p = active_palette();
    linear_gradient(
        41.0,
        linear_color_stop(cha(p.page_bg_start), 0.0),
        linear_color_stop(cha(p.page_bg_end), 1.0),
    )
}

pub fn glass_nav_bg() -> Background {
    let p = active_palette();
    linear_gradient(
        180.0,
        linear_color_stop(cha(p.glass_nav_start), 0.0),
        linear_color_stop(cha(p.glass_nav_end), 1.0),
    )
}

pub fn glass_panel_bg() -> Background {
    let p = active_palette();
    linear_gradient(
        180.0,
        linear_color_stop(cha(p.glass_panel_start), 0.0),
        linear_color_stop(cha(p.glass_panel_end), 1.0),
    )
}

pub fn glass_modal_bg() -> Background {
    let p = active_palette();
    linear_gradient(
        180.0,
        linear_color_stop(cha(p.glass_modal_start), 0.0),
        linear_color_stop(cha(p.glass_modal_end), 1.0),
    )
}

pub fn glass_tooltip_bg() -> Background {
    let p = active_palette();
    linear_gradient(
        180.0,
        linear_color_stop(cha(p.glass_tooltip_start), 0.0),
        linear_color_stop(cha(p.glass_tooltip_end), 1.0),
    )
}

pub fn glass_shadow() -> Vec<BoxShadow> {
    let light = active_theme().is_light();
    vec![
        BoxShadow {
            color: cha(if light { 0x00000024 } else { 0x00000066 }),
            offset: point(px(0.), px(8.)),
            blur_radius: px(22.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: cha(if light { 0x00000014 } else { 0x00000040 }),
            offset: point(px(0.), px(2.)),
            blur_radius: px(6.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: cha(if light { 0xffffff99 } else { 0xffffff24 }),
            offset: point(px(0.), px(1.)),
            blur_radius: px(1.),
            spread_radius: px(0.),
            inset: true,
        },
    ]
}

pub fn glass_shadow_lg() -> Vec<BoxShadow> {
    let light = active_theme().is_light();
    vec![
        BoxShadow {
            color: cha(if light { 0x00000030 } else { 0x00000080 }),
            offset: point(px(0.), px(14.)),
            blur_radius: px(34.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: cha(if light { 0x0000001a } else { 0x0000004d }),
            offset: point(px(0.), px(4.)),
            blur_radius: px(10.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: cha(if light { 0xffffffa8 } else { 0xffffff24 }),
            offset: point(px(0.), px(1.)),
            blur_radius: px(1.),
            spread_radius: px(0.),
            inset: true,
        },
    ]
}

fn with_alpha(rgb_hex: u32, alpha: u8) -> u32 {
    (rgb_hex << 8) | u32::from(alpha)
}

pub fn scrim_bottom() -> Background {
    let base = active_palette().scrim_rgb;
    linear_gradient(
        0.0,
        linear_color_stop(cha(with_alpha(base, 0xd9)), 0.0),
        linear_color_stop(cha(with_alpha(base, 0x00)), 0.58),
    )
}

pub fn scrim_top() -> Background {
    let base = active_palette().scrim_rgb;
    linear_gradient(
        180.0,
        linear_color_stop(cha(with_alpha(base, 0xa6)), 0.0),
        linear_color_stop(cha(with_alpha(base, 0x00)), 0.28),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_round_trip_and_resolve_distinct_palettes() {
        let mut accents = std::collections::HashSet::new();
        for theme in ThemeId::ALL {
            assert_eq!(ThemeId::from_id(theme.id()), theme);
            assert!(!theme.label().is_empty());
            set_active_theme(theme);
            assert_eq!(active_theme(), theme);
            let p = active_palette();
            accents.insert(p.accent);
            assert_eq!(BG_PRIMARY.resolve(), p.bg_primary);
            assert_eq!(FG_PRIMARY.resolve(), p.fg_primary);
            if theme.is_light() {
                assert!(p.bg_primary > 0xd0d0d0);
                assert!((p.fg_primary >> 8) < 0x303030);
            } else {
                assert!(p.bg_primary < 0x303030);
                assert!((p.fg_primary >> 8) > 0xd0d0d0);
            }
        }
        assert_eq!(accents.len(), ThemeId::ALL.len());
        assert_eq!(ThemeId::from_id("unknown"), ThemeId::Monochrome);
        set_active_theme(ThemeId::Monochrome);
    }
}
