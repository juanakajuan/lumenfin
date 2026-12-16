use crate::addon::{Addon, Meta, Stream};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{BufReader, BufWriter, ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use url::Url;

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

    pub fn mpv_af(self) -> &'static str {
        match self {
            Self::Off => "",
            Self::Light => {
                "lavfi=[acompressor=threshold=-20dB:ratio=2.5:attack=25:release=350:makeup=1.6:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
            }
            Self::Medium => {
                "lavfi=[acompressor=threshold=-24dB:ratio=4:attack=25:release=350:makeup=2.5:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
            }
            Self::Strong => {
                "lavfi=[acompressor=threshold=-28dB:ratio=6:attack=25:release=350:makeup=3.5:knee=6:link=maximum,equalizer=f=2500:t=o:w=1.5:g=2.5,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
            }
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

    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Auto => "auto-safe",
            Self::Stereo => "stereo",
            Self::Surround51 => "5.1",
            Self::Surround71 => "7.1",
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

    pub fn mpv_embedded_value(self) -> &'static str {
        match self {
            Self::Auto => "auto-copy-safe",
            Self::Off => "no",
            Self::Vaapi => "vaapi-copy",
            Self::Nvdec => "nvdec-copy",
        }
    }

    pub fn mpv_external_value(self) -> &'static str {
        match self {
            Self::Auto => "auto-safe",
            Self::Off => "no",
            Self::Vaapi => "vaapi",
            Self::Nvdec => "nvdec",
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

    pub fn peer_limit(self) -> usize {
        match self {
            Self::Soft => 35,
            Self::Default => 60,
            Self::Fast => 120,
            Self::UltraFast => 220,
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

fn default_true() -> bool {
    true
}

fn default_seek() -> i64 {
    10
}

fn default_theme() -> String {
    "monochrome".into()
}

fn default_ui_scale() -> u16 {
    UI_SCALE_DEFAULT
}

fn default_cache_size_gb() -> Option<u32> {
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

fn normalize_css_hex(hex: &str) -> Option<String> {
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

// EXTERNAL(mpv https://mpv.io/manual/stable/): 8-digit mpv colors use #AARRGGBB (alpha first), opposite CSS #RRGGBBAA.
pub fn css_hex_to_mpv_argb(hex: &str) -> String {
    let Some(normalized) = normalize_css_hex(hex) else {
        return "#FFFFFF".to_owned();
    };
    let digits = &normalized[1..];
    if digits.len() == 8 {
        let rgb = &digits[0..6];
        let alpha = &digits[6..8];
        format!("#{alpha}{rgb}")
    } else {
        normalized
    }
}

fn join_mpv_langs(primary: &str, secondary: &str) -> String {
    let p = primary.trim();
    let s = secondary.trim();
    match (p.is_empty(), s.is_empty()) {
        (true, true) => String::new(),
        (false, true) => p.to_owned(),
        (true, false) => s.to_owned(),
        (false, false) if p.eq_ignore_ascii_case(s) => p.to_owned(),
        (false, false) => format!("{p},{s}"),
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

    pub fn mpv_slang(&self, primary: &str) -> String {
        join_mpv_langs(primary, &self.secondary_sub_language)
    }

    pub fn mpv_alang(&self, primary: &str) -> String {
        join_mpv_langs(primary, &self.secondary_audio_language)
    }

    pub fn mpv_sub_pos(&self) -> i64 {
        100 - i64::from(self.sub_offset_pct.clamp(SUB_OFFSET_MIN, SUB_OFFSET_MAX))
    }

    pub fn mpv_sub_scale(&self) -> f64 {
        f64::from(self.sub_size_pct.clamp(SUB_SIZE_MIN, SUB_SIZE_MAX)) / 100.0
    }

    pub fn mpv_sub_ass_override(&self) -> &'static str {
        if self.ass_styling { "no" } else { "force" }
    }

    pub fn mpv_sub_color(&self) -> String {
        css_hex_to_mpv_argb(&self.sub_color)
    }

    pub fn mpv_sub_back_color(&self) -> String {
        css_hex_to_mpv_argb(&self.sub_bg_color)
    }

    pub fn mpv_sub_border_color(&self) -> String {
        css_hex_to_mpv_argb(&self.sub_outline_color)
    }

    pub fn mpv_af(&self) -> &'static str {
        self.audio_leveler.mpv_af()
    }

    pub fn mpv_audio_channels(&self) -> &'static str {
        self.audio_channels.mpv_value()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Data {
    #[serde(default)]
    pub account: Option<crate::account::Account>,
    #[serde(default)]
    pub sync_account: Option<crate::sync::SyncAccount>,
    pub addons: Vec<Addon>,
    pub library: Vec<Meta>,
    #[serde(default)]
    pub library_updated_at: BTreeMap<String, i64>,
    #[serde(default)]
    pub library_removed: BTreeMap<String, i64>,
    pub history: Vec<Entry>,
    pub language: String,
    pub autoplay: bool,
    #[serde(default)]
    pub external_player: bool,
    #[serde(default)]
    pub nav_style: NavStyle,
    #[serde(default = "default_true")]
    pub show_spotlight: bool,
    #[serde(default)]
    pub blur_unwatched: bool,
    #[serde(default)]
    pub show_player_clock: bool,
    #[serde(default)]
    pub show_player_stats: bool,
    #[serde(default = "default_seek")]
    pub seek_seconds: i64,
    #[serde(default)]
    pub search_history: Vec<String>,
    #[serde(default)]
    pub dismissed_server_warning: bool,
    #[serde(default = "default_theme")]
    pub theme_id: String,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: u16,
    #[serde(default)]
    pub window: WindowState,
    #[serde(default)]
    pub torrent_profile: TorrentProfile,
    #[serde(default = "default_cache_size_gb")]
    pub cache_size_gb: Option<u32>,
    #[serde(default)]
    pub player_prefs: PlayerPrefs,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            account: None,
            sync_account: None,
            addons: vec![],
            library: vec![],
            library_updated_at: BTreeMap::new(),
            library_removed: BTreeMap::new(),
            history: vec![],
            language: String::new(),
            autoplay: false,
            external_player: false,
            nav_style: NavStyle::Minimalistic,
            show_spotlight: true,
            blur_unwatched: false,
            show_player_clock: false,
            show_player_stats: false,
            seek_seconds: 10,
            search_history: vec![],
            dismissed_server_warning: false,
            theme_id: default_theme(),
            ui_scale: default_ui_scale(),
            window: WindowState::default(),
            torrent_profile: TorrentProfile::Default,
            cache_size_gb: default_cache_size_gb(),
            player_prefs: PlayerPrefs::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedStream {
    pub url: Url,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub binge_group: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub provider_url: Option<Url>,
}

fn canonical_stream_key(url: &Url) -> String {
    if url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "localhost")) {
        let segs: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
        let route = match segs.as_slice() {
            ["torrent", hash, idx] if hash.len() == 40 => Some((*hash, *idx)),
            [hash, idx] if hash.len() == 40 => Some((*hash, *idx)),
            _ => None,
        };
        if let Some((hash, idx)) = route {
            return format!("torrent:{}:{}", hash.to_ascii_lowercase(), idx);
        }
    }
    url.as_str().to_owned()
}

impl SavedStream {
    pub fn from_stream(stream: &Stream, provider_url: Option<Url>) -> Self {
        Self {
            url: stream.url.clone(),
            name: stream.name.clone(),
            description: stream.description.clone(),
            label: stream.label.clone(),
            binge_group: stream.binge_group.clone(),
            headers: stream.headers.clone(),
            provider_url,
        }
    }

    pub fn to_stream(&self) -> Stream {
        Stream {
            binge_group: self.binge_group.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            label: self.label.clone(),
            url: self.url.clone(),
            external: false,
            headers: self.headers.clone(),
            subtitles: vec![],
        }
    }

    pub fn find_match_index(
        &self,
        streams: &[(usize, &Stream)],
        addons: &[Addon],
    ) -> Option<usize> {
        let target_key = canonical_stream_key(&self.url);
        let same_provider = |provider: usize| -> bool {
            self.provider_url
                .as_ref()
                .is_some_and(|pu| addons.get(provider).is_some_and(|a| &a.url == pu))
        };

        if let Some(i) = streams
            .iter()
            .position(|(_, s)| !s.external && canonical_stream_key(&s.url) == target_key)
        {
            return Some(i);
        }
        if !self.label.is_empty() {
            if let Some(i) = streams
                .iter()
                .position(|(p, s)| !s.external && same_provider(*p) && s.label == self.label)
            {
                return Some(i);
            }
            if let Some(i) = streams
                .iter()
                .position(|(_, s)| !s.external && s.label == self.label)
            {
                return Some(i);
            }
        }
        if !self.name.is_empty() {
            if let Some(i) = streams.iter().position(|(p, s)| {
                !s.external
                    && same_provider(*p)
                    && s.name == self.name
                    && s.description == self.description
            }) {
                return Some(i);
            }
            if let Some(i) = streams.iter().position(|(_, s)| {
                !s.external && s.name == self.name && s.description == self.description
            }) {
                return Some(i);
            }
        }
        None
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub meta: Meta,
    pub video_id: String,
    pub position: f64,
    pub duration: f64,
    pub watched: bool,
    #[serde(default)]
    pub times_watched: u32,
    #[serde(default)]
    pub last_stream: Option<SavedStream>,
    #[serde(default)]
    pub updated_at: i64,
}

pub fn library_key(kind: &str, id: &str) -> String {
    format!("{kind}:{id}")
}

fn directory() -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|base| base.join("lumenfin"))
        .ok_or_else(|| "Cannot find your local data folder.".to_owned())
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "wired by follow-up player and settings UI modules"
    )
)]
pub fn custom_mpv_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|base| base.join("lumenfin").join("mpv.conf"))
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "wired by follow-up settings UI module")
)]
pub fn display_path_with_tilde(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "wired by follow-up settings UI module")
)]
pub fn ensure_custom_mpv_config_file(path: &Path) -> Result<PathBuf, String> {
    const STARTER: &str = "# Lumenfin custom mpv.conf\n# Applied on next playback.\n";

    if !path.is_absolute() {
        return Err("Custom mpv config path must be absolute.".to_owned());
    }
    let Some(parent) = path.parent() else {
        return Err("Custom mpv config path must point to a file.".to_owned());
    };
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)
        .map_err(|_| "Cannot create your Lumenfin config folder.".to_owned())?;

    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(mut file) => {
            if file
                .write_all(STARTER.as_bytes())
                .and_then(|()| file.sync_all())
                .is_err()
            {
                let _ = fs::remove_file(path);
                return Err("Cannot write your custom mpv config file.".to_owned());
            }
            Ok(path.to_path_buf())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            if path.is_file() {
                Ok(path.to_path_buf())
            } else {
                Err("Custom mpv config path must be a regular file.".to_owned())
            }
        }
        Err(_) => Err("Cannot create your custom mpv config file.".to_owned()),
    }
}

