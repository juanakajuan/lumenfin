use crate::{
    addon::Stream,
    store::{
        AudioChannels, AudioLeveler, HwdecMode, PLAYBACK_SPEED_DEFAULT, PLAYBACK_SPEED_MAX,
        PLAYBACK_SPEED_MIN, PlayerPrefs, SUB_OFFSET_MAX, SUB_OFFSET_MIN, SUB_SIZE_DEFAULT,
        SUB_SIZE_MAX, SUB_SIZE_MIN, normalize_css_hex, sanitize_volume,
    },
};
use serde::Deserialize;
use serde_json::json;
use std::{
    borrow::Cow,
    fs::{self, OpenOptions},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Receiver,
    },
};

impl AudioLeveler {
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

impl AudioChannels {
    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Auto => "auto-safe",
            Self::Stereo => "stereo",
            Self::Surround51 => "5.1",
            Self::Surround71 => "7.1",
        }
    }
}

impl HwdecMode {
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

impl PlayerPrefs {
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

pub fn custom_mpv_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|base| base.join("lumenfin").join("mpv.conf"))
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
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if path.is_file() {
                Ok(())
            } else {
                Err("Custom mpv config path must be a regular file.".to_owned())
            }
        }
        Err(_) => Err("Cannot create your custom mpv config file.".to_owned()),
    }
}

const SPEED_MIN: f64 = PLAYBACK_SPEED_MIN;
const SPEED_MAX: f64 = PLAYBACK_SPEED_MAX;
const SPEED_DEFAULT: f64 = PLAYBACK_SPEED_DEFAULT;
const SUB_SCALE_MIN: f64 = SUB_SIZE_MIN as f64 / 100.0;
const SUB_SCALE_MAX: f64 = SUB_SIZE_MAX as f64 / 100.0;
const SUB_SCALE_DEFAULT: f64 = SUB_SIZE_DEFAULT as f64 / 100.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackConfig {
    pub language: String,
    pub prefs: PlayerPrefs,
    pub custom_mpv_config_path: Option<PathBuf>,
}

