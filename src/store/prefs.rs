use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavStyle {
    #[default]
    Minimalistic,
    Standard,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioLeveler {
    #[default]
    Off,
    Light,
    Medium,
    Strong,
}

impl AudioLeveler {
    pub const ALL: [Self; 4] = [Self::Off, Self::Light, Self::Medium, Self::Strong];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Light => "Light",
            Self::Medium => "Medium",
            Self::Strong => "Strong",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Off => "Original dynamics",
            Self::Light => "Gentle volume leveling",
            Self::Medium => "Balanced compression for movies & TV",
            Self::Strong => "Night mode compression + subtle vocal boost",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioChannels {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "stereo")]
    Stereo,
    #[serde(rename = "5.1")]
    Surround51,
    #[serde(rename = "7.1")]
    Surround71,
}

impl AudioChannels {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Stereo, Self::Surround51, Self::Surround71];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Stereo => "Stereo",
            Self::Surround51 => "5.1",
            Self::Surround71 => "7.1",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Auto => "Match system audio layout",
            Self::Stereo => "Downmix multichannel tracks to 2.0 stereo",
            Self::Surround51 => "Output 5.1 surround channels",
            Self::Surround71 => "Output 7.1 surround channels",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HwdecMode {
    #[default]
    Auto,
    Off,
    Vaapi,
    Nvdec,
}

impl HwdecMode {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Off, Self::Vaapi, Self::Nvdec];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Off => "Off",
            Self::Vaapi => "VA-API",
            Self::Nvdec => "NVDEC",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Auto => "Use hardware decoding when supported",
            Self::Off => "Use software CPU decoding only",
            Self::Vaapi => "Use VA-API hardware decoding (Intel and AMD)",
            Self::Nvdec => "Use NVDEC hardware decoding (NVIDIA)",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TorrentProfile {
    #[default]
    Default,
    Soft,
    Fast,
    UltraFast,
}

impl TorrentProfile {
    pub const ALL: [Self; 4] = [Self::Default, Self::Soft, Self::Fast, Self::UltraFast];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Soft => "Soft",
            Self::Fast => "Fast",
            Self::UltraFast => "Ultra Fast",
        }
    }
}

pub const UI_SCALE_MIN: u16 = 50;
pub const UI_SCALE_MAX: u16 = 200;
pub const UI_SCALE_STEP: u16 = 10;
pub const UI_SCALE_DEFAULT: u16 = 100;

pub const SUB_SIZE_MIN: u16 = 50;
pub const SUB_SIZE_MAX: u16 = 200;
pub const SUB_SIZE_STEP: u16 = 10;
pub const SUB_SIZE_DEFAULT: u16 = 100;

pub const SUB_OFFSET_MIN: u8 = 0;
pub const SUB_OFFSET_MAX: u8 = 30;
pub const SUB_OFFSET_STEP: u8 = 2;
pub const SUB_OFFSET_DEFAULT: u8 = 10;

pub const SUB_BG_OPACITY_MAX: u8 = 85;
pub const SUB_BG_OPACITY_STEP: u8 = 5;

pub const SUB_DELAY_MIN: f64 = -60.0;
pub const SUB_DELAY_MAX: f64 = 60.0;
pub const SUB_DELAY_STEP: f64 = 0.25;
pub const SUB_DELAY_DEFAULT: f64 = 0.0;

pub const PLAYBACK_SPEED_MIN: f64 = 0.25;
pub const PLAYBACK_SPEED_MAX: f64 = 2.5;
pub const PLAYBACK_SPEED_DEFAULT: f64 = 1.0;
pub const PLAYBACK_SPEED_PRESETS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

pub const VOLUME_MIN: f64 = 0.0;
pub const VOLUME_MAX: f64 = 130.0;
pub const VOLUME_DEFAULT: f64 = 100.0;

pub const NEXT_VIDEO_COUNTDOWN_DEFAULT: u8 = 10;
pub const NEXT_VIDEO_COUNTDOWN_MAX: u8 = 30;
pub const NEXT_VIDEO_COUNTDOWN_OPTIONS: [u8; 6] = [0, 5, 10, 15, 20, 30];

