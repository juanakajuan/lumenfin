use crate::addon::{Addon, Meta};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavStyle {
    #[default]
    Minimalistic,
    Standard,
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

pub fn clamp_ui_scale(scale: u16) -> u16 {
    scale.clamp(UI_SCALE_MIN, UI_SCALE_MAX)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Data {
    #[serde(default)]
    pub account: Option<crate::account::Account>,
    pub addons: Vec<Addon>,
    pub library: Vec<Meta>,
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
}

impl Default for Data {
    fn default() -> Self {
        Self {
            account: None,
            addons: vec![],
            library: vec![],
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
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub meta: Meta,
    pub video_id: String,
    pub position: f64,
    pub duration: f64,
    pub watched: bool,
}

fn directory() -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|base| base.join("lumenfin"))
        .ok_or_else(|| "Cannot find your local data folder.".to_owned())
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
    pub fn record(&mut self, entry: Entry) {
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
        }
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
}
