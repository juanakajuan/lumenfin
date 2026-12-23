use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    io::{self, ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const ENV_CLIENT_ID: &str = "LUMENFIN_DISCORD_CLIENT_ID";
pub const ENV_IPC_SOCKET: &str = "LUMENFIN_DISCORD_IPC_SOCKET";

const MAX_FRAME_BYTES: usize = 1024 * 1024;
const MAX_POSTER_URL_BYTES: usize = 256;
const MIN_DISCORD_TEXT_CHARS: usize = 2;
const MAX_DISCORD_TEXT_CHARS: usize = 128;
const ACTIVITY_TYPE_WATCHING: u8 = 3;
const STATUS_DISPLAY_APP_NAME: u8 = 0;
const MAX_GENRES: usize = 2;
const IPC_IO_TIMEOUT: Duration = Duration::from_secs(2);
const SHUTDOWN_IO_TIMEOUT: Duration = Duration::from_millis(500);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(5);
const MAX_RECONNECT_INTERVAL: Duration = Duration::from_secs(30);
const CONNECTED_POLL_INTERVAL: Duration = Duration::from_millis(1500);
const MAX_CONTROL_FRAMES_PER_WAIT: usize = 8;
const MIN_PUBLISH_GAP: Duration = Duration::from_secs(1);
const PLAYING_START_DRIFT_SECS: i64 = 3;
const PAUSED_POSITION_DELTA_SECS: f64 = 2.0;
const DURATION_CHANGE_DELTA_SECS: f64 = 1.0;
const CLOSE_CODE_INVALID_CLIENT_ID: i64 = 4000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientId(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientIdError {
    Empty,
    InvalidFormat,
}

impl ClientId {
    pub fn parse(raw: &str) -> Result<Self, ClientIdError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ClientIdError::Empty);
        }
        if !(17..=22).contains(&trimmed.len()) || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ClientIdError::InvalidFormat);
        }
        match trimmed.parse::<u64>() {
            Ok(id) if id > 0 => Ok(Self(trimmed.to_owned())),
            _ => Err(ClientIdError::InvalidFormat),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientIdSource {
    EnvOverride(ClientId),
    Configured(ClientId),
    InvalidEnvOverride,
    InvalidConfigured,
    Missing,
}

pub fn resolve_client_id(configured: &str, env_override: Option<&str>) -> ClientIdSource {
    if let Some(raw) = env_override {
        match ClientId::parse(raw) {
            Ok(id) => return ClientIdSource::EnvOverride(id),
            Err(ClientIdError::InvalidFormat) => return ClientIdSource::InvalidEnvOverride,
            Err(ClientIdError::Empty) => {}
        }
    }
    match ClientId::parse(configured) {
        Ok(id) => ClientIdSource::Configured(id),
        Err(ClientIdError::InvalidFormat) => ClientIdSource::InvalidConfigured,
        Err(ClientIdError::Empty) => ClientIdSource::Missing,
    }
}

pub fn current_client_id_source(configured: &str) -> ClientIdSource {
    let env_override = std::env::var(ENV_CLIENT_ID).ok();
    resolve_client_id(configured, env_override.as_deref())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Disabled,
    NeedsClientId,
    InvalidClientId,
    WaitingForDiscord,
    Connected,
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Movie,
    Series,
    Other,
}

impl MediaKind {
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("movie") {
            Self::Movie
        } else if trimmed.eq_ignore_ascii_case("series") {
            Self::Series
        } else {
            Self::Other
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeInfo {
    pub season: u32,
    pub episode: u32,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WatchingMedia {
    pub title: String,
    pub kind: MediaKind,
    pub video_id: String,
    pub imdb_id: Option<String>,
    pub year: Option<String>,
    pub rating: Option<String>,
    pub genres: Vec<String>,
    pub poster: Option<String>,
    pub episode: Option<EpisodeInfo>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub paused: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PresenceSnapshot {
    Idle,
    Watching(Box<WatchingMedia>),
}

fn sanitize_secs(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

fn sanitize_poster_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_POSTER_URL_BYTES {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn sanitize_imdb_id(raw: &str) -> Option<String> {
    let candidate = raw.split(':').next()?.trim();
    let prefix = candidate.get(..2)?;
    let digits = candidate.get(2..)?;
    if prefix.eq_ignore_ascii_case("tt")
        && (7..=10).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
    {
        Some(format!("tt{digits}"))
    } else {
        None
    }
}

fn sanitize_rating(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let numeric = trimmed.strip_suffix("/10").map_or(trimmed, str::trim);
    let val = numeric.parse::<f32>().ok()?;
    if val.is_finite() && val > 0.0 && val <= 10.0 {
        Some(format!("{val:.1}"))
    } else {
        None
    }
}

fn sanitize_genres(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(MAX_GENRES);
    for genre in raw {
        let trimmed = genre.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if out.iter().any(|existing| existing.to_lowercase() == lower) {
            continue;
        }
        out.push(trimmed.to_owned());
        if out.len() == MAX_GENRES {
            break;
        }
    }
    out
}

fn parse_episode_from_video_id(video_id: &str) -> Option<EpisodeInfo> {
    let (rest, ep_str) = video_id.rsplit_once(':')?;
    let (prefix, season_str) = rest.rsplit_once(':')?;
    if prefix.is_empty() {
        return None;
    }
    let season = season_str.parse::<u32>().ok()?;
    let episode = ep_str.parse::<u32>().ok()?;
    if season == 0 && episode == 0 {
        return None;
    }
    Some(EpisodeInfo {
        season,
        episode,
        title: String::new(),
    })
}

impl PresenceSnapshot {
    pub fn from_session(playing: Option<&crate::store::Entry>, paused: bool) -> Self {
        let Some(entry) = playing else {
            return Self::Idle;
        };
        let duration_secs = sanitize_secs(entry.duration);
        let raw_position = sanitize_secs(entry.position);
        let position_secs = if duration_secs > 0.0 {
            raw_position.min(duration_secs)
        } else {
            raw_position
        };
        let matched_video = entry.meta.videos.iter().find(|v| v.id == entry.video_id);
        let episode = matched_video
            .and_then(|v| {
                (v.season > 0 || v.episode > 0).then(|| EpisodeInfo {
                    season: v.season,
                    episode: v.episode,
                    title: v.title.trim().to_owned(),
                })
            })
            .or_else(|| parse_episode_from_video_id(&entry.video_id));
        let imdb_id = entry
            .meta
            .imdb_id
            .as_deref()
            .and_then(sanitize_imdb_id)
            .or_else(|| sanitize_imdb_id(&entry.meta.id));
        let year = entry
            .meta
            .year
            .as_deref()
            .map(str::trim)
            .filter(|y| !y.is_empty())
            .map(str::to_owned);
        let rating = entry.meta.rating.as_deref().and_then(sanitize_rating);
        let genres = sanitize_genres(&entry.meta.genres);
        let poster = matched_video
            .and_then(|v| v.season_poster.as_deref())
            .and_then(sanitize_poster_url)
            .or_else(|| {
                episode
                    .as_ref()
                    .and_then(|ep| entry.meta.season_posters.get(&ep.season))
                    .map(String::as_str)
                    .and_then(sanitize_poster_url)
            })
            .or_else(|| entry.meta.poster.as_deref().and_then(sanitize_poster_url))
            .or_else(|| {
                matched_video
                    .and_then(|v| v.thumbnail.as_deref())
                    .and_then(sanitize_poster_url)
            });

        Self::Watching(Box::new(WatchingMedia {
            title: entry.meta.name.trim().to_owned(),
            kind: MediaKind::parse(&entry.meta.kind),
            video_id: entry.video_id.clone(),
            imdb_id,
            year,
            rating,
            genres,
            poster,
            episode,
            position_secs,
            duration_secs,
            paused,
        }))
    }
}

fn format_clock(seconds: f64) -> String {
    let secs = if seconds.is_finite() && seconds > 0.0 {
        seconds.round() as u64
    } else {
        0
    };
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

fn truncate_discord_text(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= MAX_DISCORD_TEXT_CHARS {
        return trimmed.to_owned();
    }
    let prefix: String = trimmed.chars().take(MAX_DISCORD_TEXT_CHARS - 1).collect();
    let cleaned = prefix.trim_end();
    if cleaned.is_empty() {
        format!("{prefix}…")
    } else {
        format!("{cleaned}…")
    }
}

fn clean_year(year: Option<&str>) -> Option<&str> {
    year.map(str::trim).filter(|y| !y.is_empty())
}

fn title_with_year(title: &str, year: &str) -> String {
    let suffix = format!("({year})");
    if title.ends_with(&suffix) {
        title.to_owned()
    } else {
        format!("{title} ({year})")
    }
}

fn is_redundant_episode_title(title: &str, ep: &EpisodeInfo) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("episode")
        .or_else(|| lower.strip_prefix("ep."))
        .or_else(|| lower.strip_prefix("ep"))
        .or_else(|| lower.strip_prefix('e'));
    if let Some(after) = rest {
        let after_ws = after.trim_start();
        let digits = after_ws.strip_prefix('#').unwrap_or(after_ws).trim();
        if !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && digits.parse::<u32>().ok() == Some(ep.episode)
        {
            return true;
        }
    }
    lower == format!("s{:02}e{:02}", ep.season, ep.episode)
        || lower == format!("s{}e{}", ep.season, ep.episode)
}

fn format_details(media: &WatchingMedia) -> String {
    let raw = media.title.trim();
    let year = clean_year(media.year.as_deref());
    let enriched = if raw.is_empty() {
        "Lumenfin".to_owned()
    } else if media.kind == MediaKind::Movie && media.episode.is_none() {
        match year {
            Some(y) => title_with_year(raw, y),
            None if raw.chars().count() < MIN_DISCORD_TEXT_CHARS => format!("{raw} · Lumenfin"),
            None => raw.to_owned(),
        }
    } else if raw.chars().count() < MIN_DISCORD_TEXT_CHARS {
        match year {
            Some(y) => title_with_year(raw, y),
            None => format!("{raw} · Lumenfin"),
        }
    } else {
        raw.to_owned()
    };
    truncate_discord_text(&enriched)
}

fn format_state(media: &WatchingMedia) -> String {
    let raw = match &media.episode {
        Some(ep) => {
            let code = format!("S{:02}E{:02}", ep.season, ep.episode);
            if media.paused {
                if media.duration_secs > 0.0 {
                    format!(
                        "Paused · {code} · {} / {}",
                        format_clock(media.position_secs),
                        format_clock(media.duration_secs)
                    )
                } else {
                    format!("Paused · {code}")
                }
            } else {
                let ep_title = ep.title.trim();
                if is_redundant_episode_title(ep_title, ep) {
                    code
                } else {
                    format!("{code} · {ep_title}")
                }
            }
        }
        None => {
            if media.paused {
                if media.duration_secs > 0.0 {
                    format!(
                        "Paused · {} / {}",
                        format_clock(media.position_secs),
                        format_clock(media.duration_secs)
                    )
                } else {
                    "Paused".to_owned()
                }
            } else {
                let genres: Vec<&str> = media
                    .genres
                    .iter()
                    .map(String::as_str)
                    .map(str::trim)
                    .filter(|g| !g.is_empty())
                    .take(MAX_GENRES)
                    .collect();
                let rating = media
                    .rating
                    .as_deref()
                    .map(str::trim)
                    .filter(|r| !r.is_empty());
                let year = clean_year(media.year.as_deref());
                match media.kind {
                    MediaKind::Movie => {
                        if !genres.is_empty() {
                            format!("Movie · {}", genres.join(", "))
                        } else if let Some(r) = rating {
                            format!("Movie · IMDb {r}")
                        } else {
                            "Movie".to_owned()
                        }
                    }
                    MediaKind::Series => {
                        if !genres.is_empty() {
                            format!("Series · {}", genres.join(", "))
                        } else if let Some(y) = year {
                            format!("Series ({y})")
                        } else {
                            "Series".to_owned()
                        }
                    }
                    MediaKind::Other => {
                        if let Some(y) = year {
                            format!("Watching on Lumenfin ({y})")
                        } else {
                            "Watching on Lumenfin".to_owned()
                        }
                    }
                }
            }
        }
    };
    truncate_discord_text(&raw)
}

fn format_large_text(media: &WatchingMedia) -> String {
    let base = media.title.trim();
    let mut text = if base.is_empty() {
        "Lumenfin".to_owned()
    } else if let Some(year) = clean_year(media.year.as_deref()) {
        title_with_year(base, year)
    } else {
        base.to_owned()
    };
    if let Some(ep) = &media.episode
        && ep.season > 0
    {
        text.push_str(&format!(" · Season {}", ep.season));
    } else if let Some(rating) = media
        .rating
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        text.push_str(&format!(" · IMDb {rating}"));
    }
    if text.chars().count() < MIN_DISCORD_TEXT_CHARS {
        text.push_str(" · Lumenfin");
    }
    truncate_discord_text(&text)
}

fn expected_start_epoch(media: &WatchingMedia, now_epoch_secs: i64) -> i64 {
    let pos_rounded = if media.position_secs.is_finite() && media.position_secs > 0.0 {
        media.position_secs.round() as i64
    } else {
        0
    };
    now_epoch_secs.saturating_sub(pos_rounded)
}

pub fn build_activity_payload(
    media: &WatchingMedia,
    now_epoch_secs: i64,
    pid: u32,
    nonce: &str,
) -> Value {
    let details = format_details(media);
    let state = format_state(media);
    let mut activity = Map::new();
    activity.insert("type".into(), json!(ACTIVITY_TYPE_WATCHING));
    activity.insert("status_display_type".into(), json!(STATUS_DISPLAY_APP_NAME));
    activity.insert("details".into(), json!(details));
    activity.insert("state".into(), json!(state));
    activity.insert("instance".into(), json!(false));

    if !media.paused {
        let start = expected_start_epoch(media, now_epoch_secs);
        if media.duration_secs > 0.0 {
            let dur_rounded = media.duration_secs.round() as i64;
            let end = start.saturating_add(dur_rounded.max(1));
            activity.insert("timestamps".into(), json!({ "start": start, "end": end }));
        } else {
            activity.insert("timestamps".into(), json!({ "start": start }));
        }
    }

    if let Some(poster_url) = media.poster.as_deref().and_then(sanitize_poster_url) {
        activity.insert(
            "assets".into(),
            json!({
                "large_image": poster_url,
                "large_text": format_large_text(media),
            }),
        );
    }

    if let Some(imdb_id) = media.imdb_id.as_deref().and_then(sanitize_imdb_id) {
        activity.insert(
            "buttons".into(),
            json!([{
                "label": "View on IMDb",
                "url": format!("https://www.imdb.com/title/{imdb_id}/"),
            }]),
        );
    }

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": Value::Object(activity),
        },
        "nonce": nonce,
    })
}

pub fn build_clear_payload(pid: u32, nonce: &str) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": Value::Null,
        },
        "nonce": nonce,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishedPresence {
    pub media: WatchingMedia,
    pub start_epoch_secs: Option<i64>,
}

pub fn should_publish(
    last: Option<&PublishedPresence>,
    next: &PresenceSnapshot,
    now_epoch_secs: i64,
    elapsed_since_last: Duration,
) -> bool {
    match (last, next) {
        (None, PresenceSnapshot::Idle) => false,
        (Some(_), PresenceSnapshot::Idle) => true,
        (None, PresenceSnapshot::Watching(_)) => true,
        (Some(prev), PresenceSnapshot::Watching(media)) => {
            if prev.media.title != media.title
                || prev.media.video_id != media.video_id
                || prev.media.paused != media.paused
                || prev.media.episode != media.episode
                || prev.media.poster != media.poster
                || prev.media.kind != media.kind
                || prev.media.year != media.year
                || prev.media.imdb_id != media.imdb_id
                || prev.media.rating != media.rating
                || prev.media.genres != media.genres
                || (prev.media.duration_secs - media.duration_secs).abs()
                    >= DURATION_CHANGE_DELTA_SECS
            {
                return true;
            }
            if elapsed_since_last < MIN_PUBLISH_GAP {
                return false;
            }
            if media.paused {
                (media.position_secs - prev.media.position_secs).abs() >= PAUSED_POSITION_DELTA_SECS
            } else {
                let expected = expected_start_epoch(media, now_epoch_secs);
                match prev.start_epoch_secs {
                    Some(last_start) => (expected - last_start).abs() >= PLAYING_START_DRIFT_SECS,
                    None => true,
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Opcode {
    Handshake = 0,
    Frame = 1,
    Close = 2,
    Ping = 3,
    Pong = 4,
}

impl Opcode {
    fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Handshake),
            1 => Some(Self::Frame),
            2 => Some(Self::Close),
            3 => Some(Self::Ping),
            4 => Some(Self::Pong),
            _ => None,
        }
    }
}

#[derive(Debug)]
enum FrameReadError {
    Io,
    UnknownOpcode(u32),
    TooLarge(usize),
}

fn write_frame(stream: &mut impl Write, opcode: Opcode, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Discord IPC frame exceeds maximum payload size",
        ));
    }
    let mut header = [0u8; 8];
    header[..4].copy_from_slice(&(opcode as u32).to_le_bytes());
    header[4..8].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    stream.write_all(&header)?;
    stream.write_all(payload)?;
    stream.flush()
}

fn read_frame_from_header(
    stream: &mut impl Read,
    header: [u8; 8],
) -> Result<(Opcode, Vec<u8>), FrameReadError> {
    let opcode_raw = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    let opcode = Opcode::from_u32(opcode_raw).ok_or(FrameReadError::UnknownOpcode(opcode_raw))?;
    if length > MAX_FRAME_BYTES {
        return Err(FrameReadError::TooLarge(length));
    }
    let mut body = vec![0u8; length];
    if length > 0 {
        stream
            .read_exact(&mut body)
            .map_err(|_| FrameReadError::Io)?;
    }
    Ok((opcode, body))
}

fn read_frame(stream: &mut impl Read) -> Result<(Opcode, Vec<u8>), FrameReadError> {
    let mut header = [0u8; 8];
    stream
        .read_exact(&mut header)
        .map_err(|_| FrameReadError::Io)?;
    read_frame_from_header(stream, header)
}

fn socket_candidates(env_socket: Option<&str>, base_dirs: &[PathBuf]) -> Vec<PathBuf> {
    if let Some(explicit) = env_socket.map(str::trim).filter(|s| !s.is_empty()) {
        return vec![PathBuf::from(explicit)];
    }
    const SUBDIRS: [&str; 4] = [
        "",
        "app/com.discordapp.Discord",
        "snap.discord",
        ".flatpak/com.discordapp.Discord/xdg-run",
    ];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for base in base_dirs {
        if base.as_os_str().is_empty() {
            continue;
        }
        for sub in SUBDIRS {
            let dir = if sub.is_empty() {
                base.clone()
            } else {
                base.join(sub)
            };
            for slot in 0..=9 {
                let candidate = dir.join(format!("discord-ipc-{slot}"));
                if seen.insert(candidate.clone()) {
                    out.push(candidate);
                }
            }
        }
    }
    out
}

pub fn discover_socket_paths() -> Vec<PathBuf> {
    let env_socket = std::env::var(ENV_IPC_SOCKET).ok();
    if env_socket
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty())
    {
        return socket_candidates(env_socket.as_deref(), &[]);
    }
    let mut dirs = Vec::new();
    for key in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Some(val) = std::env::var_os(key)
            && !val.is_empty()
        {
            dirs.push(PathBuf::from(val));
        }
    }
    dirs.push(PathBuf::from("/tmp"));
    let mut dir_exists: std::collections::HashMap<PathBuf, bool> = std::collections::HashMap::new();
    socket_candidates(None, &dirs)
        .into_iter()
        .filter(|path| {
            path.parent().is_some_and(|parent| {
                *dir_exists
                    .entry(parent.to_path_buf())
                    .or_insert_with(|| parent.is_dir())
            })
        })
        .collect()
}