const FILE: &str = "profile.json";

impl Data {
    pub fn install(&mut self, addon: Addon) {
        if let Some(old) = self.addons.iter_mut().find(|a| a.url == addon.url) {
            *old = addon
        } else {
            self.addons.push(addon)
        }
    }
    pub fn history_entry(&self, kind: &str, video_id: &str) -> Option<&Entry> {
        self.history
            .iter()
            .find(|entry| entry.meta.kind == kind && entry.video_id == video_id)
    }

    pub fn is_video_watched(&self, kind: &str, video_id: &str) -> bool {
        self.history_entry(kind, video_id)
            .is_some_and(|entry| entry.watched)
    }

    pub fn record(&mut self, mut entry: Entry) {
        if entry.updated_at <= 0 {
            entry.updated_at = chrono::Utc::now().timestamp_millis();
        }
        let (prev_watched, prev_times) =
            if let Some(old) = self.history_entry(&entry.meta.kind, &entry.video_id) {
                if entry.last_stream.is_none() {
                    entry.last_stream = old.last_stream.clone();
                }
                (old.watched, old.times_watched)
            } else {
                (false, 0)
            };
        entry.times_watched = if entry.watched {
            if !prev_watched || entry.times_watched > prev_times {
                prev_times.saturating_add(1).max(entry.times_watched).max(1)
            } else {
                prev_times.max(entry.times_watched).max(1)
            }
        } else {
            prev_times.max(entry.times_watched)
        };
        self.history
            .retain(|old| old.meta.kind != entry.meta.kind || old.video_id != entry.video_id);
        self.history.insert(0, entry);
    }

