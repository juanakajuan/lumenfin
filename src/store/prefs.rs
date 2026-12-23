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
    ("#F6C700", "Yellow"),
    ("#5CE1E6", "Cyan"),
    ("#22B365", "Green"),
    ("#E0E0E0", "Silver"),
];

pub const SUB_BG_COLORS: [(&str, &str); 4] = [
    ("#000000B3", "Semi-Black"),
    ("#00000000", "None"),
    ("#000000FF", "Solid Black"),
    ("#151515CC", "Charcoal"),
];

pub const SUB_OUTLINE_COLORS: [(&str, &str); 3] = [
    ("#000000", "Black"),
    ("#222222", "Dark Gray"),
    ("#00000000", "None"),
];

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
    "#000000B3".into()
}

fn default_sub_outline_color() -> String {
    "#000000".into()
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
            sub_bg_color: sanitize_css_hex(&self.sub_bg_color, "#000000B3"),
            sub_outline_color: sanitize_css_hex(&self.sub_outline_color, "#000000"),
            sub_bold: self.sub_bold,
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
}