fn is_invalid_client_id_payload(value: &Value) -> bool {
    let code = value
        .get("code")
        .and_then(Value::as_i64)
        .or_else(|| value.pointer("/data/code").and_then(Value::as_i64));
    if code == Some(CLOSE_CODE_INVALID_CLIENT_ID) {
        return true;
    }
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/data/message").and_then(Value::as_str))
        .unwrap_or_default()
        .to_ascii_lowercase();
    message.contains("invalid client") || message.contains("client_id")
}

fn is_invalid_client_id_bytes(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .is_some_and(|v| is_invalid_client_id_payload(&v))
}

fn extract_error_message(value: &Value, fallback: &str) -> String {
    value
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/data/message").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.to_owned())
}

enum ConnectError {
    NotRunning,
    InvalidClientId,
    Protocol(String),
}

enum SendError {
    InvalidClientId,
    Disconnected,
    Rejected(String),
}

enum PollOutcome {
    Connected,
    Disconnected,
    InvalidClientId,
}

struct IpcConnection {
    stream: UnixStream,
}

impl IpcConnection {
    fn connect(paths: &[PathBuf], client_id: &ClientId) -> Result<Self, ConnectError> {
        let mut last_protocol_error = None;
        for path in paths {
            let Ok(mut stream) = UnixStream::connect(path) else {
                continue;
            };
            let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
            let handshake = json!({
                "v": 1,
                "client_id": client_id.as_str(),
            });
            let Ok(bytes) = serde_json::to_vec(&handshake) else {
                return Err(ConnectError::Protocol(
                    "Failed to serialize Discord IPC handshake.".into(),
                ));
            };
            if write_frame(&mut stream, Opcode::Handshake, &bytes).is_err() {
                continue;
            }
            match Self::finish_handshake(stream) {
                Ok(conn) => return Ok(conn),
                Err(ConnectError::InvalidClientId) => return Err(ConnectError::InvalidClientId),
                Err(ConnectError::Protocol(msg)) => last_protocol_error = Some(msg),
                Err(ConnectError::NotRunning) => {}
            }
        }
        match last_protocol_error {
            Some(msg) => Err(ConnectError::Protocol(msg)),
            None => Err(ConnectError::NotRunning),
        }
    }

