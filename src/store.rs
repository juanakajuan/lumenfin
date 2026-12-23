use crate::{
    addon::{Addon, Meta, Stream, Video},
    profiles::{
        CloneAddonsMode, CloneAddonsResult, MAIN_PROFILE_ID, PROFILE_NAME_MAX_CHARS, PinCode,
        PinHash, ProfileAvatarColor, ProfileId, ProfileLockTimeout, ProfileMeta,
        generate_random_hex_id, validate_profile_name,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{BufReader, BufWriter, ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, OnceLock},
    thread,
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
}

fn default_active_profile_id() -> ProfileId {
    ProfileId::main()
}

fn default_profiles() -> Vec<StoredProfile> {
    vec![StoredProfile {
        meta: ProfileMeta::main_default(),
        payload: None,
    }]
}

pub const LIST_WATCH_LATER: &str = "watch_later";
pub const LIST_FOLLOWING: &str = "following";
pub const LIST_FAVORITES: &str = "favorites";
pub const CUSTOM_LIST_NAME_MAX_CHARS: usize = 60;

const RESERVED_LIST_NAMES: [&str; 5] = [
    "watch later",
    "following",
    "favorites",
    "watched",
    "local files",
];

pub fn is_builtin_list_id(id: &str) -> bool {
    matches!(id, LIST_WATCH_LATER | LIST_FOLLOWING | LIST_FAVORITES)
}

pub fn list_item_key(list_id: &str, kind: &str, id: &str) -> String {
    format!("{list_id}|{kind}:{id}")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomList {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub position: i64,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMembership {
    pub list_id: String,
    pub kind: String,
    pub meta_id: String,
    #[serde(default)]
    pub added_at_ms: i64,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseNotificationState {
    pub kind: String,
    pub meta_id: String,
    #[serde(default)]
    pub updated_at_ms: i64,
    #[serde(default)]
    pub removed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchLaterTransition {
    None,
    RemovedCompletedMovie,
    MovedSeriesToFollowing,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ProfilePayload {
    #[serde(default)]
    pub sync_account: Option<crate::sync::SyncAccount>,
    #[serde(default)]
    pub addons: Vec<Addon>,
    #[serde(default)]
    pub library: Vec<Meta>,
    #[serde(default)]
    pub library_updated_at: BTreeMap<String, i64>,
    #[serde(default)]
    pub library_removed: BTreeMap<String, i64>,
    #[serde(default)]
    pub custom_lists: Vec<CustomList>,
    #[serde(default)]
    pub list_items: BTreeMap<String, ListMembership>,
    #[serde(default)]
    pub saved_metas: BTreeMap<String, Meta>,
    #[serde(default)]
    pub local_files: Vec<Meta>,
    #[serde(default)]
    pub library_migrated_v2: bool,
    #[serde(default)]
    pub history: Vec<Entry>,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub autoplay: bool,
    #[serde(default = "default_true")]
    pub show_spotlight: bool,
    #[serde(default)]
    pub blur_unwatched: bool,
    #[serde(default)]
    pub show_player_clock: bool,
    #[serde(default)]
    pub show_player_stats: bool,
    #[serde(default = "default_true")]
    pub skip_segments_enabled: bool,
    #[serde(default = "default_seek")]
    pub seek_seconds: i64,
    #[serde(default)]
    pub search_history: Vec<String>,
    #[serde(default)]
    pub episode_notifications: BTreeSet<String>,
    #[serde(default)]
    pub notified_episodes: BTreeSet<String>,
    #[serde(default)]
    pub release_notifications: BTreeSet<String>,
    #[serde(default)]
    pub release_notification_states: BTreeMap<String, ReleaseNotificationState>,
    #[serde(default)]
    pub notified_releases: BTreeSet<String>,
    #[serde(default)]
    pub player_prefs: PlayerPrefs,
}

impl Default for ProfilePayload {
    fn default() -> Self {
        Self {
            sync_account: None,
            addons: vec![],
            library: vec![],
            library_updated_at: BTreeMap::new(),
            library_removed: BTreeMap::new(),
            custom_lists: vec![],
            list_items: BTreeMap::new(),
            saved_metas: BTreeMap::new(),
            local_files: vec![],
            library_migrated_v2: true,
            history: vec![],
            language: String::new(),
            autoplay: false,
            show_spotlight: true,
            blur_unwatched: false,
            show_player_clock: false,
            show_player_stats: false,
            skip_segments_enabled: true,
            seek_seconds: default_seek(),
            search_history: vec![],
            episode_notifications: BTreeSet::new(),
            notified_episodes: BTreeSet::new(),
            release_notifications: BTreeSet::new(),
            release_notification_states: BTreeMap::new(),
            notified_releases: BTreeSet::new(),
            player_prefs: PlayerPrefs::default(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct StoredProfile {
    #[serde(flatten)]
    pub meta: ProfileMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<ProfilePayload>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Data {
    #[serde(default = "default_active_profile_id")]
    pub active_profile_id: ProfileId,
    #[serde(default = "default_profiles")]
    pub profiles: Vec<StoredProfile>,
    #[serde(default)]
    pub sync_account: Option<crate::sync::SyncAccount>,
    pub addons: Vec<Addon>,
    #[serde(default)]
    pub library: Vec<Meta>,
    #[serde(default)]
    pub library_updated_at: BTreeMap<String, i64>,
    #[serde(default)]
    pub library_removed: BTreeMap<String, i64>,
    #[serde(default)]
    pub custom_lists: Vec<CustomList>,
    #[serde(default)]
    pub list_items: BTreeMap<String, ListMembership>,
    #[serde(default)]
    pub saved_metas: BTreeMap<String, Meta>,
    #[serde(default)]
    pub local_files: Vec<Meta>,
    #[serde(default)]
    pub library_migrated_v2: bool,
    pub history: Vec<Entry>,
    pub language: String,
    pub autoplay: bool,
    #[serde(default)]
    pub external_player: bool,
    #[serde(default)]
    pub nav_style: NavStyle,
    #[serde(default = "default_true")]
    pub show_spotlight: bool,
    #[serde(default = "default_true")]
    pub spotlight_autoplay: bool,
    #[serde(default)]
    pub blur_unwatched: bool,
    #[serde(default)]
    pub show_player_clock: bool,
    #[serde(default)]
    pub show_player_stats: bool,
    #[serde(default = "default_true")]
    pub skip_segments_enabled: bool,
    #[serde(default = "default_seek")]
    pub seek_seconds: i64,
    #[serde(default)]
    pub search_history: Vec<String>,
    #[serde(default)]
    pub episode_notifications: BTreeSet<String>,
    #[serde(default)]
    pub notified_episodes: BTreeSet<String>,
    #[serde(default)]
    pub release_notifications: BTreeSet<String>,
    #[serde(default)]
    pub release_notification_states: BTreeMap<String, ReleaseNotificationState>,
    #[serde(default)]
    pub notified_releases: BTreeSet<String>,
    #[serde(default)]
    pub dismissed_server_warning: bool,
    #[serde(default = "default_theme")]
    pub theme_id: String,
    #[serde(default)]
    pub interface_language: crate::i18n::InterfaceLanguage,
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
    #[serde(default)]
    pub discord_rich_presence: bool,
    #[serde(default)]
    pub discord_client_id: String,
    #[serde(default)]
    pub downloads: Vec<crate::downloads::DownloadItem>,
}

impl Default for Data {
    fn default() -> Self {
        let mut data = Self {
            active_profile_id: default_active_profile_id(),
            profiles: default_profiles(),
            sync_account: None,
            addons: vec![],
            library: vec![],
            library_updated_at: BTreeMap::new(),
            library_removed: BTreeMap::new(),
            custom_lists: vec![],
            list_items: BTreeMap::new(),
            saved_metas: BTreeMap::new(),
            local_files: vec![],
            library_migrated_v2: true,
            history: vec![],
            language: String::new(),
            autoplay: false,
            external_player: false,
            nav_style: NavStyle::Minimalistic,
            show_spotlight: true,
            spotlight_autoplay: true,
            blur_unwatched: false,
            show_player_clock: false,
            show_player_stats: false,
            skip_segments_enabled: true,
            seek_seconds: 10,
            search_history: vec![],
            episode_notifications: BTreeSet::new(),
            notified_episodes: BTreeSet::new(),
            release_notifications: BTreeSet::new(),
            release_notification_states: BTreeMap::new(),
            notified_releases: BTreeSet::new(),
            dismissed_server_warning: false,
            theme_id: default_theme(),
            interface_language: crate::i18n::InterfaceLanguage::default(),
            ui_scale: default_ui_scale(),
            window: WindowState::default(),
            torrent_profile: TorrentProfile::Default,
            cache_size_gb: default_cache_size_gb(),
            player_prefs: PlayerPrefs::default(),
            discord_rich_presence: false,
            discord_client_id: String::new(),
            downloads: vec![],
        };
        data.normalize_profiles();
        data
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
            informational: false,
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

pub struct WatchCompletionPolicy;

impl WatchCompletionPolicy {
    pub const MINIMUM_DURATION_SECS: f64 = 60.0;
    pub const EPISODE_PROGRESS_THRESHOLD: f64 = 0.90;
    pub const EPISODE_MAX_REMAINING_SECS: f64 = 300.0;
    pub const MOVIE_PROGRESS_THRESHOLD: f64 = 0.93;
    pub const MOVIE_FALLBACK_PROGRESS_THRESHOLD: f64 = 0.90;
    pub const MOVIE_MAX_REMAINING_SECS: f64 = 480.0;
    pub const NEXT_EPISODE_ADVANCE_PROGRESS_THRESHOLD: f64 = 0.85;

    pub fn should_mark_watched(
        position_secs: f64,
        duration_secs: f64,
        is_series_episode: bool,
        ended: bool,
    ) -> bool {
        if ended {
            return true;
        }
        if !duration_secs.is_finite()
            || !position_secs.is_finite()
            || duration_secs < Self::MINIMUM_DURATION_SECS
            || position_secs <= 0.0
        {
            return false;
        }
        let progress = position_secs / duration_secs;
        let remaining = (duration_secs - position_secs).max(0.0);
        if is_series_episode {
            progress >= Self::EPISODE_PROGRESS_THRESHOLD
                && remaining <= Self::EPISODE_MAX_REMAINING_SECS
        } else {
            progress >= Self::MOVIE_PROGRESS_THRESHOLD
                || (progress >= Self::MOVIE_FALLBACK_PROGRESS_THRESHOLD
                    && remaining <= Self::MOVIE_MAX_REMAINING_SECS)
        }
    }

    pub fn should_mark_watched_when_advancing_next(
        position_secs: f64,
        duration_secs: f64,
        ended: bool,
    ) -> bool {
        if ended {
            return true;
        }
        if !duration_secs.is_finite()
            || !position_secs.is_finite()
            || duration_secs < Self::MINIMUM_DURATION_SECS
            || position_secs <= 0.0
        {
            return false;
        }
        let progress = position_secs / duration_secs;
        progress >= Self::NEXT_EPISODE_ADVANCE_PROGRESS_THRESHOLD
            || Self::should_mark_watched(position_secs, duration_secs, true, false)
    }
}

impl Entry {
    pub fn is_series_episode(&self) -> bool {
        self.meta.kind == "series"
            || self
                .meta
                .videos
                .iter()
                .any(|v| v.season > 0 || v.episode > 0)
            || (!self.meta.video_id().is_empty() && self.video_id != self.meta.video_id())
    }

    pub fn should_auto_mark_watched(&self, advancing_next: bool, ended: bool) -> bool {
        if advancing_next {
            WatchCompletionPolicy::should_mark_watched_when_advancing_next(
                self.position,
                self.duration,
                ended,
            )
        } else {
            WatchCompletionPolicy::should_mark_watched(
                self.position,
                self.duration,
                self.is_series_episode(),
                ended,
            )
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EpisodeWatchState {
    Unwatched,
    InProgress {
        progress: f32,
        position: f64,
        duration: f64,
    },
    Watched,
}

impl EpisodeWatchState {
    pub fn is_watched(self) -> bool {
        matches!(self, Self::Watched)
    }

    pub fn progress(self) -> Option<f32> {
        match self {
            Self::InProgress { progress, .. } => Some(progress),
            Self::Unwatched | Self::Watched => None,
        }
    }

    pub fn percent(self) -> Option<u8> {
        match self {
            Self::InProgress { progress, .. } => {
                Some((progress.clamp(0.0, 1.0) * 100.0).round().clamp(1.0, 99.0) as u8)
            }
            Self::Unwatched | Self::Watched => None,
        }
    }

    pub fn remaining_mins(self) -> Option<u64> {
        match self {
            Self::InProgress {
                position, duration, ..
            } if duration > position => Some(((duration - position) / 60.0).ceil().max(1.0) as u64),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeasonWatchSummary {
    pub watched: usize,
    pub total: usize,
}

impl SeasonWatchSummary {
    pub fn all_watched(self) -> bool {
        self.total > 0 && self.watched >= self.total
    }
}

pub fn released_episodes(videos: &[Video], today: chrono::NaiveDate) -> Vec<&Video> {
    let refs: Vec<&Video> = videos.iter().collect();
    released_episode_refs(&refs, today)
}

fn released_episode_refs<'a>(videos: &[&'a Video], today: chrono::NaiveDate) -> Vec<&'a Video> {
    let any_dated = videos.iter().any(|v| {
        v.released
            .as_deref()
            .and_then(crate::calendar::parse_ymd)
            .is_some()
    });
    if !any_dated {
        return videos.to_vec();
    }
    videos
        .iter()
        .copied()
        .filter(|v| {
            v.released
                .as_deref()
                .and_then(crate::calendar::parse_ymd)
                .is_some_and(|d| d <= today)
        })
        .collect()
}

pub fn library_key(kind: &str, id: &str) -> String {
    format!("{kind}:{id}")
}

fn directory() -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|base| base.join("lumenfin"))
        .ok_or_else(|| "Cannot find your local data folder.".to_owned())
}

pub fn custom_mpv_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|base| base.join("lumenfin").join("mpv.conf"))
}

fn format_path_with_tilde(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home
        && let Ok(rest) = path.strip_prefix(home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

pub fn display_path_with_tilde(path: &Path) -> String {
    format_path_with_tilde(path, dirs::home_dir().as_deref())
}

pub fn ensure_custom_mpv_config_file(path: &Path) -> Result<(), String> {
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
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            if path.is_file() {
                Ok(())
            } else {
                Err("Custom mpv config path must be a regular file.".to_owned())
            }
        }
        Err(_) => Err("Cannot create your custom mpv config file.".to_owned()),
    }
}

const FILE: &str = "profile.json";

fn sanitize_stored_profile_name(raw: &str, id: &ProfileId, ordinal: usize) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(PROFILE_NAME_MAX_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        if id.as_str() == MAIN_PROFILE_ID {
            "Main Profile".to_owned()
        } else {
            format!("Profile {ordinal}")
        }
    } else {
        trimmed.to_owned()
    }
}

fn validate_history_entries(entries: &[Entry]) -> Result<(), String> {
    for entry in entries {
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

fn merge_opt_string(target: &mut Option<String>, incoming: Option<String>) {
    if let Some(val) = incoming
        && !val.trim().is_empty()
    {
        *target = Some(val);
    }
}

pub(crate) fn merge_meta_preserve_richer(existing: &mut Meta, incoming: Meta) -> bool {
    let before = existing.clone();
    if !incoming.name.trim().is_empty() {
        existing.name = incoming.name;
    }
    if incoming.local.is_some() {
        existing.local = incoming.local;
    }
    merge_opt_string(&mut existing.poster, incoming.poster);
    merge_opt_string(&mut existing.background, incoming.background);
    merge_opt_string(&mut existing.logo, incoming.logo);
    merge_opt_string(&mut existing.poster_shape, incoming.poster_shape);
    merge_opt_string(&mut existing.description, incoming.description);
    merge_opt_string(&mut existing.year, incoming.year);
    merge_opt_string(&mut existing.rating, incoming.rating);
    if !incoming.genres.is_empty() {
        existing.genres = incoming.genres;
    }
    if !incoming.videos.is_empty() && incoming.videos.len() >= existing.videos.len() {
        existing.videos = incoming.videos;
    }
    merge_opt_string(&mut existing.default_video, incoming.default_video);
    merge_opt_string(&mut existing.runtime, incoming.runtime);
    if !incoming.cast.is_empty() {
        existing.cast = incoming.cast;
    }
    if !incoming.directors.is_empty() {
        existing.directors = incoming.directors;
    }
    if !incoming.writers.is_empty() {
        existing.writers = incoming.writers;
    }
    merge_opt_string(&mut existing.awards, incoming.awards);
    if incoming.trailer.is_some() {
        existing.trailer = incoming.trailer;
    }
    merge_opt_string(&mut existing.status, incoming.status);
    merge_opt_string(&mut existing.certification, incoming.certification);
    merge_opt_string(&mut existing.country, incoming.country);
    merge_opt_string(&mut existing.language, incoming.language);
    merge_opt_string(&mut existing.imdb_id, incoming.imdb_id);
    if !incoming.cast_members.is_empty() {
        existing.cast_members = incoming.cast_members;
    }
    if !incoming.trailers.is_empty() {
        existing.trailers = incoming.trailers;
    }
    for (season, url) in incoming.season_posters {
        if !url.trim().is_empty() {
            existing.season_posters.insert(season, url);
        }
    }
    *existing != before
}

fn upsert_meta_into_map(saved_metas: &mut BTreeMap<String, Meta>, meta: Meta) {
    if meta.kind.is_empty() || meta.id.is_empty() || meta.kind == "local" || meta.local.is_some() {
        return;
    }
    let key = library_key(&meta.kind, &meta.id);
    match saved_metas.entry(key) {
        std::collections::btree_map::Entry::Vacant(slot) => {
            slot.insert(meta);
        }
        std::collections::btree_map::Entry::Occupied(mut slot) => {
            merge_meta_preserve_richer(slot.get_mut(), meta);
        }
    }
}

fn promote_completed_history_entries(entries: &mut [Entry]) {
    for entry in entries {
        if !entry.watched && entry.should_auto_mark_watched(false, false) {
            entry.watched = true;
            entry.times_watched = entry.times_watched.max(1);
        }
    }
}

fn is_active_list_id(custom_lists: &[CustomList], list_id: &str) -> bool {
    is_builtin_list_id(list_id)
        || custom_lists
            .iter()
            .any(|list| list.id == list_id && !list.removed)
}

fn count_saved_titles(
    custom_lists: &[CustomList],
    list_items: &BTreeMap<String, ListMembership>,
    local_files: &[Meta],
) -> usize {
    let mut distinct: HashSet<(&str, &str)> = HashSet::new();
    for item in list_items.values() {
        if !item.removed && is_active_list_id(custom_lists, &item.list_id) {
            distinct.insert((item.kind.as_str(), item.meta_id.as_str()));
        }
    }
    distinct.len() + local_files.len()
}

fn validate_custom_list_name(
    raw: &str,
    custom_lists: &[CustomList],
    exclude_id: Option<&str>,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("List name cannot be empty.".to_owned());
    }
    if trimmed.chars().count() > CUSTOM_LIST_NAME_MAX_CHARS {
        return Err(format!(
            "List name must be at most {CUSTOM_LIST_NAME_MAX_CHARS} characters."
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("List name cannot contain control characters.".to_owned());
    }
    let lower = trimmed.to_lowercase();
    if RESERVED_LIST_NAMES.contains(&lower.as_str()) {
        return Err("That name is reserved for a built-in list.".to_owned());
    }
    if custom_lists.iter().any(|list| {
        !list.removed
            && exclude_id.is_none_or(|id| list.id != id)
            && list.name.to_lowercase() == lower
    }) {
        return Err("A list with that name already exists.".to_owned());
    }
    Ok(trimmed.to_owned())
}

#[expect(
    clippy::too_many_arguments,
    reason = "shared migration helper across active Data and inactive ProfilePayload"
)]
fn migrate_legacy_library_fields(
    library: &mut Vec<Meta>,
    library_updated_at: &mut BTreeMap<String, i64>,
    library_removed: &mut BTreeMap<String, i64>,
    list_items: &mut BTreeMap<String, ListMembership>,
    saved_metas: &mut BTreeMap<String, Meta>,
    local_files: &mut Vec<Meta>,
    library_migrated_v2: &mut bool,
    history: &[Entry],
    episode_notifications: &BTreeSet<String>,
    now_ms: i64,
) -> bool {
    if *library_migrated_v2 && library.is_empty() {
        return false;
    }
    let fallback_ts = if now_ms > 0 {
        now_ms
    } else {
        chrono::Utc::now().timestamp_millis().max(1)
    };
    for meta in std::mem::take(library) {
        if meta.kind == "local" || meta.local.is_some() {
            if !local_files
                .iter()
                .any(|existing| existing.kind == meta.kind && existing.id == meta.id)
            {
                local_files.push(meta);
            }
            continue;
        }
        if meta.kind.is_empty() || meta.id.is_empty() {
            continue;
        }
        let key = library_key(&meta.kind, &meta.id);
        let ts = library_updated_at
            .get(&key)
            .copied()
            .filter(|&t| t > 0)
            .unwrap_or(fallback_ts);
        let is_series = is_calendar_series_meta(&meta);
        let target_list = if is_series
            && (history
                .iter()
                .any(|entry| entry.meta.kind == meta.kind && entry.meta.id == meta.id)
                || episode_notifications.contains(&key))
        {
            LIST_FOLLOWING
        } else if !is_series
            && history.iter().any(|entry| {
                entry.watched && entry.meta.kind == meta.kind && entry.video_id == meta.video_id()
            })
        {
            LIST_FAVORITES
        } else {
            LIST_WATCH_LATER
        };
        let kind = meta.kind.clone();
        let meta_id = meta.id.clone();
        upsert_meta_into_map(saved_metas, meta);
        let item_key = list_item_key(target_list, &kind, &meta_id);
        match list_items.get(&item_key) {
            Some(existing) if existing.updated_at_ms >= ts => {}
            _ => {
                list_items.insert(
                    item_key,
                    ListMembership {
                        list_id: target_list.to_owned(),
                        kind,
                        meta_id,
                        added_at_ms: ts,
                        updated_at_ms: ts,
                        removed: false,
                    },
                );
            }
        }
    }
    library_updated_at.clear();
    library_removed.clear();
    *library_migrated_v2 = true;
    true
}

fn is_calendar_series_meta(meta: &Meta) -> bool {
    meta.local.is_none()
        && (meta.kind == "series"
            || meta.kind == "anime"
            || (meta.kind != "movie" && !meta.videos.is_empty()))
}

fn resolved_timestamp(now_ms: i64) -> i64 {
    if now_ms > 0 {
        now_ms
    } else {
        chrono::Utc::now().timestamp_millis()
    }
}

impl Data {
    pub fn migrate_legacy_library_to_lists(&mut self, now_ms: i64) -> bool {
        migrate_legacy_library_fields(
            &mut self.library,
            &mut self.library_updated_at,
            &mut self.library_removed,
            &mut self.list_items,
            &mut self.saved_metas,
            &mut self.local_files,
            &mut self.library_migrated_v2,
            &self.history,
            &self.episode_notifications,
            now_ms,
        )
    }

    pub fn normalize_profiles(&mut self) {
        let mut seen = HashSet::new();
        let mut normalized = Vec::new();
        let previous = std::mem::take(&mut self.profiles);

        for mut profile in previous {
            if ProfileId::parse(profile.meta.id.as_str()).is_err() {
                let candidate = if !seen.contains(&ProfileId::main()) {
                    ProfileId::main()
                } else {
                    let mut generated = ProfileId::generate();
                    while seen.contains(&generated) {
                        generated = ProfileId::generate();
                    }
                    generated
                };
                profile.meta.id = candidate;
            }
            if !seen.insert(profile.meta.id.clone()) {
                continue;
            }
            profile.meta.name = sanitize_stored_profile_name(
                &profile.meta.name,
                &profile.meta.id,
                normalized.len() + 1,
            );
            normalized.push(profile);
        }

        if normalized.is_empty() {
            normalized.push(StoredProfile {
                meta: ProfileMeta::main_default(),
                payload: None,
            });
            self.active_profile_id = ProfileId::main();
        } else if !normalized
            .iter()
            .any(|p| p.meta.id == self.active_profile_id)
        {
            let fallback_idx = normalized
                .iter()
                .position(|p| p.meta.id.as_str() == MAIN_PROFILE_ID)
                .unwrap_or(0);
            self.active_profile_id = normalized[fallback_idx].meta.id.clone();
            let top_level_empty = self.sync_account.is_none()
                && self.addons.is_empty()
                && self.library.is_empty()
                && self.list_items.is_empty()
                && self.custom_lists.is_empty()
                && self.local_files.is_empty()
                && self.history.is_empty();
            if top_level_empty && let Some(payload) = normalized[fallback_idx].payload.take() {
                self.apply_active_payload(payload);
            }
        }

        let migration_now_ms = chrono::Utc::now().timestamp_millis().max(1);
        self.migrate_legacy_library_to_lists(migration_now_ms);
        self.player_prefs = self.player_prefs.sanitized();
        if self.seek_seconds <= 0 {
            self.seek_seconds = default_seek();
        }

        for profile in &mut normalized {
            if profile.meta.id == self.active_profile_id {
                profile.payload = None;
            } else {
                let payload = profile.payload.get_or_insert_with(ProfilePayload::default);
                migrate_legacy_library_fields(
                    &mut payload.library,
                    &mut payload.library_updated_at,
                    &mut payload.library_removed,
                    &mut payload.list_items,
                    &mut payload.saved_metas,
                    &mut payload.local_files,
                    &mut payload.library_migrated_v2,
                    &payload.history,
                    &payload.episode_notifications,
                    migration_now_ms,
                );
                payload.player_prefs = payload.player_prefs.sanitized();
                if payload.seek_seconds <= 0 {
                    payload.seek_seconds = default_seek();
                }
            }
        }

        if !normalized.iter().any(|p| p.meta.is_admin) {
            if let Some(active) = normalized
                .iter_mut()
                .find(|p| p.meta.id == self.active_profile_id)
            {
                active.meta.is_admin = true;
            } else if let Some(first) = normalized.first_mut() {
                first.meta.is_admin = true;
            }
        }

        self.profiles = normalized;
    }

    fn apply_active_payload(&mut self, payload: ProfilePayload) {
        self.sync_account = payload.sync_account;
        self.addons = payload.addons;
        self.library = payload.library;
        self.library_updated_at = payload.library_updated_at;
        self.library_removed = payload.library_removed;
        self.custom_lists = payload.custom_lists;
        self.list_items = payload.list_items;
        self.saved_metas = payload.saved_metas;
        self.local_files = payload.local_files;
        self.library_migrated_v2 = payload.library_migrated_v2;
        self.history = payload.history;
        self.language = payload.language;
        self.autoplay = payload.autoplay;
        self.show_spotlight = payload.show_spotlight;
        self.blur_unwatched = payload.blur_unwatched;
        self.show_player_clock = payload.show_player_clock;
        self.show_player_stats = payload.show_player_stats;
        self.skip_segments_enabled = payload.skip_segments_enabled;
        self.seek_seconds = if payload.seek_seconds > 0 {
            payload.seek_seconds
        } else {
            default_seek()
        };
        self.search_history = payload.search_history;
        self.episode_notifications = payload.episode_notifications;
        self.notified_episodes = payload.notified_episodes;
        self.release_notifications = payload.release_notifications;
        self.release_notification_states = payload.release_notification_states;
        self.notified_releases = payload.notified_releases;
        self.player_prefs = payload.player_prefs.sanitized();
    }

    pub fn is_in_list(&self, list_id: &str, kind: &str, id: &str) -> bool {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return false;
        }
        self.list_items
            .get(&list_item_key(list_id, kind, id))
            .is_some_and(|item| !item.removed)
    }

    pub fn is_in_watch_later(&self, kind: &str, id: &str) -> bool {
        self.is_in_list(LIST_WATCH_LATER, kind, id)
    }

    pub fn is_following(&self, kind: &str, id: &str) -> bool {
        self.is_in_list(LIST_FOLLOWING, kind, id)
    }

    pub fn is_in_favorites(&self, kind: &str, id: &str) -> bool {
        self.is_in_list(LIST_FAVORITES, kind, id)
    }

    pub fn lists_containing(&self, kind: &str, id: &str) -> Vec<String> {
        let mut lists = Vec::new();
        for builtin in [LIST_WATCH_LATER, LIST_FOLLOWING, LIST_FAVORITES] {
            if self.is_in_list(builtin, kind, id) {
                lists.push(builtin.to_owned());
            }
        }
        for custom in self.active_custom_lists() {
            if self.is_in_list(&custom.id, kind, id) {
                lists.push(custom.id.clone());
            }
        }
        lists
    }

    pub fn active_custom_lists(&self) -> Vec<&CustomList> {
        let mut lists: Vec<&CustomList> = self
            .custom_lists
            .iter()
            .filter(|list| !list.removed)
            .collect();
        lists.sort_by(|a, b| {
            a.position
                .cmp(&b.position)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.id.cmp(&b.id))
        });
        lists
    }

    pub fn custom_list_by_id(&self, id: &str) -> Option<&CustomList> {
        self.custom_lists
            .iter()
            .find(|list| list.id == id && !list.removed)
    }

    pub fn list_metas(&self, list_id: &str) -> Vec<(Meta, i64)> {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return Vec::new();
        }
        let mut items: Vec<(Meta, i64)> = self
            .list_items
            .values()
            .filter(|item| !item.removed && item.list_id == list_id)
            .map(|item| {
                let meta = self
                    .saved_meta(&item.kind, &item.meta_id)
                    .cloned()
                    .or_else(|| {
                        self.history
                            .iter()
                            .find(|e| e.meta.kind == item.kind && e.meta.id == item.meta_id)
                            .map(|e| e.meta.clone())
                    })
                    .unwrap_or_else(|| Meta {
                        id: item.meta_id.clone(),
                        kind: item.kind.clone(),
                        ..Default::default()
                    });
                (meta, item.added_at_ms)
            })
            .collect();
        items.sort_by(|(meta_a, added_a), (meta_b, added_b)| {
            added_b
                .cmp(added_a)
                .then_with(|| meta_a.id.cmp(&meta_b.id))
                .then_with(|| meta_a.kind.cmp(&meta_b.kind))
        });
        items
    }

    pub fn list_item_count(&self, list_id: &str) -> usize {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return 0;
        }
        self.list_items
            .values()
            .filter(|item| !item.removed && item.list_id == list_id)
            .count()
    }

    pub fn total_saved_titles_count(&self) -> usize {
        count_saved_titles(&self.custom_lists, &self.list_items, &self.local_files)
    }

    pub fn saved_meta(&self, kind: &str, id: &str) -> Option<&Meta> {
        self.saved_metas.get(&library_key(kind, id))
    }

    pub fn saved_meta_mut(&mut self, kind: &str, id: &str) -> Option<&mut Meta> {
        self.saved_metas.get_mut(&library_key(kind, id))
    }

    pub fn upsert_saved_meta(&mut self, meta: Meta) {
        upsert_meta_into_map(&mut self.saved_metas, meta);
    }

    pub(crate) fn prune_saved_meta_if_orphaned(&mut self, kind: &str, id: &str) {
        let still_in_list = self.list_items.values().any(|item| {
            !item.removed
                && item.kind == kind
                && item.meta_id == id
                && is_active_list_id(&self.custom_lists, &item.list_id)
        });
        if still_in_list {
            return;
        }
        let key = library_key(kind, id);
        if self.release_notifications.contains(&key) || self.episode_notifications.contains(&key) {
            return;
        }
        self.saved_metas.remove(&key);
    }

    pub fn add_to_list(&mut self, list_id: &str, meta: Meta, now_ms: i64) -> bool {
        if !is_active_list_id(&self.custom_lists, list_id) {
            return false;
        }
        if meta.kind.is_empty()
            || meta.id.is_empty()
            || meta.kind == "local"
            || meta.local.is_some()
        {
            return false;
        }
        let ts = resolved_timestamp(now_ms);
        let kind = meta.kind.clone();
        let meta_id = meta.id.clone();
        self.upsert_saved_meta(meta);
        let key = list_item_key(list_id, &kind, &meta_id);
        let prev_updated = match self.list_items.get(&key) {
            Some(item) if !item.removed => return false,
            Some(item) => item.updated_at_ms,
            None => 0,
        };
        let updated_ts = ts.max(prev_updated.saturating_add(1));
        self.list_items.insert(
            key,
            ListMembership {
                list_id: list_id.to_owned(),
                kind,
                meta_id,
                added_at_ms: ts,
                updated_at_ms: updated_ts,
                removed: false,
            },
        );
        true
    }

    pub fn remove_from_list(&mut self, list_id: &str, kind: &str, id: &str, now_ms: i64) -> bool {
        let key = list_item_key(list_id, kind, id);
        let Some(existing) = self.list_items.get_mut(&key) else {
            return false;
        };
        if existing.removed {
            return false;
        }
        let ts = resolved_timestamp(now_ms);
        existing.removed = true;
        existing.updated_at_ms = ts.max(existing.updated_at_ms.saturating_add(1));
        self.prune_saved_meta_if_orphaned(kind, id);
        true
    }

    pub fn toggle_list_item(&mut self, list_id: &str, meta: Meta, now_ms: i64) -> bool {
        if self.is_in_list(list_id, &meta.kind, &meta.id) {
            self.remove_from_list(list_id, &meta.kind, &meta.id, now_ms);
            false
        } else {
            self.add_to_list(list_id, meta, now_ms)
        }
    }

    pub fn create_custom_list(&mut self, name: &str, now_ms: i64) -> Result<CustomList, String> {
        let clean_name = validate_custom_list_name(name, &self.custom_lists, None)?;
        let ts = resolved_timestamp(now_ms);
        let mut id = generate_random_hex_id("list");
        while is_builtin_list_id(&id) || self.custom_lists.iter().any(|list| list.id == id) {
            id = generate_random_hex_id("list");
        }
        let position = self
            .custom_lists
            .iter()
            .filter(|list| !list.removed)
            .map(|list| list.position)
            .max()
            .map_or(0, |pos| pos.saturating_add(1));
        let list = CustomList {
            id,
            name: clean_name,
            position,
            updated_at_ms: ts,
            removed: false,
        };
        self.custom_lists.push(list.clone());
        Ok(list)
    }

    pub fn rename_custom_list(
        &mut self,
        id: &str,
        new_name: &str,
        now_ms: i64,
    ) -> Result<(), String> {
        if is_builtin_list_id(id) {
            return Err("Built-in lists cannot be renamed.".to_owned());
        }
        let clean_name = validate_custom_list_name(new_name, &self.custom_lists, Some(id))?;
        let ts = resolved_timestamp(now_ms);
        let list = self
            .custom_lists
            .iter_mut()
            .find(|list| list.id == id && !list.removed)
            .ok_or_else(|| "List not found.".to_owned())?;
        list.name = clean_name;
        list.updated_at_ms = ts.max(list.updated_at_ms.saturating_add(1));
        Ok(())
    }

    pub fn delete_custom_list(&mut self, id: &str, now_ms: i64) -> bool {
        if is_builtin_list_id(id) {
            return false;
        }
        let Some(list) = self
            .custom_lists
            .iter_mut()
            .find(|list| list.id == id && !list.removed)
        else {
            return false;
        };
        let ts = resolved_timestamp(now_ms);
        list.removed = true;
        list.updated_at_ms = ts.max(list.updated_at_ms.saturating_add(1));

        let mut affected = Vec::new();
        for item in self.list_items.values_mut() {
            if item.list_id == id && !item.removed {
                item.removed = true;
                item.updated_at_ms = ts.max(item.updated_at_ms.saturating_add(1));
                affected.push((item.kind.clone(), item.meta_id.clone()));
            }
        }
        for (kind, meta_id) in affected {
            self.prune_saved_meta_if_orphaned(&kind, &meta_id);
        }
        true
    }

    pub fn add_local_file(&mut self, meta: Meta) {
        self.local_files
            .retain(|existing| !(existing.kind == meta.kind && existing.id == meta.id));
        self.local_files.insert(0, meta);
    }

    pub fn remove_local_file(&mut self, kind: &str, id: &str) -> bool {
        let before = self.local_files.len();
        self.local_files
            .retain(|existing| !(existing.kind == kind && existing.id == id));
        self.local_files.len() < before
    }

    pub fn apply_watch_later_auto_transition(
        &mut self,
        meta: &Meta,
        started_or_watched: bool,
        watched: bool,
        now_ms: i64,
    ) -> WatchLaterTransition {
        if !self.is_in_watch_later(&meta.kind, &meta.id) {
            return WatchLaterTransition::None;
        }
        let is_series = is_calendar_series_meta(meta);
        if is_series && started_or_watched {
            self.add_to_list(LIST_FOLLOWING, meta.clone(), now_ms);
            self.remove_from_list(LIST_WATCH_LATER, &meta.kind, &meta.id, now_ms);
            WatchLaterTransition::MovedSeriesToFollowing
        } else if !is_series && watched {
            self.remove_from_list(LIST_WATCH_LATER, &meta.kind, &meta.id, now_ms);
            WatchLaterTransition::RemovedCompletedMovie
        } else {
            WatchLaterTransition::None
        }
    }

    pub fn calendar_series(&self) -> Vec<Meta> {
        let mut order: Vec<(String, String)> = Vec::new();
        let mut best: HashMap<(String, String), (Meta, bool)> = HashMap::new();

        let mut consider = |meta: Meta, from_saved: bool| {
            if !is_calendar_series_meta(&meta) {
                return;
            }
            let key = (meta.kind.clone(), meta.id.clone());
            match best.get_mut(&key) {
                None => {
                    order.push(key.clone());
                    best.insert(key, (meta, from_saved));
                }
                Some((existing, existing_from_saved)) => {
                    let is_better = meta.videos.len() > existing.videos.len()
                        || (meta.videos.len() == existing.videos.len()
                            && from_saved
                            && !*existing_from_saved);
                    if is_better {
                        *existing = meta;
                        *existing_from_saved = from_saved;
                    }
                }
            }
        };

        for (meta, _) in self.list_metas(LIST_FOLLOWING) {
            consider(meta, true);
        }
        for entry in &self.history {
            if entry.watched || !is_calendar_series_meta(&entry.meta) {
                continue;
            }
            consider(entry.meta.clone(), false);
            if let Some(saved) = self.saved_meta(&entry.meta.kind, &entry.meta.id) {
                consider(saved.clone(), true);
            }
        }

        order
            .into_iter()
            .filter_map(|key| best.remove(&key).map(|(meta, _)| meta))
            .collect()
    }

    pub fn release_notification_metas(&self) -> Vec<Meta> {
        let mut metas = Vec::new();
        for key in &self.release_notifications {
            if let Some(meta) = self.saved_metas.get(key) {
                metas.push(meta.clone());
            } else if let Some(entry) = self
                .history
                .iter()
                .find(|entry| library_key(&entry.meta.kind, &entry.meta.id) == *key)
            {
                metas.push(entry.meta.clone());
            }
        }
        metas
    }

    pub fn all_saved_metas(&self) -> impl Iterator<Item = &Meta> {
        self.saved_metas.values().chain(self.local_files.iter())
    }

    pub fn episode_notifications_enabled(&self, kind: &str, id: &str) -> bool {
        self.episode_notifications.contains(&library_key(kind, id))
    }

    pub fn toggle_episode_notifications(&mut self, kind: &str, id: &str) -> bool {
        let key = library_key(kind, id);
        if self.episode_notifications.contains(&key) {
            self.episode_notifications.remove(&key);
            self.prune_saved_meta_if_orphaned(kind, id);
            false
        } else {
            self.episode_notifications.insert(key);
            true
        }
    }

    pub fn release_notifications_enabled(&self, kind: &str, id: &str) -> bool {
        self.release_notifications.contains(&library_key(kind, id))
    }

    pub fn release_notified(&self, kind: &str, id: &str) -> bool {
        self.notified_releases.contains(&library_key(kind, id))
    }

    pub fn toggle_release_notifications_at(&mut self, kind: &str, id: &str, now_ms: i64) -> bool {
        let key = library_key(kind, id);
        let ts = resolved_timestamp(now_ms);
        let prev_updated = self
            .release_notification_states
            .get(&key)
            .map_or(0, |s| s.updated_at_ms);
        let updated_ts = ts.max(prev_updated.saturating_add(1));
        if self.release_notifications.contains(&key) {
            self.release_notifications.remove(&key);
            self.notified_releases.remove(&key);
            self.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: kind.to_owned(),
                    meta_id: id.to_owned(),
                    updated_at_ms: updated_ts,
                    removed: true,
                },
            );
            self.prune_saved_meta_if_orphaned(kind, id);
            false
        } else {
            self.release_notifications.insert(key.clone());
            self.notified_releases.remove(&key);
            self.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: kind.to_owned(),
                    meta_id: id.to_owned(),
                    updated_at_ms: updated_ts,
                    removed: false,
                },
            );
            true
        }
    }

    pub fn toggle_release_notifications(&mut self, kind: &str, id: &str) -> bool {
        self.toggle_release_notifications_at(kind, id, chrono::Utc::now().timestamp_millis())
    }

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

    fn entry_watch_state(entry: &Entry) -> EpisodeWatchState {
        if entry.watched {
            EpisodeWatchState::Watched
        } else if entry.duration > 0.0 && entry.position > 0.0 {
            EpisodeWatchState::InProgress {
                progress: (entry.position / entry.duration).clamp(0.0, 1.0) as f32,
                position: entry.position,
                duration: entry.duration,
            }
        } else {
            EpisodeWatchState::Unwatched
        }
    }

    pub fn episode_watch_state(&self, kind: &str, video_id: &str) -> EpisodeWatchState {
        let mut best = EpisodeWatchState::Unwatched;
        for entry in &self.history {
            if entry.meta.kind == kind && entry.video_id == video_id {
                let state = Self::entry_watch_state(entry);
                if state.is_watched() {
                    return EpisodeWatchState::Watched;
                }
                if matches!(best, EpisodeWatchState::Unwatched) {
                    best = state;
                }
            }
        }
        best
    }

    pub fn episode_watch_states(&self, kind: &str) -> HashMap<&str, EpisodeWatchState> {
        let mut states = HashMap::new();
        for entry in &self.history {
            if entry.meta.kind != kind {
                continue;
            }
            let next = Self::entry_watch_state(entry);
            match states.entry(entry.video_id.as_str()) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(next);
                }
                std::collections::hash_map::Entry::Occupied(mut slot) => {
                    if next.is_watched()
                        || (matches!(*slot.get(), EpisodeWatchState::Unwatched)
                            && !matches!(next, EpisodeWatchState::Unwatched))
                    {
                        slot.insert(next);
                    }
                }
            }
        }
        states
    }

    pub fn season_watch_summary(
        &self,
        meta: &Meta,
        season: u32,
        today: chrono::NaiveDate,
    ) -> SeasonWatchSummary {
        let season_videos: Vec<&Video> =
            meta.videos.iter().filter(|v| v.season == season).collect();
        let released = released_episode_refs(&season_videos, today);
        if released.is_empty() {
            return SeasonWatchSummary::default();
        }
        let states = self.episode_watch_states(&meta.kind);
        let watched = released
            .iter()
            .filter(|v| {
                states
                    .get(v.id.as_str())
                    .is_some_and(|state| state.is_watched())
            })
            .count();
        SeasonWatchSummary {
            watched,
            total: released.len(),
        }
    }

    pub fn set_videos_watched(
        &mut self,
        meta: &Meta,
        video_ids: &[String],
        watched: bool,
        now_ms: i64,
    ) -> Vec<crate::sync::ProgressRecord> {
        let now_ms = if now_ms > 0 {
            now_ms
        } else {
            chrono::Utc::now().timestamp_millis()
        };
        let mut records = Vec::new();
        if watched {
            for vid in video_ids {
                if !self.is_video_watched(&meta.kind, vid) {
                    self.record(Entry {
                        meta: meta.clone(),
                        video_id: vid.clone(),
                        position: 0.0,
                        duration: 0.0,
                        watched: true,
                        times_watched: 1,
                        last_stream: None,
                        updated_at: now_ms,
                    });
                    if let Some(saved) = self.history.first() {
                        records.push(crate::sync::entry_to_record(saved));
                    }
                }
            }
        } else {
            for vid in video_ids {
                if let Some(entry) = self.history.iter_mut().find(|e| {
                    e.meta.kind == meta.kind && e.video_id == *vid && e.last_stream.is_some()
                }) {
                    entry.watched = false;
                    entry.position = 0.0;
                    entry.updated_at = now_ms;
                    records.push(crate::sync::entry_to_record(entry));
                } else {
                    self.history
                        .retain(|e| e.meta.kind != meta.kind || e.video_id != *vid);
                    let meta_id = if meta.id.is_empty() {
                        vid.clone()
                    } else {
                        meta.id.clone()
                    };
                    records.push(crate::sync::ProgressRecord {
                        kind: meta.kind.clone(),
                        meta_id,
                        video_id: vid.clone(),
                        title: meta.name.clone(),
                        poster: meta.poster.clone(),
                        position_ms: 0,
                        duration_ms: 0,
                        watched: false,
                        times_watched: 0,
                        updated_at_ms: now_ms,
                        removed: false,
                    });
                }
            }
        }
        records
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
        validate_history_entries(&self.history)?;
        if self.profiles.is_empty() {
            return Err("The profile list cannot be empty.".into());
        }
        let mut seen = HashSet::new();
        let mut has_active = false;
        for profile in &self.profiles {
            ProfileId::parse(profile.meta.id.as_str())
                .map_err(|_| "The profile contains an invalid profile ID.")?;
            if !seen.insert(&profile.meta.id) {
                return Err("The profile contains duplicate profile IDs.".into());
            }
            if profile.meta.id == self.active_profile_id {
                has_active = true;
            }
            if let Some(pin_hash) = &profile.meta.pin_hash {
                pin_hash
                    .validate_format()
                    .map_err(|_| "The profile contains an invalid PIN hash.")?;
            }
            if let Some(payload) = &profile.payload {
                validate_history_entries(&payload.history)?;
            }
        }
        if !has_active {
            return Err("The active profile does not exist.".into());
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
        let mut data: Self = serde_json::from_reader(BufReader::new(file))
            .map_err(|_| "Cannot read your profile. Check profile.json.")?;
        data.normalize_profiles();
        data.validate()?;
        promote_completed_history_entries(&mut data.history);
        for profile in &mut data.profiles {
            if let Some(payload) = profile.payload.as_mut() {
                promote_completed_history_entries(&mut payload.history);
            }
        }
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

struct ProfileSaverState {
    pending: Option<Data>,
    in_flight: bool,
    closed: bool,
    last_error: Option<String>,
}

struct ProfileSaverInner {
    state: Mutex<ProfileSaverState>,
    work_cv: Condvar,
    flush_cv: Condvar,
}

type SaveWriteFn = Box<dyn Fn(&Data) -> Result<(), String> + Send + Sync>;

pub struct ProfileSaver {
    inner: Arc<ProfileSaverInner>,
    worker: Option<thread::JoinHandle<()>>,
    fallback_write: SaveWriteFn,
    fallback_error: Box<dyn Fn(String) + Send + Sync>,
}

impl ProfileSaver {
    pub fn new(on_error: impl Fn(String) + Send + Sync + 'static) -> Self {
        Self::with_writer(|data| data.save(), on_error)
    }

    fn with_writer(
        write_fn: impl Fn(&Data) -> Result<(), String> + Send + Sync + 'static,
        on_error: impl Fn(String) + Send + Sync + 'static,
    ) -> Self {
        let write_fn = Arc::new(write_fn);
        let on_error = Arc::new(on_error);
        let inner = Arc::new(ProfileSaverInner {
            state: Mutex::new(ProfileSaverState {
                pending: None,
                in_flight: false,
                closed: false,
                last_error: None,
            }),
            work_cv: Condvar::new(),
            flush_cv: Condvar::new(),
        });
        let worker_inner = Arc::clone(&inner);
        let worker_write = Arc::clone(&write_fn);
        let worker_error = Arc::clone(&on_error);
        let worker = thread::Builder::new()
            .name("lumenfin-profile-saver".to_owned())
            .spawn(move || {
                let mut state = worker_inner.state.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    while state.pending.is_none() && !state.closed {
                        state = worker_inner
                            .work_cv
                            .wait(state)
                            .unwrap_or_else(|e| e.into_inner());
                    }
                    if let Some(data) = state.pending.take() {
                        state.in_flight = true;
                        drop(state);
                        let err_msg = (worker_write)(&data).err();
                        state = worker_inner.state.lock().unwrap_or_else(|e| e.into_inner());
                        state.in_flight = false;
                        state.last_error = err_msg.clone();
                        worker_inner.flush_cv.notify_all();
                        if let Some(err) = err_msg {
                            drop(state);
                            (worker_error)(err);
                            state = worker_inner.state.lock().unwrap_or_else(|e| e.into_inner());
                        }
                    } else if state.closed {
                        break;
                    }
                }
            })
            .ok();
        Self {
            inner,
            worker,
            fallback_write: Box::new(move |data| (write_fn)(data)),
            fallback_error: Box::new(move |err| (on_error)(err)),
        }
    }

    pub fn enqueue(&self, data: Data) {
        if self.worker.is_none() {
            let err_msg = (self.fallback_write)(&data).err();
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.last_error = err_msg.clone();
            if let Some(err) = err_msg {
                drop(state);
                (self.fallback_error)(err);
            }
            return;
        }
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        state.pending = Some(data);
        self.inner.work_cv.notify_one();
    }

    pub fn flush(&self) -> Result<(), String> {
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        while state.pending.is_some() || state.in_flight {
            state = self
                .inner
                .flush_cv
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
        match &state.last_error {
            Some(err) => Err(err.clone()),
            None => Ok(()),
        }
    }
}

impl Drop for ProfileSaver {
    fn drop(&mut self) {
        {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.closed = true;
            self.inner.work_cv.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Data {
    fn take_active_payload(&mut self) -> ProfilePayload {
        ProfilePayload {
            sync_account: self.sync_account.take(),
            addons: std::mem::take(&mut self.addons),
            library: std::mem::take(&mut self.library),
            library_updated_at: std::mem::take(&mut self.library_updated_at),
            library_removed: std::mem::take(&mut self.library_removed),
            custom_lists: std::mem::take(&mut self.custom_lists),
            list_items: std::mem::take(&mut self.list_items),
            saved_metas: std::mem::take(&mut self.saved_metas),
            local_files: std::mem::take(&mut self.local_files),
            library_migrated_v2: std::mem::replace(&mut self.library_migrated_v2, true),
            history: std::mem::take(&mut self.history),
            language: std::mem::take(&mut self.language),
            autoplay: std::mem::take(&mut self.autoplay),
            show_spotlight: std::mem::replace(&mut self.show_spotlight, true),
            blur_unwatched: std::mem::take(&mut self.blur_unwatched),
            show_player_clock: std::mem::take(&mut self.show_player_clock),
            show_player_stats: std::mem::take(&mut self.show_player_stats),
            skip_segments_enabled: std::mem::replace(&mut self.skip_segments_enabled, true),
            seek_seconds: std::mem::replace(&mut self.seek_seconds, default_seek()),
            search_history: std::mem::take(&mut self.search_history),
            episode_notifications: std::mem::take(&mut self.episode_notifications),
            notified_episodes: std::mem::take(&mut self.notified_episodes),
            release_notifications: std::mem::take(&mut self.release_notifications),
            release_notification_states: std::mem::take(&mut self.release_notification_states),
            notified_releases: std::mem::take(&mut self.notified_releases),
            player_prefs: std::mem::take(&mut self.player_prefs),
        }
    }

    pub fn active_profile(&self) -> &ProfileMeta {
        static FALLBACK: OnceLock<ProfileMeta> = OnceLock::new();
        self.profiles
            .iter()
            .find(|p| p.meta.id == self.active_profile_id)
            .or_else(|| self.profiles.first())
            .map(|p| &p.meta)
            .unwrap_or_else(|| FALLBACK.get_or_init(ProfileMeta::main_default))
    }

    pub fn profile_meta(&self, id: &ProfileId) -> Option<&ProfileMeta> {
        self.profiles
            .iter()
            .find(|p| &p.meta.id == id)
            .map(|p| &p.meta)
    }

    pub fn profile_counts(&self, id: &ProfileId) -> (usize, usize, usize) {
        let Some(stored) = self.profiles.iter().find(|p| &p.meta.id == id) else {
            return (0, 0, 0);
        };
        if stored.meta.id == self.active_profile_id {
            (
                self.total_saved_titles_count(),
                self.history.len(),
                self.addons.len(),
            )
        } else {
            stored.payload.as_ref().map_or((0, 0, 0), |payload| {
                (
                    count_saved_titles(
                        &payload.custom_lists,
                        &payload.list_items,
                        &payload.local_files,
                    ),
                    payload.history.len(),
                    payload.addons.len(),
                )
            })
        }
    }

    pub fn create_profile(
        &mut self,
        name: &str,
        color: ProfileAvatarColor,
        copy_addons_from_active: bool,
    ) -> Result<ProfileMeta, String> {
        if self.profiles.is_empty() {
            self.normalize_profiles();
        }
        let clean_name = validate_profile_name(name)?;
        let normalized_name = clean_name.to_lowercase();
        if self
            .profiles
            .iter()
            .any(|p| p.meta.name.to_lowercase() == normalized_name)
        {
            return Err("A profile with that name already exists.".to_owned());
        }

        let mut id = ProfileId::generate();
        while self.profiles.iter().any(|p| p.meta.id == id) {
            id = ProfileId::generate();
        }

        let addons = if copy_addons_from_active {
            self.addons.clone()
        } else {
            self.addons
                .iter()
                .filter(|addon| addon.url.as_str() == crate::CINEMA)
                .cloned()
                .collect()
        };

        let meta = ProfileMeta {
            id,
            name: clean_name,
            avatar_color: color,
            is_admin: false,
            pin_hash: None,
            lock_timeout: ProfileLockTimeout::default(),
        };
        let payload = ProfilePayload {
            addons,
            ..ProfilePayload::default()
        };
        self.profiles.push(StoredProfile {
            meta: meta.clone(),
            payload: Some(payload),
        });
        Ok(meta)
    }

    pub fn update_profile(
        &mut self,
        id: &ProfileId,
        name: &str,
        color: ProfileAvatarColor,
    ) -> Result<(), String> {
        let clean_name = validate_profile_name(name)?;
        let idx = self
            .profiles
            .iter()
            .position(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        let normalized_name = clean_name.to_lowercase();
        if self
            .profiles
            .iter()
            .enumerate()
            .any(|(i, p)| i != idx && p.meta.name.to_lowercase() == normalized_name)
        {
            return Err("A profile with that name already exists.".to_owned());
        }
        self.profiles[idx].meta.name = clean_name;
        self.profiles[idx].meta.avatar_color = color;
        Ok(())
    }

    pub fn set_profile_pin(&mut self, id: &ProfileId, pin: &PinCode) -> Result<(), String> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        if profile.meta.pin_hash.is_some() {
            return Err("A PIN is already set for this profile.".to_owned());
        }
        profile.meta.pin_hash = Some(PinHash::from_pin(pin)?);
        Ok(())
    }

    pub fn change_profile_pin(
        &mut self,
        id: &ProfileId,
        current: &PinCode,
        next: &PinCode,
    ) -> Result<(), String> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        let Some(existing) = &profile.meta.pin_hash else {
            return Err("This profile does not have a PIN set.".to_owned());
        };
        if !existing.verify(current) {
            return Err("Current PIN is incorrect.".to_owned());
        }
        profile.meta.pin_hash = Some(PinHash::from_pin(next)?);
        Ok(())
    }

    pub fn remove_profile_pin(&mut self, id: &ProfileId, current: &PinCode) -> Result<(), String> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        let Some(existing) = &profile.meta.pin_hash else {
            return Err("This profile does not have a PIN set.".to_owned());
        };
        if !existing.verify(current) {
            return Err("Current PIN is incorrect.".to_owned());
        }
        profile.meta.pin_hash = None;
        Ok(())
    }

    pub fn verify_profile_pin(&self, id: &ProfileId, pin: &PinCode) -> bool {
        self.profile_meta(id)
            .and_then(|meta| meta.pin_hash.as_ref())
            .is_some_and(|hash| hash.verify(pin))
    }

    pub fn set_profile_lock_timeout(
        &mut self,
        id: &ProfileId,
        timeout: ProfileLockTimeout,
    ) -> Result<(), String> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        profile.meta.lock_timeout = timeout;
        Ok(())
    }

    pub fn switch_profile(&mut self, target_id: &ProfileId) -> Result<bool, String> {
        if self.profiles.is_empty() {
            self.normalize_profiles();
        }
        let target_idx = self
            .profiles
            .iter()
            .position(|p| &p.meta.id == target_id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        if self.active_profile_id == *target_id {
            return Ok(false);
        }
        let current_idx = self
            .profiles
            .iter()
            .position(|p| p.meta.id == self.active_profile_id);
        let outgoing = self.take_active_payload();
        if let Some(idx) = current_idx {
            self.profiles[idx].payload = Some(outgoing);
        }
        let incoming = self.profiles[target_idx].payload.take().unwrap_or_default();
        self.apply_active_payload(incoming);
        self.active_profile_id = target_id.clone();
        Ok(true)
    }

    pub fn delete_profile(&mut self, id: &ProfileId) -> Result<bool, String> {
        if self.profiles.is_empty() {
            self.normalize_profiles();
        }
        let idx = self
            .profiles
            .iter()
            .position(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        if self.profiles.len() <= 1 {
            return Err("Cannot delete the last remaining profile.".to_owned());
        }
        let deleting_active = self.active_profile_id == *id;
        let removed = self.profiles.remove(idx);

        if deleting_active {
            let next_idx = self
                .profiles
                .iter()
                .position(|p| p.meta.id.as_str() == MAIN_PROFILE_ID)
                .or_else(|| self.profiles.iter().position(|p| p.meta.is_admin))
                .unwrap_or(0);
            let incoming = self.profiles[next_idx].payload.take().unwrap_or_default();
            self.apply_active_payload(incoming);
            self.active_profile_id = self.profiles[next_idx].meta.id.clone();
        }

        if removed.meta.is_admin && !self.profiles.iter().any(|p| p.meta.is_admin) {
            if let Some(active) = self
                .profiles
                .iter_mut()
                .find(|p| p.meta.id == self.active_profile_id)
            {
                active.meta.is_admin = true;
            } else if let Some(first) = self.profiles.first_mut() {
                first.meta.is_admin = true;
            }
        }

        Ok(deleting_active)
    }

    pub fn clone_addons(
        &mut self,
        source_id: &ProfileId,
        target_id: &ProfileId,
        mode: CloneAddonsMode,
    ) -> Result<CloneAddonsResult, String> {
        if self.profiles.is_empty() {
            self.normalize_profiles();
        }
        if source_id == target_id {
            return Err("Source and target profiles must be different.".to_owned());
        }
        let source_idx = self
            .profiles
            .iter()
            .position(|p| &p.meta.id == source_id)
            .ok_or_else(|| "Source profile not found.".to_owned())?;
        let target_idx = self
            .profiles
            .iter()
            .position(|p| &p.meta.id == target_id)
            .ok_or_else(|| "Target profile not found.".to_owned())?;

        let source_addons = if *source_id == self.active_profile_id {
            self.addons.clone()
        } else {
            self.profiles[source_idx]
                .payload
                .as_ref()
                .map(|payload| payload.addons.clone())
                .unwrap_or_default()
        };

        let target_addons = if *target_id == self.active_profile_id {
            &mut self.addons
        } else {
            &mut self.profiles[target_idx]
                .payload
                .get_or_insert_with(ProfilePayload::default)
                .addons
        };

        let (mut copied, mut updated) = (0usize, 0usize);
        match mode {
            CloneAddonsMode::Merge => {
                for addon in source_addons {
                    if let Some(existing) = target_addons.iter_mut().find(|a| a.url == addon.url) {
                        *existing = addon;
                        updated += 1;
                    } else {
                        target_addons.push(addon);
                        copied += 1;
                    }
                }
            }
            CloneAddonsMode::Replace => {
                target_addons.clear();
                for addon in source_addons {
                    if let Some(existing) = target_addons.iter_mut().find(|a| a.url == addon.url) {
                        *existing = addon;
                    } else {
                        target_addons.push(addon);
                    }
                }
                copied = target_addons.len();
            }
        }

        Ok(CloneAddonsResult {
            copied,
            updated,
            total: target_addons.len(),
        })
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
            informational: false,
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
            informational: false,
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
            informational: false,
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
        assert_eq!(clean.audio_channels.mpv_value(), "5.1");

        let default_prefs = PlayerPrefs::default();
        assert_eq!(default_prefs.mpv_sub_pos(), 90);
        assert_eq!(default_prefs.mpv_sub_scale(), 1.0);
        assert_eq!(default_prefs.mpv_sub_ass_override(), "no");
        assert_eq!(default_prefs.mpv_sub_back_color(), "#B3000000");
        assert_eq!(default_prefs.mpv_slang(""), "");
        assert_eq!(default_prefs.mpv_af(), "");
        assert_eq!(default_prefs.audio_channels.mpv_value(), "auto-safe");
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
        assert_eq!(prefs.audio_channels.mpv_value(), "7.1");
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

        ensure_custom_mpv_config_file(&conf_path).unwrap();
        assert_eq!(fs::metadata(&nested_dir).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&conf_path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            fs::read_to_string(&conf_path).unwrap(),
            "# Lumenfin custom mpv.conf\n# Applied on next playback.\n"
        );

        let user_edit = "# custom\nvolume=75\nhwdec=vaapi-copy\n";
        fs::write(&conf_path, user_edit).unwrap();
        let original_ino = fs::metadata(&conf_path).unwrap().ino();

        ensure_custom_mpv_config_file(&conf_path).unwrap();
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
    fn format_path_with_tilde_shortens_only_home_descendants() {
        let home = Path::new("/home/alice");
        assert_eq!(
            format_path_with_tilde(Path::new("/etc/mpv/mpv.conf"), Some(home)),
            "/etc/mpv/mpv.conf"
        );
        assert_eq!(
            format_path_with_tilde(
                Path::new("/home/alice/.config/lumenfin/mpv.conf"),
                Some(home)
            ),
            "~/.config/lumenfin/mpv.conf"
        );
        assert_eq!(format_path_with_tilde(home, Some(home)), "~");
        assert_eq!(
            format_path_with_tilde(Path::new("/home/alice-sibling/mpv.conf"), Some(home)),
            "/home/alice-sibling/mpv.conf"
        );
        assert_eq!(
            format_path_with_tilde(Path::new("/home/alice/.config/lumenfin/mpv.conf"), None),
            "/home/alice/.config/lumenfin/mpv.conf"
        );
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
        assert!(parsed.spotlight_autoplay);
    }

    #[test]
    fn spotlight_autoplay_persists_false_and_defaults_true_when_omitted() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let mut data = Data::default();
        assert!(data.spotlight_autoplay);
        data.spotlight_autoplay = false;
        data.write(&dir).unwrap();
        let reloaded = Data::read(&dir).unwrap();
        assert!(!reloaded.spotlight_autoplay);
    }

    #[test]
    fn discord_settings_default_on_legacy_json_and_round_trip() {
        let legacy = r#"{"addons":[],"library":[],"history":[],"language":"eng","autoplay":false}"#;
        let parsed: Data = serde_json::from_str(legacy).unwrap();
        assert!(!parsed.discord_rich_presence);
        assert!(parsed.discord_client_id.is_empty());

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let mut data = Data {
            discord_rich_presence: true,
            discord_client_id: "1234567890123456789".into(),
            ..Data::default()
        };
        data.write(&dir).unwrap();

        let reloaded = Data::read(&dir).unwrap();
        assert!(reloaded.discord_rich_presence);
        assert_eq!(reloaded.discord_client_id, "1234567890123456789");

        data.discord_rich_presence = false;
        data.discord_client_id.clear();
        data.write(&dir).unwrap();

        let cleared = Data::read(&dir).unwrap();
        assert!(!cleared.discord_rich_presence);
        assert!(cleared.discord_client_id.is_empty());
    }

    fn sample_addon(name: &str, url: &str) -> Addon {
        Addon {
            name: name.into(),
            url: Url::parse(url).unwrap(),
            version: Some("1.0.0".into()),
            description: None,
            logo: None,
            types: vec!["movie".into()],
            configurable: false,
            catalogs: vec![],
            resources: vec![],
        }
    }

    #[test]
    fn legacy_profile_json_migrates_and_normalizes_invariants() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("legacy");
        fs::create_dir_all(&dir).unwrap();
        let legacy_json = r#"{
            "addons": [],
            "library": [{"id":"tt100","kind":"movie","name":"Legacy Film","poster":null,"background":null,"description":null,"year":null,"rating":null,"genres":[],"videos":[],"runtime":null,"cast":[],"trailer":null}],
            "history": [],
            "language": "eng",
            "autoplay": true,
            "seek_seconds": 0,
            "ui_scale": 130,
            "nav_style": "Standard"
        }"#;
        fs::write(dir.join(FILE), legacy_json).unwrap();

        let loaded = Data::read(&dir).unwrap();
        assert_eq!(loaded.active_profile_id, ProfileId::main());
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.active_profile().name, "Main Profile");
        assert!(loaded.active_profile().is_admin);
        assert!(loaded.profiles[0].payload.is_none());
        assert!(loaded.library_migrated_v2);
        assert!(loaded.library.is_empty());
        assert!(loaded.is_in_watch_later("movie", "tt100"));
        assert_eq!(
            loaded.saved_meta("movie", "tt100").map(|m| m.name.as_str()),
            Some("Legacy Film")
        );
        assert!(loaded.autoplay);
        assert_eq!(loaded.seek_seconds, 10);
        assert_eq!(loaded.ui_scale, 130);
        assert_eq!(loaded.nav_style, NavStyle::Standard);

        let mut dirty = Data {
            active_profile_id: ProfileId::parse("missing").unwrap(),
            profiles: vec![
                StoredProfile {
                    meta: ProfileMeta {
                        id: ProfileId::parse("p1").unwrap(),
                        name: "   ".into(),
                        avatar_color: ProfileAvatarColor::Ocean,
                        is_admin: false,
                        pin_hash: None,
                        lock_timeout: ProfileLockTimeout::Never,
                    },
                    payload: Some(ProfilePayload {
                        seek_seconds: -5,
                        player_prefs: PlayerPrefs {
                            volume: 999.0,
                            ..PlayerPrefs::default()
                        },
                        ..ProfilePayload::default()
                    }),
                },
                StoredProfile {
                    meta: ProfileMeta {
                        id: ProfileId::parse("p1").unwrap(),
                        name: "Duplicate".into(),
                        avatar_color: ProfileAvatarColor::Rose,
                        is_admin: false,
                        pin_hash: None,
                        lock_timeout: ProfileLockTimeout::Never,
                    },
                    payload: None,
                },
                StoredProfile {
                    meta: ProfileMeta {
                        id: ProfileId::parse("p2").unwrap(),
                        name: "Guest".into(),
                        avatar_color: ProfileAvatarColor::Emerald,
                        is_admin: false,
                        pin_hash: None,
                        lock_timeout: ProfileLockTimeout::Never,
                    },
                    payload: Some(ProfilePayload {
                        seek_seconds: 0,
                        player_prefs: PlayerPrefs {
                            volume: 250.0,
                            ..PlayerPrefs::default()
                        },
                        ..ProfilePayload::default()
                    }),
                },
            ],
            ..Data::default()
        };
        dirty.normalize_profiles();

        assert_eq!(dirty.profiles.len(), 2);
        assert_eq!(dirty.active_profile_id.as_str(), "p1");
        assert_eq!(dirty.profiles[0].meta.name, "Profile 1");
        assert!(dirty.profiles[0].meta.is_admin);
        assert!(dirty.profiles[0].payload.is_none());
        assert_eq!(dirty.seek_seconds, 10);
        assert_eq!(dirty.player_prefs.volume, VOLUME_MAX);
        let inactive = dirty.profiles[1].payload.as_ref().unwrap();
        assert_eq!(inactive.seek_seconds, 10);
        assert_eq!(inactive.player_prefs.volume, VOLUME_MAX);
    }

    #[test]
    fn multi_profile_lifecycle_isolates_per_profile_data_and_preserves_device_settings() {
        let mut data = Data::default();
        let cinemeta = sample_addon("Cinemeta", crate::CINEMA);
        let extra = sample_addon("Custom Addon", "https://addons.example/manifest.json");
        data.install(cinemeta.clone());
        data.install(extra.clone());
        let sci_fi = data.create_custom_list("Sci-Fi", 1_000).unwrap();
        let main_movie = Meta {
            id: "tt1".into(),
            kind: "movie".into(),
            name: "Main Movie".into(),
            ..Default::default()
        };
        assert!(data.add_to_list(LIST_WATCH_LATER, main_movie.clone(), 1_100));
        assert!(data.add_to_list(&sci_fi.id, main_movie, 1_200));
        data.add_local_file(Meta {
            id: "file:///tmp/main.mkv".into(),
            kind: "local".into(),
            name: "main.mkv".into(),
            local: Some(PathBuf::from("/tmp/main.mkv")),
            ..Default::default()
        });
        data.record(entry("tt1", 120.0));
        data.language = "eng".into();
        data.autoplay = true;
        data.player_prefs.volume = 75.0;
        data.sync_account = Some(crate::sync::SyncAccount {
            server_url: "https://sync.example".into(),
            account_id: "acc_main".into(),
            email: "main@example.com".into(),
            token: "tok_main".into(),
            cursor: 5,
            last_synced_at_ms: 1000,
        });
        data.ui_scale = 120;
        data.nav_style = NavStyle::Standard;
        data.window = WindowState {
            width: 1400.0,
            height: 900.0,
            maximized: true,
        };

        let kids = data
            .create_profile("Kids", ProfileAvatarColor::Emerald, false)
            .unwrap();
        let partner = data
            .create_profile("Partner", ProfileAvatarColor::Rose, true)
            .unwrap();
        assert!(
            data.create_profile("kids", ProfileAvatarColor::Amber, false)
                .is_err()
        );
        assert_eq!(data.profile_counts(&ProfileId::main()), (2, 1, 2));
        assert_eq!(data.profile_counts(&kids.id), (0, 0, 1));
        assert_eq!(data.profile_counts(&partner.id), (0, 0, 2));

        data.update_profile(&kids.id, "KIDS Room", ProfileAvatarColor::Cyan)
            .unwrap();
        assert_eq!(data.profile_meta(&kids.id).unwrap().name, "KIDS Room");
        assert_eq!(
            data.profile_meta(&kids.id).unwrap().avatar_color,
            ProfileAvatarColor::Cyan
        );
        assert!(
            data.update_profile(&kids.id, "partner", ProfileAvatarColor::Cyan)
                .is_err()
        );

        assert!(!data.switch_profile(&ProfileId::main()).unwrap());
        assert!(data.switch_profile(&kids.id).unwrap());
        assert_eq!(data.active_profile_id, kids.id);
        assert_eq!(data.addons.len(), 1);
        assert_eq!(data.addons[0].url.as_str(), crate::CINEMA);
        assert!(data.list_items.is_empty());
        assert!(data.custom_lists.is_empty());
        assert!(data.saved_metas.is_empty());
        assert!(data.local_files.is_empty());
        assert!(data.library_migrated_v2);
        assert!(data.history.is_empty());
        assert!(data.sync_account.is_none());
        assert_eq!(data.player_prefs.volume, VOLUME_DEFAULT);
        assert_eq!(data.ui_scale, 120);
        assert_eq!(data.nav_style, NavStyle::Standard);
        assert!(data.window.maximized);

        let cartoons = data.create_custom_list("Cartoons", 2_000).unwrap();
        assert!(data.add_to_list(
            &cartoons.id,
            Meta {
                id: "tt_kids".into(),
                kind: "movie".into(),
                name: "Cartoon".into(),
                ..Default::default()
            },
            2_100,
        ));
        data.language = "spa".into();
        data.player_prefs.volume = 50.0;
        data.ui_scale = 140;

        let dir = tempfile::tempdir().unwrap();
        data.write(dir.path()).unwrap();
        let mut reloaded = Data::read(dir.path()).unwrap();
        assert_eq!(reloaded.active_profile_id, kids.id);
        assert_eq!(reloaded.active_custom_lists().len(), 1);
        assert!(reloaded.is_in_list(&cartoons.id, "movie", "tt_kids"));
        assert_eq!(reloaded.total_saved_titles_count(), 1);
        assert_eq!(reloaded.language, "spa");
        assert_eq!(reloaded.player_prefs.volume, 50.0);
        assert_eq!(reloaded.ui_scale, 140);

        assert!(reloaded.switch_profile(&ProfileId::main()).unwrap());
        assert!(reloaded.is_in_watch_later("movie", "tt1"));
        assert!(reloaded.is_in_list(&sci_fi.id, "movie", "tt1"));
        assert_eq!(reloaded.local_files.len(), 1);
        assert_eq!(reloaded.total_saved_titles_count(), 2);
        assert_eq!(reloaded.history.len(), 1);
        assert_eq!(reloaded.addons.len(), 2);
        assert_eq!(reloaded.language, "eng");
        assert_eq!(reloaded.player_prefs.volume, 75.0);
        assert_eq!(
            reloaded.sync_account.as_ref().unwrap().email,
            "main@example.com"
        );
        assert_eq!(reloaded.ui_scale, 140);
        assert_eq!(reloaded.nav_style, NavStyle::Standard);
    }

    #[test]
    fn profile_pin_operations_and_validation_across_inactive_profiles() {
        let mut data = Data::default();
        let main_id = ProfileId::main();
        let pin1 = PinCode::parse("1234").unwrap();
        let pin2 = PinCode::parse("5678").unwrap();
        let wrong = PinCode::parse("0000").unwrap();

        assert!(!data.verify_profile_pin(&main_id, &pin1));
        assert!(data.change_profile_pin(&main_id, &pin1, &pin2).is_err());
        assert!(data.remove_profile_pin(&main_id, &pin1).is_err());

        data.set_profile_pin(&main_id, &pin1).unwrap();
        assert!(data.set_profile_pin(&main_id, &pin2).is_err());
        assert!(data.verify_profile_pin(&main_id, &pin1));
        assert!(!data.verify_profile_pin(&main_id, &wrong));

        data.set_profile_lock_timeout(&main_id, ProfileLockTimeout::Minutes15)
            .unwrap();
        assert_eq!(
            data.active_profile().lock_timeout,
            ProfileLockTimeout::Minutes15
        );

        assert!(data.change_profile_pin(&main_id, &wrong, &pin2).is_err());
        data.change_profile_pin(&main_id, &pin1, &pin2).unwrap();
        assert!(!data.verify_profile_pin(&main_id, &pin1));
        assert!(data.verify_profile_pin(&main_id, &pin2));

        assert!(data.remove_profile_pin(&main_id, &wrong).is_err());
        data.remove_profile_pin(&main_id, &pin2).unwrap();
        assert!(!data.active_profile().has_pin());

        let guest = data
            .create_profile("Guest", ProfileAvatarColor::Amber, false)
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        data.profiles
            .iter_mut()
            .find(|p| p.meta.id == guest.id)
            .unwrap()
            .meta
            .pin_hash = Some(serde_json::from_value(serde_json::json!("bad$hash")).unwrap());
        assert!(data.write(dir.path()).is_err());

        data.profiles
            .iter_mut()
            .find(|p| p.meta.id == guest.id)
            .unwrap()
            .meta
            .pin_hash = None;
        data.profiles
            .iter_mut()
            .find(|p| p.meta.id == guest.id)
            .unwrap()
            .payload
            .as_mut()
            .unwrap()
            .history
            .push(entry("tt_bad", f64::NAN));
        assert!(data.write(dir.path()).is_err());
    }

    #[test]
    fn delete_profile_handles_last_inactive_and_active_profiles() {
        let mut data = Data::default();
        let main_id = ProfileId::main();
        assert!(data.delete_profile(&main_id).is_err());

        let guest = data
            .create_profile("Guest", ProfileAvatarColor::Ocean, false)
            .unwrap();
        let kids = data
            .create_profile("Kids", ProfileAvatarColor::Emerald, false)
            .unwrap();

        data.switch_profile(&guest.id).unwrap();
        data.language = "fra".into();
        data.switch_profile(&main_id).unwrap();

        assert!(!data.delete_profile(&kids.id).unwrap());
        assert_eq!(data.profiles.len(), 2);
        assert_eq!(data.active_profile_id, main_id);

        assert!(data.delete_profile(&main_id).unwrap());
        assert_eq!(data.profiles.len(), 1);
        assert_eq!(data.active_profile_id, guest.id);
        assert_eq!(data.language, "fra");
        assert!(data.active_profile().is_admin);
        assert!(data.profiles[0].payload.is_none());
        assert!(data.delete_profile(&guest.id).is_err());
    }

    #[test]
    fn clone_addons_supports_merge_and_replace_across_active_and_inactive() {
        let mut data = Data::default();
        let main_id = ProfileId::main();
        let addon_a_v1 = sample_addon("Addon A v1", "https://a.example/manifest.json");
        let addon_a_v2 = sample_addon("Addon A v2", "https://a.example/manifest.json");
        let addon_b = sample_addon("Addon B", "https://b.example/manifest.json");
        let addon_c = sample_addon("Addon C", "https://c.example/manifest.json");

        data.addons = vec![addon_a_v2.clone(), addon_b.clone()];
        let target = data
            .create_profile("Target", ProfileAvatarColor::Indigo, false)
            .unwrap();
        let third = data
            .create_profile("Third", ProfileAvatarColor::Slate, false)
            .unwrap();

        data.switch_profile(&target.id).unwrap();
        data.addons = vec![addon_a_v1.clone(), addon_c.clone()];
        data.switch_profile(&main_id).unwrap();

        assert!(
            data.clone_addons(&main_id, &main_id, CloneAddonsMode::Merge)
                .is_err()
        );

        let merged = data
            .clone_addons(&main_id, &target.id, CloneAddonsMode::Merge)
            .unwrap();
        assert_eq!(
            merged,
            CloneAddonsResult {
                copied: 1,
                updated: 1,
                total: 3,
            }
        );

        data.switch_profile(&target.id).unwrap();
        assert_eq!(data.addons.len(), 3);
        assert_eq!(data.addons[0].name, "Addon A v2");
        assert_eq!(data.addons[1].name, "Addon C");
        assert_eq!(data.addons[2].name, "Addon B");
        data.switch_profile(&main_id).unwrap();

        let replaced = data
            .clone_addons(&target.id, &third.id, CloneAddonsMode::Replace)
            .unwrap();
        assert_eq!(
            replaced,
            CloneAddonsResult {
                copied: 3,
                updated: 0,
                total: 3,
            }
        );

        let back = data
            .clone_addons(&third.id, &main_id, CloneAddonsMode::Replace)
            .unwrap();
        assert_eq!(
            back,
            CloneAddonsResult {
                copied: 3,
                updated: 0,
                total: 3,
            }
        );
        assert_eq!(data.addons.len(), 3);
        assert_eq!(data.addons[1].name, "Addon C");
    }

    #[test]
    fn profile_saver_coalesces_writes_and_reports_errors() {
        use std::sync::mpsc;

        let dir = tempfile::tempdir().unwrap();
        let save_dir = dir.path().to_path_buf();
        let (tx, rx) = mpsc::channel();
        let saver = ProfileSaver::with_writer(
            move |data| data.write(&save_dir),
            move |err| {
                let _ = tx.send(err);
            },
        );

        let first = Data {
            language: "fra".into(),
            ..Default::default()
        };
        let second = Data {
            language: "jpn".into(),
            ..Default::default()
        };
        saver.enqueue(first);
        saver.enqueue(second);
        saver.flush().unwrap();

        let loaded = Data::read(dir.path()).unwrap();
        assert_eq!(loaded.language, "jpn");
        assert!(rx.try_recv().is_err());

        let (err_tx, err_rx) = mpsc::channel();
        let failing = ProfileSaver::with_writer(
            |_| Err("disk full".into()),
            move |err| {
                let _ = err_tx.send(err);
            },
        );
        failing.enqueue(Data::default());
        assert_eq!(failing.flush().unwrap_err(), "disk full");
        assert_eq!(err_rx.recv().unwrap(), "disk full");
    }

    #[test]
    fn skip_segments_enabled_defaults_true_and_round_trips() {
        let legacy_json = r#"{
            "addons": [],
            "library": [],
            "history": [],
            "language": "",
            "autoplay": false
        }"#;
        let legacy: Data = serde_json::from_str(legacy_json).unwrap();
        assert!(legacy.skip_segments_enabled);

        let dir = tempfile::tempdir().unwrap();
        let mut data = Data::default();
        assert!(data.skip_segments_enabled);
        data.skip_segments_enabled = false;
        let guest = data
            .create_profile("Guest", ProfileAvatarColor::Ocean, false)
            .unwrap();
        data.switch_profile(&guest.id).unwrap();
        assert!(data.skip_segments_enabled);
        data.switch_profile(&ProfileId::main()).unwrap();
        assert!(!data.skip_segments_enabled);

        data.write(dir.path()).unwrap();
        let reloaded = Data::read(dir.path()).unwrap();
        assert!(!reloaded.skip_segments_enabled);
    }

    #[test]
    fn episode_watch_state_helpers_report_status_progress_and_remaining_minutes() {
        let unwatched = EpisodeWatchState::Unwatched;
        assert!(!unwatched.is_watched());
        assert_eq!(unwatched.progress(), None);
        assert_eq!(unwatched.percent(), None);
        assert_eq!(unwatched.remaining_mins(), None);

        let watched = EpisodeWatchState::Watched;
        assert!(watched.is_watched());
        assert_eq!(watched.progress(), None);
        assert_eq!(watched.percent(), None);
        assert_eq!(watched.remaining_mins(), None);

        let in_progress = EpisodeWatchState::InProgress {
            progress: 0.45,
            position: 1350.0,
            duration: 3000.0,
        };
        assert!(!in_progress.is_watched());
        assert_eq!(in_progress.progress(), Some(0.45));
        assert_eq!(in_progress.percent(), Some(45));
        assert_eq!(in_progress.remaining_mins(), Some(28));

        let near_end = EpisodeWatchState::InProgress {
            progress: 0.998,
            position: 1796.4,
            duration: 1800.0,
        };
        assert!(!near_end.is_watched());
        assert_eq!(near_end.percent(), Some(99));
        assert_eq!(near_end.remaining_mins(), Some(1));
    }

    #[test]
    fn episode_watch_states_isolates_kind_and_prefers_watched_over_duplicates() {
        let mut data = Data::default();

        let mut series_watched = entry("tt500:1:1", 1800.0);
        series_watched.meta.kind = "series".into();
        series_watched.duration = 1800.0;
        series_watched.watched = true;

        let mut series_in_progress = entry("tt500:1:2", 900.0);
        series_in_progress.meta.kind = "series".into();
        series_in_progress.duration = 1800.0;
        series_in_progress.watched = false;

        let mut movie_same_id = entry("tt500:1:2", 1800.0);
        movie_same_id.meta.kind = "movie".into();
        movie_same_id.duration = 1800.0;
        movie_same_id.watched = true;

        let mut series_dup_unwatched = entry("tt500:1:1", 300.0);
        series_dup_unwatched.meta.kind = "series".into();
        series_dup_unwatched.duration = 1800.0;
        series_dup_unwatched.watched = false;

        data.history = vec![
            series_dup_unwatched,
            series_watched,
            series_in_progress,
            movie_same_id,
        ];

        let series_states = data.episode_watch_states("series");
        assert_eq!(
            series_states.get("tt500:1:1"),
            Some(&EpisodeWatchState::Watched)
        );
        assert_eq!(
            series_states.get("tt500:1:2"),
            Some(&EpisodeWatchState::InProgress {
                progress: 0.5,
                position: 900.0,
                duration: 1800.0,
            })
        );
        assert_eq!(
            data.episode_watch_state("series", "tt500:1:1"),
            EpisodeWatchState::Watched
        );
        assert_eq!(
            data.episode_watch_state("movie", "tt500:1:2"),
            EpisodeWatchState::Watched
        );
        assert_eq!(
            data.episode_watch_state("anime", "tt500:1:1"),
            EpisodeWatchState::Unwatched
        );
    }

    #[test]
    fn season_watch_summary_handles_released_upcoming_and_undated_episodes() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let make_ep = |id: &str, season: u32, episode: u32, released: Option<&str>| Video {
            id: id.into(),
            title: format!("Episode {episode}"),
            season,
            episode,
            released: released.map(str::to_owned),
            thumbnail: None,
            description: None,
            ..Default::default()
        };
        let meta = Meta {
            id: "tt700".into(),
            kind: "series".into(),
            name: "Summary Show".into(),
            videos: vec![
                make_ep("tt700:1:1", 1, 1, Some("2026-06-01T00:00:00.000Z")),
                make_ep("tt700:1:2", 1, 2, Some("2026-06-15T00:00:00.000Z")),
                make_ep("tt700:1:3", 1, 3, Some("2026-07-01T00:00:00.000Z")),
                make_ep("tt700:0:1", 0, 1, None),
                make_ep("tt700:0:2", 0, 2, None),
            ],
            ..Meta::default()
        };

        let mut data = Data::default();
        assert_eq!(
            data.season_watch_summary(&meta, 1, today),
            SeasonWatchSummary {
                watched: 0,
                total: 2
            }
        );
        assert!(!data.season_watch_summary(&meta, 1, today).all_watched());
        assert_eq!(
            data.season_watch_summary(&meta, 0, today),
            SeasonWatchSummary {
                watched: 0,
                total: 2
            }
        );
        assert_eq!(
            data.season_watch_summary(&meta, 9, today),
            SeasonWatchSummary {
                watched: 0,
                total: 0
            }
        );
        assert!(!data.season_watch_summary(&meta, 9, today).all_watched());

        data.set_videos_watched(&meta, &["tt700:1:1".into()], true, 1_700_000_000_000);
        assert_eq!(
            data.season_watch_summary(&meta, 1, today),
            SeasonWatchSummary {
                watched: 1,
                total: 2
            }
        );

        data.set_videos_watched(&meta, &["tt700:1:2".into()], true, 1_700_000_001_000);
        let done = data.season_watch_summary(&meta, 1, today);
        assert_eq!(
            done,
            SeasonWatchSummary {
                watched: 2,
                total: 2
            }
        );
        assert!(done.all_watched());
    }

    #[test]
    fn set_videos_watched_preserves_last_stream_and_emits_sync_records() {
        let mut data = Data::default();
        let meta = Meta {
            id: "tt800".into(),
            kind: "series".into(),
            name: "Sync Show".into(),
            ..Meta::default()
        };
        let saved_stream = SavedStream {
            url: Url::parse("https://cdn.example/s01e01.mkv").unwrap(),
            name: "1080p".into(),
            description: "Direct".into(),
            label: "1080p Direct".into(),
            binge_group: None,
            headers: BTreeMap::new(),
            provider_url: None,
        };
        data.record(Entry {
            meta: meta.clone(),
            video_id: "tt800:1:1".into(),
            position: 600.0,
            duration: 1800.0,
            watched: false,
            times_watched: 0,
            last_stream: Some(saved_stream.clone()),
            updated_at: 1_000,
        });

        let mark_records = data.set_videos_watched(
            &meta,
            &["tt800:1:1".into(), "tt800:1:2".into()],
            true,
            2_000,
        );
        assert_eq!(mark_records.len(), 2);
        assert!(
            mark_records
                .iter()
                .all(|r| r.watched && r.updated_at_ms == 2_000)
        );
        assert!(data.is_video_watched("series", "tt800:1:1"));
        assert!(data.is_video_watched("series", "tt800:1:2"));
        assert_eq!(
            data.history_entry("series", "tt800:1:1")
                .and_then(|e| e.last_stream.as_ref()),
            Some(&saved_stream)
        );

        let repeat_records = data.set_videos_watched(&meta, &["tt800:1:1".into()], true, 2_500);
        assert!(repeat_records.is_empty());

        let unmark_records = data.set_videos_watched(
            &meta,
            &["tt800:1:1".into(), "tt800:1:2".into()],
            false,
            3_000,
        );
        assert_eq!(unmark_records.len(), 2);
        assert!(
            unmark_records
                .iter()
                .all(|r| !r.watched && r.updated_at_ms == 3_000)
        );
        assert!(!data.is_video_watched("series", "tt800:1:1"));
        assert!(!data.is_video_watched("series", "tt800:1:2"));

        let ep1 = data.history_entry("series", "tt800:1:1").unwrap();
        assert_eq!(ep1.last_stream.as_ref(), Some(&saved_stream));
        assert_eq!(ep1.position, 0.0);
        assert_eq!(ep1.updated_at, 3_000);
        assert!(data.history_entry("series", "tt800:1:2").is_none());
    }

    #[test]
    fn legacy_profile_with_removed_fields_loads_and_drops_them() {
        let mut raw = serde_json::to_value(Data::default()).unwrap();
        let obj = raw.as_object_mut().unwrap();
        obj.insert(
            "account".into(),
            serde_json::json!({ "authKey": "legacy-secret-token" }),
        );
        obj.insert(
            "title_ratings".into(),
            serde_json::json!({ "movie::tt0133093": "liked" }),
        );

        let parsed: Data = serde_json::from_value(raw).unwrap();
        let reserialized = serde_json::to_string(&parsed).unwrap();
        assert!(!reserialized.contains("legacy-secret-token"));
        assert!(!reserialized.contains("title_ratings"));
        assert!(!reserialized.contains("\"account\""));
    }

    #[test]
    fn release_notifications_toggle_resets_notified_and_survives_profile_switch() {
        let mut data = Data::default();
        assert!(!data.release_notifications_enabled("movie", "tt0133093"));
        assert!(!data.release_notified("movie", "tt0133093"));

        assert!(data.toggle_release_notifications("movie", "tt0133093"));
        assert!(data.release_notifications_enabled("movie", "tt0133093"));
        assert!(!data.release_notified("movie", "tt0133093"));

        data.notified_releases
            .insert(library_key("movie", "tt0133093"));
        assert!(data.release_notified("movie", "tt0133093"));

        assert!(!data.toggle_release_notifications("movie", "tt0133093"));
        assert!(!data.release_notifications_enabled("movie", "tt0133093"));
        assert!(!data.release_notified("movie", "tt0133093"));

        assert!(data.toggle_release_notifications("movie", "tt0133093"));
        data.notified_releases
            .insert(library_key("movie", "tt0133093"));
        assert!(data.release_notified("movie", "tt0133093"));

        let second_id = data
            .create_profile("Guest", ProfileAvatarColor::Ocean, false)
            .unwrap()
            .id;
        assert!(data.switch_profile(&second_id).unwrap());
        assert!(!data.release_notifications_enabled("movie", "tt0133093"));
        assert!(!data.release_notified("movie", "tt0133093"));

        assert!(data.toggle_release_notifications("movie", "tt9999999"));
        assert!(data.release_notifications_enabled("movie", "tt9999999"));

        let main_id = ProfileId::main();
        assert!(data.switch_profile(&main_id).unwrap());
        assert!(data.release_notifications_enabled("movie", "tt0133093"));
        assert!(data.release_notified("movie", "tt0133093"));
        assert!(!data.release_notifications_enabled("movie", "tt9999999"));

        let root = tempfile::tempdir().unwrap();
        data.write(root.path()).unwrap();
        let reloaded = Data::read(root.path()).unwrap();
        assert!(reloaded.release_notifications_enabled("movie", "tt0133093"));
        assert!(reloaded.release_notified("movie", "tt0133093"));
        assert!(!reloaded.release_notifications_enabled("movie", "tt9999999"));
    }

    #[test]
    fn release_notification_states_track_monotonic_tombstones_profile_switch_and_legacy_json() {
        let mut data = Data::default();
        data.upsert_saved_meta(Meta {
            id: "tt2026001".into(),
            kind: "movie".into(),
            name: "Upcoming Film".into(),
            poster: Some("https://img.example/upcoming.jpg".into()),
            ..Default::default()
        });

        assert!(data.toggle_release_notifications_at("movie", "tt2026001", 10_000));
        let key = library_key("movie", "tt2026001");
        assert_eq!(
            data.release_notification_states.get(&key),
            Some(&ReleaseNotificationState {
                kind: "movie".into(),
                meta_id: "tt2026001".into(),
                updated_at_ms: 10_000,
                removed: false,
            })
        );

        data.notified_releases.insert(key.clone());
        assert!(!data.toggle_release_notifications_at("movie", "tt2026001", 10_000));
        assert!(!data.release_notifications_enabled("movie", "tt2026001"));
        assert!(!data.release_notified("movie", "tt2026001"));
        assert!(data.saved_meta("movie", "tt2026001").is_none());
        assert_eq!(
            data.release_notification_states.get(&key),
            Some(&ReleaseNotificationState {
                kind: "movie".into(),
                meta_id: "tt2026001".into(),
                updated_at_ms: 10_001,
                removed: true,
            })
        );

        assert!(data.toggle_release_notifications_at("movie", "tt2026001", 9_000));
        assert!(data.release_notifications_enabled("movie", "tt2026001"));
        assert_eq!(
            data.release_notification_states.get(&key),
            Some(&ReleaseNotificationState {
                kind: "movie".into(),
                meta_id: "tt2026001".into(),
                updated_at_ms: 10_002,
                removed: false,
            })
        );

        assert!(!data.toggle_release_notifications_at("movie", "tt2026001", 20_000));
        let second_id = data
            .create_profile("Guest", ProfileAvatarColor::Ocean, false)
            .unwrap()
            .id;
        assert!(data.switch_profile(&second_id).unwrap());
        assert!(data.release_notification_states.is_empty());

        let main_id = ProfileId::main();
        assert!(data.switch_profile(&main_id).unwrap());
        assert_eq!(
            data.release_notification_states.get(&key),
            Some(&ReleaseNotificationState {
                kind: "movie".into(),
                meta_id: "tt2026001".into(),
                updated_at_ms: 20_000,
                removed: true,
            })
        );

        let mut legacy_value = serde_json::to_value(Data::default()).unwrap();
        let obj = legacy_value.as_object_mut().unwrap();
        obj.remove("release_notification_states");
        obj.insert(
            "release_notifications".into(),
            serde_json::json!(["movie:tt_legacy_sub"]),
        );
        let decoded: Data = serde_json::from_value(legacy_value).unwrap();
        assert!(decoded.release_notifications_enabled("movie", "tt_legacy_sub"));
        assert!(decoded.release_notification_states.is_empty());
    }

    #[test]
    fn smart_migration_routes_legacy_library_to_lists_and_local_files_and_is_idempotent() {
        let mut data = Data {
            library_migrated_v2: false,
            ..Data::default()
        };
        let local_video = Meta {
            id: "file:///videos/home.mkv".into(),
            kind: "local".into(),
            name: "home.mkv".into(),
            local: Some(PathBuf::from("/videos/home.mkv")),
            ..Default::default()
        };
        let started_series = Meta {
            id: "tt_s_started".into(),
            kind: "series".into(),
            name: "Started Show".into(),
            ..Default::default()
        };
        let notified_series = Meta {
            id: "tt_s_notified".into(),
            kind: "series".into(),
            name: "Notified Show".into(),
            ..Default::default()
        };
        let unwatched_series = Meta {
            id: "tt_s_unwatched".into(),
            kind: "series".into(),
            name: "Queued Show".into(),
            ..Default::default()
        };
        let watched_movie = Meta {
            id: "tt_m_watched".into(),
            kind: "movie".into(),
            name: "Loved Movie".into(),
            ..Default::default()
        };
        let unwatched_movie = Meta {
            id: "tt_m_unwatched".into(),
            kind: "movie".into(),
            name: "Queued Movie".into(),
            ..Default::default()
        };

        data.library = vec![
            local_video.clone(),
            local_video,
            started_series.clone(),
            notified_series.clone(),
            unwatched_series,
            watched_movie.clone(),
            unwatched_movie,
        ];
        data.library_updated_at
            .insert(library_key("series", "tt_s_started"), 5_000);
        data.library_updated_at
            .insert(library_key("movie", "tt_m_watched"), 7_000);
        data.library_removed
            .insert(library_key("movie", "tt_old_removed"), 3_000);
        data.episode_notifications
            .insert(library_key("series", "tt_s_notified"));

        data.record(Entry {
            meta: started_series,
            video_id: "tt_s_started:1:1".into(),
            position: 420.0,
            duration: 1800.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 4_000,
        });
        data.record(Entry {
            meta: watched_movie,
            video_id: "tt_m_watched".into(),
            position: 7200.0,
            duration: 7200.0,
            watched: true,
            times_watched: 1,
            last_stream: None,
            updated_at: 6_000,
        });

        assert!(data.migrate_legacy_library_to_lists(9_000));
        assert!(data.library_migrated_v2);
        assert!(data.library.is_empty());
        assert!(data.library_updated_at.is_empty());
        assert!(data.library_removed.is_empty());

        assert_eq!(data.local_files.len(), 1);
        assert_eq!(data.local_files[0].id, "file:///videos/home.mkv");

        assert!(data.is_following("series", "tt_s_started"));
        assert!(data.is_following("series", "tt_s_notified"));
        assert!(data.is_in_watch_later("series", "tt_s_unwatched"));
        assert!(data.is_in_favorites("movie", "tt_m_watched"));
        assert!(data.is_in_watch_later("movie", "tt_m_unwatched"));

        assert_eq!(
            data.list_items
                .get(&list_item_key(LIST_FOLLOWING, "series", "tt_s_started"))
                .map(|m| m.added_at_ms),
            Some(5_000)
        );
        assert_eq!(
            data.list_items
                .get(&list_item_key(LIST_FAVORITES, "movie", "tt_m_watched"))
                .map(|m| m.added_at_ms),
            Some(7_000)
        );
        assert_eq!(
            data.list_items
                .get(&list_item_key(LIST_WATCH_LATER, "movie", "tt_m_unwatched"))
                .map(|m| m.added_at_ms),
            Some(9_000)
        );
        assert!(!data.migrate_legacy_library_to_lists(10_000));

        let guest_id = data
            .create_profile("Guest", ProfileAvatarColor::Amber, false)
            .unwrap()
            .id;
        let guest_slot = data
            .profiles
            .iter_mut()
            .find(|p| p.meta.id == guest_id)
            .unwrap();
        let guest_payload = guest_slot.payload.as_mut().unwrap();
        guest_payload.library_migrated_v2 = false;
        guest_payload.library.push(Meta {
            id: "tt_guest".into(),
            kind: "movie".into(),
            name: "Guest Film".into(),
            ..Default::default()
        });
        data.normalize_profiles();
        data.switch_profile(&guest_id).unwrap();
        assert!(data.library_migrated_v2);
        assert!(data.library.is_empty());
        assert!(data.is_in_watch_later("movie", "tt_guest"));
    }

    #[test]
    fn custom_list_crud_validation_cascade_and_saved_meta_pruning() {
        let mut data = Data::default();

        assert!(data.create_custom_list("   ", 1_000).is_err());
        assert!(
            data.create_custom_list(&"x".repeat(CUSTOM_LIST_NAME_MAX_CHARS + 1), 1_000)
                .is_err()
        );
        assert!(data.create_custom_list("Bad\nName", 1_000).is_err());
        assert!(data.create_custom_list("Watch Later", 1_000).is_err());
        assert!(data.create_custom_list("following", 1_000).is_err());
        assert!(data.create_custom_list("FAVORITES", 1_000).is_err());
        assert!(data.create_custom_list("watched", 1_000).is_err());
        assert!(data.create_custom_list("Watched", 1_000).is_err());
        assert!(data.create_custom_list("Local Files", 1_000).is_err());

        let weekend = data.create_custom_list("  Weekend Picks  ", 1_000).unwrap();
        assert!(weekend.id.starts_with("list_"));
        assert_eq!(weekend.name, "Weekend Picks");
        assert_eq!(weekend.position, 0);
        assert!(data.create_custom_list("weekend picks", 1_100).is_err());

        let classics = data.create_custom_list("Classics", 1_200).unwrap();
        assert_eq!(classics.position, 1);
        assert!(
            data.rename_custom_list(&classics.id, "WEEKEND PICKS", 1_300)
                .is_err()
        );
        assert!(
            data.rename_custom_list(&classics.id, "Favorites", 1_300)
                .is_err()
        );
        assert!(
            data.rename_custom_list(&classics.id, "watched", 1_300)
                .is_err()
        );
        assert!(
            data.rename_custom_list(&classics.id, "Watched", 1_300)
                .is_err()
        );
        data.rename_custom_list(&classics.id, "All-Time Classics", 1_400)
            .unwrap();
        assert_eq!(
            data.custom_list_by_id(&classics.id).unwrap().name,
            "All-Time Classics"
        );

        let local = Meta {
            id: "file:///tmp/a.mkv".into(),
            kind: "local".into(),
            name: "a.mkv".into(),
            local: Some(PathBuf::from("/tmp/a.mkv")),
            ..Default::default()
        };
        assert!(!data.add_to_list(&weekend.id, local, 1_500));

        let rich = Meta {
            id: "tt_rich".into(),
            kind: "movie".into(),
            name: "Rich Movie".into(),
            poster: Some("https://img.example/poster.jpg".into()),
            background: Some("https://img.example/bg.jpg".into()),
            description: Some("Full synopsis".into()),
            ..Default::default()
        };
        let slim = Meta {
            id: "tt_rich".into(),
            kind: "movie".into(),
            name: "Rich Movie".into(),
            ..Default::default()
        };
        let exclusive = Meta {
            id: "tt_only_weekend".into(),
            kind: "movie".into(),
            name: "Only Weekend".into(),
            ..Default::default()
        };
        assert!(data.add_to_list(&weekend.id, rich, 1_600));
        assert!(data.add_to_list(LIST_FAVORITES, slim, 1_700));
        assert!(data.add_to_list(&weekend.id, exclusive, 1_800));
        let saved = data.saved_meta("movie", "tt_rich").unwrap();
        assert_eq!(saved.description.as_deref(), Some("Full synopsis"));
        assert_eq!(
            saved.background.as_deref(),
            Some("https://img.example/bg.jpg")
        );
        assert_eq!(
            data.lists_containing("movie", "tt_rich"),
            vec![LIST_FAVORITES.to_owned(), weekend.id.clone()]
        );

        assert!(!data.delete_custom_list(LIST_WATCH_LATER, 2_000));
        assert!(data.delete_custom_list(&weekend.id, 2_000));
        assert!(data.custom_list_by_id(&weekend.id).is_none());
        assert!(!data.is_in_list(&weekend.id, "movie", "tt_only_weekend"));
        assert!(data.saved_meta("movie", "tt_only_weekend").is_none());
        assert!(data.saved_meta("movie", "tt_rich").is_some());
        assert!(data.is_in_favorites("movie", "tt_rich"));
        assert!(
            data.list_items
                .get(&list_item_key(&weekend.id, "movie", "tt_only_weekend"))
                .is_some_and(|m| m.removed && m.updated_at_ms == 2_000)
        );

        assert!(data.toggle_release_notifications("movie", "tt_rich"));
        assert!(data.remove_from_list(LIST_FAVORITES, "movie", "tt_rich", 2_100));
        assert!(data.saved_meta("movie", "tt_rich").is_some());
        assert_eq!(data.release_notification_metas().len(), 1);
    }

    #[test]
    fn existing_custom_list_named_watched_remains_readable_listed_and_deletable() {
        let mut data = Data::default();
        let legacy = CustomList {
            id: "list_legacy_watched".into(),
            name: "Watched".into(),
            position: 0,
            updated_at_ms: 1_000,
            removed: false,
        };
        data.custom_lists.push(legacy.clone());

        assert_eq!(
            data.custom_list_by_id(&legacy.id).map(|l| l.name.as_str()),
            Some("Watched")
        );
        assert_eq!(
            data.active_custom_lists()
                .into_iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>(),
            vec!["list_legacy_watched"]
        );
        assert!(data.create_custom_list("watched", 1_100).is_err());
        assert!(data.create_custom_list("Watched", 1_100).is_err());
        assert!(data.delete_custom_list(&legacy.id, 1_200));
        assert!(data.custom_list_by_id(&legacy.id).is_none());
        assert!(data.active_custom_lists().is_empty());
    }

    #[test]
    fn watch_later_auto_transitions_handle_movies_series_and_unlisted_titles() {
        let mut data = Data::default();
        let movie = Meta {
            id: "tt_m1".into(),
            kind: "movie".into(),
            name: "Movie One".into(),
            ..Default::default()
        };
        let series_rich = Meta {
            id: "tt_s1".into(),
            kind: "series".into(),
            name: "Series One".into(),
            description: Some("Rich description".into()),
            ..Default::default()
        };
        let series_slim = Meta {
            id: "tt_s1".into(),
            kind: "series".into(),
            name: "Series One".into(),
            ..Default::default()
        };
        let unlisted_series = Meta {
            id: "tt_s2".into(),
            kind: "series".into(),
            name: "Unlisted Show".into(),
            ..Default::default()
        };

        data.add_to_list(LIST_WATCH_LATER, movie.clone(), 1_000);
        data.add_to_list(LIST_WATCH_LATER, series_rich, 1_100);

        assert_eq!(
            data.apply_watch_later_auto_transition(&movie, true, false, 2_000),
            WatchLaterTransition::None
        );
        assert!(data.is_in_watch_later("movie", "tt_m1"));

        assert_eq!(
            data.apply_watch_later_auto_transition(&movie, true, true, 2_100),
            WatchLaterTransition::RemovedCompletedMovie
        );
        assert!(!data.is_in_watch_later("movie", "tt_m1"));
        assert!(data.saved_meta("movie", "tt_m1").is_none());

        assert_eq!(
            data.apply_watch_later_auto_transition(&series_slim, true, false, 2_200),
            WatchLaterTransition::MovedSeriesToFollowing
        );
        assert!(!data.is_in_watch_later("series", "tt_s1"));
        assert!(data.is_following("series", "tt_s1"));
        assert_eq!(
            data.saved_meta("series", "tt_s1")
                .and_then(|m| m.description.as_deref()),
            Some("Rich description")
        );

        assert_eq!(
            data.apply_watch_later_auto_transition(&unlisted_series, true, true, 2_300),
            WatchLaterTransition::None
        );
        assert!(!data.is_following("series", "tt_s2"));
    }

    #[test]
    fn calendar_series_combines_following_and_continue_watching_without_duplicates() {
        let mut data = Data::default();
        let make_vid = |id: &str| Video {
            id: id.into(),
            title: "Ep".into(),
            season: 1,
            episode: 1,
            ..Default::default()
        };

        let following_slim = Meta {
            id: "tt_shared".into(),
            kind: "series".into(),
            name: "Shared Show (Saved)".into(),
            videos: vec![make_vid("tt_shared:1:1")],
            ..Default::default()
        };
        let following_history_richer = Meta {
            id: "tt_shared".into(),
            kind: "series".into(),
            name: "Shared Show (History)".into(),
            videos: vec![make_vid("tt_shared:1:1"), make_vid("tt_shared:1:2")],
            ..Default::default()
        };
        let following_only = Meta {
            id: "tt_following".into(),
            kind: "series".into(),
            name: "Following Only".into(),
            ..Default::default()
        };
        let cw_only = Meta {
            id: "tt_cw".into(),
            kind: "series".into(),
            name: "Continue Watching Only".into(),
            videos: vec![make_vid("tt_cw:1:1")],
            ..Default::default()
        };
        let wl_only = Meta {
            id: "tt_wl".into(),
            kind: "series".into(),
            name: "Watch Later Only".into(),
            ..Default::default()
        };
        let fav_watched = Meta {
            id: "tt_fav".into(),
            kind: "series".into(),
            name: "Favorites Watched".into(),
            ..Default::default()
        };

        data.add_to_list(LIST_FOLLOWING, following_slim, 1_000);
        data.add_to_list(LIST_FOLLOWING, following_only, 1_100);
        data.add_to_list(LIST_WATCH_LATER, wl_only, 1_200);
        data.add_to_list(LIST_FAVORITES, fav_watched.clone(), 1_300);

        data.record(Entry {
            meta: following_history_richer,
            video_id: "tt_shared:1:1".into(),
            position: 100.0,
            duration: 1800.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 2_000,
        });
        data.record(Entry {
            meta: cw_only,
            video_id: "tt_cw:1:1".into(),
            position: 300.0,
            duration: 1800.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 2_100,
        });
        data.record(Entry {
            meta: fav_watched,
            video_id: "tt_fav:1:1".into(),
            position: 1800.0,
            duration: 1800.0,
            watched: true,
            times_watched: 1,
            last_stream: None,
            updated_at: 2_200,
        });

        let series = data.calendar_series();
        let ids: Vec<&str> = series.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.contains(&"tt_shared"));
        assert!(ids.contains(&"tt_following"));
        assert!(ids.contains(&"tt_cw"));
        assert!(!ids.contains(&"tt_wl"));
        assert!(!ids.contains(&"tt_fav"));

        let shared = series.iter().find(|m| m.id == "tt_shared").unwrap();
        assert_eq!(shared.videos.len(), 2);
    }

    #[test]
    fn list_mutations_advance_updated_at_monotonically_under_clock_skew() {
        let mut data = Data::default();
        let movie = Meta {
            id: "tt_skew".into(),
            kind: "movie".into(),
            name: "Clock Skew".into(),
            ..Default::default()
        };
        assert!(data.add_to_list(LIST_WATCH_LATER, movie.clone(), 5_000));
        let key = list_item_key(LIST_WATCH_LATER, "movie", "tt_skew");
        assert_eq!(data.list_items[&key].updated_at_ms, 5_000);

        assert!(data.remove_from_list(LIST_WATCH_LATER, "movie", "tt_skew", 4_000));
        assert_eq!(data.list_items[&key].updated_at_ms, 5_001);

        assert!(data.add_to_list(LIST_WATCH_LATER, movie.clone(), 5_001));
        assert_eq!(data.list_items[&key].updated_at_ms, 5_002);

        let list = data.create_custom_list("Sci-Fi", 10_000).unwrap();
        assert!(data.add_to_list(&list.id, movie, 10_000));
        data.rename_custom_list(&list.id, "Sci-Fi Classics", 9_000)
            .unwrap();
        let renamed = data.custom_lists.iter().find(|l| l.id == list.id).unwrap();
        assert_eq!(renamed.updated_at_ms, 10_001);

        assert!(data.delete_custom_list(&list.id, 9_500));
        let deleted = data.custom_lists.iter().find(|l| l.id == list.id).unwrap();
        assert!(deleted.removed);
        assert_eq!(deleted.updated_at_ms, 10_002);
        let item_key = list_item_key(&list.id, "movie", "tt_skew");
        assert!(data.list_items[&item_key].removed);
        assert_eq!(data.list_items[&item_key].updated_at_ms, 10_001);
    }

    #[test]
    fn anime_in_watch_later_moves_to_following_when_started_or_watched() {
        let mut data = Data::default();
        let anime = Meta {
            id: "kitsu:123".into(),
            kind: "anime".into(),
            name: "Sample Anime".into(),
            ..Default::default()
        };
        assert!(data.add_to_list(LIST_WATCH_LATER, anime.clone(), 1_000));
        let transition = data.apply_watch_later_auto_transition(&anime, true, true, 2_000);
        assert_eq!(transition, WatchLaterTransition::MovedSeriesToFollowing);
        assert!(!data.is_in_watch_later("anime", "kitsu:123"));
        assert!(data.is_following("anime", "kitsu:123"));
    }

    #[test]
    fn watch_completion_policy_episode_thresholds() {
        assert!(!WatchCompletionPolicy::should_mark_watched(
            2300.0, 2640.0, true, false
        ));
        assert!(WatchCompletionPolicy::should_mark_watched(
            2380.0, 2640.0, true, false
        ));
        assert!(WatchCompletionPolicy::should_mark_watched(
            1188.0, 1320.0, true, false
        ));
        assert!(!WatchCompletionPolicy::should_mark_watched(
            1180.0, 1320.0, true, false
        ));
        assert!(!WatchCompletionPolicy::should_mark_watched(
            3240.0, 3600.0, true, false
        ));
        assert!(WatchCompletionPolicy::should_mark_watched(
            3320.0, 3600.0, true, false
        ));
        assert!(!WatchCompletionPolicy::should_mark_watched(
            42.0, 45.0, true, false
        ));
        assert!(WatchCompletionPolicy::should_mark_watched(
            42.0, 45.0, true, true
        ));
        assert!(!WatchCompletionPolicy::should_mark_watched(
            0.0, 1320.0, true, false
        ));
        assert!(!WatchCompletionPolicy::should_mark_watched(
            f64::NAN,
            1320.0,
            true,
            false
        ));
        assert!(!WatchCompletionPolicy::should_mark_watched(
            1200.0,
            f64::INFINITY,
            true,
            false
        ));
    }

    #[test]
    fn watch_completion_policy_movie_thresholds() {
        assert!(!WatchCompletionPolicy::should_mark_watched(
            6480.0, 7200.0, false, false
        ));
        assert!(WatchCompletionPolicy::should_mark_watched(
            6720.0, 7200.0, false, false
        ));
        assert!(WatchCompletionPolicy::should_mark_watched(
            4344.0, 4800.0, false, false
        ));
        assert!(WatchCompletionPolicy::should_mark_watched(
            10055.0, 10800.0, false, false
        ));
        assert!(!WatchCompletionPolicy::should_mark_watched(
            54.0, 55.0, false, false
        ));
        assert!(WatchCompletionPolicy::should_mark_watched(
            54.0, 55.0, false, true
        ));
    }

    #[test]
    fn watch_completion_policy_next_episode_advance_thresholds() {
        assert!(
            !WatchCompletionPolicy::should_mark_watched_when_advancing_next(1000.0, 2640.0, false)
        );
        assert!(
            WatchCompletionPolicy::should_mark_watched_when_advancing_next(2260.0, 2640.0, false)
        );
        assert!(!WatchCompletionPolicy::should_mark_watched_when_advancing_next(40.0, 45.0, false));
        assert!(WatchCompletionPolicy::should_mark_watched_when_advancing_next(40.0, 45.0, true));
    }

    #[test]
    fn read_promotes_legacy_completed_history_entries_across_profiles_preserving_updated_at() {
        let mut data = Data::default();

        let movie_meta = Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Meta::default()
        };
        let series_meta = Meta {
            id: "tt0944947".into(),
            kind: "series".into(),
            name: "Game of Thrones".into(),
            ..Meta::default()
        };

        data.record(Entry {
            meta: movie_meta.clone(),
            video_id: "tt0133093".into(),
            position: 6750.0,
            duration: 7200.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 1_700_000_001_000,
        });
        data.record(Entry {
            meta: series_meta.clone(),
            video_id: "tt0944947:1:1".into(),
            position: 1200.0,
            duration: 3000.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 1_700_000_002_000,
        });

        let guest_id = data
            .create_profile("Guest", ProfileAvatarColor::Ocean, false)
            .unwrap()
            .id;
        assert!(data.switch_profile(&guest_id).unwrap());

        data.record(Entry {
            meta: series_meta.clone(),
            video_id: "tt0944947:1:2".into(),
            position: 2450.0,
            duration: 2640.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 1_700_000_003_000,
        });
        data.record(Entry {
            meta: movie_meta,
            video_id: "tt0133093".into(),
            position: 3600.0,
            duration: 7200.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 1_700_000_004_000,
        });

        let root = tempfile::tempdir().unwrap();
        data.write(root.path()).unwrap();

        let mut reloaded = Data::read(root.path()).unwrap();
        let guest_ep = reloaded.history_entry("series", "tt0944947:1:2").unwrap();
        assert!(guest_ep.watched);
        assert_eq!(guest_ep.times_watched, 1);
        assert_eq!(guest_ep.updated_at, 1_700_000_003_000);

        let guest_movie = reloaded.history_entry("movie", "tt0133093").unwrap();
        assert!(!guest_movie.watched);
        assert_eq!(guest_movie.times_watched, 0);
        assert_eq!(guest_movie.updated_at, 1_700_000_004_000);

        let main_id = ProfileId::main();
        assert!(reloaded.switch_profile(&main_id).unwrap());

        let main_movie = reloaded.history_entry("movie", "tt0133093").unwrap();
        assert!(main_movie.watched);
        assert_eq!(main_movie.times_watched, 1);
        assert_eq!(main_movie.updated_at, 1_700_000_001_000);

        let main_ep = reloaded.history_entry("series", "tt0944947:1:1").unwrap();
        assert!(!main_ep.watched);
        assert_eq!(main_ep.times_watched, 0);
        assert_eq!(main_ep.updated_at, 1_700_000_002_000);
    }
}