impl PlaybackConfig {
    fn startup_commands(&self) -> Vec<serde_json::Value> {
        let prefs = self.prefs.sanitized();
        let mut cmds = Vec::with_capacity(13);
        let slang = prefs.mpv_slang(&self.language);
        if !slang.is_empty() {
            let langs: Vec<&str> = slang.split(',').collect();
            cmds.push(json!(["set_property", "slang", langs]));
        }
        let alang = prefs.mpv_alang(&self.language);
        if !alang.is_empty() {
            let langs: Vec<&str> = alang.split(',').collect();
            cmds.push(json!(["set_property", "alang", langs]));
        }
        cmds.push(json!(["set_property", "sub-scale", prefs.mpv_sub_scale()]));
        cmds.push(json!(["set_property", "sub-pos", prefs.mpv_sub_pos()]));
        cmds.push(json!(["set_property", "sub-color", prefs.mpv_sub_color()]));
        cmds.push(json!([
            "set_property",
            "sub-back-color",
            prefs.mpv_sub_back_color()
        ]));
        cmds.push(json!([
            "set_property",
            "sub-border-color",
            prefs.mpv_sub_border_color()
        ]));
        cmds.push(json!(["set_property", "sub-bold", prefs.sub_bold]));
        cmds.push(json!([
            "set_property",
            "sub-ass-override",
            prefs.mpv_sub_ass_override()
        ]));
        cmds.push(json!(["set_property", "speed", prefs.playback_speed]));
        cmds.push(json!(["set_property", "volume", prefs.volume]));
        if !prefs.custom_mpv_config || prefs.audio_leveler != AudioLeveler::Off {
            cmds.push(json!(["set_property", "af", prefs.mpv_af()]));
        }
        if !prefs.custom_mpv_config || prefs.audio_channels != AudioChannels::Auto {
            cmds.push(json!([
                "set_property",
                "audio-channels",
                prefs.audio_channels.mpv_value()
            ]));
        }
        cmds
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    VideoViewport(u32, u32),
    Pause,
    SetPause(bool),
    Seek(f32),
    SeekRelative(f64),
    SeekAbsolute(f64),
    Audio,
    Subtitle,
    Quieter,
    Louder,
    SetVolume(f64),
    ToggleMute,
    SetMute(bool),
    SetSpeed(f64),
    SelectAudio(i64),
    SelectSub(Option<i64>),
    AddSubDelay(f64),
    SetSubScale(f64),
    SetSubPos(i64),
    SetSubColor(String),
    SetSubBackColor(String),
    SetSubBorderColor(String),
    SetSubBold(bool),
    SetSubAssOverride(bool),
    SetAudioLeveler(AudioLeveler),
    SetAudioChannels(AudioChannels),
    SetStatsTelemetry(bool),
    Stop,
}
impl Control {
    fn command(self) -> serde_json::Value {
        match self {
            Self::VideoViewport(width, height) => json!([
                "script-message",
                "lumenfin-viewport",
                width.to_string(),
                height.to_string()
            ]),
            Self::Seek(percent) => {
                let pct = if percent.is_finite() {
                    percent.clamp(0., 100.)
                } else {
                    0.
                };
                json!(["seek", pct, "absolute-percent+exact"])
            }
            Self::SeekRelative(secs) => {
                let secs = if secs.is_finite() { secs } else { 0. };
                json!(["seek", secs, "relative+exact"])
            }
            Self::SeekAbsolute(secs) => {
                let secs = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
                json!(["seek", secs, "absolute+exact"])
            }
            Self::Pause => json!(["cycle", "pause"]),
            Self::SetPause(paused) => json!(["set_property", "pause", paused]),
            Self::Audio => json!(["cycle", "audio"]),
            Self::Subtitle => json!(["cycle", "sub"]),
            Self::Quieter => json!(["add", "volume", -5]),
            Self::Louder => json!(["add", "volume", 5]),
            Self::SetVolume(vol) => json!(["set_property", "volume", sanitize_volume(vol)]),
            Self::ToggleMute => json!(["cycle", "mute"]),
            Self::SetMute(muted) => json!(["set_property", "mute", muted]),
            Self::SetSpeed(speed) => {
                let speed = if speed.is_finite() {
                    speed.clamp(SPEED_MIN, SPEED_MAX)
                } else {
                    SPEED_DEFAULT
                };
                json!(["set_property", "speed", speed])
            }
            Self::SelectAudio(id) => json!(["set_property", "aid", id]),
            Self::SelectSub(Some(id)) => json!(["set_property", "sid", id]),
            Self::SelectSub(None) => json!(["set_property", "sid", "no"]),
            Self::AddSubDelay(delta) => {
                let delta = if delta.is_finite() { delta } else { 0. };
                json!(["add", "sub-delay", delta])
            }
            Self::SetSubScale(scale) => {
                let scale = if scale.is_finite() {
                    scale.clamp(SUB_SCALE_MIN, SUB_SCALE_MAX)
                } else {
                    SUB_SCALE_DEFAULT
                };
                json!(["set_property", "sub-scale", scale])
            }
            Self::SetSubPos(pos) => json!(["set_property", "sub-pos", pos.clamp(0, 100)]),
            Self::SetSubColor(color) => {
                json!(["set_property", "sub-color", css_hex_to_mpv_argb(&color)])
            }
            Self::SetSubBackColor(color) => {
                json!([
                    "set_property",
                    "sub-back-color",
                    css_hex_to_mpv_argb(&color)
                ])
            }
            Self::SetSubBorderColor(color) => {
                json!([
                    "set_property",
                    "sub-border-color",
                    css_hex_to_mpv_argb(&color)
                ])
            }
            Self::SetSubBold(bold) => json!(["set_property", "sub-bold", bold]),
            Self::SetSubAssOverride(ass_styling) => {
                json!([
                    "set_property",
                    "sub-ass-override",
                    if ass_styling { "no" } else { "force" }
                ])
            }
            Self::SetAudioLeveler(leveler) => json!(["set_property", "af", leveler.mpv_af()]),
            Self::SetAudioChannels(channels) => {
                json!(["set_property", "audio-channels", channels.mpv_value()])
            }
            Self::SetStatsTelemetry(_) => json!(["noop"]),
            Self::Stop => json!(["stop"]),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub lang: String,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackState {
    pub paused: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub sub_delay: f64,
    pub sub_scale: f64,
    pub tracks: Vec<Track>,
    pub chapters: Vec<crate::skip_segments::MediaChapter>,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            paused: false,
            volume: 100.0,
            muted: false,
            speed: 1.0,
            sub_delay: 0.0,
            sub_scale: 1.0,
            tracks: vec![],
            chapters: vec![],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerStats {
    pub width: u32,
    pub height: u32,
    pub container_fps: f64,
    pub vf_fps: f64,
    pub codec: String,
    pub hwdec: String,
    pub pixel_format: String,
    pub mpv_vo_drops: u64,
    pub mpv_decoder_drops: u64,
    pub pipe_drops: u64,
    pub pipe_received: u64,
    pub pipe_copy_us: u64,
    pub avsync_ms: f64,
    pub cache_secs: f64,
    pub video_bitrate_kbps: f64,
    pub audio_bitrate_kbps: f64,
    pub render_mode: String,
}

#[derive(Default)]
struct PipeCounters {
    received: AtomicU64,
    drops: AtomicU64,
    copy_us: AtomicU64,
    shm: AtomicBool,
}

impl PipeCounters {
    fn record_copy_us(&self, elapsed_us: u64) {
        let prev = self.copy_us.load(Ordering::Relaxed);
        let smoothed = if prev == 0 {
            elapsed_us
        } else {
            (prev * 3 + elapsed_us + 2) / 4
        };
        self.copy_us.store(smoothed, Ordering::Relaxed);
    }
}

use std::{
    ffi::OsString,
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    os::{
        fd::OwnedFd,
        unix::{
            fs::{FileExt, PermissionsExt},
            net::UnixStream,
        },
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct NativePlaybackTarget {
    pub wayland: wayland_video::WaylandTarget,
    pub geometry: wayland_video::SurfaceGeometry,
    pub active_handle: Arc<Mutex<Option<wayland_video::WaylandVideoHandle>>>,
    pub on_ready: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Progress(f64, f64),
    State(PlaybackState),
    Stats(PlayerStats),
    VideoReady,
    Ended,
    Stopped,
    Error(String),
}

pub type VideoSink = async_channel::Sender<image::RgbaImage>;

const SHM_SLOTS: u32 = 3;
const SHM_SLOT_HEADER_BYTES: u64 = 64;
const SHM_SLOT_TRAILER_BYTES: u64 = 8;
const MAX_SUBTITLE_BYTES: u64 = 16 * 1024 * 1024;
const QUIT_WAIT_TIMEOUT: Duration = Duration::from_millis(250);
const QUIT_POLL_INTERVAL: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameProtocol {
    PipeLf2,
    ShmLf3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ShmFrameDesc {
    slot: u32,
    width: u32,
    height: u32,
    offset: u64,
    seq: u32,
}

fn valid_dimensions(width: u32, height: u32) -> bool {
    (1..=8192).contains(&width)
        && (1..=8192).contains(&height)
        && u64::from(width) * u64::from(height) <= 8192 * 4320
}

fn create_shm_file() -> io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new()
        .prefix("lumenfin-shm-")
        .tempfile_in("/dev/shm")
        .or_else(|_| tempfile::Builder::new().prefix("lumenfin-shm-").tempfile())
}

fn embedded_render_mode(shm: bool, hwdec: &str) -> String {
    if shm {
        if !hwdec.is_empty() && !hwdec.eq_ignore_ascii_case("software") && hwdec != "no" {
            "embedded (shm+hwdec)".into()
        } else {
            "embedded (shm)".into()
        }
    } else {
        "embedded (pipe)".into()
    }
}

fn native_render_mode(hwdec: &str) -> String {
    if !hwdec.is_empty() && !hwdec.eq_ignore_ascii_case("software") && hwdec != "no" {
        format!("embedded (wayland-egl+{hwdec})")
    } else {
        "embedded (wayland-egl)".into()
    }
}

fn force_shm_backend() -> bool {
    std::env::var("LUMENFIN_VIDEO_BACKEND")
        .ok()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("shm"))
}

fn read_frame_timed(output: &mut impl Read) -> io::Result<(image::RgbaImage, u64)> {
    let mut header = [0u8; 8];
    output.read_exact(&mut header)?;
    let width = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let height = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
    if !valid_dimensions(width, height) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let frame_bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|px| px.checked_mul(4))
        .ok_or(io::ErrorKind::InvalidData)?;
    let len = usize::try_from(frame_bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    let started = Instant::now();
    let mut pixels = Vec::with_capacity(len);
    if output.take(frame_bytes).read_to_end(&mut pixels)? != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let frame =
        image::RgbaImage::from_raw(width, height, pixels).ok_or(io::ErrorKind::InvalidData)?;
    let copy_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    Ok((frame, copy_us))
}

fn read_lf3_desc(output: &mut impl Read) -> io::Result<ShmFrameDesc> {
    let mut buf = [0u8; 24];
    output.read_exact(&mut buf)?;
    let slot = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let width = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let height = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
    let offset_lo = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]);
    let offset_hi = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
    let seq = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
    if slot >= SHM_SLOTS || !valid_dimensions(width, height) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let offset = (u64::from(offset_hi) << 32) | u64::from(offset_lo);
    Ok(ShmFrameDesc {
        slot,
        width,
        height,
        offset,
        seq,
    })
}

fn shm_done_stamp(seq: u32) -> u64 {
    u64::from(seq) * 2 + 2
}

fn shm_trailer_rel_offset(frame_bytes: u64) -> Option<u64> {
    SHM_SLOT_HEADER_BYTES
        .checked_add(frame_bytes)?
        .checked_add(7)
        .map(|n| n & !7)
}

fn read_u64_at(shm: &File, offset: u64) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    shm.read_exact_at(&mut buf, offset)?;
    Ok(u64::from_ne_bytes(buf))
}

fn read_lf3_frame(
    shm: &File,
    desc: &ShmFrameDesc,
    cached_shm_len: &mut u64,
) -> io::Result<Option<image::RgbaImage>> {
    if desc.slot >= SHM_SLOTS {
        return Ok(None);
    }
    let frame_bytes = u64::from(desc.width)
        .checked_mul(u64::from(desc.height))
        .and_then(|px| px.checked_mul(4))
        .ok_or(io::ErrorKind::InvalidData)?;
    let Some(pixel_offset) = desc.offset.checked_add(SHM_SLOT_HEADER_BYTES) else {
        return Ok(None);
    };
    let Some(trailer_rel) = shm_trailer_rel_offset(frame_bytes) else {
        return Ok(None);
    };
    let Some(trailer_offset) = desc.offset.checked_add(trailer_rel) else {
        return Ok(None);
    };
    let Some(end_offset) = trailer_offset.checked_add(SHM_SLOT_TRAILER_BYTES) else {
        return Ok(None);
    };
    if end_offset > *cached_shm_len {
        *cached_shm_len = shm.metadata()?.len();
        if end_offset > *cached_shm_len {
            return Ok(None);
        }
    }
    let expected = shm_done_stamp(desc.seq);
    match read_u64_at(shm, desc.offset) {
        Ok(stamp) if stamp == expected => {}
        Ok(_) => return Ok(None),
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            *cached_shm_len = shm.metadata()?.len();
            return Ok(None);
        }
        Err(err) => return Err(err),
    }
    let len = usize::try_from(frame_bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    let mut pixels = Vec::with_capacity(len);
    let mut reader = shm;
    reader.seek(SeekFrom::Start(pixel_offset))?;
    if reader.take(frame_bytes).read_to_end(&mut pixels)? != len {
        *cached_shm_len = shm.metadata()?.len();
        if end_offset > *cached_shm_len {
            return Ok(None);
        }
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let frame = image::RgbaImage::from_raw(desc.width, desc.height, pixels)
        .ok_or(io::ErrorKind::InvalidData)?;
    let post_after = match read_u64_at(shm, trailer_offset) {
        Ok(v) => v,
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            *cached_shm_len = shm.metadata()?.len();
            return Ok(None);
        }
        Err(err) => return Err(err),
    };
    let pre_after = match read_u64_at(shm, desc.offset) {
        Ok(v) => v,
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            *cached_shm_len = shm.metadata()?.len();
            return Ok(None);
        }
        Err(err) => return Err(err),
    };
    if post_after != expected || pre_after != expected {
        return Ok(None);
    }
    Ok(Some(frame))
}

fn negotiate_protocol(output: &mut impl Read, has_shm: bool) -> io::Result<FrameProtocol> {
    let mut header = [0u8; 4];
    output.read_exact(&mut header)?;
    match &header {
        b"LF3\n" if has_shm => Ok(FrameProtocol::ShmLf3),
        b"LF2\n" => Ok(FrameProtocol::PipeLf2),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn pump_frames(
    mut output: impl Read,
    protocol: FrameProtocol,
    shm: Option<&File>,
    tx: &VideoSink,
    counters: &PipeCounters,
) {
    match protocol {
        FrameProtocol::ShmLf3 => {
            let Some(shm_file) = shm else {
                return;
            };
            let mut cached_shm_len = 0u64;
            while !tx.is_closed() {
                let Ok(desc) = read_lf3_desc(&mut output) else {
                    break;
                };
                counters.received.fetch_add(1, Ordering::Relaxed);
                if tx.is_full() {
                    counters.drops.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                let started = Instant::now();
                let frame = match read_lf3_frame(shm_file, &desc, &mut cached_shm_len) {
                    Ok(Some(frame)) => frame,
                    Ok(None) => {
                        counters.drops.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    Err(_) => break,
                };
                let copy_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
                counters.record_copy_us(copy_us);
                if let Err(async_channel::TrySendError::Full(_)) = tx.try_send(frame) {
                    counters.drops.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        FrameProtocol::PipeLf2 => {
            while !tx.is_closed() {
                let Ok((frame, copy_us)) = read_frame_timed(&mut output) else {
                    break;
                };
                counters.record_copy_us(copy_us);
                counters.received.fetch_add(1, Ordering::Relaxed);
                if let Err(async_channel::TrySendError::Full(_)) = tx.try_send(frame) {
                    counters.drops.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

fn frames(
    mut output: std::process::ChildStdout,
    shm: Option<tempfile::NamedTempFile>,
    tx: VideoSink,
    counters: Arc<PipeCounters>,
) -> io::Result<std::thread::JoinHandle<()>> {
    let protocol = negotiate_protocol(&mut output, shm.is_some())?;
    counters
        .shm
        .store(protocol == FrameProtocol::ShmLf3, Ordering::Relaxed);
    let shm_file = match (protocol, shm) {
        (FrameProtocol::ShmLf3, Some(named)) => {
            let (file, path) = named.into_parts();
            drop(path);
            Some(file)
        }
        (_, named) => {
            drop(named);
            None
        }
    };
    Ok(std::thread::spawn(move || {
        pump_frames(output, protocol, shm_file.as_ref(), &tx, &counters);
    }))
}

#[cfg(test)]
pub fn play(
    stream: Stream,
    start: f64,
    config: PlaybackConfig,
    video: Option<VideoSink>,
    controls: Receiver<Control>,
    emit: impl FnMut(Event),
) {
    play_with_native(stream, start, config, video, None, controls, emit);
}

pub fn play_with_native(
    stream: Stream,
    start: f64,
    config: PlaybackConfig,
    video: Option<VideoSink>,
    native_target: Option<NativePlaybackTarget>,
    controls: Receiver<Control>,
    mut emit: impl FnMut(Event),
) {
    let outcome = run(
        &stream,
        start,
        &config,
        video,
        native_target,
        controls,
        &mut emit,
    )
    .unwrap_or_else(|e| {
        Event::Error(if e.kind() == io::ErrorKind::NotFound {
            "Install mpv to play this stream.".into()
        } else {
            "Could not start or control mpv.".into()
        })
    });
    emit(outcome);
}

fn resolve_custom_mpv_config_path(enabled: bool, candidate: Option<PathBuf>) -> Option<PathBuf> {
    if !enabled {
        return None;
    }
    candidate.filter(|path| {
        path.is_absolute()
            && std::fs::metadata(path).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o022 == 0
            })
    })
}

fn build_embedded_video_command(
    shm_path: Option<&Path>,
    hwdec_mode: HwdecMode,
    custom_config: Option<&Path>,
) -> io::Result<Command> {
    let helper = std::env::current_exe()?.with_file_name("lumenfin-video");
    let mut child = if helper.is_file() {
        Command::new(helper)
    } else {
        Command::new(env!("LUMENFIN_RENDERER"))
    };
    if let Some(shm) = shm_path {
        child.arg("--shm").arg(shm);
    }
    child.arg("--hwdec").arg(hwdec_mode.mpv_embedded_value());
    if let Some(config_path) = custom_config {
        child.arg("--config-file").arg(config_path);
    }
    if cfg!(test) {
        child.arg("--no-audio");
    }
    child.stdout(Stdio::piped());
    Ok(child)
}

fn build_external_mpv_command(hwdec_mode: HwdecMode, custom_config: Option<&Path>) -> Command {
    let mut child = Command::new("mpv");
    child.args(["--network-timeout=45", "--title=Lumenfin"]);
    child.arg(format!("--hwdec={}", hwdec_mode.mpv_external_value()));
    if let Some(path) = custom_config {
        let mut include_arg = OsString::from("--include=");
        include_arg.push(path.as_os_str());
        child.arg(include_arg);
    }
    child
        .args([
            "--no-terminal",
            "--no-config",
            "--no-load-scripts",
            "--idle=yes",
            "--input-ipc-client=fd://0",
            "--no-ytdl",
            "--no-autoload-files",
        ])
        .stdout(Stdio::null());
    if cfg!(test) {
        child.args(["--vo=null", "--ao=null"]);
    }
    child
}

fn run(
    stream: &Stream,
    start: f64,
    config: &PlaybackConfig,
    video: Option<VideoSink>,
    native_target: Option<NativePlaybackTarget>,
    controls: Receiver<Control>,
    emit: &mut impl FnMut(Event),
) -> io::Result<Event> {
    use reqwest::header::{HeaderName, HeaderValue};
    let Some(stream_url) = stream.direct_url() else {
        return Ok(Event::Error("Unsupported stream link.".into()));
    };
    if !matches!(stream_url.scheme(), "https" | "http" | "file") {
        return Ok(Event::Error("Unsupported stream link.".into()));
    }
    let mut headers = Vec::new();
    for (key, value) in &stream.headers {
        if key.parse::<HeaderName>().is_err() || value.parse::<HeaderValue>().is_err() {
            return Ok(Event::Error("Invalid stream headers.".into()));
        }
        headers.push(format!("{key}: {value}"));
    }
    let prefs = config.prefs.sanitized();
    let custom_config = resolve_custom_mpv_config_path(
        prefs.custom_mpv_config,
        config
            .custom_mpv_config_path
            .clone()
            .or_else(custom_mpv_config_path),
    );

    let (mut ipc, child_socket_raw) = UnixStream::pair()?;
    ipc.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut child_socket = Some(child_socket_raw);

    let mut native_handle = None;
    let mut active_slot = None;
    let mut child = None;
    let mut shm_file = None;

    if video.is_some()
        && !force_shm_backend()
        && let Some(target) = native_target
        && let Some(sock) = child_socket.take()
    {
        let on_ready = Arc::clone(&target.on_ready);
        match wayland_video::WaylandVideoHandle::start(
            target.wayland,
            target.geometry,
            OwnedFd::from(sock),
            prefs.hwdec_mode.mpv_external_value(),
            custom_config.as_deref(),
            cfg!(test),
            move || on_ready(),
        ) {
            Ok(handle) => {
                *target
                    .active_handle
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(handle.clone());
                active_slot = Some(target.active_handle);
                native_handle = Some(handle);
            }
            Err(_) => {
                let (new_ipc, new_child_socket) = UnixStream::pair()?;
                new_ipc.set_write_timeout(Some(Duration::from_secs(10)))?;
                ipc = new_ipc;
                child_socket = Some(new_child_socket);
            }
        }
    }

    if native_handle.is_none() {
        let mut command = if video.is_some() {
            shm_file = create_shm_file().ok();
            let cmd = build_embedded_video_command(
                shm_file.as_ref().map(|file| file.path()),
                prefs.hwdec_mode,
                custom_config.as_deref(),
            )?;
            if cfg!(test) {
                ipc.set_read_timeout(Some(Duration::from_secs(45)))?;
            }
            cmd
        } else {
            let cmd = build_external_mpv_command(prefs.hwdec_mode, custom_config.as_deref());
            if cfg!(test) {
                ipc.set_read_timeout(Some(Duration::from_secs(5)))?;
            }
            cmd
        };
        let sock = child_socket.ok_or(io::ErrorKind::BrokenPipe)?;
        child = Some(
            command
                .stdin(Stdio::from(OwnedFd::from(sock)))
                .stderr(Stdio::null())
                .spawn()?,
        );
    }

    let ipc_reader = ipc.try_clone()?;
    let ipc_writer = Arc::new(Mutex::new(ipc));
    let session_done = Arc::new(AtomicBool::new(false));
    let mut sub_temp_dir = None;
    let embedded = video.is_some();
    let counters = Arc::new(PipeCounters::default());
    let mut reader_thread = None;
    let outcome = (|| {
        if native_handle.is_none()
            && let Some(sink) = video
        {
            let child_proc = child.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
            reader_thread = Some(frames(
                child_proc.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?,
                shm_file.take(),
                sink,
                counters.clone(),
            )?);
        }
        session(
            SessionRuntime {
                ipc_reader,
                ipc_writer: Arc::clone(&ipc_writer),
                session_done: Arc::clone(&session_done),
                controls,
                embedded,
                counters,
                native_handle: native_handle.clone(),
            },
            &mut sub_temp_dir,
            stream,
            start,
            config,
            headers,
            emit,
        )
    })();
    session_done.store(true, Ordering::Release);
    if let Some(slot) = active_slot {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    if let Some(handle) = native_handle {
        let _ = send(&ipc_writer, json!(["quit"]), None);
        handle.shutdown();
        if let Ok(guard) = ipc_writer.lock() {
            let _ = guard.shutdown(std::net::Shutdown::Both);
        }
    } else if let Some(mut proc_child) = child {
        let _ = shutdown_child(&mut proc_child, &ipc_writer);
    }
    drop(sub_temp_dir);
    if let Some(handle) = reader_thread {
        let _ = handle.join();
    }
    outcome
}

fn subtitle_extension(url: &url::Url) -> &str {
    url.path_segments()
        .and_then(|mut segments| segments.next_back())
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, ext)| ext)
        .filter(|ext| {
            (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .unwrap_or("srt")
}

fn plan_external_subtitles(
    stream: &Stream,
    primary_lang: &str,
    secondary_lang: &str,
) -> Vec<(url::Url, &'static str, String)> {
    let primary_lang = primary_lang.trim();
    let has_primary_sub = !primary_lang.is_empty()
        && stream.subtitles.iter().any(|s| {
            matches!(s.url.scheme(), "http" | "https") && primary_lang.eq_ignore_ascii_case(&s.lang)
        });
    let mut preferred = false;
    let mut planned = Vec::new();
    for subtitle in &stream.subtitles {
        if !matches!(subtitle.url.scheme(), "http" | "https") {
            continue;
        }
        let matches_pref = if !primary_lang.is_empty() && has_primary_sub {
            primary_lang.eq_ignore_ascii_case(&subtitle.lang)
        } else if !secondary_lang.is_empty() {
            secondary_lang.eq_ignore_ascii_case(&subtitle.lang)
        } else {
            primary_lang.is_empty()
        };
        let mode = if !preferred && matches_pref {
            preferred = true;
            "select"
        } else {
            "auto"
        };
        planned.push((subtitle.url.clone(), mode, subtitle.lang.clone()));
    }
    planned
}

fn subtitle_http_client() -> Option<reqwest::blocking::Client> {
    static CLIENT: OnceLock<Option<reqwest::blocking::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| crate::http::external(Duration::from_secs(15)).ok())
        .clone()
}

fn spawn_headerless_subtitle_loader(
    mut planned: Vec<(url::Url, &'static str, String)>,
    ipc_writer: Arc<Mutex<UnixStream>>,
    session_done: Arc<AtomicBool>,
) -> Option<Arc<tempfile::TempDir>> {
    if planned.is_empty() {
        return None;
    }
    planned.sort_by_key(|(_, mode, _)| if *mode == "select" { 0u8 } else { 1u8 });
    let temp_dir = Arc::new(
        tempfile::Builder::new()
            .prefix("lumenfin-subs-")
            .tempdir()
            .ok()?,
    );
    let worker_dir = Arc::clone(&temp_dir);
    std::thread::spawn(move || {
        let Some(client) = subtitle_http_client() else {
            return;
        };
        for (idx, (url, mode, lang)) in planned.into_iter().enumerate() {
            if session_done.load(Ordering::Acquire) {
                break;
            }
            let Ok(resp) = client.get(url.as_str()).send() else {
                continue;
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(body) = crate::http::read_bounded_bytes(resp, MAX_SUBTITLE_BYTES) else {
                continue;
            };
            if body.is_empty() {
                continue;
            }
            if session_done.load(Ordering::Acquire) {
                break;
            }
            let ext = subtitle_extension(&url);
            let file_path = worker_dir.path().join(format!("sub-{idx}.{ext}"));
            if std::fs::write(&file_path, &body).is_err() {
                continue;
            }
            let Some(path_str) = file_path.to_str() else {
                continue;
            };
            if send(
                &ipc_writer,
                json!(["sub-add", path_str, mode, lang, lang]),
                None,
            )
            .is_err()
            {
                break;
            }
        }
    });
    Some(temp_dir)
}

const STATS_TELEMETRY_PROPS: [(u64, &str); 5] = [
    (13, "estimated-vf-fps"),
    (19, "avsync"),
    (20, "demuxer-cache-duration"),
    (21, "video-bitrate"),
    (22, "audio-bitrate"),
];

fn write_command(
    ipc: &mut impl Write,
    command: serde_json::Value,
    request_id: Option<u64>,
) -> io::Result<()> {
    match request_id {
        Some(id) => writeln!(ipc, "{}", json!({"command": command, "request_id": id})),
        None => writeln!(ipc, "{}", json!({"command": command})),
    }
}

fn send_stats_telemetry(ipc: &Mutex<UnixStream>, enabled: bool) -> io::Result<()> {
    let mut guard = ipc.lock().unwrap_or_else(|e| e.into_inner());
    let mut writer = BufWriter::new(&mut *guard);
    for (id, prop) in STATS_TELEMETRY_PROPS {
        let cmd = if enabled {
            json!(["observe_property", id, prop])
        } else {
            json!(["unobserve_property", id])
        };
        write_command(&mut writer, cmd, None)?;
    }
    writer.flush()
}

#[derive(Deserialize)]
#[serde(untagged)]
enum IpcData<'a> {
    Bool(bool),
    Int(i64),
    Float(f64),
    #[serde(borrow)]
    Str(Cow<'a, str>),
    List(Vec<serde_json::Value>),
    Other(serde::de::IgnoredAny),
}

impl<'a> IpcData<'a> {
    fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::Float(v) => Some(v),
            Self::Int(v) => Some(v as f64),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match *self {
            Self::Int(v) => u64::try_from(v).ok(),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match *self {
            Self::Bool(v) => Some(v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_ref()),
            _ => None,
        }
    }

    fn into_tracks(self) -> Option<Vec<Track>> {
        match self {
            Self::List(list) => Some(
                list.into_iter()
                    .filter_map(|v| {
                        let obj = v.as_object()?;
                        let kind = obj.get("type")?.as_str()?;
                        if kind != "audio" && kind != "sub" {
                            return None;
                        }
                        let id = obj.get("id")?.as_i64()?;
                        let title = obj
                            .get("title")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let lang = obj
                            .get("lang")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let selected = obj
                            .get("selected")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        Some(Track {
                            id,
                            kind: kind.to_owned(),
                            title,
                            lang,
                            selected,
                        })
                    })
                    .collect(),
            ),
            _ => None,
        }
    }

    fn into_chapters(self) -> Option<Vec<crate::skip_segments::MediaChapter>> {
        match self {
            Self::List(list) => Some(
                list.into_iter()
                    .filter_map(|v| {
                        let obj = v.as_object()?;
                        let start = obj.get("time")?.as_f64()?;
                        if !start.is_finite() || start < 0.0 {
                            return None;
                        }
                        let title = obj
                            .get("title")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        Some(crate::skip_segments::MediaChapter {
                            start,
                            end: 0.0,
                            title,
                        })
                    })
                    .collect(),
            ),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct IpcMessage<'a> {
    request_id: Option<u64>,
    #[serde(borrow)]
    error: Option<Cow<'a, str>>,
    #[serde(borrow)]
    event: Option<Cow<'a, str>>,
    #[serde(borrow)]
    name: Option<Cow<'a, str>>,
    #[serde(borrow)]
    reason: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    data: Option<IpcData<'a>>,
}

fn send(
    ipc: &Mutex<UnixStream>,
    command: serde_json::Value,
    request_id: Option<u64>,
) -> io::Result<()> {
    let mut guard = ipc.lock().unwrap_or_else(|e| e.into_inner());
    write_command(&mut *guard, command, request_id)
}

fn shutdown_child(
    child: &mut std::process::Child,
    ipc_writer: &Mutex<UnixStream>,
) -> Option<std::process::ExitStatus> {
    let status = match child.try_wait() {
        Ok(Some(status)) => Some(status),
        _ => {
            let _ = send(ipc_writer, json!(["quit"]), None);
            let deadline = Instant::now() + QUIT_WAIT_TIMEOUT;
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) => {
                        if Instant::now() >= deadline {
                            let _ = child.kill();
                            break child.wait().ok();
                        }
                        std::thread::sleep(QUIT_POLL_INTERVAL);
                    }
                    Err(_) => {
                        let _ = child.kill();
                        break child.wait().ok();
                    }
                }
            }
        }
    };
    if let Ok(guard) = ipc_writer.lock() {
        let _ = guard.shutdown(std::net::Shutdown::Both);
    }
    status
}

struct SessionRuntime {
    ipc_reader: UnixStream,
    ipc_writer: Arc<Mutex<UnixStream>>,
    session_done: Arc<AtomicBool>,
    controls: Receiver<Control>,
    embedded: bool,
    counters: Arc<PipeCounters>,
    native_handle: Option<wayland_video::WaylandVideoHandle>,
}

fn session(
    runtime: SessionRuntime,
    sub_temp_dir: &mut Option<Arc<tempfile::TempDir>>,
    stream: &Stream,
    start: f64,
    config: &PlaybackConfig,
    headers: Vec<String>,
    emit: &mut impl FnMut(Event),
) -> io::Result<Event> {
    let SessionRuntime {
        ipc_reader,
        ipc_writer,
        session_done,
        controls,
        embedded,
        counters,
        native_handle,
    } = runtime;
    let Some(stream_url) = stream.direct_url() else {
        return Ok(Event::Error("Unsupported stream link.".into()));
    };
    if !headers.is_empty() && !stream.subtitles.is_empty() {
        let _ = subtitle_http_client();
    }
    let mut next_request_id = 1u64;
    {
        let mut guard = ipc_writer.lock().unwrap_or_else(|e| e.into_inner());
        let mut writer = BufWriter::new(&mut *guard);
        let mut send_startup = |command: serde_json::Value| -> io::Result<()> {
            let id = next_request_id;
            next_request_id += 1;
            write_command(&mut writer, command, Some(id))
        };
        if !headers.is_empty() {
            send_startup(json!(["set_property", "http-header-fields", &headers]))?;
        }
        if start.is_finite() && start > 0.0 {
            send_startup(json!(["set_property", "start", start.to_string()]))?;
        }
        for cmd in config.startup_commands() {
            send_startup(cmd)?;
        }
        for (id, prop) in [
            (1, "duration"),
            (2, "time-pos"),
            (3, "pause"),
            (4, "volume"),
            (5, "mute"),
            (6, "speed"),
            (7, "sub-delay"),
            (8, "sub-scale"),
            (9, "track-list"),
            (10, "dwidth"),
            (11, "dheight"),
            (12, "container-fps"),
            (14, "video-codec"),
            (15, "hwdec-current"),
            (16, "video-params/pixelformat"),
            (17, "frame-drop-count"),
            (18, "decoder-frame-drop-count"),
            (23, "chapter-list"),
        ] {
            send_startup(json!(["observe_property", id, prop]))?;
        }
        send_startup(json!(["loadfile", stream_url.as_str()]))?;
        writer.flush()?;
    }
    let startup_max_request_id = next_request_id - 1;

    let prefs = config.prefs.sanitized();
    let mut duration = 0.;
    let mut last = None;
    let mut state = PlaybackState {
        volume: prefs.volume,
        speed: prefs.playback_speed,
        sub_scale: prefs.mpv_sub_scale(),
        ..Default::default()
    };
    let control_ipc = Arc::clone(&ipc_writer);
    let control_done = Arc::clone(&session_done);
    std::thread::spawn(move || {
        while let Ok(command) = controls.recv() {
            if control_done.load(Ordering::Acquire) {
                break;
            }
            if let Control::SetStatsTelemetry(enabled) = command {
                if send_stats_telemetry(&control_ipc, enabled).is_err() {
                    break;
                }
                continue;
            }
            let payload = command.command();
            if send(&control_ipc, payload, None).is_err() {
                break;
            }
        }
    });

    let mut last_shm = counters.shm.load(Ordering::Relaxed);
    let mut stats = PlayerStats {
        render_mode: if native_handle.is_some() {
            native_render_mode("")
        } else if embedded {
            embedded_render_mode(last_shm, "")
        } else {
            "External mpv".into()
        },
        ..Default::default()
    };
    let mut loaded = false;
    let mut playing = false;
    let mut reader = BufReader::new(ipc_reader);
    let mut line = String::with_capacity(512);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let msg: IpcMessage<'_> = serde_json::from_str(&line)?;
        let is_startup_reply = msg
            .request_id
            .is_some_and(|id| (1..=startup_max_request_id).contains(&id));
        if !loaded && is_startup_reply && msg.error.as_deref().is_some_and(|e| e != "success") {
            return Ok(Event::Error("mpv rejected the stream settings.".into()));
        }
        match msg.event.as_deref() {
            Some("file-loaded") => {
                if !loaded {
                    loaded = true;
                    let planned = plan_external_subtitles(
                        stream,
                        &config.language,
                        &prefs.secondary_sub_language,
                    );
                    if !planned.is_empty() {
                        if headers.is_empty() {
                            let mut guard = ipc_writer.lock().unwrap_or_else(|e| e.into_inner());
                            let mut writer = BufWriter::new(&mut *guard);
                            for (url, mode, lang) in planned {
                                write_command(
                                    &mut writer,
                                    json!(["sub-add", url.as_str(), mode, lang, lang]),
                                    None,
                                )?;
                            }
                            writer.flush()?;
                        } else {
                            *sub_temp_dir = spawn_headerless_subtitle_loader(
                                planned,
                                Arc::clone(&ipc_writer),
                                Arc::clone(&session_done),
                            );
                        }
                    }
                }
                emit(Event::State(state.clone()));
            }
            Some("playback-restart") => playing = true,
            Some("property-change") => {
                let mut state_changed = false;
                match msg.name.as_deref() {
                    Some("duration") => {
                        if let Some(value) = msg
                            .data
                            .as_ref()
                            .and_then(IpcData::as_f64)
                            .filter(|n| *n >= 0.)
                        {
                            duration = value;
                        }
                    }
                    Some("time-pos") => {
                        if let Some(value) = msg
                            .data
                            .as_ref()
                            .and_then(IpcData::as_f64)
                            .filter(|n| *n >= 0.)
                            && playing
                            && last.is_none_or(|prev: f64| (value - prev).abs() >= 0.5)
                        {
                            emit(Event::Progress(value, duration));
                            last = Some(value);
                            stats.pipe_received = counters.received.load(Ordering::Relaxed);
                            stats.pipe_drops = counters.drops.load(Ordering::Relaxed);
                            stats.pipe_copy_us = counters.copy_us.load(Ordering::Relaxed);
                            if embedded && native_handle.is_none() {
                                let shm_now = counters.shm.load(Ordering::Relaxed);
                                if shm_now != last_shm {
                                    last_shm = shm_now;
                                    stats.render_mode = embedded_render_mode(shm_now, &stats.hwdec);
                                }
                            }
                            emit(Event::Stats(stats.clone()));
                        }
                    }
                    Some("pause") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_bool) {
                            state.paused = v;
                            state_changed = true;
                            if let Some(handle) = &native_handle {
                                handle.reset_telemetry_gap();
                            }
                        }
                    }
                    Some("volume") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            state.volume = v;
                            state_changed = true;
                        }
                    }
                    Some("mute") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_bool) {
                            state.muted = v;
                            state_changed = true;
                        }
                    }
                    Some("speed") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            state.speed = v;
                            state_changed = true;
                            if let Some(handle) = &native_handle {
                                handle.set_target_fps(stats.container_fps * state.speed);
                            }
                        }
                    }
                    Some("sub-delay") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            state.sub_delay = v;
                            state_changed = true;
                        }
                    }
                    Some("sub-scale") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            state.sub_scale = v;
                            state_changed = true;
                        }
                    }
                    Some("track-list") => {
                        if let Some(tracks) = msg.data.and_then(IpcData::into_tracks) {
                            state.tracks = tracks;
                            state_changed = true;
                        }
                    }
                    Some("chapter-list") => {
                        if let Some(chapters) = msg.data.and_then(IpcData::into_chapters) {
                            state.chapters = chapters;
                            state_changed = true;
                        }
                    }
                    Some("dwidth") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_u64) {
                            stats.width = u32::try_from(v).unwrap_or(0);
                        }
                    }
                    Some("dheight") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_u64) {
                            stats.height = u32::try_from(v).unwrap_or(0);
                        }
                    }
                    Some("container-fps") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            stats.container_fps = v;
                            if let Some(handle) = &native_handle {
                                handle.set_target_fps(stats.container_fps * state.speed);
                            }
                        }
                    }
                    Some("estimated-vf-fps") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            stats.vf_fps = v;
                        }
                    }
                    Some("video-codec") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_str) {
                            stats.codec = v.to_owned();
                        }
                    }
                    Some("hwdec-current") => {
                        let next_hwdec = msg
                            .data
                            .as_ref()
                            .and_then(IpcData::as_str)
                            .filter(|s| !s.is_empty() && *s != "no")
                            .unwrap_or("software");
                        if stats.hwdec != next_hwdec {
                            stats.hwdec = next_hwdec.to_owned();
                            if native_handle.is_some() {
                                stats.render_mode = native_render_mode(&stats.hwdec);
                            } else if embedded {
                                last_shm = counters.shm.load(Ordering::Relaxed);
                                stats.render_mode = embedded_render_mode(last_shm, &stats.hwdec);
                            }
                        }
                    }
                    Some("video-params/pixelformat") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_str) {
                            stats.pixel_format = v.to_owned();
                        }
                    }
                    Some("frame-drop-count") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_u64) {
                            stats.mpv_vo_drops = v;
                        }
                    }
                    Some("decoder-frame-drop-count") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_u64) {
                            stats.mpv_decoder_drops = v;
                        }
                    }
                    Some("avsync") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            stats.avsync_ms = v * 1000.0;
                        }
                    }
                    Some("demuxer-cache-duration") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            stats.cache_secs = v;
                        }
                    }
                    Some("video-bitrate") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            stats.video_bitrate_kbps = v / 1000.0;
                        }
                    }
                    Some("audio-bitrate") => {
                        if let Some(v) = msg.data.as_ref().and_then(IpcData::as_f64) {
                            stats.audio_bitrate_kbps = v / 1000.0;
                        }
                    }
                    _ => {}
                }
                if state_changed && loaded {
                    emit(Event::State(state.clone()));
                }
            }
            Some("end-file") => match msg.reason.as_deref() {
                Some("eof") if loaded => return Ok(Event::Ended),
                Some("redirect") => continue,
                Some("stop" | "quit") => return Ok(Event::Stopped),
                _ => {
                    return Ok(Event::Error(
                        "Playback failed. Try a different stream.".into(),
                    ));
                }
            },
            Some("shutdown") => return Ok(Event::Stopped),
            _ => {}
        }
    }
    Ok(Event::Error("The player closed unexpectedly.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};
    use url::Url;

    #[test]
    fn embedded_native_dimensions() {
        for (width, height) in [(1920, 1080), (3840, 2160), (360, 640)] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("native.mp4");
            assert!(
                Command::new("ffmpeg")
                    .args([
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        &format!("testsrc2=size={width}x{height}:rate=5"),
                        "-frames:v",
                        "5",
                        "-c:v",
                        "libx264",
                        "-preset",
                        "ultrafast"
                    ])
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            );
            let stream = Stream {
                binge_group: None,
                name: "clip".into(),
                description: String::new(),
                label: "clip".into(),
                source: crate::addon::StreamSource::Direct(Url::from_file_path(path).unwrap()),
                informational: false,
                headers: Default::default(),
                subtitles: vec![],
            };
            let (tx, rx) = async_channel::bounded(1);
            let mut last = None;
            play(
                stream,
                0.,
                PlaybackConfig::default(),
                Some(tx),
                std::sync::mpsc::channel().1,
                |e| last = Some(e),
            );
            assert_eq!(last, Some(Event::Ended));
            let frame = rx.recv_blocking().unwrap();
            assert_eq!(frame.dimensions(), (width, height));
            assert!(frame.pixels().all(|p| p[3] == 255));
            assert!(frame.pixels().any(|p| p[2] > 190));
        }
    }

    #[test]
    fn embedded_frames_follow_the_viewport_without_upscaling() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("resize.y4m");
        let mut video = b"YUV4MPEG2 W160 H120 F10:1 Ip A1:1 C420jpeg\n".to_vec();
        for _ in 0..15 {
            video.extend_from_slice(b"FRAME\n");
            video.extend_from_slice(&[128; 160 * 120 * 3 / 2]);
        }
        std::fs::write(&path, video).unwrap();
        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let (tx, rx) = async_channel::bounded::<image::RgbaImage>(1);
        let (control, commands) = std::sync::mpsc::channel();
        let reader = thread::spawn(move || {
            for (width, height, expected) in [
                (80, 100, (80, 60)),
                (160, 48, (64, 48)),
                (320, 240, (160, 120)),
            ] {
                control.send(Control::VideoViewport(width, height)).unwrap();
                let mut seen = Vec::new();
                while let Ok(frame) = rx.recv_blocking() {
                    seen.push(frame.dimensions());
                    if frame.dimensions() == expected {
                        break;
                    }
                }
                assert_eq!(seen.last(), Some(&expected), "received {seen:?}");
            }
            while rx.recv_blocking().is_ok() {}
        });
        let mut last = None;
        play(
            stream,
            0.,
            PlaybackConfig::default(),
            Some(tx),
            commands,
            |e| last = Some(e),
        );
        reader.join().unwrap();
        assert_eq!(last, Some(Event::Ended));
    }

    #[test]
    fn rejects_untrusted_headers_before_launch() {
        let stream = Stream {
            binge_group: None,
            name: "fixture".into(),
            description: String::new(),
            label: "fixture".into(),
            source: crate::addon::StreamSource::Direct(
                Url::parse("https://example.com/?secret=1").unwrap(),
            ),
            informational: false,
            headers: [("X-Test".into(), "abc\r\nSecond: def".into())].into(),
            subtitles: vec![],
        };
        let mut events = vec![];
        play(
            stream,
            0.0,
            PlaybackConfig::default(),
            None,
            std::sync::mpsc::channel().1,
            |e| events.push(e),
        );
        assert_eq!(events, [Event::Error("Invalid stream headers.".into())]);
    }

    #[test]
    fn stops_a_local_file_from_gpui() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local file.wav");
        let mut wav=b"RIFF\xa4\x3e\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x80\x3e\0\0".to_vec();
        wav.resize(16044, 128);
        std::fs::write(&path, wav).unwrap();
        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sent = false;
        let mut events = vec![];
        play(stream, 0., PlaybackConfig::default(), None, rx, |e| {
            if matches!(e, Event::Progress(..)) && !sent {
                tx.send(Control::Stop).unwrap();
                sent = true;
            }
            events.push(e);
        });
        assert!(sent, "{events:?}");
        assert_eq!(events.last(), Some(&Event::Stopped), "{events:?}");
    }
    #[test]
    fn plays_http_with_headers_and_reports_progress() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!(
            "http://{}/test.wav?private=1",
            server.local_addr().unwrap()
        ))
        .unwrap();
        let response = thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let request = BufReader::new(&socket)
                .lines()
                .map_while(Result::ok)
                .take_while(|s| !s.is_empty())
                .collect::<Vec<_>>();
            assert_eq!(request[0], "GET /test.wav?private=1 HTTP/1.1");
            assert!(
                request
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("X-Test: abc,def"))
            );
            let mut wav=b"RIFF\xa4\x3e\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x80\x3e\0\0".to_vec();
            wav.resize(16044, 128);
            write!(socket,"HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",wav.len()).unwrap();
            socket.write_all(&wav).unwrap();
        });
        let stream = Stream {
            binge_group: None,
            name: "fixture".into(),
            description: String::new(),
            label: "fixture".into(),
            source: crate::addon::StreamSource::Direct(url),
            informational: false,
            headers: [("X-Test".into(), "abc,def".into())].into(),
            subtitles: vec![],
        };
        let config = PlaybackConfig {
            language: "eng".into(),
            prefs: PlayerPrefs {
                secondary_sub_language: "spa".into(),
                secondary_audio_language: "jpn".into(),
                sub_size_pct: 125,
                sub_offset_pct: 15,
                sub_color: "#F6C700".into(),
                sub_bg_color: "#000000B3".into(),
                sub_outline_color: "#000000".into(),
                sub_bold: true,
                ass_styling: false,
                playback_speed: 1.0,
                volume: 80.0,
                next_video_countdown_secs: 10,
                audio_leveler: AudioLeveler::Off,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut events = vec![];
        play(
            stream,
            0.25,
            config,
            None,
            std::sync::mpsc::channel().1,
            |e| events.push(e),
        );
        assert_eq!(events.last(), Some(&Event::Ended), "{events:?}");
        response.join().unwrap();
        let first_progress = events.iter().find(|e| matches!(e, Event::Progress(..)));
        assert!(
            matches!(first_progress, Some(Event::Progress(t, _)) if *t >= 0.2),
            "{events:?}"
        );
        assert!(
            matches!(events.first(), Some(Event::State(_))),
            "{events:?}"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e,Event::Progress(t,d) if *t>0.7 && *d>1.9)),
            "{events:?}"
        );
    }

    #[test]
    fn startup_and_control_commands_serialize_for_mpv() {
        let cfg = PlaybackConfig {
            language: "eng".into(),
            prefs: PlayerPrefs {
                secondary_sub_language: "spa".into(),
                secondary_audio_language: "jpn".into(),
                sub_size_pct: 150,
                sub_offset_pct: 20,
                sub_color: "#F6C700".into(),
                sub_bg_color: "#000000B3".into(),
                sub_outline_color: "#00000000".into(),
                sub_bold: true,
                ass_styling: false,
                playback_speed: 1.25,
                volume: 42.0,
                next_video_countdown_secs: 15,
                audio_leveler: AudioLeveler::Medium,
                audio_channels: AudioChannels::Surround51,
                ..Default::default()
            },
            ..Default::default()
        };
        let cmds = cfg.startup_commands();
        assert!(cmds.contains(&json!(["set_property", "slang", ["eng", "spa"]])));
        assert!(cmds.contains(&json!(["set_property", "alang", ["eng", "jpn"]])));
        assert!(cmds.contains(&json!(["set_property", "sub-scale", 1.5])));
        assert!(cmds.contains(&json!(["set_property", "sub-pos", 80])));
        assert!(cmds.contains(&json!(["set_property", "sub-color", "#F6C700"])));
        assert!(cmds.contains(&json!(["set_property", "sub-back-color", "#B3000000"])));
        assert!(cmds.contains(&json!(["set_property", "sub-border-color", "#00000000"])));
        assert!(cmds.contains(&json!(["set_property", "sub-bold", true])));
        assert!(cmds.contains(&json!(["set_property", "sub-ass-override", "force"])));
        assert!(cmds.contains(&json!(["set_property", "speed", 1.25])));
        assert!(cmds.contains(&json!(["set_property", "volume", 42.0])));
        assert!(cmds.contains(&json!([
            "set_property",
            "af",
            AudioLeveler::Medium.mpv_af()
        ])));
        assert!(cmds.contains(&json!(["set_property", "audio-channels", "5.1"])));

        let default_cmds = PlaybackConfig::default().startup_commands();
        assert!(default_cmds.contains(&json!(["set_property", "af", ""])));
        assert!(default_cmds.contains(&json!(["set_property", "volume", 100.0])));
        assert!(default_cmds.contains(&json!(["set_property", "audio-channels", "auto-safe"])));

        let custom_defaults_cmds = PlaybackConfig {
            prefs: PlayerPrefs {
                custom_mpv_config: true,
                ..Default::default()
            },
            ..Default::default()
        }
        .startup_commands();
        assert!(
            !custom_defaults_cmds.iter().any(|cmd| cmd[1] == "af"),
            "custom_mpv_config with AudioLeveler::Off must not clobber mpv.conf af: {custom_defaults_cmds:?}"
        );
        assert!(
            !custom_defaults_cmds
                .iter()
                .any(|cmd| cmd[1] == "audio-channels"),
            "custom_mpv_config with AudioChannels::Auto must not clobber mpv.conf audio-channels: {custom_defaults_cmds:?}"
        );

        let custom_explicit_cmds = PlaybackConfig {
            prefs: PlayerPrefs {
                custom_mpv_config: true,
                audio_leveler: AudioLeveler::Light,
                audio_channels: AudioChannels::Stereo,
                ..Default::default()
            },
            ..Default::default()
        }
        .startup_commands();
        assert!(custom_explicit_cmds.contains(&json!([
            "set_property",
            "af",
            AudioLeveler::Light.mpv_af()
        ])));
        assert!(custom_explicit_cmds.contains(&json!([
            "set_property",
            "audio-channels",
            "stereo"
        ])));

        assert_eq!(
            Control::SetPause(true).command(),
            json!(["set_property", "pause", true])
        );
        assert_eq!(
            Control::SetPause(false).command(),
            json!(["set_property", "pause", false])
        );

        assert_eq!(
            Control::SetVolume(200.0).command(),
            json!(["set_property", "volume", 130.0])
        );
        assert_eq!(
            Control::SetVolume(-5.0).command(),
            json!(["set_property", "volume", 0.0])
        );
        assert_eq!(
            Control::SetVolume(f64::NAN).command(),
            json!(["set_property", "volume", 100.0])
        );
        assert_eq!(
            Control::SetMute(true).command(),
            json!(["set_property", "mute", true])
        );
        assert_eq!(
            Control::SetMute(false).command(),
            json!(["set_property", "mute", false])
        );
        assert_eq!(
            Control::SetSpeed(0.05).command(),
            json!(["set_property", "speed", 0.25])
        );
        assert_eq!(
            Control::SetSpeed(4.0).command(),
            json!(["set_property", "speed", 2.5])
        );
        assert_eq!(
            Control::SetSpeed(f64::NAN).command(),
            json!(["set_property", "speed", 1.0])
        );

        assert_eq!(
            Control::SeekRelative(-15.0).command(),
            json!(["seek", -15.0, "relative+exact"])
        );
        assert_eq!(
            Control::SetSubScale(1.25).command(),
            json!(["set_property", "sub-scale", 1.25])
        );
        assert_eq!(
            Control::SetSubScale(2.5).command(),
            json!(["set_property", "sub-scale", crate::store::SUB_SIZE_MAX as f64 / 100.0])
        );
        assert_eq!(
            Control::SetSubScale(0.1).command(),
            json!(["set_property", "sub-scale", crate::store::SUB_SIZE_MIN as f64 / 100.0])
        );
        assert_eq!(
            Control::SetSubScale(f64::NAN).command(),
            json!(["set_property", "sub-scale", crate::store::SUB_SIZE_DEFAULT as f64 / 100.0])
        );
        let external_cmd = build_external_mpv_command(HwdecMode::Auto, None);
        let no_config_count = external_cmd
            .get_args()
            .filter(|arg| *arg == "--no-config")
            .count();
        assert_eq!(no_config_count, 1);
        assert_eq!(
            Control::SetSubPos(85).command(),
            json!(["set_property", "sub-pos", 85])
        );
        assert_eq!(
            Control::SetSubColor("#5CE1E6".into()).command(),
            json!(["set_property", "sub-color", "#5CE1E6"])
        );
        assert_eq!(
            Control::SetSubBackColor("#151515CC".into()).command(),
            json!(["set_property", "sub-back-color", "#CC151515"])
        );
        assert_eq!(
            Control::SetSubBorderColor("#222222".into()).command(),
            json!(["set_property", "sub-border-color", "#222222"])
        );
        assert_eq!(
            Control::SetSubBold(true).command(),
            json!(["set_property", "sub-bold", true])
        );
        assert_eq!(
            Control::SetSubAssOverride(true).command(),
            json!(["set_property", "sub-ass-override", "no"])
        );
        assert_eq!(
            Control::SetSubAssOverride(false).command(),
            json!(["set_property", "sub-ass-override", "force"])
        );
        assert_eq!(
            Control::SetAudioLeveler(AudioLeveler::Off).command(),
            json!(["set_property", "af", ""])
        );
        assert_eq!(
            Control::SetAudioLeveler(AudioLeveler::Light).command(),
            json!(["set_property", "af", AudioLeveler::Light.mpv_af()])
        );
        assert_eq!(
            Control::SetAudioLeveler(AudioLeveler::Strong).command(),
            json!(["set_property", "af", AudioLeveler::Strong.mpv_af()])
        );
        assert_eq!(
            Control::SetAudioChannels(AudioChannels::Auto).command(),
            json!(["set_property", "audio-channels", "auto-safe"])
        );
        assert_eq!(
            Control::SetAudioChannels(AudioChannels::Stereo).command(),
            json!(["set_property", "audio-channels", "stereo"])
        );
        assert_eq!(
            Control::SetAudioChannels(AudioChannels::Surround51).command(),
            json!(["set_property", "audio-channels", "5.1"])
        );
        assert_eq!(
            Control::SetAudioChannels(AudioChannels::Surround71).command(),
            json!(["set_property", "audio-channels", "7.1"])
        );
    }

    #[test]
    fn live_controls_update_running_mpv_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.wav");
        let mut wav = b"RIFF\xa4\x3e\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x80\x3e\0\0".to_vec();
        wav.resize(16044, 128);
        std::fs::write(&path, wav).unwrap();
        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sent = false;
        let mut saw_scale = false;
        let mut saw_speed = false;
        let mut stopped = false;
        let mut last = None;
        play(stream, 0., PlaybackConfig::default(), None, rx, |e| {
            match &e {
                Event::Progress(..) if !sent => {
                    sent = true;
                    tx.send(Control::SetSubScale(1.5)).unwrap();
                    tx.send(Control::SetSubPos(80)).unwrap();
                    tx.send(Control::SetSubColor("#F6C700".into())).unwrap();
                    tx.send(Control::SetSubBackColor("#000000B3".into()))
                        .unwrap();
                    tx.send(Control::SetSubBorderColor("#00000000".into()))
                        .unwrap();
                    tx.send(Control::SetSubBold(true)).unwrap();
                    tx.send(Control::SetSubAssOverride(false)).unwrap();
                    tx.send(Control::SetSpeed(1.5)).unwrap();
                }
                Event::State(state) => {
                    if (state.sub_scale - 1.5).abs() < 0.01 {
                        saw_scale = true;
                    }
                    if (state.speed - 1.5).abs() < 0.01 {
                        saw_speed = true;
                    }
                    if saw_scale && saw_speed && !stopped {
                        stopped = true;
                        let _ = tx.send(Control::Stop);
                    }
                }
                _ => {}
            }
            last = Some(e);
        });
        assert!(saw_scale, "mpv did not emit updated sub-scale");
        assert!(saw_speed, "mpv did not emit updated speed");
        assert!(
            matches!(last, Some(Event::Stopped | Event::Ended)),
            "{last:?}"
        );
    }

    #[test]
    fn saved_volume_applies_at_startup_and_persists_across_streams() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("volume.wav");
        let mut wav = b"RIFF\xa4\x3e\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x80\x3e\0\0".to_vec();
        wav.resize(16044, 128);
        std::fs::write(&path, wav).unwrap();
        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };

        let mut prefs = PlayerPrefs {
            volume: 35.0,
            ..Default::default()
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut first_volume = None;
        let mut sent_set = false;
        let mut saw_set = false;
        let mut sent_quieter = false;
        let mut saw_quieter = false;
        let mut stopped = false;
        let mut last = None;
        play(
            stream.clone(),
            0.,
            PlaybackConfig {
                language: String::new(),
                prefs: prefs.clone(),
                ..Default::default()
            },
            None,
            rx,
            |e| {
                if let Event::State(state) = &e {
                    if first_volume.is_none() {
                        first_volume = Some(state.volume);
                    }
                    assert!(
                        (state.volume - 100.0).abs() > 1.0,
                        "stream volume unexpectedly reset to 100%: {}",
                        state.volume
                    );
                    prefs.update_volume(state.volume);
                    if !sent_set && (state.volume - 35.0).abs() < 0.01 {
                        sent_set = true;
                        tx.send(Control::SetVolume(55.0)).unwrap();
                    } else if sent_set && !sent_quieter && (state.volume - 55.0).abs() < 0.01 {
                        saw_set = true;
                        sent_quieter = true;
                        tx.send(Control::Quieter).unwrap();
                    } else if sent_quieter && !stopped && (state.volume - 50.0).abs() < 0.01 {
                        saw_quieter = true;
                        stopped = true;
                        let _ = tx.send(Control::Stop);
                    }
                }
                last = Some(e);
            },
        );
        assert!(
            first_volume.is_some_and(|v| (v - 35.0).abs() < 0.01),
            "expected initial mpv volume 35.0, got {first_volume:?}"
        );
        assert!(saw_set, "mpv did not emit updated volume 55.0");
        assert!(saw_quieter, "mpv did not emit quieter volume 50.0");
        assert!((prefs.volume - 50.0).abs() < 0.01);
        assert!(
            matches!(last, Some(Event::Stopped | Event::Ended)),
            "{last:?}"
        );

        let (tx2, rx2) = std::sync::mpsc::channel();
        let mut second_volumes = Vec::new();
        let mut stopped2 = false;
        let mut last2 = None;
        play(
            stream,
            0.,
            PlaybackConfig {
                language: String::new(),
                prefs,
                ..Default::default()
            },
            None,
            rx2,
            |e| {
                if let Event::State(state) = &e {
                    second_volumes.push(state.volume);
                    if !stopped2 {
                        stopped2 = true;
                        let _ = tx2.send(Control::Stop);
                    }
                }
                last2 = Some(e);
            },
        );
        assert!(
            !second_volumes.is_empty(),
            "second stream did not emit playback state"
        );
        assert!(
            second_volumes.iter().all(|v| (*v - 50.0).abs() < 0.01),
            "expected second stream to start at 50.0, got {second_volumes:?}"
        );
        assert!(
            matches!(last2, Some(Event::Stopped | Event::Ended)),
            "{last2:?}"
        );
    }

    #[test]
    fn render_mode_labels_transport_and_hwdec() {
        assert_eq!(embedded_render_mode(true, ""), "embedded (shm)");
        assert_eq!(embedded_render_mode(true, "software"), "embedded (shm)");
        assert_eq!(embedded_render_mode(true, "no"), "embedded (shm)");
        assert_eq!(
            embedded_render_mode(true, "vaapi-copy"),
            "embedded (shm+hwdec)"
        );
        assert_eq!(embedded_render_mode(false, ""), "embedded (pipe)");
        assert_eq!(embedded_render_mode(false, "vaapi-copy"), "embedded (pipe)");
        assert_eq!(native_render_mode(""), "embedded (wayland-egl)");
        assert_eq!(native_render_mode("software"), "embedded (wayland-egl)");
        assert_eq!(native_render_mode("no"), "embedded (wayland-egl)");
        assert_eq!(native_render_mode("vaapi"), "embedded (wayland-egl+vaapi)");
    }

    #[test]
    fn lf2_frame_decode_reads_pixels() {
        let mut wire = Vec::new();
        wire.extend_from_slice(b"LF2\n");
        let w = 4u32;
        let h = 2u32;
        for seq in 0u8..2 {
            wire.extend_from_slice(&w.to_be_bytes());
            wire.extend_from_slice(&h.to_be_bytes());
            for px in 0..(w * h) {
                wire.extend_from_slice(&[seq * 50 + px as u8, 100, 200, 255]);
            }
        }
        let mut cursor = io::Cursor::new(wire);
        let protocol = negotiate_protocol(&mut cursor, false).unwrap();
        assert_eq!(protocol, FrameProtocol::PipeLf2);
        let (tx, rx) = async_channel::bounded(4);
        let counters = PipeCounters::default();
        pump_frames(&mut cursor, protocol, None, &tx, &counters);
        assert_eq!(counters.received.load(Ordering::Relaxed), 2);
        assert_eq!(counters.drops.load(Ordering::Relaxed), 0);
        let f0 = rx.recv_blocking().unwrap();
        let f1 = rx.recv_blocking().unwrap();
        assert_eq!(f0.dimensions(), (w, h));
        assert_eq!(f0.get_pixel(0, 0).0, [0, 100, 200, 255]);
        assert_eq!(f1.get_pixel(1, 0).0, [51, 100, 200, 255]);
    }

    fn test_slot_bytes(width: u32, height: u32) -> u64 {
        let frame_bytes = u64::from(width) * u64::from(height) * 4;
        let trailer_rel = shm_trailer_rel_offset(frame_bytes).unwrap();
        let used = trailer_rel + SHM_SLOT_TRAILER_BYTES;
        (used + 4095) & !4095
    }

    fn write_shm_slot(shm: &File, offset: u64, pixels: &[u8], pre_stamp: u64, post_stamp: u64) {
        let trailer_rel = shm_trailer_rel_offset(pixels.len() as u64).unwrap();
        shm.write_all_at(&pre_stamp.to_ne_bytes(), offset).unwrap();
        shm.write_all_at(pixels, offset + SHM_SLOT_HEADER_BYTES)
            .unwrap();
        shm.write_all_at(&post_stamp.to_ne_bytes(), offset + trailer_rel)
            .unwrap();
    }

    fn push_lf3_desc(
        wire: &mut Vec<u8>,
        slot: u32,
        width: u32,
        height: u32,
        offset: u64,
        seq: u32,
    ) {
        wire.extend_from_slice(&slot.to_be_bytes());
        wire.extend_from_slice(&width.to_be_bytes());
        wire.extend_from_slice(&height.to_be_bytes());
        wire.extend_from_slice(&(offset as u32).to_be_bytes());
        wire.extend_from_slice(&((offset >> 32) as u32).to_be_bytes());
        wire.extend_from_slice(&seq.to_be_bytes());
    }

    #[test]
    fn lf3_shm_decode_reads_triple_buffered_slots() {
        let w = 16u32;
        let h = 8u32;
        let frame_bytes = (w * h * 4) as usize;
        let slot_bytes = test_slot_bytes(w, h);
        let shm = create_shm_file().unwrap();
        shm.as_file()
            .set_len(slot_bytes * u64::from(SHM_SLOTS))
            .unwrap();

        let mut wire = Vec::new();
        wire.extend_from_slice(b"LF3\n");
        for seq in 0u32..4 {
            let slot = seq % SHM_SLOTS;
            let offset = u64::from(slot) * slot_bytes;
            let mut pixels = vec![0u8; frame_bytes];
            for chunk in pixels.as_chunks_mut::<4>().0 {
                *chunk = [(seq * 40) as u8, (slot * 70) as u8, 180, 255];
            }
            let stamp = shm_done_stamp(seq);
            write_shm_slot(shm.as_file(), offset, &pixels, stamp, stamp);
            push_lf3_desc(&mut wire, slot, w, h, offset, seq);
        }

        let mut cursor = io::Cursor::new(wire);
        let protocol = negotiate_protocol(&mut cursor, true).unwrap();
        assert_eq!(protocol, FrameProtocol::ShmLf3);
        let (tx, rx) = async_channel::bounded(4);
        let counters = PipeCounters::default();
        pump_frames(&mut cursor, protocol, Some(shm.as_file()), &tx, &counters);
        assert_eq!(counters.received.load(Ordering::Relaxed), 4);
        assert_eq!(counters.drops.load(Ordering::Relaxed), 1);
        let frames: Vec<_> = (0..3).map(|_| rx.recv_blocking().unwrap()).collect();
        assert!(rx.try_recv().is_err());
        for f in &frames {
            assert_eq!(f.dimensions(), (w, h));
            assert!(f.pixels().all(|p| p[3] == 255));
        }
        assert_eq!(frames[0].get_pixel(0, 0).0, [40, 70, 180, 255]);
        assert_eq!(frames[1].get_pixel(0, 0).0, [80, 140, 180, 255]);
        assert_eq!(frames[2].get_pixel(0, 0).0, [120, 0, 180, 255]);
    }

    #[test]
    fn lf3_rejects_torn_and_stale_slots() {
        let w = 3u32;
        let h = 3u32;
        let frame_bytes = (w * h * 4) as usize;
        let slot_bytes = test_slot_bytes(w, h);
        let shm = create_shm_file().unwrap();
        shm.as_file()
            .set_len(slot_bytes * u64::from(SHM_SLOTS))
            .unwrap();

        let make_pixels = |r: u8| -> Vec<u8> {
            let mut pixels = vec![0u8; frame_bytes];
            for chunk in pixels.as_chunks_mut::<4>().0 {
                *chunk = [r, 90, 180, 255];
            }
            pixels
        };

        let slot0 = 0u64;
        let slot1 = slot_bytes;
        let slot2 = slot_bytes * 2;

        write_shm_slot(
            shm.as_file(),
            slot0,
            &make_pixels(11),
            shm_done_stamp(0),
            shm_done_stamp(0),
        );
        write_shm_slot(
            shm.as_file(),
            slot1,
            &make_pixels(22),
            u64::from(1u32) * 2 + 1,
            shm_done_stamp(1),
        );
        write_shm_slot(
            shm.as_file(),
            slot2,
            &make_pixels(33),
            shm_done_stamp(2),
            u64::from(2u32) * 2 + 1,
        );

        let mut wire = Vec::new();
        wire.extend_from_slice(b"LF3\n");
        push_lf3_desc(&mut wire, 0, w, h, slot0, 0);
        push_lf3_desc(&mut wire, 1, w, h, slot1, 1);
        push_lf3_desc(&mut wire, 2, w, h, slot2, 2);
        push_lf3_desc(&mut wire, 0, w, h, slot0, 99);
        push_lf3_desc(&mut wire, 0, w, h, slot_bytes * u64::from(SHM_SLOTS), 4);
        push_lf3_desc(&mut wire, 0, w, h, slot0, 0);

        let mut cursor = io::Cursor::new(wire);
        let protocol = negotiate_protocol(&mut cursor, true).unwrap();
        let (tx, rx) = async_channel::bounded(8);
        let counters = PipeCounters::default();
        pump_frames(&mut cursor, protocol, Some(shm.as_file()), &tx, &counters);

        assert_eq!(counters.received.load(Ordering::Relaxed), 6);
        assert_eq!(counters.drops.load(Ordering::Relaxed), 4);
        let first = rx.recv_blocking().unwrap();
        let second = rx.recv_blocking().unwrap();
        assert!(rx.try_recv().is_err());
        assert_eq!(first.dimensions(), (w, h));
        assert_eq!(first.get_pixel(0, 0).0, [11, 90, 180, 255]);
        assert_eq!(second.get_pixel(2, 2).0, [11, 90, 180, 255]);
    }

    #[test]
    fn lf3_skips_copy_when_channel_full() {
        let shm = create_shm_file().unwrap();
        assert_eq!(shm.as_file().metadata().unwrap().len(), 0);

        let mut wire = Vec::new();
        wire.extend_from_slice(b"LF3\n");
        for seq in 0u32..10 {
            let slot = seq % SHM_SLOTS;
            let offset = (slot as u64) * 4096;
            wire.extend_from_slice(&slot.to_be_bytes());
            wire.extend_from_slice(&1920u32.to_be_bytes());
            wire.extend_from_slice(&1080u32.to_be_bytes());
            wire.extend_from_slice(&(offset as u32).to_be_bytes());
            wire.extend_from_slice(&((offset >> 32) as u32).to_be_bytes());
            wire.extend_from_slice(&seq.to_be_bytes());
        }

        let (tx, rx) = async_channel::bounded(1);
        tx.try_send(image::RgbaImage::new(2, 2)).unwrap();

        let mut cursor = io::Cursor::new(wire);
        let protocol = negotiate_protocol(&mut cursor, true).unwrap();
        let counters = PipeCounters::default();
        pump_frames(&mut cursor, protocol, Some(shm.as_file()), &tx, &counters);

        assert_eq!(counters.received.load(Ordering::Relaxed), 10);
        assert_eq!(counters.drops.load(Ordering::Relaxed), 10);
        assert_eq!(counters.copy_us.load(Ordering::Relaxed), 0);
        assert_eq!(rx.recv_blocking().unwrap().dimensions(), (2, 2));
    }

    #[test]
    fn bench_1080p_lf3_shm_vs_lf2_pipe() {
        let width = 1920u32;
        let height = 1080u32;
        let frame_bytes = (width as usize) * (height as usize) * 4;
        let slot_bytes = test_slot_bytes(width, height);
        let frame_count: usize = std::env::var("LUMENFIN_BENCH_FRAMES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(12);
        let runs: usize = std::env::var("LUMENFIN_BENCH_RUNS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);

        let mut source = vec![0u8; frame_bytes];
        for (i, chunk) in source.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *chunk = [(i & 0xFF) as u8, ((i >> 8) & 0xFF) as u8, 0xAA, 0xFF];
        }
        let expected_frame_sum = u64::from(source[0])
            + u64::from(source[frame_bytes / 2])
            + u64::from(source[frame_bytes - 1]);
        let expected_total_sum = expected_frame_sum * (frame_count as u64);

        let shm = create_shm_file().unwrap();
        shm.as_file()
            .set_len(slot_bytes * u64::from(SHM_SLOTS))
            .unwrap();
        for slot in 0..SHM_SLOTS {
            let stamp = shm_done_stamp(slot);
            write_shm_slot(
                shm.as_file(),
                u64::from(slot) * slot_bytes,
                &source,
                stamp,
                stamp,
            );
        }

        let run_lf2_delivered = || -> (Duration, u64, u64, u64) {
            let (mut reader, mut writer) = io::pipe().unwrap();
            let (tx, rx) = async_channel::bounded::<image::RgbaImage>(8);
            let counters = Arc::new(PipeCounters::default());
            let src = source.clone();

            let producer = thread::spawn(move || {
                writer.write_all(b"LF2\n").unwrap();
                let mut hdr = [0u8; 8];
                hdr[0..4].copy_from_slice(&width.to_be_bytes());
                hdr[4..8].copy_from_slice(&height.to_be_bytes());
                for _ in 0..frame_count {
                    writer.write_all(&hdr).unwrap();
                    writer.write_all(&src).unwrap();
                }
            });

            let consumer = thread::spawn(move || {
                let mut checksum = 0u64;
                while let Ok(frame) = rx.recv_blocking() {
                    let raw = frame.as_raw();
                    checksum = checksum
                        .wrapping_add(u64::from(raw[0]))
                        .wrapping_add(u64::from(raw[raw.len() / 2]))
                        .wrapping_add(u64::from(raw[raw.len() - 1]));
                }
                checksum
            });

            let started = Instant::now();
            let protocol = negotiate_protocol(&mut reader, false).unwrap();
            pump_frames(reader, protocol, None, &tx, &counters);
            drop(tx);
            producer.join().unwrap();
            let checksum = consumer.join().unwrap();
            (
                started.elapsed(),
                counters.received.load(Ordering::Relaxed),
                counters.drops.load(Ordering::Relaxed),
                checksum,
            )
        };

        let run_lf3_delivered = || -> (Duration, u64, u64, u64) {
            let (mut reader, mut writer) = io::pipe().unwrap();
            let (tx, rx) = async_channel::bounded::<image::RgbaImage>(8);
            let counters = Arc::new(PipeCounters::default());

            let producer = thread::spawn(move || {
                writer.write_all(b"LF3\n").unwrap();
                for seq in 0..frame_count {
                    let slot = (seq as u32) % SHM_SLOTS;
                    let offset = u64::from(slot) * slot_bytes;
                    let mut desc = [0u8; 24];
                    desc[0..4].copy_from_slice(&slot.to_be_bytes());
                    desc[4..8].copy_from_slice(&width.to_be_bytes());
                    desc[8..12].copy_from_slice(&height.to_be_bytes());
                    desc[12..16].copy_from_slice(&(offset as u32).to_be_bytes());
                    desc[16..20].copy_from_slice(&((offset >> 32) as u32).to_be_bytes());
                    desc[20..24].copy_from_slice(&slot.to_be_bytes());
                    writer.write_all(&desc).unwrap();
                }
            });

            let consumer = thread::spawn(move || {
                let mut checksum = 0u64;
                while let Ok(frame) = rx.recv_blocking() {
                    let raw = frame.as_raw();
                    checksum = checksum
                        .wrapping_add(u64::from(raw[0]))
                        .wrapping_add(u64::from(raw[raw.len() / 2]))
                        .wrapping_add(u64::from(raw[raw.len() - 1]));
                }
                checksum
            });

            let started = Instant::now();
            let protocol = negotiate_protocol(&mut reader, true).unwrap();
            pump_frames(reader, protocol, Some(shm.as_file()), &tx, &counters);
            drop(tx);
            producer.join().unwrap();
            let checksum = consumer.join().unwrap();
            (
                started.elapsed(),
                counters.received.load(Ordering::Relaxed),
                counters.drops.load(Ordering::Relaxed),
                checksum,
            )
        };

        let run_full_drop_lf2 = || -> (Duration, u64, u64) {
            let (mut reader, mut writer) = io::pipe().unwrap();
            let (tx, _rx) = async_channel::bounded(1);
            tx.try_send(image::RgbaImage::new(1, 1)).unwrap();
            let counters = Arc::new(PipeCounters::default());
            let src = source.clone();

            let producer = thread::spawn(move || {
                writer.write_all(b"LF2\n").unwrap();
                let mut hdr = [0u8; 8];
                hdr[0..4].copy_from_slice(&width.to_be_bytes());
                hdr[4..8].copy_from_slice(&height.to_be_bytes());
                for _ in 0..frame_count {
                    writer.write_all(&hdr).unwrap();
                    writer.write_all(&src).unwrap();
                }
            });

            let started = Instant::now();
            let protocol = negotiate_protocol(&mut reader, false).unwrap();
            pump_frames(reader, protocol, None, &tx, &counters);
            producer.join().unwrap();
            (
                started.elapsed(),
                counters.received.load(Ordering::Relaxed),
                counters.drops.load(Ordering::Relaxed),
            )
        };

        let run_full_drop_lf3 = || -> (Duration, u64, u64) {
            let (mut reader, mut writer) = io::pipe().unwrap();
            let (tx, _rx) = async_channel::bounded(1);
            tx.try_send(image::RgbaImage::new(1, 1)).unwrap();
            let counters = Arc::new(PipeCounters::default());

            let producer = thread::spawn(move || {
                writer.write_all(b"LF3\n").unwrap();
                for seq in 0..frame_count {
                    let slot = (seq as u32) % SHM_SLOTS;
                    let offset = u64::from(slot) * slot_bytes;
                    let mut desc = [0u8; 24];
                    desc[0..4].copy_from_slice(&slot.to_be_bytes());
                    desc[4..8].copy_from_slice(&width.to_be_bytes());
                    desc[8..12].copy_from_slice(&height.to_be_bytes());
                    desc[12..16].copy_from_slice(&(offset as u32).to_be_bytes());
                    desc[16..20].copy_from_slice(&((offset >> 32) as u32).to_be_bytes());
                    desc[20..24].copy_from_slice(&slot.to_be_bytes());
                    writer.write_all(&desc).unwrap();
                }
            });

            let started = Instant::now();
            let protocol = negotiate_protocol(&mut reader, true).unwrap();
            pump_frames(reader, protocol, Some(shm.as_file()), &tx, &counters);
            producer.join().unwrap();
            (
                started.elapsed(),
                counters.received.load(Ordering::Relaxed),
                counters.drops.load(Ordering::Relaxed),
            )
        };

        let mut lf2_ms = Vec::with_capacity(runs);
        let mut lf3_ms = Vec::with_capacity(runs);
        let mut drop2_ms = Vec::with_capacity(runs);
        let mut drop3_ms = Vec::with_capacity(runs);
        for run in 0..runs {
            let (d2, r2, drops2, c2) = run_lf2_delivered();
            let (d3, r3, drops3, c3) = run_lf3_delivered();
            assert_eq!(r2, frame_count as u64);
            assert_eq!(r3, frame_count as u64);
            assert_eq!(drops2, 0);
            assert_eq!(drops3, 0);
            assert_eq!(c2, expected_total_sum);
            assert_eq!(c3, expected_total_sum);

            let (fd2, fr2, fdrops2) = run_full_drop_lf2();
            let (fd3, fr3, fdrops3) = run_full_drop_lf3();
            assert_eq!(fr2, frame_count as u64);
            assert_eq!(fdrops2, frame_count as u64);
            assert_eq!(fr3, frame_count as u64);
            assert_eq!(fdrops3, frame_count as u64);

            let ms2 = d2.as_secs_f64() * 1000.0 / (frame_count as f64);
            let ms3 = d3.as_secs_f64() * 1000.0 / (frame_count as f64);
            let dms2 = fd2.as_secs_f64() * 1000.0 / (frame_count as f64);
            let dms3 = fd3.as_secs_f64() * 1000.0 / (frame_count as f64);
            lf2_ms.push(ms2);
            lf3_ms.push(ms3);
            drop2_ms.push(dms2);
            drop3_ms.push(dms3);
            println!(
                "run {}: delivered LF2={ms2:.2} ms/f ({:.1} fps) vs LF3={ms3:.2} ms/f ({:.1} fps) | full-drop LF2={dms2:.2} ms/f vs LF3={dms3:.4} ms/f",
                run + 1,
                1000.0 / ms2,
                1000.0 / ms3,
            );
        }
        lf2_ms.sort_by(f64::total_cmp);
        lf3_ms.sort_by(f64::total_cmp);
        drop2_ms.sort_by(f64::total_cmp);
        drop3_ms.sort_by(f64::total_cmp);
        let med2 = lf2_ms[lf2_ms.len() / 2];
        let med3 = lf3_ms[lf3_ms.len() / 2];
        let dmed2 = drop2_ms[drop2_ms.len() / 2];
        let dmed3 = drop3_ms[drop3_ms.len() / 2];
        println!(
            "MEDIAN delivered ({runs} runs x {frame_count} 1080p): LF2={med2:.2} ms/f ({:.1} fps) vs LF3={med3:.2} ms/f ({:.1} fps), speedup={:.2}x",
            1000.0 / med2,
            1000.0 / med3,
            med2 / med3
        );
        println!(
            "MEDIAN full-drop ({runs} runs x {frame_count} 1080p): LF2={dmed2:.2} ms/f vs LF3={dmed3:.4} ms/f, speedup={:.1}x",
            dmed2 / dmed3.max(1e-6)
        );
    }

    fn make_wav_bytes(seconds: u32) -> Vec<u8> {
        let data_len = 8000u32 * seconds;
        let riff_len = 36u32 + data_len;
        let mut wav = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_len.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        wav.resize(44 + data_len as usize, 128);
        wav
    }

    #[test]
    fn set_mute_updates_live_mpv_state_idempotently() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mute.wav");
        std::fs::write(&path, make_wav_bytes(3)).unwrap();
        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sent_mute = false;
        let mut saw_muted = false;
        let mut sent_unmute = false;
        let mut saw_unmuted = false;
        let mut stopped = false;
        let mut last = None;
        play(stream, 0., PlaybackConfig::default(), None, rx, |e| {
            if let Event::State(state) = &e {
                if !sent_mute {
                    assert!(!state.muted);
                    sent_mute = true;
                    tx.send(Control::SetMute(true)).unwrap();
                    tx.send(Control::SetMute(true)).unwrap();
                } else if state.muted && !sent_unmute {
                    saw_muted = true;
                    sent_unmute = true;
                    tx.send(Control::SetMute(false)).unwrap();
                } else if saw_muted && !state.muted && !stopped {
                    saw_unmuted = true;
                    stopped = true;
                    let _ = tx.send(Control::Stop);
                }
            }
            last = Some(e);
        });
        assert!(saw_muted, "mpv did not emit muted state");
        assert!(saw_unmuted, "mpv did not emit unmuted state");
        assert!(
            matches!(last, Some(Event::Stopped | Event::Ended)),
            "{last:?}"
        );
    }

    #[test]
    fn stop_cancels_hanging_stream_immediately() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let (accepted_tx, accepted_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let server_thread = thread::spawn(move || {
            let (socket, _) = server.accept().unwrap();
            let _ = accepted_tx.send(());
            let _ = release_rx.recv_timeout(Duration::from_secs(5));
            drop(socket);
        });

        let stream = Stream {
            binge_group: None,
            name: "hang".into(),
            description: String::new(),
            label: "hang".into(),
            source: crate::addon::StreamSource::Direct(
                Url::parse(&format!("http://{addr}/slow.mp4")).unwrap(),
            ),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let stopper = thread::spawn(move || {
            accepted_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            thread::sleep(Duration::from_millis(50));
            let _ = tx.send(Control::Seek(50.0));
            let _ = tx.send(Control::Stop);
        });

        let started = Instant::now();
        let mut events = Vec::new();
        play(stream, 0.0, PlaybackConfig::default(), None, rx, |e| {
            events.push(e);
        });
        let elapsed = started.elapsed();

        let _ = release_tx.send(());
        stopper.join().unwrap();
        server_thread.join().unwrap();

        assert!(
            elapsed < Duration::from_secs(2),
            "stop took too long on hanging stream: {elapsed:?}, events={events:?}"
        );
        assert_eq!(events.last(), Some(&Event::Stopped), "{events:?}");
        assert!(
            !events.iter().any(|e| matches!(e, Event::Progress(..))),
            "hanging stream should not emit progress: {events:?}"
        );
    }

    #[test]
    fn http_headers_stay_intact_across_seeks_with_external_subtitles() {
        use crate::addon::Subtitle;

        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let base_url = format!("http://{addr}");
        let stop_server = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop_server);
        let sub_requested = Arc::new(AtomicBool::new(false));
        let sub_flag = Arc::clone(&sub_requested);
        let post_seek_seen = Arc::new(AtomicBool::new(false));
        let post_seek_flag = Arc::clone(&post_seek_seen);
        let requests = Arc::new(Mutex::new(Vec::<(String, bool)>::new()));
        let recorded = Arc::clone(&requests);
        let seg_wav = make_wav_bytes(10);
        let base_for_srv = base_url.clone();

        let server_thread = thread::spawn(move || {
            while !stop_flag.load(Ordering::Acquire) {
                let Ok((mut socket, _)) = server.accept() else {
                    break;
                };
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
                let req_lines: Vec<String> = BufReader::new(&socket)
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect();
                let Some(first_line) = req_lines.first() else {
                    continue;
                };
                let path = first_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                let has_header = req_lines
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("X-Test: abc,def"));
                recorded.lock().unwrap().push((path.clone(), has_header));

                if path == "/sub.srt" {
                    sub_flag.store(true, Ordering::Release);
                    let body = "1\r\n00:00:00,000 --> 00:00:10,000\r\nHello\r\n";
                    let _ = write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                } else if !has_header {
                    let _ = write!(
                        socket,
                        "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                } else if path == "/playlist.m3u8" {
                    let mut m3u = String::from(
                        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:10\n#EXT-X-MEDIA-SEQUENCE:0\n",
                    );
                    for i in 0..50 {
                        m3u.push_str(&format!("#EXTINF:10.0,\n{base_for_srv}/seg{i}.wav\n"));
                    }
                    m3u.push_str("#EXT-X-ENDLIST\n");
                    let _ = write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        m3u.len(),
                        m3u
                    );
                } else if path.starts_with("/seg") && path.ends_with(".wav") {
                    if sub_flag.load(Ordering::Acquire)
                        && path
                            .strip_prefix("/seg")
                            .and_then(|s| s.strip_suffix(".wav"))
                            .and_then(|n| n.parse::<u32>().ok())
                            .is_some_and(|n| n >= 40)
                    {
                        post_seek_flag.store(true, Ordering::Release);
                    }
                    let _ = write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        seg_wav.len()
                    );
                    let _ = socket.write_all(&seg_wav);
                } else {
                    let _ = write!(
                        socket,
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                }
            }
        });

        let stream = Stream {
            binge_group: None,
            name: "hls".into(),
            description: String::new(),
            label: "hls".into(),
            source: crate::addon::StreamSource::Direct(
                Url::parse(&format!("{base_url}/playlist.m3u8")).unwrap(),
            ),
            informational: false,
            headers: [("X-Test".into(), "abc,def".into())].into(),
            subtitles: vec![Subtitle {
                lang: "eng".into(),
                url: Url::parse(&format!("{base_url}/sub.srt")).unwrap(),
            }],
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sought = false;
        let mut saw_seek_progress = false;
        let mut events = Vec::new();
        play(stream, 0.0, PlaybackConfig::default(), None, rx, |e| {
            match &e {
                Event::State(state) if !sought && state.tracks.iter().any(|t| t.kind == "sub") => {
                    sought = true;
                    let _ = tx.send(Control::Seek(90.0));
                }
                Event::Progress(pos, _) if sought && *pos >= 440.0 => {
                    saw_seek_progress = true;
                    if post_seek_seen.load(Ordering::Acquire) {
                        let _ = tx.send(Control::Stop);
                    }
                }
                _ => {}
            }
            events.push(e);
        });

        stop_server.store(true, Ordering::Release);
        let _ = std::net::TcpStream::connect(addr);
        server_thread.join().unwrap();

        let log = requests.lock().unwrap();
        assert!(
            sought,
            "subtitle track never loaded; log={log:?}, events={events:?}"
        );
        assert!(
            saw_seek_progress,
            "seek to 90% did not report progress; log={log:?}, events={events:?}"
        );
        assert!(
            matches!(events.last(), Some(Event::Stopped | Event::Ended)),
            "{events:?}"
        );
        let sub_idx = log
            .iter()
            .position(|(p, _)| p == "/sub.srt")
            .expect("subtitle should be requested");
        assert!(
            log.iter()
                .filter(|(p, _)| p == "/sub.srt")
                .all(|(_, has_hdr)| !*has_hdr),
            "stream headers leaked to subtitle request: {log:?}"
        );
        assert!(
            log.iter()
                .filter(|(p, _)| p != "/sub.srt")
                .all(|(_, has_hdr)| *has_hdr),
            "media request lost stream headers: {log:?}"
        );
        let post_seek_segs: Vec<&(String, bool)> = log[sub_idx + 1..]
            .iter()
            .filter(|(p, _)| {
                p.strip_prefix("/seg")
                    .and_then(|s| s.strip_suffix(".wav"))
                    .and_then(|n| n.parse::<u32>().ok())
                    .is_some_and(|n| n >= 40)
            })
            .collect();
        assert!(
            !post_seek_segs.is_empty(),
            "no post-seek segment requests found after subtitle load: {log:?}"
        );
        assert!(
            post_seek_segs.iter().all(|(_, has_hdr)| *has_hdr),
            "post-seek segments lost stream headers: {post_seek_segs:?}"
        );
    }

    #[test]
    fn shm_file_is_unlinked_during_and_after_embedded_playback() {
        let dir = tempfile::tempdir().unwrap();
        let video_path = dir.path().join("shm_unlink.mp4");
        assert!(
            Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=160x120:rate=5",
                    "-frames:v",
                    "5",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                ])
                .arg(&video_path)
                .status()
                .unwrap()
                .success()
        );

        let shm = create_shm_file().unwrap();
        let shm_path = shm.path().to_path_buf();
        assert!(shm_path.exists());

        let (ipc, child_socket) = UnixStream::pair().unwrap();
        ipc.set_write_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        ipc.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        let helper = std::env::current_exe()
            .unwrap()
            .with_file_name("lumenfin-video");
        let mut command = if helper.is_file() {
            Command::new(helper)
        } else {
            Command::new(env!("LUMENFIN_RENDERER"))
        };
        let mut child = command
            .arg("--shm")
            .arg(&shm_path)
            .arg("--no-audio")
            .stdin(Stdio::from(OwnedFd::from(child_socket)))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        let (tx, rx) = async_channel::bounded(4);
        let counters = Arc::new(PipeCounters::default());
        let reader_thread = frames(
            child.stdout.take().unwrap(),
            Some(shm),
            tx,
            Arc::clone(&counters),
        )
        .unwrap();

        assert!(counters.shm.load(Ordering::Relaxed));
        assert!(
            !shm_path.exists(),
            "SHM path should be unlinked immediately after LF3 negotiation: {}",
            shm_path.display()
        );

        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(video_path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let ipc_reader = ipc.try_clone().unwrap();
        let ipc_writer = Arc::new(Mutex::new(ipc));
        let session_done = Arc::new(AtomicBool::new(false));
        let mut sub_temp_dir = None;
        let outcome = session(
            SessionRuntime {
                ipc_reader,
                ipc_writer: Arc::clone(&ipc_writer),
                session_done: Arc::clone(&session_done),
                controls: std::sync::mpsc::channel().1,
                embedded: true,
                counters,
                native_handle: None,
            },
            &mut sub_temp_dir,
            &stream,
            0.0,
            &PlaybackConfig::default(),
            vec![],
            &mut |_| {},
        )
        .unwrap();
        session_done.store(true, Ordering::Release);
        let exit_status = shutdown_child(&mut child, &ipc_writer);
        drop(sub_temp_dir);
        reader_thread.join().unwrap();

        assert_eq!(outcome, Event::Ended);
        assert!(
            exit_status.is_some_and(|s| s.success()),
            "lumenfin-video did not exit cleanly on quit: {exit_status:?}"
        );
        let frame = rx.recv_blocking().unwrap();
        assert_eq!(frame.dimensions(), (160, 120));
        assert!(frame.pixels().all(|p| p[3] == 255));
        assert!(!shm_path.exists());
    }

    fn run_ipc_commands(
        mut command: Command,
        expected_magic: Option<&[u8; 4]>,
        commands: &[serde_json::Value],
    ) -> Vec<serde_json::Value> {
        let (ipc, child_socket) = UnixStream::pair().unwrap();
        ipc.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        ipc.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut child = command
            .stdin(Stdio::from(OwnedFd::from(child_socket)))
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        drop(command);

        let _stdout_guard = expected_magic.map(|magic| {
            let mut stdout = child.stdout.take().unwrap();
            let mut header = [0u8; 4];
            stdout.read_exact(&mut header).unwrap();
            assert_eq!(
                &header, magic,
                "embedded renderer stdout header corrupted: {header:?}"
            );
            stdout
        });

        let reader = ipc.try_clone().unwrap();
        let writer = Mutex::new(ipc);
        for (idx, cmd) in commands.iter().enumerate() {
            send(&writer, cmd.clone(), Some((idx + 1) as u64)).unwrap();
        }
        let mut replies = vec![serde_json::Value::Null; commands.len()];
        let mut seen = 0usize;
        for line in BufReader::new(reader).lines() {
            let msg: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
            if let Some(id) = msg["request_id"].as_u64()
                && id >= 1
                && (id as usize) <= commands.len()
            {
                let slot = (id as usize) - 1;
                if replies[slot].is_null() {
                    seen += 1;
                }
                replies[slot] = msg;
                if seen == commands.len() {
                    break;
                }
            }
        }
        let status = shutdown_child(&mut child, &writer);
        assert!(
            status.is_some_and(|s| s.success()),
            "mpv did not exit cleanly: {status:?}"
        );
        assert_eq!(seen, commands.len(), "missing IPC replies: {replies:?}");
        replies
    }

    fn run_external_mpv_ipc_commands(
        hwdec_mode: HwdecMode,
        custom_config: Option<&Path>,
        commands: &[serde_json::Value],
    ) -> Vec<serde_json::Value> {
        run_ipc_commands(
            build_external_mpv_command(hwdec_mode, custom_config),
            None,
            commands,
        )
    }

    fn run_embedded_video_ipc_commands(
        hwdec_mode: HwdecMode,
        custom_config: Option<&Path>,
        commands: &[serde_json::Value],
    ) -> Vec<serde_json::Value> {
        run_ipc_commands(
            build_embedded_video_command(None, hwdec_mode, custom_config).unwrap(),
            Some(b"LF2\n"),
            commands,
        )
    }

    #[test]
    fn resolve_custom_mpv_config_path_validates_flag_and_filesystem() {
        let dir = tempfile::tempdir().unwrap();
        let valid_file = dir.path().join("mpv.conf");
        std::fs::write(&valid_file, "volume-max=145\n").unwrap();
        std::fs::set_permissions(&valid_file, std::fs::Permissions::from_mode(0o600)).unwrap();
        let missing_file = dir.path().join("missing.conf");

        assert_eq!(
            resolve_custom_mpv_config_path(false, Some(valid_file.clone())),
            None
        );
        assert_eq!(resolve_custom_mpv_config_path(true, None), None);
        assert_eq!(
            resolve_custom_mpv_config_path(true, Some(PathBuf::from("mpv.conf"))),
            None
        );
        assert_eq!(
            resolve_custom_mpv_config_path(true, Some(PathBuf::from("Cargo.toml"))),
            None
        );
        assert_eq!(
            resolve_custom_mpv_config_path(true, Some(missing_file)),
            None
        );
        assert_eq!(
            resolve_custom_mpv_config_path(true, Some(dir.path().to_path_buf())),
            None
        );
        assert_eq!(
            resolve_custom_mpv_config_path(true, Some(valid_file.clone())),
            Some(valid_file.clone())
        );

        std::fs::set_permissions(&valid_file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            resolve_custom_mpv_config_path(true, Some(valid_file.clone())),
            Some(valid_file.clone())
        );

        for writable_mode in [0o664, 0o602, 0o666] {
            std::fs::set_permissions(&valid_file, std::fs::Permissions::from_mode(writable_mode))
                .unwrap();
            assert_eq!(
                resolve_custom_mpv_config_path(true, Some(valid_file.clone())),
                None,
                "expected mode {writable_mode:o} to be rejected"
            );
        }

        let symlink_path = dir.path().join("symlink.conf");
        std::os::unix::fs::symlink(&valid_file, &symlink_path).unwrap();
        assert_eq!(
            resolve_custom_mpv_config_path(true, Some(symlink_path.clone())),
            None
        );
        std::fs::set_permissions(&valid_file, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            resolve_custom_mpv_config_path(true, Some(symlink_path.clone())),
            Some(symlink_path)
        );
    }

    #[test]
    fn set_pause_is_idempotent_and_set_audio_channels_succeeds_live() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pause_channels.wav");
        std::fs::write(&path, make_wav_bytes(3)).unwrap();
        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let config = PlaybackConfig {
            language: String::new(),
            prefs: PlayerPrefs {
                audio_channels: AudioChannels::Surround51,
                ..Default::default()
            },
            ..Default::default()
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut phase = 0u8;
        let mut saw_idempotent_paused = false;
        let mut saw_idempotent_unpaused = false;
        let mut last = None;
        play(stream, 0.0, config, None, rx, |e| {
            if let Event::State(state) = &e {
                if phase == 0 {
                    assert!(!state.paused);
                    phase = 1;
                    tx.send(Control::SetPause(true)).unwrap();
                    tx.send(Control::SetPause(true)).unwrap();
                    tx.send(Control::SetAudioChannels(AudioChannels::Stereo))
                        .unwrap();
                    tx.send(Control::SetVolume(77.0)).unwrap();
                } else if phase == 1 && (state.volume - 77.0).abs() < 0.01 {
                    assert!(
                        state.paused,
                        "SetPause(true) twice must keep paused=true, got {state:?}"
                    );
                    saw_idempotent_paused = true;
                    phase = 2;
                    tx.send(Control::SetPause(false)).unwrap();
                    tx.send(Control::SetPause(false)).unwrap();
                    tx.send(Control::SetVolume(66.0)).unwrap();
                } else if phase == 2 && (state.volume - 66.0).abs() < 0.01 {
                    assert!(
                        !state.paused,
                        "SetPause(false) twice must keep paused=false, got {state:?}"
                    );
                    saw_idempotent_unpaused = true;
                    phase = 3;
                    let _ = tx.send(Control::Stop);
                }
            }
            last = Some(e);
        });
        assert!(
            saw_idempotent_paused,
            "mpv did not confirm paused=true after duplicate SetPause(true)"
        );
        assert!(
            saw_idempotent_unpaused,
            "mpv did not confirm paused=false after duplicate SetPause(false)"
        );
        assert!(
            matches!(last, Some(Event::Stopped | Event::Ended)),
            "{last:?}"
        );

        let replies = run_external_mpv_ipc_commands(
            HwdecMode::Auto,
            None,
            &[
                Control::SetAudioChannels(AudioChannels::Stereo).command(),
                json!(["get_property", "audio-channels"]),
            ],
        );
        assert_eq!(replies[0]["error"].as_str(), Some("success"), "{replies:?}");
        assert_eq!(replies[1]["data"].as_str(), Some("stereo"), "{replies:?}");
    }

    #[test]
    fn embedded_hwdec_off_and_custom_mpv_config_enforces_invariants() {
        let dir = tempfile::tempdir().unwrap();
        let video_path = dir.path().join("sw_custom.mp4");
        assert!(
            Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=160x120:rate=10",
                    "-frames:v",
                    "15",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                ])
                .arg(&video_path)
                .status()
                .unwrap()
                .success()
        );

        let conf_path = dir.path().join("mpv.conf");
        std::fs::write(
            &conf_path,
            "vo=null\nidle=no\nytdl=yes\nautoload-files=yes\nterminal=yes\nconfig=yes\nload-scripts=yes\nvolume-max=145\nsub-delay=0.75\n",
        )
        .unwrap();
        std::fs::set_permissions(&conf_path, std::fs::Permissions::from_mode(0o600)).unwrap();

        let embedded_replies = run_embedded_video_ipc_commands(
            HwdecMode::Off,
            Some(&conf_path),
            &[
                json!(["get_property", "idle"]),
                json!(["get_property", "ytdl"]),
                json!(["get_property", "autoload-files"]),
                json!(["get_property", "terminal"]),
                json!(["get_property", "config"]),
                json!(["get_property", "load-scripts"]),
                json!(["get_property", "volume-max"]),
                json!(["get_property", "sub-delay"]),
            ],
        );
        assert_eq!(
            embedded_replies[0]["data"].as_bool(),
            Some(true),
            "{embedded_replies:?}"
        );
        assert_eq!(
            embedded_replies[1]["data"].as_bool(),
            Some(false),
            "{embedded_replies:?}"
        );
        assert_eq!(
            embedded_replies[2]["data"].as_bool(),
            Some(false),
            "{embedded_replies:?}"
        );
        assert_eq!(
            embedded_replies[3]["data"].as_bool(),
            Some(false),
            "{embedded_replies:?}"
        );
        assert_eq!(
            embedded_replies[4]["data"].as_bool(),
            Some(false),
            "{embedded_replies:?}"
        );
        assert_eq!(
            embedded_replies[5]["data"].as_bool(),
            Some(false),
            "{embedded_replies:?}"
        );
        assert!(
            embedded_replies[6]["data"]
                .as_f64()
                .is_some_and(|v| (v - 145.0).abs() < 0.01),
            "expected volume-max=145 from custom mpv.conf, got {embedded_replies:?}"
        );
        assert!(
            embedded_replies[7]["data"]
                .as_f64()
                .is_some_and(|v| (v - 0.75).abs() < 0.01),
            "expected sub-delay=0.75 from custom mpv.conf, got {embedded_replies:?}"
        );

        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(video_path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let config = PlaybackConfig {
            language: String::new(),
            prefs: PlayerPrefs {
                hwdec_mode: HwdecMode::Off,
                custom_mpv_config: true,
                ..Default::default()
            },
            custom_mpv_config_path: Some(conf_path),
        };

        let (tx, rx) = async_channel::bounded::<image::RgbaImage>(4);
        let reader = thread::spawn(move || {
            let mut count = 0usize;
            let mut sample = None;
            while let Ok(frame) = rx.recv_blocking() {
                count += 1;
                sample = Some(frame);
            }
            (count, sample)
        });

        let mut saw_custom_sub_delay = false;
        let mut stats_events = Vec::new();
        let mut outcome = None;
        play(
            stream,
            0.0,
            config,
            Some(tx),
            std::sync::mpsc::channel().1,
            |e| {
                match &e {
                    Event::State(state) => {
                        if (state.sub_delay - 0.75).abs() < 0.01 {
                            saw_custom_sub_delay = true;
                        }
                    }
                    Event::Stats(stats) => stats_events.push(stats.clone()),
                    _ => {}
                }
                outcome = Some(e);
            },
        );

        let (frame_count, sample) = reader.join().unwrap();
        assert_eq!(outcome, Some(Event::Ended));
        assert!(frame_count > 0, "expected real frames from lumenfin-video");
        let frame = sample.unwrap();
        assert_eq!(frame.dimensions(), (160, 120));
        assert!(frame.pixels().all(|p| p[3] == 255));
        assert!(
            saw_custom_sub_delay,
            "lumenfin-video did not apply custom --config-file"
        );
        assert!(
            !stats_events.is_empty(),
            "expected Event::Stats during embedded playback"
        );
        for stats in &stats_events {
            assert!(
                matches!(stats.hwdec.as_str(), "" | "no" | "software"),
                "expected software decoding with HwdecMode::Off, got {stats:?}"
            );
            assert_ne!(
                stats.render_mode, "embedded (shm+hwdec)",
                "unexpected hwdec render mode: {stats:?}"
            );
        }
    }

    #[test]
    fn external_custom_mpv_config_enforces_invariants_and_plays() {
        let dir = tempfile::tempdir().unwrap();
        let conf_path = dir.path().join("mpv.conf");
        std::fs::write(
            &conf_path,
            "idle=no\nytdl=yes\nautoload-files=yes\nterminal=yes\nconfig=yes\nload-scripts=yes\nvolume-max=145\nsub-delay=0.75\n",
        )
        .unwrap();
        std::fs::set_permissions(&conf_path, std::fs::Permissions::from_mode(0o600)).unwrap();

        let replies = run_external_mpv_ipc_commands(
            HwdecMode::Auto,
            Some(&conf_path),
            &[
                json!(["get_property", "idle"]),
                json!(["get_property", "ytdl"]),
                json!(["get_property", "autoload-files"]),
                json!(["get_property", "terminal"]),
                json!(["get_property", "config"]),
                json!(["get_property", "load-scripts"]),
                json!(["get_property", "volume-max"]),
                json!(["get_property", "sub-delay"]),
            ],
        );
        assert_eq!(replies[0]["data"].as_bool(), Some(true), "{replies:?}");
        assert_eq!(replies[1]["data"].as_bool(), Some(false), "{replies:?}");
        assert_eq!(replies[2]["data"].as_bool(), Some(false), "{replies:?}");
        assert_eq!(replies[3]["data"].as_bool(), Some(false), "{replies:?}");
        assert_eq!(replies[4]["data"].as_bool(), Some(false), "{replies:?}");
        assert_eq!(replies[5]["data"].as_bool(), Some(false), "{replies:?}");
        assert!(
            replies[6]["data"]
                .as_f64()
                .is_some_and(|v| (v - 145.0).abs() < 0.01),
            "expected volume-max=145 from custom mpv.conf, got {replies:?}"
        );
        assert!(
            replies[7]["data"]
                .as_f64()
                .is_some_and(|v| (v - 0.75).abs() < 0.01),
            "expected sub-delay=0.75 from custom mpv.conf, got {replies:?}"
        );

        let hwdec_conf = dir.path().join("hwdec_override.conf");
        std::fs::write(&hwdec_conf, "hwdec=no\n").unwrap();
        std::fs::set_permissions(&hwdec_conf, std::fs::Permissions::from_mode(0o600)).unwrap();
        let hwdec_replies = run_external_mpv_ipc_commands(
            HwdecMode::Auto,
            Some(&hwdec_conf),
            &[json!(["get_property", "hwdec"])],
        );
        assert_eq!(
            hwdec_replies[0]["data"],
            json!(["no"]),
            "expected mpv.conf to override --hwdec flag: {hwdec_replies:?}"
        );

        let wav_path = dir.path().join("custom_ext.wav");
        std::fs::write(&wav_path, make_wav_bytes(2)).unwrap();
        let stream = Stream {
            binge_group: None,
            name: "clip".into(),
            description: String::new(),
            label: "clip".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(wav_path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };

        let enabled_cfg = PlaybackConfig {
            language: String::new(),
            prefs: PlayerPrefs {
                custom_mpv_config: true,
                ..Default::default()
            },
            custom_mpv_config_path: Some(conf_path.clone()),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sent_vol = false;
        let mut saw_custom_sub_delay = false;
        let mut saw_vol_update = false;
        let mut outcome = None;
        play(stream.clone(), 0.0, enabled_cfg, None, rx, |e| {
            if let Event::State(state) = &e {
                if (state.sub_delay - 0.75).abs() < 0.01 {
                    saw_custom_sub_delay = true;
                }
                if !sent_vol {
                    sent_vol = true;
                    let _ = tx.send(Control::SetVolume(85.0));
                } else if (state.volume - 85.0).abs() < 0.01 {
                    saw_vol_update = true;
                }
            }
            outcome = Some(e);
        });
        assert_eq!(outcome, Some(Event::Ended));
        assert!(
            saw_custom_sub_delay,
            "external mpv did not apply custom mpv.conf"
        );
        assert!(
            saw_vol_update,
            "external mpv with custom mpv.conf did not respond to IPC SetVolume"
        );

        let disabled_cfg = PlaybackConfig {
            language: String::new(),
            prefs: PlayerPrefs {
                custom_mpv_config: false,
                ..Default::default()
            },
            custom_mpv_config_path: Some(conf_path),
        };
        let mut saw_disabled_sub_delay = false;
        let mut disabled_outcome = None;
        play(
            stream,
            0.0,
            disabled_cfg,
            None,
            std::sync::mpsc::channel().1,
            |e| {
                if let Event::State(state) = &e
                    && (state.sub_delay - 0.75).abs() < 0.01
                {
                    saw_disabled_sub_delay = true;
                }
                disabled_outcome = Some(e);
            },
        );
        assert_eq!(disabled_outcome, Some(Event::Ended));
        assert!(
            !saw_disabled_sub_delay,
            "custom mpv.conf should not load when custom_mpv_config is false"
        );
    }

    #[test]
    fn seek_absolute_command_sanitizes_values() {
        assert_eq!(
            Control::SeekAbsolute(135.5).command(),
            json!(["seek", 135.5, "absolute+exact"])
        );
        assert_eq!(
            Control::SeekAbsolute(-12.0).command(),
            json!(["seek", 0.0, "absolute+exact"])
        );
        assert_eq!(
            Control::SeekAbsolute(f64::NAN).command(),
            json!(["seek", 0.0, "absolute+exact"])
        );
        assert_eq!(
            Control::SeekAbsolute(f64::INFINITY).command(),
            json!(["seek", 0.0, "absolute+exact"])
        );
    }

    #[test]
    fn ipc_data_parses_tracks_and_chapters_including_empty_lists() {
        let track_msg: IpcMessage<'_> = serde_json::from_str(
            r#"{"event":"property-change","name":"track-list","data":[{"id":1,"type":"audio","title":"English","lang":"eng","selected":true},{"id":2,"type":"video"}]}"#,
        )
        .unwrap();
        let tracks = track_msg.data.and_then(IpcData::into_tracks).unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, 1);
        assert_eq!(tracks[0].kind, "audio");
        assert_eq!(tracks[0].title, "English");
        assert!(tracks[0].selected);

        let empty_tracks: IpcMessage<'_> =
            serde_json::from_str(r#"{"event":"property-change","name":"track-list","data":[]}"#)
                .unwrap();
        assert_eq!(
            empty_tracks.data.and_then(IpcData::into_tracks),
            Some(vec![])
        );

        let chapter_msg: IpcMessage<'_> = serde_json::from_str(
            r#"{"event":"property-change","name":"chapter-list","data":[{"title":"Intro","time":12.5},{"time":95.0},{"title":"Bad","time":-1.0}]}"#,
        )
        .unwrap();
        let chapters = chapter_msg.data.and_then(IpcData::into_chapters).unwrap();
        assert_eq!(
            chapters,
            vec![
                crate::skip_segments::MediaChapter {
                    start: 12.5,
                    end: 0.0,
                    title: "Intro".into(),
                },
                crate::skip_segments::MediaChapter {
                    start: 95.0,
                    end: 0.0,
                    title: String::new(),
                },
            ]
        );

        let empty_chapters: IpcMessage<'_> =
            serde_json::from_str(r#"{"event":"property-change","name":"chapter-list","data":[]}"#)
                .unwrap();
        assert_eq!(
            empty_chapters.data.and_then(IpcData::into_chapters),
            Some(vec![])
        );
    }

    #[test]
    fn mpv_observes_embedded_mkv_chapters() {
        let dir = tempfile::tempdir().unwrap();
        let meta_path = dir.path().join("chapters.ffmeta");
        std::fs::write(
            &meta_path,
            ";FFMETADATA1\n\
             [CHAPTER]\n\
             TIMEBASE=1/1000\n\
             START=0\n\
             END=3000\n\
             title=Opening Credits\n\
             [CHAPTER]\n\
             TIMEBASE=1/1000\n\
             START=3000\n\
             END=6000\n\
             title=Episode\n",
        )
        .unwrap();
        let mkv_path = dir.path().join("chapters.mkv");
        assert!(
            Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=64x64:d=6:r=5",
                    "-i",
                ])
                .arg(&meta_path)
                .args([
                    "-map_metadata",
                    "1",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                ])
                .arg(&mkv_path)
                .status()
                .unwrap()
                .success()
        );
        let stream = Stream {
            binge_group: None,
            name: "chapters".into(),
            description: String::new(),
            label: "chapters".into(),
            source: crate::addon::StreamSource::Direct(Url::from_file_path(mkv_path).unwrap()),
            informational: false,
            headers: Default::default(),
            subtitles: vec![],
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut observed_chapters = vec![];
        let mut outcome = None;
        play(stream, 0.0, PlaybackConfig::default(), None, rx, |e| {
            if let Event::State(state) = &e
                && !state.chapters.is_empty()
                && observed_chapters.is_empty()
            {
                observed_chapters = state.chapters.clone();
                let _ = tx.send(Control::Stop);
            }
            outcome = Some(e);
        });
        assert!(matches!(outcome, Some(Event::Stopped | Event::Ended)));
        assert_eq!(observed_chapters.len(), 2);
        assert_eq!(observed_chapters[0].title, "Opening Credits");
        assert!((observed_chapters[0].start - 0.0).abs() < 0.05);
        assert_eq!(observed_chapters[1].title, "Episode");
        assert!((observed_chapters[1].start - 3.0).abs() < 0.05);

        let segments = crate::skip_segments::segments_from_chapters(&observed_chapters, 6.0);
        assert_eq!(segments.len(), 1);
        assert_eq!(
            segments[0].kind,
            crate::skip_segments::SkipSegmentKind::Intro
        );
        assert!((segments[0].start_time - 0.0).abs() < 0.05);
        assert!((segments[0].end_time - 3.0).abs() < 0.05);
    }
}