    fn finish_handshake(mut stream: UnixStream) -> Result<Self, ConnectError> {
        for _ in 0..MAX_CONTROL_FRAMES_PER_WAIT {
            let (opcode, body) = match read_frame(&mut stream) {
                Ok(frame) => frame,
                Err(FrameReadError::TooLarge(len)) => {
                    return Err(ConnectError::Protocol(format!(
                        "Discord IPC handshake frame too large ({len} bytes)."
                    )));
                }
                Err(FrameReadError::UnknownOpcode(op)) => {
                    return Err(ConnectError::Protocol(format!(
                        "Discord IPC returned unknown opcode {op}."
                    )));
                }
                Err(FrameReadError::Io) => {
                    return Err(ConnectError::Protocol(
                        "Discord closed the IPC connection during handshake.".into(),
                    ));
                }
            };
            match opcode {
                Opcode::Ping => {
                    if write_frame(&mut stream, Opcode::Pong, &body).is_err() {
                        return Err(ConnectError::Protocol(
                            "Failed to respond to Discord IPC ping.".into(),
                        ));
                    }
                }
                Opcode::Pong => {}
                Opcode::Close => {
                    if let Ok(value) = serde_json::from_slice::<Value>(&body) {
                        if is_invalid_client_id_payload(&value) {
                            return Err(ConnectError::InvalidClientId);
                        }
                        return Err(ConnectError::Protocol(extract_error_message(
                            &value,
                            "Discord rejected the IPC handshake.",
                        )));
                    }
                    return Err(ConnectError::Protocol(
                        "Discord closed the IPC handshake.".into(),
                    ));
                }
                Opcode::Frame => {
                    let value = serde_json::from_slice::<Value>(&body).map_err(|_| {
                        ConnectError::Protocol("Discord returned invalid handshake JSON.".into())
                    })?;
                    match value.get("evt").and_then(Value::as_str) {
                        Some("READY") => return Ok(Self { stream }),
                        Some("ERROR") => {
                            if is_invalid_client_id_payload(&value) {
                                return Err(ConnectError::InvalidClientId);
                            }
                            return Err(ConnectError::Protocol(extract_error_message(
                                &value,
                                "Discord IPC handshake error.",
                            )));
                        }
                        _ => {
                            return Err(ConnectError::Protocol(
                                "Unexpected Discord IPC handshake response.".into(),
                            ));
                        }
                    }
                }
                Opcode::Handshake => {
                    return Err(ConnectError::Protocol(
                        "Unexpected Discord IPC handshake opcode.".into(),
                    ));
                }
            }
        }
        Err(ConnectError::Protocol(
            "Timed out waiting for Discord IPC READY response.".into(),
        ))
    }

    fn send_activity(
        &mut self,
        payload: &Value,
        expected_nonce: &str,
        io_timeout: Duration,
    ) -> Result<(), SendError> {
        let _ = self.stream.set_read_timeout(Some(io_timeout));
        let _ = self.stream.set_write_timeout(Some(io_timeout));
        let Ok(bytes) = serde_json::to_vec(payload) else {
            return Err(SendError::Rejected(
                "Failed to serialize Discord activity payload.".into(),
            ));
        };
        if write_frame(&mut self.stream, Opcode::Frame, &bytes).is_err() {
            return Err(SendError::Disconnected);
        }
        for _ in 0..MAX_CONTROL_FRAMES_PER_WAIT {
            let (opcode, body) = match read_frame(&mut self.stream) {
                Ok(frame) => frame,
                Err(_) => return Err(SendError::Disconnected),
            };
            match opcode {
                Opcode::Ping => {
                    if write_frame(&mut self.stream, Opcode::Pong, &body).is_err() {
                        return Err(SendError::Disconnected);
                    }
                }
                Opcode::Pong => {}
                Opcode::Close => {
                    if is_invalid_client_id_bytes(&body) {
                        return Err(SendError::InvalidClientId);
                    }
                    return Err(SendError::Disconnected);
                }
                Opcode::Frame => {
                    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
                        return Err(SendError::Disconnected);
                    };
                    if value.get("evt").and_then(Value::as_str) == Some("ERROR") {
                        if is_invalid_client_id_payload(&value) {
                            return Err(SendError::InvalidClientId);
                        }
                        return Err(SendError::Rejected(extract_error_message(
                            &value,
                            "Discord rejected Rich Presence activity update.",
                        )));
                    }
                    let reply_nonce = value.get("nonce").and_then(Value::as_str);
                    if reply_nonce.is_some() && reply_nonce != Some(expected_nonce) {
                        continue;
                    }
                    if reply_nonce.is_none()
                        && value.get("cmd").and_then(Value::as_str) == Some("DISPATCH")
                    {
                        continue;
                    }
                    return Ok(());
                }
                Opcode::Handshake => return Err(SendError::Disconnected),
            }
        }
        Err(SendError::Disconnected)
    }

    fn poll_incoming(&mut self) -> PollOutcome {
        if self.stream.set_nonblocking(true).is_err() {
            return PollOutcome::Disconnected;
        }
        for _ in 0..MAX_CONTROL_FRAMES_PER_WAIT {
            let mut header = [0u8; 8];
            match self.stream.read(&mut header) {
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    let _ = self.stream.set_nonblocking(false);
                    return PollOutcome::Connected;
                }
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(_) | Ok(0) => {
                    let _ = self.stream.set_nonblocking(false);
                    return PollOutcome::Disconnected;
                }
                Ok(n) => {
                    if self.stream.set_nonblocking(false).is_err() {
                        return PollOutcome::Disconnected;
                    }
                    let _ = self.stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
                    let _ = self.stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
                    if n < 8 && self.stream.read_exact(&mut header[n..]).is_err() {
                        return PollOutcome::Disconnected;
                    }
                    match read_frame_from_header(&mut self.stream, header) {
                        Ok((Opcode::Ping, body)) => {
                            if write_frame(&mut self.stream, Opcode::Pong, &body).is_err() {
                                return PollOutcome::Disconnected;
                            }
                        }
                        Ok((Opcode::Close, body)) => {
                            return if is_invalid_client_id_bytes(&body) {
                                PollOutcome::InvalidClientId
                            } else {
                                PollOutcome::Disconnected
                            };
                        }
                        Ok((Opcode::Frame | Opcode::Pong, _)) => {}
                        Ok((Opcode::Handshake, _)) | Err(_) => return PollOutcome::Disconnected,
                    }
                    if self.stream.set_nonblocking(true).is_err() {
                        return PollOutcome::Disconnected;
                    }
                }
            }
        }
        let _ = self.stream.set_nonblocking(false);
        PollOutcome::Connected
    }
}

enum SocketSource {
    Auto,
    #[cfg(test)]
    Fixed(Vec<PathBuf>),
}

impl SocketSource {
    fn paths(&self) -> Vec<PathBuf> {
        match self {
            Self::Auto => discover_socket_paths(),
            #[cfg(test)]
            Self::Fixed(paths) => paths.clone(),
        }
    }
}