pub const SUB_TEXT_COLORS: [(&str, &str); 5] = [
    ("#FFFFFF", "White"),
    ("#F6D32D", "Yellow"),
    ("#5CE1E6", "Cyan"),
    ("#57E389", "Green"),
    ("#E0E0E0", "Silver"),
];

pub const SUB_OUTLINE_COLORS: [(&str, &str); 3] = [
    ("#000000", "Black"),
    ("#222222", "Dark Gray"),
    ("#00000000", "None"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleFontFamily {
    #[default]
    Sans,
    Rounded,
    Serif,
    Monospaced,
}

impl SubtitleFontFamily {
    pub const ALL: [Self; 4] = [Self::Sans, Self::Rounded, Self::Serif, Self::Monospaced];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sans => "Sans",
            Self::Rounded => "Rounded",
            Self::Serif => "Serif",
            Self::Monospaced => "Mono",
        }
    }

    pub fn mpv_font(self) -> &'static str {
        match self {
            Self::Sans => "sans-serif",
            Self::Rounded => "Cantarell",
            Self::Serif => "serif",
            Self::Monospaced => "monospace",
        }
    }

    pub fn ui_font(self) -> &'static str {
        match self {
            Self::Sans => ".SystemUIFont",
            Self::Rounded => "Cantarell",
            Self::Serif => "DejaVu Serif",
            Self::Monospaced => "DejaVu Sans Mono",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleOutlineThickness {
    None,
    Thin,
    #[default]
    Medium,
    Thick,
}

impl SubtitleOutlineThickness {
    pub const ALL: [Self; 4] = [Self::None, Self::Thin, Self::Medium, Self::Thick];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Thin => "Thin",
            Self::Medium => "Med",
            Self::Thick => "Thick",
        }
    }

    pub fn mpv_size(self) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Thin => 1.15,
            Self::Medium => 1.85,
            Self::Thick => 2.7,
        }
    }

    pub fn ui_stroke_px(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Thin => 1.0,
            Self::Medium => 2.0,
            Self::Thick => 3.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleBackgroundColor {
    #[default]
    None,
    TranslucentBlack,
    Charcoal,
    SolidBlack,
}

impl SubtitleBackgroundColor {
    pub const ALL: [Self; 4] = [
        Self::None,
        Self::TranslucentBlack,
        Self::Charcoal,
        Self::SolidBlack,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::TranslucentBlack => "Black",
            Self::Charcoal => "Charcoal",
            Self::SolidBlack => "Solid",
        }
    }

    pub fn rgb_hex(self) -> u32 {
        match self {
            Self::None | Self::TranslucentBlack | Self::SolidBlack => 0x000000,
            Self::Charcoal => 0x151515,
        }
    }

    pub fn default_opacity_pct(self) -> u8 {
        match self {
            Self::None => 0,
            Self::TranslucentBlack => 55,
            Self::Charcoal => 65,
            Self::SolidBlack => 85,
        }
    }

    pub fn css_swatch(self) -> String {
        rgba_css(
            self.rgb_hex(),
            alpha_for_opacity_pct(self.default_opacity_pct()),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleStylePreset {
    #[default]
    Classic,
    Cinema,
    Boxed,
    Minimal,
}

impl SubtitleStylePreset {
    pub const ALL: [Self; 4] = [Self::Classic, Self::Cinema, Self::Boxed, Self::Minimal];

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Cinema => "Cinema",
            Self::Boxed => "Boxed",
            Self::Minimal => "Minimal",
        }
    }

    pub fn spec(self) -> SubtitleStyleSpec {
        match self {
            Self::Classic => SubtitleStyleSpec {
                color: "#FFFFFF",
                font_family: SubtitleFontFamily::Sans,
                outline_thickness: SubtitleOutlineThickness::Medium,
                drop_shadow: true,
                background: SubtitleBackgroundColor::None,
                background_opacity_pct: 0,
                outline_color: "#000000",
            },
            Self::Cinema => SubtitleStyleSpec {
                color: "#F6D32D",
                font_family: SubtitleFontFamily::Sans,
                outline_thickness: SubtitleOutlineThickness::Medium,
                drop_shadow: true,
                background: SubtitleBackgroundColor::None,
                background_opacity_pct: 0,
                outline_color: "#000000",
            },
            Self::Boxed => SubtitleStyleSpec {
                color: "#FFFFFF",
                font_family: SubtitleFontFamily::Sans,
                outline_thickness: SubtitleOutlineThickness::Thin,
                drop_shadow: false,
                background: SubtitleBackgroundColor::TranslucentBlack,
                background_opacity_pct: 65,
                outline_color: "#000000",
            },
            Self::Minimal => SubtitleStyleSpec {
                color: "#FFFFFF",
                font_family: SubtitleFontFamily::Rounded,
                outline_thickness: SubtitleOutlineThickness::None,
                drop_shadow: true,
                background: SubtitleBackgroundColor::None,
                background_opacity_pct: 0,
                outline_color: "#00000000",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubtitleStyleSpec {
    pub color: &'static str,
    pub font_family: SubtitleFontFamily,
    pub outline_thickness: SubtitleOutlineThickness,
    pub drop_shadow: bool,
    pub background: SubtitleBackgroundColor,
    pub background_opacity_pct: u8,
    pub outline_color: &'static str,
}

pub const WINDOW_DEFAULT_WIDTH: f32 = 1280.0;
pub const WINDOW_DEFAULT_HEIGHT: f32 = 820.0;
pub const WINDOW_MIN_WIDTH: f32 = 480.0;
pub const WINDOW_MIN_HEIGHT: f32 = 360.0;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct WindowState {
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            width: WINDOW_DEFAULT_WIDTH,
            height: WINDOW_DEFAULT_HEIGHT,
            maximized: false,
        }
    }
}

impl WindowState {
    pub fn sanitized(self) -> Self {
        let width = if self.width.is_finite() {
            self.width.clamp(WINDOW_MIN_WIDTH, 16384.0).round()
        } else {
            WINDOW_DEFAULT_WIDTH
        };
        let height = if self.height.is_finite() {
            self.height.clamp(WINDOW_MIN_HEIGHT, 16384.0).round()
        } else {
            WINDOW_DEFAULT_HEIGHT
        };
        Self {
            width,
            height,
            maximized: self.maximized,
        }
    }
}

pub(super) fn default_true() -> bool {
    true
}

pub(super) fn default_seek() -> i64 {
    10
}

pub(super) fn default_theme() -> String {
    "monochrome".into()
}

pub(super) fn default_ui_scale() -> u16 {
    UI_SCALE_DEFAULT
}

pub(super) fn default_cache_size_gb() -> Option<u32> {
    Some(2)
}

fn default_sub_size_pct() -> u16 {
    SUB_SIZE_DEFAULT
}

fn default_sub_offset_pct() -> u8 {
    SUB_OFFSET_DEFAULT
}

fn default_sub_color() -> String {
    "#FFFFFF".into()
}

fn default_sub_bg_color() -> String {
    "#00000000".into()
}

fn default_sub_outline_color() -> String {
    "#000000".into()
}

fn default_sub_font() -> SubtitleFontFamily {
    SubtitleFontFamily::Sans
}

fn default_sub_outline_thickness() -> SubtitleOutlineThickness {
    SubtitleOutlineThickness::Medium
}

fn default_sub_drop_shadow() -> bool {
    true
}

fn default_playback_speed() -> f64 {
    PLAYBACK_SPEED_DEFAULT
}

fn default_volume() -> f64 {
    VOLUME_DEFAULT
}

pub fn sanitize_volume(volume: f64) -> f64 {
    if volume.is_finite() {
        let clamped = volume.clamp(VOLUME_MIN, VOLUME_MAX);
        if clamped == 0.0 { 0.0 } else { clamped }
    } else {
        VOLUME_DEFAULT
    }
}

fn default_next_video_countdown_secs() -> u8 {
    NEXT_VIDEO_COUNTDOWN_DEFAULT
}

pub fn clamp_ui_scale(scale: u16) -> u16 {
    scale.clamp(UI_SCALE_MIN, UI_SCALE_MAX)
}

pub(crate) fn normalize_css_hex(hex: &str) -> Option<String> {
    let raw = hex.trim().strip_prefix('#')?;
    if (raw.len() == 6 || raw.len() == 8) && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("#{}", raw.to_ascii_uppercase()))
    } else {
        None
    }
}

fn sanitize_css_hex(hex: &str, fallback: &str) -> String {
    normalize_css_hex(hex).unwrap_or_else(|| fallback.to_owned())
}

fn alpha_for_opacity_pct(pct: u8) -> u8 {
    ((f32::from(pct.clamp(0, 100)) / 100.0) * 255.0).round() as u8
}

fn rgba_css(mut rgb: u32, alpha: u8) -> String {
    rgb &= 0x00FF_FFFF;
    format!("#{rgb:06X}{alpha:02X}")
}

fn sanitize_subtitle_bg_color(hex: &str) -> String {
    let Some(normalized) = normalize_css_hex(hex) else {
        return default_sub_bg_color();
    };
    let Some(rgba) = parse_css_hex_rgba(&normalized) else {
        return default_sub_bg_color();
    };
    let alpha = (rgba & 0xFF) as u8;
    let max_alpha = alpha_for_opacity_pct(SUB_BG_OPACITY_MAX);
    rgba_css(rgba >> 8, alpha.min(max_alpha))
}

pub fn parse_css_hex_rgba(hex: &str) -> Option<u32> {
    let raw = hex.trim().strip_prefix('#')?;
    match raw.len() {
        6 => u32::from_str_radix(raw, 16).ok().map(|v| (v << 8) | 0xFF),
        8 => u32::from_str_radix(raw, 16).ok(),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerPrefs {
    #[serde(default)]
    pub secondary_sub_language: String,
    #[serde(default)]
    pub secondary_audio_language: String,
    #[serde(default = "default_sub_size_pct")]
    pub sub_size_pct: u16,
    #[serde(default = "default_sub_offset_pct")]
    pub sub_offset_pct: u8,
    #[serde(default = "default_sub_color")]
    pub sub_color: String,
    #[serde(default = "default_sub_bg_color")]
    pub sub_bg_color: String,
    #[serde(default = "default_sub_outline_color")]
    pub sub_outline_color: String,
    #[serde(default)]
    pub sub_bold: bool,
    #[serde(default = "default_sub_font")]
    pub sub_font: SubtitleFontFamily,
    #[serde(default = "default_sub_outline_thickness")]
    pub sub_outline_thickness: SubtitleOutlineThickness,
    #[serde(default = "default_sub_drop_shadow")]
    pub sub_drop_shadow: bool,
    #[serde(default = "default_true")]
    pub ass_styling: bool,
    #[serde(default = "default_playback_speed")]
    pub playback_speed: f64,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default = "default_next_video_countdown_secs")]
    pub next_video_countdown_secs: u8,
    #[serde(default)]
    pub audio_leveler: AudioLeveler,
    #[serde(default)]
    pub audio_channels: AudioChannels,
    #[serde(default)]
    pub hwdec_mode: HwdecMode,
    #[serde(default)]
    pub pause_on_minimize: bool,
    #[serde(default)]
    pub custom_mpv_config: bool,
}

impl Default for PlayerPrefs {
    fn default() -> Self {
        Self {
            secondary_sub_language: String::new(),
            secondary_audio_language: String::new(),
            sub_size_pct: default_sub_size_pct(),
            sub_offset_pct: default_sub_offset_pct(),
            sub_color: default_sub_color(),
            sub_bg_color: default_sub_bg_color(),
            sub_outline_color: default_sub_outline_color(),
            sub_bold: false,
            sub_font: default_sub_font(),
            sub_outline_thickness: default_sub_outline_thickness(),
            sub_drop_shadow: default_sub_drop_shadow(),
            ass_styling: true,
            playback_speed: default_playback_speed(),
            volume: default_volume(),
            next_video_countdown_secs: default_next_video_countdown_secs(),
            audio_leveler: AudioLeveler::default(),
            audio_channels: AudioChannels::default(),
            hwdec_mode: HwdecMode::default(),
            pause_on_minimize: false,
            custom_mpv_config: false,
        }
    }
}

impl PlayerPrefs {
    pub fn sanitized(&self) -> Self {
        let playback_speed = if self.playback_speed.is_finite() {
            self.playback_speed
                .clamp(PLAYBACK_SPEED_MIN, PLAYBACK_SPEED_MAX)
        } else {
            PLAYBACK_SPEED_DEFAULT
        };
        Self {
            secondary_sub_language: self.secondary_sub_language.trim().to_ascii_lowercase(),
            secondary_audio_language: self.secondary_audio_language.trim().to_ascii_lowercase(),
            sub_size_pct: self.sub_size_pct.clamp(SUB_SIZE_MIN, SUB_SIZE_MAX),
            sub_offset_pct: self.sub_offset_pct.clamp(SUB_OFFSET_MIN, SUB_OFFSET_MAX),
            sub_color: sanitize_css_hex(&self.sub_color, "#FFFFFF"),
            sub_bg_color: sanitize_subtitle_bg_color(&self.sub_bg_color),
            sub_outline_color: sanitize_css_hex(&self.sub_outline_color, "#000000"),
            sub_bold: self.sub_bold,
            sub_font: self.sub_font,
            sub_outline_thickness: self.sub_outline_thickness,
            sub_drop_shadow: self.sub_drop_shadow,
            ass_styling: self.ass_styling,
            playback_speed,
            volume: sanitize_volume(self.volume),
            next_video_countdown_secs: self.next_video_countdown_secs.min(NEXT_VIDEO_COUNTDOWN_MAX),
            audio_leveler: self.audio_leveler,
            audio_channels: self.audio_channels,
            hwdec_mode: self.hwdec_mode,
            pause_on_minimize: self.pause_on_minimize,
            custom_mpv_config: self.custom_mpv_config,
        }
    }

    pub fn update_volume(&mut self, volume: f64) -> bool {
        let next = sanitize_volume(volume);
        if (self.volume - next).abs() < 0.01 {
            return false;
        }
        self.volume = next;
        true
    }

    pub fn subtitle_background_alpha(&self) -> u8 {
        parse_css_hex_rgba(&self.sub_bg_color).map_or(0, |rgba| (rgba & 0xFF) as u8)
    }

    pub fn subtitle_background_rgb(&self) -> u32 {
        parse_css_hex_rgba(&self.sub_bg_color).map_or(0, |rgba| (rgba >> 8) & 0x00FF_FFFF)
    }

    pub fn subtitle_background_opacity_pct(&self) -> u8 {
        ((f32::from(self.subtitle_background_alpha()) / 255.0) * 100.0).round() as u8
    }

    pub fn subtitle_background_color(&self) -> SubtitleBackgroundColor {
        let alpha = self.subtitle_background_alpha();
        if alpha <= 2 {
            return SubtitleBackgroundColor::None;
        }
        match self.subtitle_background_rgb() {
            0x151515 => SubtitleBackgroundColor::Charcoal,
            _ if self.subtitle_background_opacity_pct() >= SUB_BG_OPACITY_MAX => {
                SubtitleBackgroundColor::SolidBlack
            }
            _ => SubtitleBackgroundColor::TranslucentBlack,
        }
    }

    pub fn has_subtitle_background(&self) -> bool {
        self.subtitle_background_alpha() > 2
    }

    pub fn subtitle_outline_enabled(&self) -> bool {
        parse_css_hex_rgba(&self.sub_outline_color).is_some_and(|rgba| (rgba & 0xFF) > 2)
            && self.sub_outline_thickness != SubtitleOutlineThickness::None
    }

    pub fn set_subtitle_background_color(&mut self, color: SubtitleBackgroundColor) {
        let opacity = match color {
            SubtitleBackgroundColor::None => 0,
            SubtitleBackgroundColor::SolidBlack => SUB_BG_OPACITY_MAX,
            SubtitleBackgroundColor::TranslucentBlack | SubtitleBackgroundColor::Charcoal => {
                let current = self.subtitle_background_opacity_pct();
                if self.has_subtitle_background() && current < SUB_BG_OPACITY_MAX {
                    current
                } else {
                    color.default_opacity_pct()
                }
            }
        };
        self.sub_bg_color = rgba_css(color.rgb_hex(), alpha_for_opacity_pct(opacity));
    }

    pub fn set_subtitle_background_opacity_pct(&mut self, pct: u8) {
        let pct = pct.min(SUB_BG_OPACITY_MAX);
        if pct == 0 {
            self.sub_bg_color = rgba_css(0, 0);
            return;
        }
        let rgb = if self.has_subtitle_background() {
            self.subtitle_background_rgb()
        } else {
            0
        };
        self.sub_bg_color = rgba_css(rgb, alpha_for_opacity_pct(pct));
    }

    pub fn apply_subtitle_preset(&mut self, preset: SubtitleStylePreset) {
        let spec = preset.spec();
        self.sub_color = spec.color.to_owned();
        self.sub_font = spec.font_family;
        self.sub_outline_thickness = spec.outline_thickness;
        self.sub_drop_shadow = spec.drop_shadow;
        self.sub_bg_color = rgba_css(
            spec.background.rgb_hex(),
            alpha_for_opacity_pct(spec.background_opacity_pct),
        );
        self.sub_outline_color = spec.outline_color.to_owned();
        self.sub_bold = false;
    }

    pub fn subtitle_preset_active(&self, preset: SubtitleStylePreset) -> bool {
        let spec = preset.spec();
        self.sub_color.eq_ignore_ascii_case(spec.color)
            && self.sub_font == spec.font_family
            && self.sub_outline_thickness == spec.outline_thickness
            && self.sub_drop_shadow == spec.drop_shadow
            && self.subtitle_background_color() == spec.background
            && self
                .subtitle_background_opacity_pct()
                .abs_diff(spec.background_opacity_pct)
                <= 8
            && self
                .sub_outline_color
                .eq_ignore_ascii_case(spec.outline_color)
    }

    pub fn subtitle_style_customized(&self) -> bool {
        let defaults = Self::default();
        self.sub_size_pct != defaults.sub_size_pct
            || self.sub_offset_pct != defaults.sub_offset_pct
            || !self.sub_color.eq_ignore_ascii_case(&defaults.sub_color)
            || !self
                .sub_bg_color
                .eq_ignore_ascii_case(&defaults.sub_bg_color)
            || !self
                .sub_outline_color
                .eq_ignore_ascii_case(&defaults.sub_outline_color)
            || self.sub_bold != defaults.sub_bold
            || self.sub_font != defaults.sub_font
            || self.sub_outline_thickness != defaults.sub_outline_thickness
            || self.sub_drop_shadow != defaults.sub_drop_shadow
    }

    pub fn reset_subtitle_style(&mut self) {
        let defaults = Self::default();
        self.sub_size_pct = defaults.sub_size_pct;
        self.sub_offset_pct = defaults.sub_offset_pct;
        self.sub_color = defaults.sub_color;
        self.sub_bg_color = defaults.sub_bg_color;
        self.sub_outline_color = defaults.sub_outline_color;
        self.sub_bold = defaults.sub_bold;
        self.sub_font = defaults.sub_font;
        self.sub_outline_thickness = defaults.sub_outline_thickness;
        self.sub_drop_shadow = defaults.sub_drop_shadow;
    }
}
