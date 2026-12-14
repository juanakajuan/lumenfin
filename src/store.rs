use crate::addon::{Addon, Meta, Stream};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufReader, BufWriter, ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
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

    /// Finds the best single matching stream in a loaded list (handling exact URLs,
    /// canonical localhost torrent hashes across port restarts, and rotated Debrid/AIOStreams
    /// resolve tokens via provider + label / name+description).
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

        // 1. Exact canonical URL (or local torrent hash+fileIdx) match
        if let Some(i) = streams
            .iter()
            .position(|(_, s)| !s.external && canonical_stream_key(&s.url) == target_key)
        {
            return Some(i);
        }
        // 2. Same provider + exact label (handles AIOStreams / Debrid rotating token URLs)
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
        // 3. Same name + description (fallback)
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
    pub last_stream: Option<SavedStream>,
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
    pub fn record(&mut self, mut entry: Entry) {
        if entry.last_stream.is_none()
            && let Some(old) = self
                .history
                .iter()
                .find(|old| old.meta.kind == entry.meta.kind && old.video_id == entry.video_id)
        {
            entry.last_stream = old.last_stream.clone();
        }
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
            last_stream: None,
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
}