#[cfg(all(test, feature = "live-torbox"))]
mod live {
    use super::*;
    use crate::store::Data;
    #[test]
    #[ignore = "Uses a private Nightly profile and TorBox bandwidth. Run only with permission."]
    fn public_domain_sample() {
        let data = Data::load().unwrap();
        let addon = data
            .addons
            .iter()
            .find(|a| {
                a.name.to_lowercase().contains("nightly")
                    || a.url.host_str().is_some_and(|h| h.contains("nightly"))
            })
            .expect("Install Nightly first");
        let sources = addon.streams("movie", "tt0017925").unwrap();
        let selected = sources
            .into_iter()
            .find(|s| {
                let label = s.label.to_lowercase();
                s.is_torbox()
                    && s.direct_url()
                        .is_some_and(|u| u.scheme() == "https" && u.path().contains("/torbox/"))
                    && label.contains("general")
                    && label.contains("1926")
                    && ![
                        "remaster",
                        "bluray",
                        "blu-ray",
                        "colorized",
                        "uncached",
                        "restored",
                    ]
                    .iter()
                    .any(|tag| label.contains(tag))
            })
            .expect("No matching edition");
        let (video, frames) = async_channel::bounded(2);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut duration = 0.;
        let mut position = 0.;
        let mut stopped = false;
        let mut changed = false;
        let mut first = None;
        let mut last = None;
        play(
            selected,
            0.,
            PlaybackConfig::default(),
            Some(video),
            rx,
            |event| {
                if let Event::Progress(pos, dur) = event {
                    duration = dur;
                    position = pos;
                    while let Ok(frame) = frames.try_recv() {
                        if let Some(previous) = &first {
                            if previous != &frame {
                                changed = true
                            }
                        } else {
                            first = Some(frame)
                        }
                    }
                    if pos >= 4. && !stopped {
                        stopped = true;
                        let _ = tx.send(Control::Stop);
                    }
                }
                last = Some(event);
            },
        );
        println!(
            "Duration {duration:.1} s. Position {position:.1} s. Changing frames: {changed}. End: {last:?}"
        );
        assert!(changed && (3600.0..5400.0).contains(&duration) && position >= 4.);
        assert_eq!(last, Some(Event::Stopped));
    }
}