enum WorkerCommand {
    Configure {
        enabled: bool,
        source: ClientIdSource,
    },
    Update(PresenceSnapshot),
    Shutdown,
}

struct WorkerState {
    socket_source: SocketSource,
    retry_interval: Duration,
    poll_interval: Duration,
    on_status: Box<dyn Fn(Status) + Send + 'static>,
    enabled: bool,
    client_id: Option<ClientId>,
    snapshot: PresenceSnapshot,
    connection: Option<IpcConnection>,
    published: Option<(PublishedPresence, Instant)>,
    status: Status,
    next_retry_at: Option<Instant>,
    retry_failures: u32,
    nonce_counter: u64,
}

impl WorkerState {
    fn next_nonce(&mut self) -> String {
        self.nonce_counter = self.nonce_counter.wrapping_add(1);
        format!("lumenfin-{}-{}", std::process::id(), self.nonce_counter)
    }

    fn emit_status(&mut self, next: Status, force: bool) {
        if force || self.status != next {
            self.status = next.clone();
            (self.on_status)(next);
        }
    }

    fn clear_active_and_disconnect(&mut self, timeout: Duration) {
        if let Some(mut conn) = self.connection.take()
            && self.published.take().is_some()
        {
            let nonce = self.next_nonce();
            let payload = build_clear_payload(std::process::id(), &nonce);
            let _ = conn.send_activity(&payload, &nonce, timeout);
        }
        self.published = None;
    }

    fn can_retry_connect(&self) -> bool {
        self.enabled
            && self.client_id.is_some()
            && matches!(self.status, Status::WaitingForDiscord | Status::Error(_))
    }

    fn current_retry_delay(&self) -> Duration {
        let max_interval = self.retry_interval.max(MAX_RECONNECT_INTERVAL);
        let mult = match self.retry_failures {
            0 | 1 => 1u32,
            2 => 3u32,
            _ => 6u32,
        };
        if self.retry_interval < Duration::from_secs(1) {
            return self.retry_interval;
        }
        self.retry_interval.saturating_mul(mult).min(max_interval)
    }

    fn handle_configure(&mut self, enabled: bool, source: ClientIdSource) {
        self.retry_failures = 0;
        if !enabled {
            self.enabled = false;
            self.client_id = None;
            self.next_retry_at = None;
            self.clear_active_and_disconnect(IPC_IO_TIMEOUT);
            self.emit_status(Status::Disabled, true);
            return;
        }

        self.enabled = true;
        match source {
            ClientIdSource::Missing => {
                self.client_id = None;
                self.next_retry_at = None;
                self.clear_active_and_disconnect(IPC_IO_TIMEOUT);
                self.emit_status(Status::NeedsClientId, true);
            }
            ClientIdSource::InvalidConfigured | ClientIdSource::InvalidEnvOverride => {
                self.client_id = None;
                self.next_retry_at = None;
                self.clear_active_and_disconnect(IPC_IO_TIMEOUT);
                self.emit_status(Status::InvalidClientId, true);
            }
            ClientIdSource::Configured(id) | ClientIdSource::EnvOverride(id) => {
                let id_changed = self.client_id.as_ref() != Some(&id);
                if id_changed {
                    self.clear_active_and_disconnect(IPC_IO_TIMEOUT);
                    self.client_id = Some(id);
                }
                if self.connection.is_none() {
                    self.try_connect_and_sync(true);
                } else {
                    self.emit_status(Status::Connected, true);
                    self.sync_snapshot();
                }
            }
        }
    }

    fn handle_update(&mut self, snapshot: PresenceSnapshot) {
        let started_watching = matches!(self.snapshot, PresenceSnapshot::Idle)
            && matches!(snapshot, PresenceSnapshot::Watching(_));
        self.snapshot = snapshot;
        if !self.enabled || self.client_id.is_none() {
            return;
        }
        if self.connection.is_some() {
            self.sync_snapshot();
        } else if self.can_retry_connect()
            && (started_watching || self.next_retry_at.is_none_or(|t| Instant::now() >= t))
        {
            if started_watching {
                self.retry_failures = 0;
            }
            self.try_connect_and_sync(false);
        }
    }

    fn try_connect_and_sync(&mut self, force_notify: bool) {
        let Some(client_id) = self.client_id.clone() else {
            return;
        };
        let paths = self.socket_source.paths();
        match IpcConnection::connect(&paths, &client_id) {
            Ok(conn) => {
                self.connection = Some(conn);
                self.published = None;
                self.next_retry_at = None;
                self.retry_failures = 0;
                self.emit_status(Status::Connected, force_notify);
                self.sync_snapshot();
            }
            Err(ConnectError::NotRunning) => {
                self.connection = None;
                self.published = None;
                self.retry_failures = self.retry_failures.saturating_add(1);
                self.next_retry_at = Some(Instant::now() + self.current_retry_delay());
                self.emit_status(Status::WaitingForDiscord, force_notify);
            }
            Err(ConnectError::InvalidClientId) => {
                self.connection = None;
                self.published = None;
                self.next_retry_at = None;
                self.retry_failures = 0;
                self.emit_status(Status::InvalidClientId, force_notify);
            }
            Err(ConnectError::Protocol(msg)) => {
                self.connection = None;
                self.published = None;
                self.retry_failures = self.retry_failures.saturating_add(1);
                self.next_retry_at = Some(Instant::now() + self.current_retry_delay());
                self.emit_status(Status::Error(msg), force_notify);
            }
        }
    }

    fn sync_snapshot(&mut self) {
        if self.connection.is_none() {
            return;
        }
        let now_epoch = chrono::Utc::now().timestamp();
        let now_instant = Instant::now();
        let (last_pub, elapsed) = match &self.published {
            Some((published, at)) => (Some(published), now_instant.saturating_duration_since(*at)),
            None => (None, Duration::MAX),
        };
        if !should_publish(last_pub, &self.snapshot, now_epoch, elapsed) {
            return;
        }
        let nonce = self.next_nonce();
        let pid = std::process::id();
        let payload = match &self.snapshot {
            PresenceSnapshot::Idle => build_clear_payload(pid, &nonce),
            PresenceSnapshot::Watching(media) => {
                build_activity_payload(media, now_epoch, pid, &nonce)
            }
        };
        let Some(mut conn) = self.connection.take() else {
            return;
        };
        match conn.send_activity(&payload, &nonce, IPC_IO_TIMEOUT) {
            Ok(()) => {
                self.connection = Some(conn);
                match &self.snapshot {
                    PresenceSnapshot::Idle => {
                        self.published = None;
                    }
                    PresenceSnapshot::Watching(media) => {
                        let start_epoch_secs =
                            (!media.paused).then(|| expected_start_epoch(media, now_epoch));
                        self.published = Some((
                            PublishedPresence {
                                media: media.as_ref().clone(),
                                start_epoch_secs,
                            },
                            now_instant,
                        ));
                    }
                }
                self.emit_status(Status::Connected, false);
            }
            Err(SendError::InvalidClientId) => {
                self.published = None;
                self.next_retry_at = None;
                self.emit_status(Status::InvalidClientId, false);
            }
            Err(SendError::Disconnected) => {
                self.published = None;
                self.next_retry_at = Some(Instant::now() + self.retry_interval);
                self.emit_status(Status::WaitingForDiscord, false);
            }
            Err(SendError::Rejected(msg)) => {
                self.connection = Some(conn);
                self.emit_status(Status::Error(msg), false);
            }
        }
    }

    fn handle_idle_tick(&mut self) {
        if let Some(mut conn) = self.connection.take() {
            match conn.poll_incoming() {
                PollOutcome::Connected => {
                    self.connection = Some(conn);
                }
                PollOutcome::InvalidClientId => {
                    self.published = None;
                    self.next_retry_at = None;
                    self.emit_status(Status::InvalidClientId, false);
                }
                PollOutcome::Disconnected => {
                    self.published = None;
                    self.next_retry_at = Some(Instant::now() + self.retry_interval);
                    self.emit_status(Status::WaitingForDiscord, false);
                }
            }
        } else if self.can_retry_connect() && self.next_retry_at.is_none_or(|t| Instant::now() >= t)
        {
            self.try_connect_and_sync(false);
        }
    }

    fn next_wait_timeout(&self) -> Option<Duration> {
        if self.connection.is_some() {
            Some(self.poll_interval)
        } else if self.can_retry_connect() {
            let now = Instant::now();
            Some(
                self.next_retry_at
                    .map_or(self.retry_interval, |t| t.saturating_duration_since(now)),
            )
        } else {
            None
        }
    }

    fn run(mut self, rx: mpsc::Receiver<WorkerCommand>) {
        loop {
            let command = match self.next_wait_timeout() {
                Some(timeout) => match rx.recv_timeout(timeout) {
                    Ok(cmd) => Some(cmd),
                    Err(RecvTimeoutError::Timeout) => {
                        self.handle_idle_tick();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => None,
                },
                None => rx.recv().ok(),
            };
            match command {
                Some(WorkerCommand::Configure { enabled, source }) => {
                    self.handle_configure(enabled, source);
                }
                Some(WorkerCommand::Update(snapshot)) => {
                    self.handle_update(snapshot);
                }
                Some(WorkerCommand::Shutdown) | None => {
                    self.clear_active_and_disconnect(SHUTDOWN_IO_TIMEOUT);
                    break;
                }
            }
        }
    }
}

pub struct DiscordPresence {
    tx: Option<Sender<WorkerCommand>>,
    worker: Option<JoinHandle<()>>,
}

impl DiscordPresence {
    pub fn new(on_status: impl Fn(Status) + Send + 'static) -> Self {
        Self::spawn(
            SocketSource::Auto,
            RECONNECT_INTERVAL,
            CONNECTED_POLL_INTERVAL,
            on_status,
        )
    }