    pub fn load() -> Result<Self, String> {
        Self::read(&directory()?)
    }

    pub fn save(&self) -> Result<(), String> {
        self.write(&directory()?)
    }

    fn validate(&self) -> Result<(), String> {
        for entry in &self.history {
            if entry.video_id.is_empty()
                || [entry.position, entry.duration]
                    .iter()
                    .any(|value| !value.is_finite() || *value < 0.0)
            {
                return Err("The profile contains invalid playback data.".into());
            }
        }
        Ok(())
    }

    fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Ok(metadata) if metadata.is_file() => {}
            _ => return Err("Cannot access your Lumenfin profile.".into()),
        }
        let file = File::open(path).map_err(|_| "Cannot open your Lumenfin profile.")?;
        let data: Self = serde_json::from_reader(BufReader::new(file))
            .map_err(|_| "Cannot read your profile. Check profile.json.")?;
        data.validate()?;
        Ok(data)
    }

    fn write(&self, dir: &Path) -> Result<(), String> {
        self.validate()?;
        let private = "Cannot secure your Lumenfin data folder.";
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|_| private)?;
        let info = dir.symlink_metadata().map_err(|_| private)?;
        if !info.is_dir() {
            return Err(private.into());
        }
        if info.mode() & 0o777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|_| private)?;
        }
        let failure = "Cannot save your Lumenfin profile.";
        let mut tmp = NamedTempFile::new_in(dir).map_err(|_| failure)?;
        {
            let mut writer = BufWriter::new(&mut tmp);
            serde_json::to_writer(&mut writer, self).map_err(|_| failure)?;
            writer.flush().map_err(|_| failure)?;
        }
        tmp.as_file().sync_all().map_err(|_| failure)?;
        tmp.persist(dir.join(FILE)).map_err(|_| failure)?;
        File::open(dir)
            .and_then(|folder| folder.sync_all())
            .map_err(|_| failure.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, position: f64) -> Entry {
        Entry {
            meta: Meta {
                kind: "series".into(),
                ..Meta::default()
            },
            video_id: id.into(),
            position,
            duration: 90.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        }
    }

    #[test]
    fn saved_stream_persists_and_matches_rotated_tokens_and_torrents() {
        let mut data = Data::default();
        let saved = SavedStream {
            url: Url::parse("https://aio.example/resolve/old-token-123").unwrap(),
            name: "[TB] 4K HDR".into(),
            description: "Movie.2025.2160p.mkv".into(),
            label: "[TB] 4K HDR\nMovie.2025.2160p.mkv".into(),
            binge_group: Some("aio|tb".into()),
            headers: BTreeMap::new(),
            provider_url: Some(Url::parse("https://aio.example/manifest.json").unwrap()),
        };
        let mut e = entry("tt1", 42.0);
        e.last_stream = Some(saved.clone());
        data.record(e);
        data.record(entry("tt1", 90.0));
        assert_eq!(data.history[0].last_stream.as_ref(), Some(&saved));

        let fresh_a = Stream {
            binge_group: None,
            name: "[TB] 1080p".into(),
            description: "Movie.2025.1080p.mkv".into(),
            label: "[TB] 1080p\nMovie.2025.1080p.mkv".into(),
            url: Url::parse("https://aio.example/resolve/other-token").unwrap(),
            external: false,
            headers: BTreeMap::new(),
            subtitles: vec![],
        };
        let fresh_b = Stream {
            binge_group: Some("aio|tb".into()),
            name: "[TB] 4K HDR".into(),
            description: "Movie.2025.2160p.mkv".into(),
            label: "[TB] 4K HDR\nMovie.2025.2160p.mkv".into(),
            url: Url::parse("https://aio.example/resolve/brand-new-token-999").unwrap(),
            external: false,
            headers: BTreeMap::new(),
            subtitles: vec![],
        };
        let list = vec![(0, &fresh_a), (0, &fresh_b)];
        assert_eq!(saved.find_match_index(&list, &[]), Some(1));

        let hash = "0123456789abcdef0123456789abcdef01234567";
        let saved_tor = SavedStream {
            url: Url::parse(&format!("http://127.0.0.1:11470/{hash}/2")).unwrap(),
            name: "P2P".into(),
            description: String::new(),
            label: String::new(),
            binge_group: None,
            headers: BTreeMap::new(),
            provider_url: None,
        };
        let fresh_tor = Stream {
            binge_group: None,
            name: "Different label".into(),
            description: String::new(),
            label: String::new(),
            url: Url::parse(&format!("http://127.0.0.1:44123/torrent/{hash}/2")).unwrap(),
            external: false,
            headers: BTreeMap::new(),
            subtitles: vec![],
        };
        assert_eq!(saved_tor.find_match_index(&[(0, &fresh_tor)], &[]), Some(0));
    }

    #[test]
    fn updates_keep_other_episodes_and_move_latest_first() {
        let mut data = Data::default();
        data.record(entry("tt1:1:1", 5.0));
        data.record(entry("tt1:1:2", 9.0));
        data.record(entry("tt1:1:1", 15.0));
        assert_eq!(data.history.len(), 2);
        assert_eq!(data.history[0].position, 15.0);
        assert_eq!(data.history[1].video_id, "tt1:1:2");
    }

    #[test]
    fn private_round_trip_and_failed_update() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let mut data = Data::read(&dir).unwrap();
        assert!(data.addons.is_empty());
        data.record(entry("tt1:1:1", 13.5));
        data.language = "eng".into();
        data.ui_scale = 125;
        data.window = WindowState {
            width: 1040.0,
            height: 680.0,
            maximized: true,
        };
        data.write(&dir).unwrap();
        let path = dir.join(FILE);
        let old = fs::metadata(&path).unwrap().ino();
        data.autoplay = true;
        data.write(&dir).unwrap();
        let current = fs::metadata(&path).unwrap();
        assert_ne!(old, current.ino());
        assert_eq!(current.mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
        data.record(entry("tt1:1:1", f64::NAN));
        assert!(data.write(&dir).is_err());
        let loaded = Data::read(&dir).unwrap();
        assert!(loaded.autoplay);
        assert_eq!(loaded.language, "eng");
        assert_eq!(loaded.ui_scale, 125);
        assert_eq!(
            loaded.window,
            WindowState {
                width: 1040.0,
                height: 680.0,
                maximized: true,
            }
        );
        assert_eq!(
            WindowState {
                width: f32::NAN,
                height: 12.0,
                maximized: false,
            }
            .sanitized(),
            WindowState {
                width: WINDOW_DEFAULT_WIDTH,
                height: WINDOW_MIN_HEIGHT,
                maximized: false,
            }
        );
        assert_eq!(loaded.history[0].position, 13.5);
    }

    #[test]
    fn corrupt_data_is_never_reported_as_an_empty_profile() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(FILE), b"broken secret").unwrap();
        assert!(!Data::read(root.path()).err().unwrap().contains("secret"));
    }

    #[test]
    fn css_hex_converts_to_mpv_argb_and_gpui_rgba() {
        assert_eq!(css_hex_to_mpv_argb("#000000B3"), "#B3000000");
        assert_eq!(css_hex_to_mpv_argb("#00000000"), "#00000000");
        assert_eq!(css_hex_to_mpv_argb("#000000FF"), "#FF000000");
        assert_eq!(css_hex_to_mpv_argb("#151515cc"), "#CC151515");
        assert_eq!(css_hex_to_mpv_argb("#f6c700"), "#F6C700");
        assert_eq!(css_hex_to_mpv_argb("invalid"), "#FFFFFF");

        assert_eq!(parse_css_hex_rgba("#000000B3"), Some(0x000000B3));
        assert_eq!(parse_css_hex_rgba("#FFFFFF"), Some(0xFFFFFFFF));
        assert_eq!(parse_css_hex_rgba("#F6C700"), Some(0xF6C700FF));
        assert_eq!(parse_css_hex_rgba("#00000000"), Some(0x00000000));
        assert_eq!(parse_css_hex_rgba("nope"), None);
    }

    #[test]
    fn player_prefs_defaults_round_trip_clamping_and_mpv_helpers() {
        let legacy = r#"{"addons":[],"library":[],"history":[],"language":"eng","autoplay":true}"#;
        let parsed: Data = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.player_prefs, PlayerPrefs::default());

        let partial: PlayerPrefs = serde_json::from_str(r#"{"sub_bold":true}"#).unwrap();
        assert!(partial.sub_bold);
        assert!(partial.ass_styling);
        assert_eq!(partial.sub_size_pct, 100);
        assert_eq!(partial.sub_offset_pct, 10);
        assert_eq!(partial.sub_color, "#FFFFFF");
        assert_eq!(partial.sub_bg_color, "#000000B3");
        assert_eq!(partial.sub_outline_color, "#000000");
        assert_eq!(partial.playback_speed, 1.0);
        assert_eq!(partial.volume, VOLUME_DEFAULT);
        assert_eq!(partial.next_video_countdown_secs, 10);
        assert_eq!(partial.audio_leveler, AudioLeveler::Off);
        assert_eq!(partial.audio_channels, AudioChannels::Auto);
        assert_eq!(partial.hwdec_mode, HwdecMode::Auto);
        assert!(!partial.pause_on_minimize);
        assert!(!partial.custom_mpv_config);

        let dirty = PlayerPrefs {
            secondary_sub_language: " SPA ".into(),
            secondary_audio_language: " JPN ".into(),
            sub_size_pct: 999,
            sub_offset_pct: 99,
            sub_color: "not-a-hex".into(),
            sub_bg_color: "#151515cc".into(),
            sub_outline_color: "bad".into(),
            sub_bold: true,
            ass_styling: false,
            playback_speed: f64::NAN,
            volume: 250.0,
            next_video_countdown_secs: 120,
            audio_leveler: AudioLeveler::Medium,
            audio_channels: AudioChannels::Surround51,
            hwdec_mode: HwdecMode::Vaapi,
            pause_on_minimize: true,
            custom_mpv_config: true,
        };
        let clean = dirty.sanitized();
        assert_eq!(clean.secondary_sub_language, "spa");
        assert_eq!(clean.secondary_audio_language, "jpn");
        assert_eq!(clean.sub_size_pct, SUB_SIZE_MAX);
        assert_eq!(clean.sub_offset_pct, SUB_OFFSET_MAX);
        assert_eq!(clean.sub_color, "#FFFFFF");
        assert_eq!(clean.sub_bg_color, "#151515CC");
        assert_eq!(clean.sub_outline_color, "#000000");
        assert_eq!(clean.playback_speed, PLAYBACK_SPEED_DEFAULT);
        assert_eq!(clean.volume, VOLUME_MAX);
        assert_eq!(clean.next_video_countdown_secs, NEXT_VIDEO_COUNTDOWN_MAX);
        assert_eq!(clean.audio_leveler, AudioLeveler::Medium);
        assert_eq!(clean.audio_channels, AudioChannels::Surround51);
        assert_eq!(clean.hwdec_mode, HwdecMode::Vaapi);
        assert!(clean.pause_on_minimize);
        assert!(clean.custom_mpv_config);

        assert_eq!(clean.mpv_slang("eng"), "eng,spa");
        assert_eq!(clean.mpv_slang("spa"), "spa");
        assert_eq!(clean.mpv_slang(""), "spa");
        assert_eq!(clean.mpv_alang("eng"), "eng,jpn");
        assert_eq!(clean.mpv_sub_pos(), 70);
        assert_eq!(clean.mpv_sub_scale(), 2.0);
        assert_eq!(clean.mpv_sub_ass_override(), "force");
        assert_eq!(clean.mpv_sub_back_color(), "#CC151515");
        assert_eq!(clean.mpv_af(), AudioLeveler::Medium.mpv_af());
        assert_eq!(clean.mpv_audio_channels(), "5.1");

        let default_prefs = PlayerPrefs::default();
        assert_eq!(default_prefs.mpv_sub_pos(), 90);
        assert_eq!(default_prefs.mpv_sub_scale(), 1.0);
        assert_eq!(default_prefs.mpv_sub_ass_override(), "no");
        assert_eq!(default_prefs.mpv_sub_back_color(), "#B3000000");
        assert_eq!(default_prefs.mpv_slang(""), "");
        assert_eq!(default_prefs.mpv_af(), "");
        assert_eq!(default_prefs.mpv_audio_channels(), "auto-safe");
        assert_eq!(default_prefs.audio_channels, AudioChannels::Auto);
        assert_eq!(default_prefs.hwdec_mode, HwdecMode::Auto);
        assert!(!default_prefs.pause_on_minimize);
        assert!(!default_prefs.custom_mpv_config);
    }

    #[test]
    fn audio_channels_defaults_serde_round_trip_and_mpv_values() {
        assert_eq!(AudioChannels::default(), AudioChannels::Auto);
        assert_eq!(
            AudioChannels::ALL,
            [
                AudioChannels::Auto,
                AudioChannels::Stereo,
                AudioChannels::Surround51,
                AudioChannels::Surround71,
            ]
        );

        for (channels, expected_json, expected_label, expected_mpv) in [
            (AudioChannels::Auto, r#""auto""#, "Auto", "auto-safe"),
            (AudioChannels::Stereo, r#""stereo""#, "Stereo", "stereo"),
            (AudioChannels::Surround51, r#""5.1""#, "5.1", "5.1"),
            (AudioChannels::Surround71, r#""7.1""#, "7.1", "7.1"),
        ] {
            assert_eq!(serde_json::to_string(&channels).unwrap(), expected_json);
            assert_eq!(
                serde_json::from_str::<AudioChannels>(expected_json).unwrap(),
                channels
            );
            assert_eq!(channels.label(), expected_label);
            assert!(!channels.description().is_empty());
            assert_eq!(channels.mpv_value(), expected_mpv);
        }

        let prefs: PlayerPrefs = serde_json::from_str(r#"{"audio_channels":"7.1"}"#).unwrap();
        assert_eq!(prefs.audio_channels, AudioChannels::Surround71);
        assert_eq!(prefs.mpv_audio_channels(), "7.1");
    }

    #[test]
    fn hwdec_mode_defaults_serde_round_trip_and_mpv_values() {
        assert_eq!(HwdecMode::default(), HwdecMode::Auto);
        assert_eq!(
            HwdecMode::ALL,
            [
                HwdecMode::Auto,
                HwdecMode::Off,
                HwdecMode::Vaapi,
                HwdecMode::Nvdec,
            ]
        );

        for (mode, expected_json, expected_label, expected_embedded, expected_external) in [
            (
                HwdecMode::Auto,
                r#""auto""#,
                "Auto",
                "auto-copy-safe",
                "auto-safe",
            ),
            (HwdecMode::Off, r#""off""#, "Off", "no", "no"),
            (
                HwdecMode::Vaapi,
                r#""vaapi""#,
                "VA-API",
                "vaapi-copy",
                "vaapi",
            ),
            (
                HwdecMode::Nvdec,
                r#""nvdec""#,
                "NVDEC",
                "nvdec-copy",
                "nvdec",
            ),
        ] {
            assert_eq!(serde_json::to_string(&mode).unwrap(), expected_json);
            assert_eq!(
                serde_json::from_str::<HwdecMode>(expected_json).unwrap(),
                mode
            );
            assert_eq!(mode.label(), expected_label);
            assert!(!mode.description().is_empty());
            assert_eq!(mode.mpv_embedded_value(), expected_embedded);
            assert_eq!(mode.mpv_external_value(), expected_external);
        }

        let prefs: PlayerPrefs = serde_json::from_str(
            r#"{"hwdec_mode":"nvdec","pause_on_minimize":true,"custom_mpv_config":true}"#,
        )
        .unwrap();
        assert_eq!(prefs.hwdec_mode, HwdecMode::Nvdec);
        assert!(prefs.pause_on_minimize);
        assert!(prefs.custom_mpv_config);

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let mut data = Data::default();
        data.player_prefs.audio_channels = AudioChannels::Stereo;
        data.player_prefs.hwdec_mode = HwdecMode::Nvdec;
        data.player_prefs.pause_on_minimize = true;
        data.player_prefs.custom_mpv_config = true;
        data.write(&dir).unwrap();

        let reloaded = Data::read(&dir).unwrap();
        assert_eq!(reloaded.player_prefs.audio_channels, AudioChannels::Stereo);
        assert_eq!(reloaded.player_prefs.hwdec_mode, HwdecMode::Nvdec);
        assert!(reloaded.player_prefs.pause_on_minimize);
        assert!(reloaded.player_prefs.custom_mpv_config);
    }

    #[test]
    fn ensure_custom_mpv_config_file_creates_privately_is_idempotent_and_rejects_bad_paths() {
        let root = tempfile::tempdir().unwrap();
        let nested_dir = root.path().join("config").join("lumenfin");
        let conf_path = nested_dir.join("mpv.conf");

        let created = ensure_custom_mpv_config_file(&conf_path).unwrap();
        assert_eq!(created, conf_path);
        assert_eq!(fs::metadata(&nested_dir).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&conf_path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            fs::read_to_string(&conf_path).unwrap(),
            "# Lumenfin custom mpv.conf\n# Applied on next playback.\n"
        );

        let user_edit = "# custom\nvolume=75\nhwdec=vaapi-copy\n";
        fs::write(&conf_path, user_edit).unwrap();
        let original_ino = fs::metadata(&conf_path).unwrap().ino();

        let existing = ensure_custom_mpv_config_file(&conf_path).unwrap();
        assert_eq!(existing, conf_path);
        assert_eq!(fs::read_to_string(&conf_path).unwrap(), user_edit);
        assert_eq!(fs::metadata(&conf_path).unwrap().ino(), original_ino);

        assert!(ensure_custom_mpv_config_file(Path::new("lumenfin/mpv.conf")).is_err());
        assert!(ensure_custom_mpv_config_file(&nested_dir).is_err());

        if let Some(default_path) = custom_mpv_config_path() {
            assert!(default_path.is_absolute());
            assert!(default_path.ends_with(Path::new("lumenfin").join("mpv.conf")));
        }
    }

    #[test]
    fn display_path_with_tilde_shortens_only_home_descendants() {
        assert_eq!(
            display_path_with_tilde(Path::new("/etc/mpv/mpv.conf")),
            "/etc/mpv/mpv.conf"
        );

        if let Some(home) = dirs::home_dir() {
            let nested = home.join(".config").join("lumenfin").join("mpv.conf");
            assert_eq!(
                display_path_with_tilde(&nested),
                "~/.config/lumenfin/mpv.conf"
            );
            assert_eq!(display_path_with_tilde(&home), "~");

            if let Some(name) = home.file_name().and_then(|n| n.to_str()) {
                let sibling = home
                    .with_file_name(format!("{name}-sibling"))
                    .join("mpv.conf");
                assert_eq!(
                    display_path_with_tilde(&sibling),
                    sibling.display().to_string()
                );
            }
        }
    }

    #[test]
    fn audio_leveler_defaults_serde_round_trip_and_mpv_filters() {
        assert_eq!(AudioLeveler::default(), AudioLeveler::Off);

        for (leveler, expected_json, expected_af) in [
            (AudioLeveler::Off, r#""off""#, ""),
            (
                AudioLeveler::Light,
                r#""light""#,
                "lavfi=[acompressor=threshold=-20dB:ratio=2.5:attack=25:release=350:makeup=1.6:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]",
            ),
            (
                AudioLeveler::Medium,
                r#""medium""#,
                "lavfi=[acompressor=threshold=-24dB:ratio=4:attack=25:release=350:makeup=2.5:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]",
            ),
            (
                AudioLeveler::Strong,
                r#""strong""#,
                "lavfi=[acompressor=threshold=-28dB:ratio=6:attack=25:release=350:makeup=3.5:knee=6:link=maximum,equalizer=f=2500:t=o:w=1.5:g=2.5,alimiter=limit=0.85:attack=5:release=50:level=disabled]",
            ),
        ] {
            assert_eq!(serde_json::to_string(&leveler).unwrap(), expected_json);
            assert_eq!(
                serde_json::from_str::<AudioLeveler>(expected_json).unwrap(),
                leveler
            );
            assert_eq!(leveler.mpv_af(), expected_af);
        }

        let prefs: PlayerPrefs = serde_json::from_str(r#"{"audio_leveler":"strong"}"#).unwrap();
        assert_eq!(prefs.audio_leveler, AudioLeveler::Strong);
        assert_eq!(prefs.mpv_af(), AudioLeveler::Strong.mpv_af());

        let missing: PlayerPrefs = serde_json::from_str(r#"{}"#).unwrap();
        assert_eq!(missing.audio_leveler, AudioLeveler::Off);
    }

    #[test]
    fn volume_sanitizes_updates_and_persists_across_restarts() {
        assert_eq!(sanitize_volume(-5.0), 0.0);
        assert_eq!(sanitize_volume(250.0), VOLUME_MAX);
        assert_eq!(sanitize_volume(f64::NAN), VOLUME_DEFAULT);
        assert_eq!(sanitize_volume(f64::INFINITY), VOLUME_DEFAULT);
        let neg_zero = sanitize_volume(-0.0);
        assert_eq!(neg_zero.to_bits(), 0.0_f64.to_bits());

        let mut prefs = PlayerPrefs::default();
        assert!(!prefs.update_volume(100.0));
        assert!(!prefs.update_volume(100.005));
        assert!(prefs.update_volume(42.0));
        assert_eq!(prefs.volume, 42.0);
        assert!(!prefs.update_volume(42.004));
        assert!(prefs.update_volume(250.0));
        assert_eq!(prefs.volume, VOLUME_MAX);
        assert!(prefs.update_volume(-5.0));
        assert_eq!(prefs.volume.to_bits(), 0.0_f64.to_bits());
        assert!(prefs.update_volume(f64::NAN));
        assert_eq!(prefs.volume, VOLUME_DEFAULT);

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let mut data = Data::default();
        assert!(data.player_prefs.update_volume(37.0));
        data.write(&dir).unwrap();

        let reloaded = Data::read(&dir).unwrap();
        assert_eq!(reloaded.player_prefs.volume, 37.0);
    }

    #[test]
    fn shared_playback_and_subtitle_bounds_are_consistent() {
        const {
            assert!(SUB_SIZE_MIN < SUB_SIZE_MAX);
            assert!(SUB_SIZE_STEP > 0);
        }
        assert!(!PLAYBACK_SPEED_PRESETS.is_empty());
        assert!(PLAYBACK_SPEED_PRESETS.contains(&PLAYBACK_SPEED_DEFAULT));
        for &preset in PLAYBACK_SPEED_PRESETS {
            assert!((PLAYBACK_SPEED_MIN..=PLAYBACK_SPEED_MAX).contains(&preset));
        }
        assert!((SUB_SIZE_MIN..=SUB_SIZE_MAX).contains(&SUB_SIZE_DEFAULT));
    }

    #[test]
    fn history_lookup_helpers_distinguish_kind_and_video_id() {
        let mut data = Data::default();
        let mut movie_entry = entry("tt42", 120.0);
        movie_entry.meta.kind = "movie".into();
        movie_entry.watched = true;

        let mut series_entry = entry("tt42", 30.0);
        series_entry.meta.kind = "series".into();
        series_entry.watched = false;

        data.record(movie_entry);
        data.record(series_entry);

        assert_eq!(
            data.history_entry("movie", "tt42").map(|e| e.position),
            Some(120.0)
        );
        assert_eq!(
            data.history_entry("series", "tt42").map(|e| e.position),
            Some(30.0)
        );
        assert!(data.history_entry("anime", "tt42").is_none());

        assert!(data.is_video_watched("movie", "tt42"));
        assert!(!data.is_video_watched("series", "tt42"));
        assert!(!data.is_video_watched("anime", "tt42"));
    }

    #[test]
    fn times_watched_increments_on_rewatch_and_deserializes_legacy_entries() {
        let legacy = r#"{
            "meta":{"id":"tt0133093","kind":"movie","name":"The Matrix","poster":null,"background":null,"description":null,"year":null,"rating":null,"genres":[],"videos":[],"runtime":null,"cast":[],"trailer":null},
            "video_id":"tt0133093",
            "position":120.0,
            "duration":120.0,
            "watched":true
        }"#;
        let parsed: Entry = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.times_watched, 0);
        assert!(parsed.watched);

        let mut data = Data::default();
        let make_movie = |position: f64, watched: bool| Entry {
            meta: Meta {
                id: "tt0133093".into(),
                kind: "movie".into(),
                name: "The Matrix".into(),
                ..Meta::default()
            },
            video_id: "tt0133093".into(),
            position,
            duration: 7200.0,
            watched,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        };

        data.record(make_movie(100.0, false));
        assert_eq!(data.history[0].times_watched, 0);

        data.record(make_movie(7200.0, true));
        assert!(data.history[0].watched);
        assert_eq!(data.history[0].times_watched, 1);

        data.record(make_movie(7200.0, true));
        assert_eq!(data.history[0].times_watched, 1);

        data.record(make_movie(600.0, false));
        assert!(!data.history[0].watched);
        assert_eq!(data.history[0].times_watched, 1);

        data.record(make_movie(7200.0, true));
        assert!(data.history[0].watched);
        assert_eq!(data.history[0].times_watched, 2);
    }

    #[test]
    fn record_stamps_updated_at_and_never_auto_marks_watched_by_percentage() {
        let mut data = Data::default();
        let mut near_end = entry("tt99:1:1", 1770.0);
        near_end.duration = 1800.0;
        near_end.watched = false;
        near_end.updated_at = 0;

        data.record(near_end);
        let saved = &data.history[0];
        assert!(saved.updated_at > 0);
        assert!(!saved.watched);
        assert_eq!(saved.position, 1770.0);
        assert_eq!(saved.duration, 1800.0);

        let mut explicit = entry("tt99:1:2", 500.0);
        explicit.updated_at = 1_700_000_000_000;
        data.record(explicit);
        assert_eq!(data.history[0].updated_at, 1_700_000_000_000);

        let legacy = r#"{"addons":[],"library":[],"history":[],"language":"eng","autoplay":false}"#;
        let parsed: Data = serde_json::from_str(legacy).unwrap();
        assert!(parsed.sync_account.is_none());
        assert!(parsed.library_updated_at.is_empty());
        assert!(parsed.library_removed.is_empty());
    }
}
