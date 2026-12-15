use crate::{
    addon::Stream,
    store::{AudioLeveler, PlayerPrefs, css_hex_to_mpv_argb},
};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::Receiver,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackConfig {
    pub language: String,
    pub prefs: PlayerPrefs,
}

impl PlaybackConfig {
    fn startup_commands(&self) -> Vec<serde_json::Value> {
        let prefs = self.prefs.sanitized();
        let mut cmds = Vec::with_capacity(11);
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
        cmds.push(json!(["set_property", "af", prefs.mpv_af()]));
        cmds
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Pause,
    Seek(f32),
    SeekRelative(f64),
    Back,
    Forward,
    Audio,
    Subtitle,
    FullScreen,
    Quieter,
    Louder,
    SetVolume(f64),
    ToggleMute,
    SetSpeed(f64),
    SelectAudio(i64),
    SelectSub(Option<i64>),
    AddSubDelay(f64),
    AddSubScale(f64),
    SetSubScale(f64),
    SetSubPos(i64),
    SetSubColor(String),
    SetSubBackColor(String),
    SetSubBorderColor(String),
    SetSubBold(bool),
    SetSubAssOverride(bool),
    SetAudioLeveler(AudioLeveler),
    Stop,
}
impl Control {
    fn command(self) -> serde_json::Value {
        match self {
            Self::Seek(percent) => {
                json!(["seek", percent.clamp(0., 100.), "absolute-percent+exact"])
            }
            Self::SeekRelative(secs) => json!(["seek", secs, "relative+exact"]),
            Self::Pause => json!(["cycle", "pause"]),
            Self::Back => json!(["seek", -10, "relative+exact"]),
            Self::Forward => json!(["seek", 10, "relative+exact"]),
            Self::Audio => json!(["cycle", "audio"]),
            Self::Subtitle => json!(["cycle", "sub"]),
            Self::FullScreen => json!(["cycle", "fullscreen"]),
            Self::Quieter => json!(["add", "volume", -5]),
            Self::Louder => json!(["add", "volume", 5]),
            Self::SetVolume(vol) => json!(["set_property", "volume", vol.clamp(0., 200.)]),
            Self::ToggleMute => json!(["cycle", "mute"]),
            Self::SetSpeed(speed) => json!(["set_property", "speed", speed.clamp(0.1, 4.0)]),
            Self::SelectAudio(id) => json!(["set_property", "aid", id]),
            Self::SelectSub(Some(id)) => json!(["set_property", "sid", id]),
            Self::SelectSub(None) => json!(["set_property", "sid", "no"]),
            Self::AddSubDelay(delta) => json!(["add", "sub-delay", delta]),
            Self::AddSubScale(delta) => json!(["add", "sub-scale", delta]),
            Self::SetSubScale(scale) => json!(["set_property", "sub-scale", scale.clamp(0.5, 2.0)]),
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
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    os::{
        fd::OwnedFd,
        unix::{fs::FileExt, net::UnixStream},
    },
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Progress(f64, f64),
    State(PlaybackState),
    Stats(PlayerStats),
    Ended,
    Stopped,
    Error(String),
}

pub type VideoSink = async_channel::Sender<image::RgbaImage>;

const SHM_SLOTS: u32 = 3;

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

fn read_frame_timed(output: &mut impl Read) -> io::Result<(image::RgbaImage, u64)> {
    let mut header = [0u8; 8];
    output.read_exact(&mut header)?;
    let width = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let height = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
    if !valid_dimensions(width, height) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let started = Instant::now();
    let mut frame = image::RgbaImage::new(width, height);
    output.read_exact(frame.as_mut())?;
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

fn read_lf3_frame(shm: &File, desc: &ShmFrameDesc) -> io::Result<image::RgbaImage> {
    let mut frame = image::RgbaImage::new(desc.width, desc.height);
    shm.read_exact_at(frame.as_mut(), desc.offset)?;
    Ok(frame)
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
                let Ok(frame) = read_lf3_frame(shm_file, &desc) else {
                    break;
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
    Ok(std::thread::spawn(move || {
        pump_frames(
            output,
            protocol,
            shm.as_ref().map(tempfile::NamedTempFile::as_file),
            &tx,
            &counters,
        );
    }))
}

pub fn play(
    stream: Stream,
    start: f64,
    config: PlaybackConfig,
    video: Option<VideoSink>,
    controls: Receiver<Control>,
    mut emit: impl FnMut(Event),
) {
    let outcome = run(&stream, start, &config, video, controls, &mut emit).unwrap_or_else(|e| {
        Event::Error(if e.kind() == io::ErrorKind::NotFound {
            "Install mpv to play this stream.".into()
        } else {
            "Could not start or control mpv.".into()
        })
    });
    emit(outcome);
}

fn run(
    stream: &Stream,
    start: f64,
    config: &PlaybackConfig,
    video: Option<VideoSink>,
    controls: Receiver<Control>,
    emit: &mut impl FnMut(Event),
) -> io::Result<Event> {
    use reqwest::header::{HeaderName, HeaderValue};
    if stream.external || !matches!(stream.url.scheme(), "https" | "http" | "file") {
        return Ok(Event::Error("Unsupported stream link.".into()));
    }
    let mut headers = Vec::new();
    for (key, value) in &stream.headers {
        if key.parse::<HeaderName>().is_err() || value.parse::<HeaderValue>().is_err() {
            return Ok(Event::Error("Invalid stream headers.".into()));
        }
        headers.push(format!("{key}: {value}"));
    }
    let (mut ipc, child_socket) = UnixStream::pair()?;
    ipc.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut shm_file = None;
    let mut command = if video.is_some() {
        let helper = std::env::current_exe()?.with_file_name("lumenfin-video");
        let mut child = if helper.is_file() {
            Command::new(helper)
        } else {
            Command::new(env!("LUMENFIN_RENDERER"))
        };
        if let Ok(file) = create_shm_file() {
            child.arg("--shm").arg(file.path());
            shm_file = Some(file);
        }
        if cfg!(test) {
            child.arg("--no-audio");
            ipc.set_read_timeout(Some(Duration::from_secs(45)))?;
        }
        child.stdout(Stdio::piped());
        child
    } else {
        let mut child = Command::new("mpv");
        child
            .args([
                "--no-config",
                "--no-terminal",
                "--idle=yes",
                "--input-ipc-client=fd://0",
                "--no-ytdl",
                "--no-autoload-files",
                "--network-timeout=45",
                "--title=Lumenfin",
            ])
            .stdout(Stdio::null());
        if cfg!(test) {
            child.args(["--vo=null", "--ao=null"]);
            ipc.set_read_timeout(Some(Duration::from_secs(5)))?;
        }
        child
    };
    let mut child = command
        .stdin(Stdio::from(OwnedFd::from(child_socket)))
        .stderr(Stdio::null())
        .spawn()?;
    drop(command);
    let embedded = video.is_some();
    let counters = Arc::new(PipeCounters::default());
    let mut reader_thread = None;
    let outcome = (|| {
        if let Some(sink) = video {
            reader_thread = Some(frames(
                child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?,
                shm_file.take(),
                sink,
                counters.clone(),
            )?);
        }
        session(
            &mut ipc, stream, start, config, headers, controls, embedded, counters, emit,
        )
    })();
    drop(ipc);
    let _ = child.kill();
    child.wait()?;
    if let Some(handle) = reader_thread {
        let _ = handle.join();
    }
    outcome
}

fn send(ipc: &mut UnixStream, command: serde_json::Value) -> io::Result<()> {
    writeln!(ipc, "{}", json!({"command":command}))
}

#[allow(clippy::too_many_arguments)]
fn session(
    ipc: &mut UnixStream,
    stream: &Stream,
    start: f64,
    config: &PlaybackConfig,
    headers: Vec<String>,
    controls: Receiver<Control>,
    embedded: bool,
    counters: Arc<PipeCounters>,
    emit: &mut impl FnMut(Event),
) -> io::Result<Event> {
    if !headers.is_empty() {
        send(ipc, json!(["set_property", "http-header-fields", headers]))?;
    }
    for cmd in config.startup_commands() {
        send(ipc, cmd)?;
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
        (13, "estimated-vf-fps"),
        (14, "video-codec"),
        (15, "hwdec-current"),
        (16, "video-params/pixelformat"),
        (17, "frame-drop-count"),
        (18, "decoder-frame-drop-count"),
        (19, "avsync"),
        (20, "demuxer-cache-duration"),
        (21, "video-bitrate"),
        (22, "audio-bitrate"),
    ] {
        send(ipc, json!(["observe_property", id, prop]))?;
    }
    send(ipc, json!(["loadfile", stream.url.as_str()]))?;
    let prefs = config.prefs.sanitized();
    let mut duration = 0.;
    let mut last = None;
    let mut emitted_progress = false;
    let mut state = PlaybackState {
        speed: prefs.playback_speed,
        sub_scale: prefs.mpv_sub_scale(),
        ..Default::default()
    };
    let mut stats = PlayerStats {
        render_mode: if embedded {
            embedded_render_mode(counters.shm.load(Ordering::Relaxed), "")
        } else {
            "External mpv".into()
        },
        ..Default::default()
    };
    let mut controls = Some(controls);
    let mut loaded = false;
    let mut playing = false;
    for line in BufReader::new(ipc.try_clone()?).lines() {
        let msg: serde_json::Value = serde_json::from_str(&line?)?;
        if !loaded && msg["error"].as_str().is_some_and(|e| e != "success") {
            return Ok(Event::Error("mpv rejected the stream settings.".into()));
        }
        match msg["event"].as_str() {
            Some("file-loaded") => {
                if !loaded && start.is_finite() && start > 0. {
                    send(ipc, json!(["seek", start, "absolute+exact"]))?;
                }
                loaded = true;
                if !headers.is_empty() && !stream.subtitles.is_empty() {
                    send(ipc, json!(["set_property", "http-header-fields", []]))?;
                }
                let primary_lang = config.language.trim();
                let secondary_lang = prefs.secondary_sub_language.as_str();
                let has_primary_sub = !primary_lang.is_empty()
                    && stream.subtitles.iter().any(|s| {
                        matches!(s.url.scheme(), "http" | "https")
                            && primary_lang.eq_ignore_ascii_case(&s.lang)
                    });
                let mut preferred = false;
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
                    send(
                        ipc,
                        json!([
                            "sub-add",
                            subtitle.url.as_str(),
                            mode,
                            subtitle.lang,
                            subtitle.lang
                        ]),
                    )?;
                }
                if let Some(rx) = controls.take() {
                    let mut writer = ipc.try_clone()?;
                    std::thread::spawn(move || {
                        while let Ok(command) = rx.recv() {
                            if send(&mut writer, command.command()).is_err() {
                                break;
                            }
                        }
                    });
                }
            }
            Some("playback-restart") => playing = true,
            Some("property-change") => {
                let data = &msg["data"];
                let mut state_changed = false;
                match msg["name"].as_str() {
                    Some("duration") => {
                        if let Some(value) = data.as_f64().filter(|n| *n >= 0.) {
                            duration = value;
                        }
                    }
                    Some("time-pos") => {
                        if let Some(value) = data.as_f64().filter(|n| *n >= 0.)
                            && playing
                            && last.is_none_or(|prev: f64| (value - prev).abs() >= 0.5)
                        {
                            emit(Event::Progress(value, duration));
                            last = Some(value);
                            if !emitted_progress {
                                emitted_progress = true;
                                emit(Event::State(state.clone()));
                            }
                            stats.pipe_received = counters.received.load(Ordering::Relaxed);
                            stats.pipe_drops = counters.drops.load(Ordering::Relaxed);
                            stats.pipe_copy_us = counters.copy_us.load(Ordering::Relaxed);
                            if embedded {
                                stats.render_mode = embedded_render_mode(
                                    counters.shm.load(Ordering::Relaxed),
                                    &stats.hwdec,
                                );
                            }
                            emit(Event::Stats(stats.clone()));
                        }
                    }
                    Some("pause") => {
                        if let Some(v) = data.as_bool() {
                            state.paused = v;
                            state_changed = true;
                        }
                    }
                    Some("volume") => {
                        if let Some(v) = data.as_f64() {
                            state.volume = v;
                            state_changed = true;
                        }
                    }
                    Some("mute") => {
                        if let Some(v) = data.as_bool() {
                            state.muted = v;
                            state_changed = true;
                        }
                    }
                    Some("speed") => {
                        if let Some(v) = data.as_f64() {
                            state.speed = v;
                            state_changed = true;
                        }
                    }
                    Some("sub-delay") => {
                        if let Some(v) = data.as_f64() {
                            state.sub_delay = v;
                            state_changed = true;
                        }
                    }
                    Some("sub-scale") => {
                        if let Some(v) = data.as_f64() {
                            state.sub_scale = v;
                            state_changed = true;
                        }
                    }
                    Some("track-list") => {
                        if let Some(list) = data.as_array() {
                            state.tracks = list
                                .iter()
                                .filter_map(|t| {
                                    let kind = t["type"].as_str()?.to_owned();
                                    if kind != "audio" && kind != "sub" {
                                        return None;
                                    }
                                    Some(Track {
                                        id: t["id"].as_i64()?,
                                        kind,
                                        title: t["title"].as_str().unwrap_or_default().to_owned(),
                                        lang: t["lang"].as_str().unwrap_or_default().to_owned(),
                                        selected: t["selected"].as_bool().unwrap_or(false),
                                    })
                                })
                                .collect();
                            state_changed = true;
                        }
                    }
                    Some("dwidth") => {
                        if let Some(v) = data.as_u64() {
                            stats.width = u32::try_from(v).unwrap_or(0);
                        }
                    }
                    Some("dheight") => {
                        if let Some(v) = data.as_u64() {
                            stats.height = u32::try_from(v).unwrap_or(0);
                        }
                    }
                    Some("container-fps") => {
                        if let Some(v) = data.as_f64() {
                            stats.container_fps = v;
                        }
                    }
                    Some("estimated-vf-fps") => {
                        if let Some(v) = data.as_f64() {
                            stats.vf_fps = v;
                        }
                    }
                    Some("video-codec") => {
                        if let Some(v) = data.as_str() {
                            stats.codec = v.to_owned();
                        }
                    }
                    Some("hwdec-current") => {
                        stats.hwdec = data
                            .as_str()
                            .filter(|s| !s.is_empty() && *s != "no")
                            .unwrap_or("software")
                            .to_owned();
                        if embedded {
                            stats.render_mode = embedded_render_mode(
                                counters.shm.load(Ordering::Relaxed),
                                &stats.hwdec,
                            );
                        }
                    }
                    Some("video-params/pixelformat") => {
                        if let Some(v) = data.as_str() {
                            stats.pixel_format = v.to_owned();
                        }
                    }
                    Some("frame-drop-count") => {
                        if let Some(v) = data.as_u64() {
                            stats.mpv_vo_drops = v;
                        }
                    }
                    Some("decoder-frame-drop-count") => {
                        if let Some(v) = data.as_u64() {
                            stats.mpv_decoder_drops = v;
                        }
                    }
                    Some("avsync") => {
                        if let Some(v) = data.as_f64() {
                            stats.avsync_ms = v * 1000.0;
                        }
                    }
                    Some("demuxer-cache-duration") => {
                        if let Some(v) = data.as_f64() {
                            stats.cache_secs = v;
                        }
                    }
                    Some("video-bitrate") => {
                        if let Some(v) = data.as_f64() {
                            stats.video_bitrate_kbps = v / 1000.0;
                        }
                    }
                    Some("audio-bitrate") => {
                        if let Some(v) = data.as_f64() {
                            stats.audio_bitrate_kbps = v / 1000.0;
                        }
                    }
                    _ => {}
                }
                if state_changed && emitted_progress {
                    emit(Event::State(state.clone()));
                }
            }
            Some("end-file") => match msg["reason"].as_str() {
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
                url: Url::from_file_path(path).unwrap(),
                external: false,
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
    fn rejects_untrusted_headers_before_launch() {
        let stream = Stream {
            binge_group: None,
            name: "fixture".into(),
            description: String::new(),
            label: "fixture".into(),
            url: Url::parse("https://example.com/?secret=1").unwrap(),
            external: false,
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
            url: Url::from_file_path(path).unwrap(),
            external: false,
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
            url,
            external: false,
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
                next_video_countdown_secs: 10,
                audio_leveler: AudioLeveler::Off,
            },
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
        assert!(
            matches!(events.first(),Some(Event::Progress(t,_)) if *t >= 0.2),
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
                next_video_countdown_secs: 15,
                audio_leveler: AudioLeveler::Medium,
            },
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
        assert!(cmds.contains(&json!([
            "set_property",
            "af",
            "lavfi=[dynaudnorm=f=150:g=15:p=0.9:m=8:s=5]"
        ])));

        let default_cmds = PlaybackConfig::default().startup_commands();
        assert!(default_cmds.contains(&json!(["set_property", "af", ""])));

        assert_eq!(
            Control::SeekRelative(-15.0).command(),
            json!(["seek", -15.0, "relative+exact"])
        );
        assert_eq!(
            Control::SetSubScale(1.25).command(),
            json!(["set_property", "sub-scale", 1.25])
        );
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
            json!([
                "set_property",
                "af",
                "lavfi=[dynaudnorm=f=250:g=21:p=0.9:m=4:s=12]"
            ])
        );
        assert_eq!(
            Control::SetAudioLeveler(AudioLeveler::Strong).command(),
            json!([
                "set_property",
                "af",
                "lavfi=[dynaudnorm=f=100:g=11:p=0.92:m=14:s=3,equalizer=f=2500:width_type=o:w=1.5:g=3]"
            ])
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
            url: Url::from_file_path(path).unwrap(),
            external: false,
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

    #[test]
    fn lf3_shm_decode_reads_triple_buffered_slots() {
        use std::os::unix::fs::FileExt as _;

        let w = 16u32;
        let h = 8u32;
        let frame_bytes = (w * h * 4) as usize;
        let slot_bytes = (frame_bytes + 4095) & !4095;
        let shm = create_shm_file().unwrap();
        shm.as_file()
            .set_len((slot_bytes * SHM_SLOTS as usize) as u64)
            .unwrap();

        let mut wire = Vec::new();
        wire.extend_from_slice(b"LF3\n");
        for seq in 0u32..4 {
            let slot = seq % SHM_SLOTS;
            let offset = (slot as u64) * (slot_bytes as u64);
            let mut pixels = vec![0u8; frame_bytes];
            for chunk in pixels.as_chunks_mut::<4>().0 {
                *chunk = [(seq * 40) as u8, (slot * 70) as u8, 180, 255];
            }
            shm.as_file().write_all_at(&pixels, offset).unwrap();
            wire.extend_from_slice(&slot.to_be_bytes());
            wire.extend_from_slice(&w.to_be_bytes());
            wire.extend_from_slice(&h.to_be_bytes());
            wire.extend_from_slice(&(offset as u32).to_be_bytes());
            wire.extend_from_slice(&((offset >> 32) as u32).to_be_bytes());
            wire.extend_from_slice(&seq.to_be_bytes());
        }

        let mut cursor = io::Cursor::new(wire);
        let protocol = negotiate_protocol(&mut cursor, true).unwrap();
        assert_eq!(protocol, FrameProtocol::ShmLf3);
        let (tx, rx) = async_channel::bounded(4);
        let counters = PipeCounters::default();
        pump_frames(&mut cursor, protocol, Some(shm.as_file()), &tx, &counters);
        assert_eq!(counters.received.load(Ordering::Relaxed), 4);
        assert_eq!(counters.drops.load(Ordering::Relaxed), 0);
        // Slot 0 was overwritten by seq=3 before pump_frames ran on the pre-built buffer,
        // while slots 1 and 2 hold seq=1 and seq=2.
        let frames: Vec<_> = (0..4).map(|_| rx.recv_blocking().unwrap()).collect();
        for f in &frames {
            assert_eq!(f.dimensions(), (w, h));
            assert!(f.pixels().all(|p| p[3] == 255));
        }
        assert_eq!(frames[1].get_pixel(0, 0).0, [40, 70, 180, 255]);
        assert_eq!(frames[2].get_pixel(0, 0).0, [80, 140, 180, 255]);
        assert_eq!(frames[3].get_pixel(0, 0).0, [120, 0, 180, 255]);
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
        use std::os::unix::fs::FileExt as _;

        let width = 1920u32;
        let height = 1080u32;
        let frame_bytes = (width as usize) * (height as usize) * 4;
        let slot_bytes = (frame_bytes + 4095) & !4095;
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
            .set_len((slot_bytes * SHM_SLOTS as usize) as u64)
            .unwrap();
        for slot in 0..SHM_SLOTS {
            shm.as_file()
                .write_all_at(&source, u64::from(slot) * (slot_bytes as u64))
                .unwrap();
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
                    let offset = u64::from(slot) * (slot_bytes as u64);
                    let mut desc = [0u8; 24];
                    desc[0..4].copy_from_slice(&slot.to_be_bytes());
                    desc[4..8].copy_from_slice(&width.to_be_bytes());
                    desc[8..12].copy_from_slice(&height.to_be_bytes());
                    desc[12..16].copy_from_slice(&(offset as u32).to_be_bytes());
                    desc[16..20].copy_from_slice(&((offset >> 32) as u32).to_be_bytes());
                    desc[20..24].copy_from_slice(&(seq as u32).to_be_bytes());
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
                    let offset = u64::from(slot) * (slot_bytes as u64);
                    let mut desc = [0u8; 24];
                    desc[0..4].copy_from_slice(&slot.to_be_bytes());
                    desc[4..8].copy_from_slice(&width.to_be_bytes());
                    desc[8..12].copy_from_slice(&height.to_be_bytes());
                    desc[12..16].copy_from_slice(&(offset as u32).to_be_bytes());
                    desc[16..20].copy_from_slice(&((offset >> 32) as u32).to_be_bytes());
                    desc[20..24].copy_from_slice(&(seq as u32).to_be_bytes());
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
                    && !s.external
                    && s.url.scheme() == "https"
                    && s.url.path().contains("/torbox/")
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