    #[cfg(test)]
    pub fn with_socket_paths(
        socket_paths: Vec<PathBuf>,
        on_status: impl Fn(Status) + Send + 'static,
    ) -> Self {
        Self::spawn(
            SocketSource::Fixed(socket_paths),
            Duration::from_millis(80),
            Duration::from_millis(50),
            on_status,
        )
    }

    fn spawn(
        socket_source: SocketSource,
        retry_interval: Duration,
        poll_interval: Duration,
        on_status: impl Fn(Status) + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let state = WorkerState {
            socket_source,
            retry_interval,
            poll_interval,
            on_status: Box::new(on_status),
            enabled: false,
            client_id: None,
            snapshot: PresenceSnapshot::Idle,
            connection: None,
            published: None,
            status: Status::Disabled,
            next_retry_at: None,
            retry_failures: 0,
            nonce_counter: 0,
        };
        let worker = thread::Builder::new()
            .name("lumenfin-discord-rpc".into())
            .spawn(move || state.run(rx))
            .ok();
        Self {
            tx: Some(tx),
            worker,
        }
    }

    pub fn configure(&self, enabled: bool, configured_client_id: String) {
        let source = current_client_id_source(&configured_client_id);
        self.configure_with_source(enabled, source);
    }

    pub fn configure_with_source(&self, enabled: bool, source: ClientIdSource) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerCommand::Configure { enabled, source });
        }
    }

    pub fn update(&self, snapshot: PresenceSnapshot) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerCommand::Update(snapshot));
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(WorkerCommand::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DiscordPresence {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        addon::{Meta, Video},
        store::Entry,
    };
    use std::os::unix::net::UnixListener;

    fn sample_movie_entry() -> Entry {
        Entry {
            meta: Meta {
                id: "tt0133093".into(),
                kind: "movie".into(),
                name: "The Matrix".into(),
                poster: Some("https://images.example/matrix.jpg".into()),
                year: Some("1999".into()),
                ..Meta::default()
            },
            video_id: "tt0133093".into(),
            position: 615.4,
            duration: 8160.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        }
    }

    fn sample_series_entry() -> Entry {
        Entry {
            meta: Meta {
                id: "tt0903747".into(),
                kind: "series".into(),
                name: "Breaking Bad".into(),
                poster: Some("https://images.example/bb.jpg".into()),
                year: Some("2008".into()),
                videos: vec![Video {
                    id: "tt0903747:5:14".into(),
                    title: "Ozymandias".into(),
                    season: 5,
                    episode: 14,
                    ..Video::default()
                }],
                ..Meta::default()
            },
            video_id: "tt0903747:5:14".into(),
            position: 1200.0,
            duration: 2880.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        }
    }

    fn wait_for_status(rx: &mpsc::Receiver<Status>, target: &Status) {
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining) {
                Ok(status) => {
                    if &status == target {
                        return;
                    }
                    seen.push(status);
                }
                Err(_) => break,
            }
        }
        panic!("did not reach status {target:?}; observed {seen:?}");
    }

    #[test]
    fn client_id_parsing_and_env_precedence() {
        assert_eq!(ClientId::parse(""), Err(ClientIdError::Empty));
        assert_eq!(ClientId::parse("   "), Err(ClientIdError::Empty));
        assert_eq!(
            ClientId::parse("1234567890123456"),
            Err(ClientIdError::InvalidFormat)
        );
        assert_eq!(
            ClientId::parse("12345678901234567890123"),
            Err(ClientIdError::InvalidFormat)
        );
        assert_eq!(
            ClientId::parse("000000000000000000"),
            Err(ClientIdError::InvalidFormat)
        );
        assert_eq!(
            ClientId::parse("999999999999999999999"),
            Err(ClientIdError::InvalidFormat)
        );
        assert_eq!(
            ClientId::parse("12345678901234567a"),
            Err(ClientIdError::InvalidFormat)
        );

        let valid = ClientId::parse("  1234567890123456789  ").unwrap();
        assert_eq!(valid.as_str(), "1234567890123456789");

        assert_eq!(
            resolve_client_id("111111111111111111", Some("222222222222222222")),
            ClientIdSource::EnvOverride(ClientId::parse("222222222222222222").unwrap())
        );
        assert_eq!(
            resolve_client_id("111111111111111111", Some("   ")),
            ClientIdSource::Configured(ClientId::parse("111111111111111111").unwrap())
        );
        assert_eq!(
            resolve_client_id("111111111111111111", Some("not-a-snowflake")),
            ClientIdSource::InvalidEnvOverride
        );
        assert_eq!(
            resolve_client_id("bad-id", None),
            ClientIdSource::InvalidConfigured
        );
        assert_eq!(resolve_client_id("", None), ClientIdSource::Missing);
    }

    #[test]
    fn socket_candidates_honors_override_and_deduplicates_paths() {
        let explicit = socket_candidates(
            Some(" /custom/discord.sock "),
            &[PathBuf::from("/run/user/1000")],
        );
        assert_eq!(explicit, vec![PathBuf::from("/custom/discord.sock")]);

        let dirs = vec![
            PathBuf::from("/run/user/1000"),
            PathBuf::from("/tmp"),
            PathBuf::from("/tmp"),
        ];
        let paths = socket_candidates(None, &dirs);
        assert!(paths.contains(&PathBuf::from("/run/user/1000/discord-ipc-0")));
        assert!(paths.contains(&PathBuf::from("/run/user/1000/discord-ipc-9")));
        assert!(paths.contains(&PathBuf::from(
            "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0"
        )));
        assert!(paths.contains(&PathBuf::from("/run/user/1000/snap.discord/discord-ipc-0")));
        assert!(paths.contains(&PathBuf::from(
            "/run/user/1000/.flatpak/com.discordapp.Discord/xdg-run/discord-ipc-0"
        )));
        assert!(paths.contains(&PathBuf::from("/tmp/discord-ipc-0")));
        let unique: HashSet<_> = paths.iter().collect();
        assert_eq!(unique.len(), paths.len());
    }

    #[test]
    fn snapshot_extraction_sanitizes_fields_and_parses_episode_fallback() {
        assert_eq!(
            PresenceSnapshot::from_session(None, false),
            PresenceSnapshot::Idle
        );

        let mut series = sample_series_entry();
        series.meta.rating = Some(" 9.5/10 ".into());
        series.meta.genres = vec![
            " Crime ".into(),
            "crime".into(),
            "Drama".into(),
            "Thriller".into(),
        ];
        let PresenceSnapshot::Watching(media) =
            PresenceSnapshot::from_session(Some(&series), false)
        else {
            panic!("expected Watching snapshot");
        };
        assert_eq!(media.kind, MediaKind::Series);
        assert_eq!(media.imdb_id.as_deref(), Some("tt0903747"));
        assert_eq!(media.rating.as_deref(), Some("9.5"));
        assert_eq!(media.genres, vec!["Crime".to_owned(), "Drama".to_owned()]);
        assert_eq!(
            media.episode,
            Some(EpisodeInfo {
                season: 5,
                episode: 14,
                title: "Ozymandias".into(),
            })
        );
        assert_eq!(
            media.poster.as_deref(),
            Some("https://images.example/bb.jpg")
        );

        series.meta.id = "kitsu:42".into();
        series.meta.imdb_id = Some("TT0903747:5:14".into());
        let PresenceSnapshot::Watching(imdb_from_field) =
            PresenceSnapshot::from_session(Some(&series), false)
        else {
            panic!("expected Watching snapshot");
        };
        assert_eq!(imdb_from_field.imdb_id.as_deref(), Some("tt0903747"));

        series.meta.imdb_id = None;
        series.meta.id = "TT0133093:1:1".into();
        let PresenceSnapshot::Watching(imdb_from_id) =
            PresenceSnapshot::from_session(Some(&series), false)
        else {
            panic!("expected Watching snapshot");
        };
        assert_eq!(imdb_from_id.imdb_id.as_deref(), Some("tt0133093"));

        series.meta.id = "kitsu:42".into();
        series.meta.videos.clear();
        series.video_id = "kitsu:42:2:7".into();
        series.meta.poster = Some(format!("https://images.example/{}", "a".repeat(260)));
        series.meta.rating = Some("11.0".into());
        series.position = 9999.0;
        series.duration = 2400.0;
        let PresenceSnapshot::Watching(fallback) =
            PresenceSnapshot::from_session(Some(&series), true)
        else {
            panic!("expected Watching snapshot");
        };
        assert_eq!(
            fallback.episode,
            Some(EpisodeInfo {
                season: 2,
                episode: 7,
                title: String::new(),
            })
        );
        assert!(fallback.imdb_id.is_none());
        assert!(fallback.rating.is_none());
        assert!(fallback.poster.is_none());
        assert_eq!(fallback.position_secs, 2400.0);
        assert!(fallback.paused);

        let mut bad_numbers = sample_movie_entry();
        bad_numbers.meta.id = "tt123456".into();
        bad_numbers.meta.imdb_id = Some("tt12345678901".into());
        bad_numbers.meta.rating = Some("0.0".into());
        bad_numbers.meta.poster = Some("ftp://invalid.example/poster.jpg".into());
        bad_numbers.position = f64::NAN;
        bad_numbers.duration = -15.0;
        let PresenceSnapshot::Watching(sanitized) =
            PresenceSnapshot::from_session(Some(&bad_numbers), false)
        else {
            panic!("expected Watching snapshot");
        };
        assert!(sanitized.imdb_id.is_none());
        assert!(sanitized.rating.is_none());
        assert!(sanitized.poster.is_none());
        assert_eq!(sanitized.position_secs, 0.0);
        assert_eq!(sanitized.duration_secs, 0.0);
    }

    #[test]
    fn poster_precedence_prefers_video_season_poster_then_map_then_meta_then_thumbnail() {
        let mut entry = sample_series_entry();
        entry.meta.poster = Some("https://images.example/meta-poster.jpg".into());
        entry
            .meta
            .season_posters
            .insert(5, "https://images.example/map-s5.jpg".into());
        entry.meta.videos[0].season_poster = Some("https://images.example/video-s5.jpg".into());
        entry.meta.videos[0].thumbnail = Some("https://images.example/ep-thumb.jpg".into());

        let PresenceSnapshot::Watching(p1) = PresenceSnapshot::from_session(Some(&entry), false)
        else {
            panic!("expected Watching");
        };
        assert_eq!(
            p1.poster.as_deref(),
            Some("https://images.example/video-s5.jpg")
        );

        entry.meta.videos[0].season_poster = Some("ftp://invalid.example/bad.jpg".into());
        let PresenceSnapshot::Watching(p2) = PresenceSnapshot::from_session(Some(&entry), false)
        else {
            panic!("expected Watching");
        };
        assert_eq!(
            p2.poster.as_deref(),
            Some("https://images.example/map-s5.jpg")
        );

        entry.meta.season_posters.clear();
        let PresenceSnapshot::Watching(p3) = PresenceSnapshot::from_session(Some(&entry), false)
        else {
            panic!("expected Watching");
        };
        assert_eq!(
            p3.poster.as_deref(),
            Some("https://images.example/meta-poster.jpg")
        );

        entry.meta.poster = None;
        let PresenceSnapshot::Watching(p4) = PresenceSnapshot::from_session(Some(&entry), false)
        else {
            panic!("expected Watching");
        };
        assert_eq!(
            p4.poster.as_deref(),
            Some("https://images.example/ep-thumb.jpg")
        );
    }

    #[test]
    fn activity_payload_formats_movies_series_paused_short_and_long_utf8_titles() {
        let mut movie_entry = sample_movie_entry();
        movie_entry.meta.rating = Some("8.7/10".into());
        movie_entry.meta.genres = vec!["Sci-Fi".into(), "Action".into(), "Thriller".into()];
        let PresenceSnapshot::Watching(movie) =
            PresenceSnapshot::from_session(Some(&movie_entry), false)
        else {
            panic!("expected movie snapshot");
        };
        let payload = build_activity_payload(&movie, 1_700_000_000, 4242, "n1");
        assert_eq!(payload["cmd"], "SET_ACTIVITY");
        assert_eq!(payload["args"]["pid"], 4242);
        assert_eq!(payload["nonce"], "n1");
        let activity = &payload["args"]["activity"];
        assert_eq!(activity["type"], 3);
        assert_eq!(activity["status_display_type"], 0);
        assert_eq!(activity["instance"], false);
        assert_eq!(activity["details"], "The Matrix (1999)");
        assert_eq!(activity["state"], "Movie · Sci-Fi, Action");
        assert_eq!(activity["timestamps"]["start"], 1_700_000_000 - 615);
        assert_eq!(activity["timestamps"]["end"], 1_700_000_000 - 615 + 8160);
        assert_eq!(
            activity["assets"]["large_image"],
            "https://images.example/matrix.jpg"
        );
        assert_eq!(
            activity["assets"]["large_text"],
            "The Matrix (1999) · IMDb 8.7"
        );
        assert_eq!(
            activity["buttons"],
            json!([{
                "label": "View on IMDb",
                "url": "https://www.imdb.com/title/tt0133093/",
            }])
        );

        let movie_with_year_in_title = WatchingMedia {
            title: "The Matrix (1999)".into(),
            genres: Vec::new(),
            ..(*movie).clone()
        };
        let rating_fallback_payload =
            build_activity_payload(&movie_with_year_in_title, 1_700_000_000, 4242, "n1b");
        assert_eq!(
            rating_fallback_payload["args"]["activity"]["details"],
            "The Matrix (1999)"
        );
        assert_eq!(
            rating_fallback_payload["args"]["activity"]["state"],
            "Movie · IMDb 8.7"
        );
        assert_eq!(
            rating_fallback_payload["args"]["activity"]["assets"]["large_text"],
            "The Matrix (1999) · IMDb 8.7"
        );

        let plain_movie = WatchingMedia {
            genres: Vec::new(),
            rating: None,
            imdb_id: None,
            ..*movie
        };
        let plain_movie_payload = build_activity_payload(&plain_movie, 1_700_000_000, 4242, "n1c");
        assert_eq!(plain_movie_payload["args"]["activity"]["state"], "Movie");
        assert_eq!(
            plain_movie_payload["args"]["activity"]["assets"]["large_text"],
            "The Matrix (1999)"
        );
        assert!(
            plain_movie_payload["args"]["activity"]
                .get("buttons")
                .is_none()
        );

        let mut series_entry = sample_series_entry();
        series_entry.meta.rating = Some("9.5".into());
        let PresenceSnapshot::Watching(series_playing) =
            PresenceSnapshot::from_session(Some(&series_entry), false)
        else {
            panic!("expected series snapshot");
        };
        let series_payload = build_activity_payload(&series_playing, 1_700_001_000, 100, "n2");
        assert_eq!(series_payload["args"]["activity"]["status_display_type"], 0);
        assert_eq!(
            series_payload["args"]["activity"]["details"],
            "Breaking Bad"
        );
        assert_eq!(
            series_payload["args"]["activity"]["state"],
            "S05E14 · Ozymandias"
        );
        assert_eq!(
            series_payload["args"]["activity"]["assets"]["large_text"],
            "Breaking Bad (2008) · Season 5"
        );
        assert_eq!(
            series_payload["args"]["activity"]["buttons"],
            json!([{
                "label": "View on IMDb",
                "url": "https://www.imdb.com/title/tt0903747/",
            }])
        );

        for redundant in [
            "Episode 14",
            "EPISODE 14",
            "ep 14",
            "Ep. 14",
            "e14",
            "E014",
            "S05E14",
        ] {
            let mut ep_media = series_playing.clone();
            ep_media.episode.as_mut().unwrap().title = redundant.into();
            let p = build_activity_payload(&ep_media, 1_700_001_000, 100, "n2r");
            assert_eq!(
                p["args"]["activity"]["state"], "S05E14",
                "expected redundant title {redundant:?} to be omitted"
            );
        }

        let mut ep_special = series_playing.clone();
        ep_special.episode = Some(EpisodeInfo {
            season: 0,
            episode: 1,
            title: "Episode 1: Pilot".into(),
        });
        let special_payload = build_activity_payload(&ep_special, 1_700_001_000, 100, "n2s");
        assert_eq!(
            special_payload["args"]["activity"]["state"],
            "S00E01 · Episode 1: Pilot"
        );
        assert_eq!(
            special_payload["args"]["activity"]["assets"]["large_text"],
            "Breaking Bad (2008) · IMDb 9.5"
        );

        let PresenceSnapshot::Watching(series_paused) =
            PresenceSnapshot::from_session(Some(&sample_series_entry()), true)
        else {
            panic!("expected paused series snapshot");
        };
        let paused_payload = build_activity_payload(&series_paused, 1_700_001_000, 100, "n3");
        assert_eq!(
            paused_payload["args"]["activity"]["state"],
            "Paused · S05E14 · 20:00 / 48:00"
        );
        assert!(
            paused_payload["args"]["activity"]
                .get("timestamps")
                .is_none()
        );

        let short_with_year = WatchingMedia {
            title: "M".into(),
            kind: MediaKind::Movie,
            video_id: "tt0022100".into(),
            imdb_id: Some("tt0022100".into()),
            year: Some("1931".into()),
            rating: None,
            genres: Vec::new(),
            poster: None,
            episode: None,
            position_secs: 30.0,
            duration_secs: 0.0,
            paused: false,
        };
        let short_year_payload = build_activity_payload(&short_with_year, 1_700_000_100, 7, "n4");
        assert_eq!(
            short_year_payload["args"]["activity"]["details"],
            "M (1931)"
        );
        assert_eq!(
            short_year_payload["args"]["activity"]["timestamps"]["start"],
            1_700_000_070
        );
        assert!(
            short_year_payload["args"]["activity"]["timestamps"]
                .get("end")
                .is_none()
        );

        let short_no_year = WatchingMedia {
            title: "X".into(),
            year: None,
            poster: Some("https://images.example/x.jpg".into()),
            ..short_with_year.clone()
        };
        let short_plain_payload = build_activity_payload(&short_no_year, 1_700_000_100, 7, "n5");
        assert_eq!(
            short_plain_payload["args"]["activity"]["details"],
            "X · Lumenfin"
        );
        assert_eq!(
            short_plain_payload["args"]["activity"]["assets"]["large_text"],
            "X · Lumenfin"
        );

        let series_no_ep = WatchingMedia {
            title: "Dark".into(),
            kind: MediaKind::Series,
            year: Some("2017".into()),
            genres: vec!["Sci-Fi".into(), "Mystery".into()],
            ..short_with_year.clone()
        };
        assert_eq!(
            build_activity_payload(&series_no_ep, 1_700_000_100, 7, "n5s1")["args"]["activity"]["state"],
            "Series · Sci-Fi, Mystery"
        );
        let series_no_ep_no_genres = WatchingMedia {
            genres: Vec::new(),
            ..series_no_ep.clone()
        };
        assert_eq!(
            build_activity_payload(&series_no_ep_no_genres, 1_700_000_100, 7, "n5s2")["args"]["activity"]
                ["state"],
            "Series (2017)"
        );
        let other_kind = WatchingMedia {
            title: "Live Concert".into(),
            kind: MediaKind::Other,
            year: Some("2024".into()),
            ..short_with_year.clone()
        };
        assert_eq!(
            build_activity_payload(&other_kind, 1_700_000_100, 7, "n5o")["args"]["activity"]["state"],
            "Watching on Lumenfin (2024)"
        );

        let long_utf8 = WatchingMedia {
            title: "日本語タイトル🎬".repeat(30),
            ..short_with_year
        };
        let long_payload = build_activity_payload(&long_utf8, 1_700_000_100, 7, "n6");
        let details = long_payload["args"]["activity"]["details"]
            .as_str()
            .unwrap();
        assert_eq!(details.chars().count(), MAX_DISCORD_TEXT_CHARS);
        assert!(details.ends_with('…'));

        let clear = build_clear_payload(4242, "clear-1");
        assert_eq!(clear["cmd"], "SET_ACTIVITY");
        assert_eq!(clear["args"]["pid"], 4242);
        assert!(clear["args"]["activity"].is_null());
        assert_eq!(clear["nonce"], "clear-1");
    }

    #[test]
    fn throttle_logic_handles_transitions_drift_seeks_and_pause() {
        let PresenceSnapshot::Watching(base) =
            PresenceSnapshot::from_session(Some(&sample_movie_entry()), false)
        else {
            panic!("expected Watching");
        };

        assert!(!should_publish(
            None,
            &PresenceSnapshot::Idle,
            1_000,
            Duration::from_secs(10)
        ));
        assert!(should_publish(
            None,
            &PresenceSnapshot::Watching(base.clone()),
            1_000,
            Duration::ZERO
        ));

        let published = PublishedPresence {
            media: (*base).clone(),
            start_epoch_secs: Some(expected_start_epoch(&base, 1_000)),
        };

        assert!(should_publish(
            Some(&published),
            &PresenceSnapshot::Idle,
            1_000,
            Duration::ZERO
        ));

        let mut steady = base.clone();
        steady.position_secs += 5.0;
        assert!(!should_publish(
            Some(&published),
            &PresenceSnapshot::Watching(steady),
            1_005,
            Duration::from_secs(5)
        ));

        let mut sought = base.clone();
        sought.position_secs += 15.0;
        assert!(!should_publish(
            Some(&published),
            &PresenceSnapshot::Watching(sought.clone()),
            1_000,
            Duration::from_millis(400)
        ));
        assert!(should_publish(
            Some(&published),
            &PresenceSnapshot::Watching(sought),
            1_001,
            Duration::from_secs(1)
        ));

        let mut paused = base.clone();
        paused.paused = true;
        assert!(should_publish(
            Some(&published),
            &PresenceSnapshot::Watching(paused.clone()),
            1_000,
            Duration::ZERO
        ));

        let published_paused = PublishedPresence {
            media: (*paused).clone(),
            start_epoch_secs: None,
        };
        let mut tiny_seek = paused.clone();
        tiny_seek.position_secs += 1.0;
        assert!(!should_publish(
            Some(&published_paused),
            &PresenceSnapshot::Watching(tiny_seek),
            1_005,
            Duration::from_secs(5)
        ));
        let mut real_seek = paused;
        real_seek.position_secs += 3.0;
        assert!(should_publish(
            Some(&published_paused),
            &PresenceSnapshot::Watching(real_seek),
            1_005,
            Duration::from_secs(2)
        ));

        let mut duration_changed = base.clone();
        duration_changed.duration_secs += 2.0;
        assert!(should_publish(
            Some(&published),
            &PresenceSnapshot::Watching(duration_changed),
            1_000,
            Duration::ZERO
        ));

        let mut imdb_hydrated = base.clone();
        imdb_hydrated.imdb_id = Some("tt9999999".into());
        assert!(should_publish(
            Some(&published),
            &PresenceSnapshot::Watching(imdb_hydrated),
            1_000,
            Duration::ZERO
        ));

        let mut rating_hydrated = base.clone();
        rating_hydrated.rating = Some("8.7".into());
        assert!(should_publish(
            Some(&published),
            &PresenceSnapshot::Watching(rating_hydrated),
            1_000,
            Duration::ZERO
        ));

        let mut genres_hydrated = base;
        genres_hydrated.genres = vec!["Sci-Fi".into()];
        assert!(should_publish(
            Some(&published),
            &PresenceSnapshot::Watching(genres_hydrated),
            1_000,
            Duration::ZERO
        ));
    }

    #[test]
    fn ipc_worker_connects_publishes_updates_clears_and_shuts_down_over_unix_socket() {
        let dir = tempfile::tempdir().unwrap();
        let sock_path = dir.path().join("discord-ipc-0");
        let listener = UnixListener::bind(&sock_path).unwrap();

        let (received_tx, received_rx) = mpsc::channel::<(Opcode, Value)>();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

            let (op, body) = read_frame(&mut stream).unwrap();
            let handshake: Value = serde_json::from_slice(&body).unwrap();
            received_tx.send((op, handshake)).unwrap();

            write_frame(&mut stream, Opcode::Ping, br#"{"ping":1}"#).unwrap();
            let (pong_op, pong_body) = read_frame(&mut stream).unwrap();
            assert_eq!(pong_op, Opcode::Pong);
            assert_eq!(pong_body, br#"{"ping":1}"#);

            let ready = serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
            write_frame(&mut stream, Opcode::Frame, &ready).unwrap();

            while let Ok((op, body)) = read_frame(&mut stream) {
                let value: Value = serde_json::from_slice(&body).unwrap();
                let nonce = value["nonce"].as_str().unwrap_or_default().to_owned();
                let is_clear = value["args"]["activity"].is_null();
                received_tx.send((op, value)).unwrap();
                let ack = serde_json::to_vec(&json!({
                    "cmd": "SET_ACTIVITY",
                    "evt": Value::Null,
                    "nonce": nonce,
                }))
                .unwrap();
                let _ = write_frame(&mut stream, Opcode::Frame, &ack);
                if is_clear
                    && received_tx
                        .send((Opcode::Pong, json!({"cleared": true})))
                        .is_err()
                {
                    break;
                }
            }
        });

        let (status_tx, status_rx) = mpsc::channel();
        let mut presence = DiscordPresence::with_socket_paths(vec![sock_path], move |status| {
            let _ = status_tx.send(status);
        });

        let valid_id = ClientId::parse("1234567890123456789").unwrap();
        presence.configure_with_source(true, ClientIdSource::Configured(valid_id));
        wait_for_status(&status_rx, &Status::Connected);

        let (op, handshake) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(op, Opcode::Handshake);
        assert_eq!(handshake["v"], 1);
        assert_eq!(handshake["client_id"], "1234567890123456789");

        assert!(
            received_rx
                .recv_timeout(Duration::from_millis(120))
                .is_err()
        );

        let movie = sample_movie_entry();
        presence.update(PresenceSnapshot::from_session(Some(&movie), false));
        let (op, playing_msg) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(op, Opcode::Frame);
        assert_eq!(playing_msg["cmd"], "SET_ACTIVITY");
        assert_eq!(playing_msg["args"]["activity"]["status_display_type"], 0);
        assert_eq!(
            playing_msg["args"]["activity"]["details"],
            "The Matrix (1999)"
        );
        assert_eq!(playing_msg["args"]["activity"]["state"], "Movie");
        assert_eq!(
            playing_msg["args"]["activity"]["assets"]["large_text"],
            "The Matrix (1999)"
        );
        assert_eq!(
            playing_msg["args"]["activity"]["buttons"],
            json!([{
                "label": "View on IMDb",
                "url": "https://www.imdb.com/title/tt0133093/",
            }])
        );
        assert!(playing_msg["args"]["activity"].get("timestamps").is_some());

        presence.update(PresenceSnapshot::from_session(Some(&movie), true));
        let (op, paused_msg) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(op, Opcode::Frame);
        assert_eq!(
            paused_msg["args"]["activity"]["state"],
            "Paused · 10:15 / 2:16:00"
        );
        assert!(paused_msg["args"]["activity"].get("timestamps").is_none());

        presence.update(PresenceSnapshot::Idle);
        let (op, clear_msg) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(op, Opcode::Frame);
        assert!(clear_msg["args"]["activity"].is_null());
        let _ = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        presence.update(PresenceSnapshot::from_session(Some(&movie), false));
        let (_, resumed_msg) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            resumed_msg["args"]["activity"]["details"],
            "The Matrix (1999)"
        );

        presence.configure_with_source(false, ClientIdSource::Missing);
        wait_for_status(&status_rx, &Status::Disabled);
        let (op, disable_clear) = received_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(op, Opcode::Frame);
        assert!(disable_clear["args"]["activity"].is_null());

        presence.shutdown();
        server.join().unwrap();
    }

    #[test]
    fn ipc_worker_maps_close_4000_to_invalid_client_id_and_reconnects_when_socket_appears() {
        let dir = tempfile::tempdir().unwrap();
        let reject_sock = dir.path().join("discord-ipc-0");
        let listener = UnixListener::bind(&reject_sock).unwrap();

        let reject_server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_frame(&mut stream).unwrap();
            let close = serde_json::to_vec(&json!({
                "code": 4000,
                "message": "Invalid Client ID",
            }))
            .unwrap();
            write_frame(&mut stream, Opcode::Close, &close).unwrap();
        });

        let (status_tx, status_rx) = mpsc::channel();
        let mut presence = DiscordPresence::with_socket_paths(vec![reject_sock], move |status| {
            let _ = status_tx.send(status);
        });
        let id = ClientId::parse("1234567890123456789").unwrap();
        presence.configure_with_source(true, ClientIdSource::Configured(id.clone()));
        wait_for_status(&status_rx, &Status::InvalidClientId);
        presence.shutdown();
        reject_server.join().unwrap();

        let delayed_sock = dir.path().join("discord-ipc-1");
        let (delayed_status_tx, delayed_status_rx) = mpsc::channel();
        let mut delayed_presence =
            DiscordPresence::with_socket_paths(vec![delayed_sock.clone()], move |status| {
                let _ = delayed_status_tx.send(status);
            });
        delayed_presence.update(PresenceSnapshot::from_session(
            Some(&sample_series_entry()),
            false,
        ));
        delayed_presence.configure_with_source(true, ClientIdSource::Configured(id));
        wait_for_status(&delayed_status_rx, &Status::WaitingForDiscord);

        let delayed_listener = UnixListener::bind(&delayed_sock).unwrap();
        let (frame_tx, frame_rx) = mpsc::channel::<Value>();
        let delayed_server = thread::spawn(move || {
            let (mut stream, _) = delayed_listener.accept().unwrap();
            let _ = read_frame(&mut stream).unwrap();
            let ready = serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
            write_frame(&mut stream, Opcode::Frame, &ready).unwrap();

            while let Ok((Opcode::Frame, body)) = read_frame(&mut stream) {
                let value: Value = serde_json::from_slice(&body).unwrap();
                let nonce = value["nonce"].as_str().unwrap_or_default().to_owned();
                let is_clear = value["args"]["activity"].is_null();
                let _ = frame_tx.send(value);
                let ack = serde_json::to_vec(&json!({
                    "cmd": "SET_ACTIVITY",
                    "evt": Value::Null,
                    "nonce": nonce,
                }))
                .unwrap();
                let _ = write_frame(&mut stream, Opcode::Frame, &ack);
                if is_clear {
                    break;
                }
            }
        });

        wait_for_status(&delayed_status_rx, &Status::Connected);
        let published = frame_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(published["args"]["activity"]["details"], "Breaking Bad");
        assert_eq!(
            published["args"]["activity"]["state"],
            "S05E14 · Ozymandias"
        );

        delayed_presence.shutdown();
        let shutdown_clear = frame_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(shutdown_clear["args"]["activity"].is_null());
        delayed_server.join().unwrap();
    }

    #[test]
    fn ipc_worker_answers_unsolicited_ping_handles_close_and_clears_on_client_id_change() {
        let dir = tempfile::tempdir().unwrap();
        let sock_path = dir.path().join("discord-ipc-0");
        let listener = UnixListener::bind(&sock_path).unwrap();

        let (events_tx, events_rx) = mpsc::channel::<String>();
        let server = thread::spawn(move || {
            let (mut s1, _) = listener.accept().unwrap();
            let _ = s1.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = s1.set_write_timeout(Some(Duration::from_secs(3)));

            let (_, hs1) = read_frame(&mut s1).unwrap();
            let hs1_json: Value = serde_json::from_slice(&hs1).unwrap();
            events_tx
                .send(format!(
                    "hs1:{}",
                    hs1_json["client_id"].as_str().unwrap_or_default()
                ))
                .unwrap();
            let ready = serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
            write_frame(&mut s1, Opcode::Frame, &ready).unwrap();

            write_frame(&mut s1, Opcode::Ping, br#"{"idle":true}"#).unwrap();
            let (pong_op, pong_body) = read_frame(&mut s1).unwrap();
            assert_eq!(pong_op, Opcode::Pong);
            assert_eq!(pong_body, br#"{"idle":true}"#);
            events_tx.send("idle_pong".into()).unwrap();

            let (_, act1) = read_frame(&mut s1).unwrap();
            let act1_json: Value = serde_json::from_slice(&act1).unwrap();
            let nonce1 = act1_json["nonce"].as_str().unwrap_or_default().to_owned();
            write_frame(
                &mut s1,
                Opcode::Frame,
                &serde_json::to_vec(
                    &json!({ "cmd": "SET_ACTIVITY", "evt": Value::Null, "nonce": nonce1 }),
                )
                .unwrap(),
            )
            .unwrap();
            events_tx.send("act1".into()).unwrap();

            let (_, clear1) = read_frame(&mut s1).unwrap();
            let clear1_json: Value = serde_json::from_slice(&clear1).unwrap();
            assert!(clear1_json["args"]["activity"].is_null());
            let clear_nonce = clear1_json["nonce"].as_str().unwrap_or_default().to_owned();
            write_frame(
                &mut s1,
                Opcode::Frame,
                &serde_json::to_vec(
                    &json!({ "cmd": "SET_ACTIVITY", "evt": Value::Null, "nonce": clear_nonce }),
                )
                .unwrap(),
            )
            .unwrap();
            events_tx.send("cleared_before_rotate".into()).unwrap();

            let (mut s2, _) = listener.accept().unwrap();
            let _ = s2.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = s2.set_write_timeout(Some(Duration::from_secs(3)));
            let (_, hs2) = read_frame(&mut s2).unwrap();
            let hs2_json: Value = serde_json::from_slice(&hs2).unwrap();
            events_tx
                .send(format!(
                    "hs2:{}",
                    hs2_json["client_id"].as_str().unwrap_or_default()
                ))
                .unwrap();
            write_frame(&mut s2, Opcode::Frame, &ready).unwrap();

            let (_, act2) = read_frame(&mut s2).unwrap();
            let act2_json: Value = serde_json::from_slice(&act2).unwrap();
            let nonce2 = act2_json["nonce"].as_str().unwrap_or_default().to_owned();
            write_frame(
                &mut s2,
                Opcode::Frame,
                &serde_json::to_vec(
                    &json!({ "cmd": "SET_ACTIVITY", "evt": Value::Null, "nonce": nonce2 }),
                )
                .unwrap(),
            )
            .unwrap();
            events_tx.send("act2".into()).unwrap();

            write_frame(
                &mut s2,
                Opcode::Close,
                &serde_json::to_vec(&json!({ "code": 1000, "message": "Closing" })).unwrap(),
            )
            .unwrap();
        });

        let (status_tx, status_rx) = mpsc::channel();
        let mut presence = DiscordPresence::with_socket_paths(vec![sock_path], move |status| {
            let _ = status_tx.send(status);
        });

        let id1 = ClientId::parse("111111111111111111").unwrap();
        let id2 = ClientId::parse("222222222222222222").unwrap();
        presence.configure_with_source(true, ClientIdSource::Configured(id1));
        wait_for_status(&status_rx, &Status::Connected);

        assert_eq!(
            events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "hs1:111111111111111111"
        );
        assert_eq!(
            events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "idle_pong"
        );

        presence.update(PresenceSnapshot::from_session(
            Some(&sample_movie_entry()),
            false,
        ));
        assert_eq!(
            events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "act1"
        );

        presence.configure_with_source(true, ClientIdSource::Configured(id2));
        assert_eq!(
            events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "cleared_before_rotate"
        );
        assert_eq!(
            events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "hs2:222222222222222222"
        );
        assert_eq!(
            events_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "act2"
        );

        wait_for_status(&status_rx, &Status::WaitingForDiscord);
        presence.shutdown();
        server.join().unwrap();
    }

    #[test]
    fn ipc_worker_skips_broken_first_socket_and_ignores_unsolicited_dispatch_before_ack() {
        let dir = tempfile::tempdir().unwrap();
        let broken_sock = dir.path().join("discord-ipc-0");
        let good_sock = dir.path().join("discord-ipc-1");
        let broken_listener = UnixListener::bind(&broken_sock).unwrap();
        let good_listener = UnixListener::bind(&good_sock).unwrap();

        let broken_server = thread::spawn(move || {
            let (mut stream, _) = broken_listener.accept().unwrap();
            let _ = read_frame(&mut stream);
        });

        let (ack_tx, ack_rx) = mpsc::channel::<String>();
        let good_server = thread::spawn(move || {
            let (mut stream, _) = good_listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

            let _ = read_frame(&mut stream).unwrap();
            let ready = serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
            write_frame(&mut stream, Opcode::Frame, &ready).unwrap();

            let (_, act_body) = read_frame(&mut stream).unwrap();
            let act_json: Value = serde_json::from_slice(&act_body).unwrap();
            let nonce = act_json["nonce"].as_str().unwrap_or_default().to_owned();
            let unrelated_dispatch =
                serde_json::to_vec(&json!({ "cmd": "DISPATCH", "evt": "ACTIVITY_JOIN" })).unwrap();
            write_frame(&mut stream, Opcode::Frame, &unrelated_dispatch).unwrap();
            let real_ack = serde_json::to_vec(&json!({
                "cmd": "SET_ACTIVITY",
                "evt": Value::Null,
                "nonce": nonce,
            }))
            .unwrap();
            write_frame(&mut stream, Opcode::Frame, &real_ack).unwrap();
            let _ = ack_tx.send(
                act_json["args"]["activity"]["details"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            );

            if let Ok((_, clear_body)) = read_frame(&mut stream) {
                let clear_json: Value = serde_json::from_slice(&clear_body).unwrap();
                let clear_nonce = clear_json["nonce"].as_str().unwrap_or_default().to_owned();
                let clear_ack = serde_json::to_vec(&json!({
                    "cmd": "SET_ACTIVITY",
                    "evt": Value::Null,
                    "nonce": clear_nonce,
                }))
                .unwrap();
                let _ = write_frame(&mut stream, Opcode::Frame, &clear_ack);
            }
        });

        let (status_tx, status_rx) = mpsc::channel();
        let mut presence =
            DiscordPresence::with_socket_paths(vec![broken_sock, good_sock], move |status| {
                let _ = status_tx.send(status);
            });
        let id = ClientId::parse("1234567890123456789").unwrap();
        presence.configure_with_source(true, ClientIdSource::Configured(id));
        wait_for_status(&status_rx, &Status::Connected);

        presence.update(PresenceSnapshot::from_session(
            Some(&sample_movie_entry()),
            false,
        ));
        assert_eq!(
            ack_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "The Matrix (1999)"
        );

        presence.shutdown();
        broken_server.join().unwrap();
        good_server.join().unwrap();
    }
}
