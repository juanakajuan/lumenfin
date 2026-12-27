mod config;
mod ipc;
mod shm;
mod subtitles;
#[cfg(test)]
mod tests_integration;
#[cfg(test)]
mod tests_unit;

pub use config::{
    PlaybackConfig, css_hex_to_mpv_argb, custom_mpv_config_path, ensure_custom_mpv_config_file,
};

use crate::{
    addon::{Stream, Subtitle},
    store::{
        AudioChannels, AudioLeveler, PLAYBACK_SPEED_DEFAULT, PLAYBACK_SPEED_MAX,
        PLAYBACK_SPEED_MIN, SUB_DELAY_MAX, SUB_DELAY_MIN, SUB_SIZE_DEFAULT, SUB_SIZE_MAX,
        SUB_SIZE_MIN, sanitize_volume,
    },
};
use config::{
    LaunchOptions, build_embedded_video_command, build_external_mpv_command,
    resolve_custom_mpv_config_path,
};
use ipc::{SessionRuntime, send, session, shutdown_child};
use serde_json::json;
use shm::{PipeCounters, create_shm_file, force_shm_backend, frames};
use std::{
    io,
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
    time::Duration,
};

const SPEED_MIN: f64 = PLAYBACK_SPEED_MIN;
const SPEED_MAX: f64 = PLAYBACK_SPEED_MAX;
const SPEED_DEFAULT: f64 = PLAYBACK_SPEED_DEFAULT;
const SUB_SCALE_MIN: f64 = SUB_SIZE_MIN as f64 / 100.0;
const SUB_SCALE_MAX: f64 = SUB_SIZE_MAX as f64 / 100.0;
const SUB_SCALE_DEFAULT: f64 = SUB_SIZE_DEFAULT as f64 / 100.0;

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
    SetSubDelay(f64),
    SetSubScale(f64),
    SetSubPos(i64),
    SetSubFont(&'static str),
    SetSubColor(String),
    SetSubBackColor(String),
    SetSubBorderColor(String),
    SetSubBorderSize(f64),
    SetSubBorderStyle(&'static str),
    SetSubShadowOffset(f64),
    SetSubBold(bool),
    SetSubAssOverride(bool),
    SetAudioLeveler(AudioLeveler),
    SetAudioChannels(AudioChannels),
    SetStatsTelemetry(bool),
    AddSubtitles(Vec<Subtitle>),
    Stop,
}

pub(super) enum ControlAction {
    Ipc(serde_json::Value),
    Telemetry(bool),
    AddSubtitles(Vec<Subtitle>),
}

impl Control {
    pub(super) fn into_action(self) -> ControlAction {
        let payload = match self {
            Self::SetStatsTelemetry(enabled) => return ControlAction::Telemetry(enabled),
            Self::AddSubtitles(subtitles) => return ControlAction::AddSubtitles(subtitles),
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
            Self::SetSubDelay(delay) => {
                let delay = if delay.is_finite() {
                    delay.clamp(SUB_DELAY_MIN, SUB_DELAY_MAX)
                } else {
                    0.0
                };
                json!(["set_property", "sub-delay", delay])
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
            Self::SetSubFont(font) => json!(["set_property", "sub-font", font]),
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
            Self::SetSubBorderSize(size) => {
                let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
                json!(["set_property", "sub-border-size", size])
            }
            Self::SetSubBorderStyle(style) => {
                json!(["set_property", "sub-border-style", style])
            }
            Self::SetSubShadowOffset(offset) => {
                let offset = if offset.is_finite() {
                    offset.max(0.0)
                } else {
                    0.0
                };
                json!(["set_property", "sub-shadow-offset", offset])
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
            Self::Stop => json!(["stop"]),
        };
        ControlAction::Ipc(payload)
    }

    #[cfg(test)]
    pub(super) fn command(self) -> serde_json::Value {
        match self.into_action() {
            ControlAction::Ipc(value) => value,
            ControlAction::Telemetry(_) => {
                panic!("SetStatsTelemetry does not map to a single IPC command")
            }
            ControlAction::AddSubtitles(_) => {
                panic!("AddSubtitles does not map to a single IPC command")
            }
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

#[cfg(test)]
pub fn play(
    stream: Stream,
    start: f64,
    config: PlaybackConfig,
    video: Option<VideoSink>,
    controls: Receiver<Control>,
    emit: impl FnMut(Event),
) {
    let launch = LaunchOptions::for_test(video.is_some());
    play_with_options(stream, start, config, video, None, launch, controls, emit);
}

pub fn play_with_native(
    stream: Stream,
    start: f64,
    config: PlaybackConfig,
    video: Option<VideoSink>,
    native_target: Option<NativePlaybackTarget>,
    controls: Receiver<Control>,
    emit: impl FnMut(Event),
) {
    play_with_options(
        stream,
        start,
        config,
        video,
        native_target,
        LaunchOptions::production(),
        controls,
        emit,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "Entry point forwards stream, timing, config, render targets, launch options, and callbacks into run."
)]
fn play_with_options(
    stream: Stream,
    start: f64,
    config: PlaybackConfig,
    video: Option<VideoSink>,
    native_target: Option<NativePlaybackTarget>,
    launch: LaunchOptions,
    controls: Receiver<Control>,
    mut emit: impl FnMut(Event),
) {
    let outcome = run(
        &stream,
        start,
        &config,
        video,
        native_target,
        launch,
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

#[expect(
    clippy::too_many_arguments,
    reason = "Session orchestrator binds stream, targets, launch options, control channel, and event sink."
)]
fn run(
    stream: &Stream,
    start: f64,
    config: &PlaybackConfig,
    video: Option<VideoSink>,
    native_target: Option<NativePlaybackTarget>,
    launch: LaunchOptions,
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
    let config = &PlaybackConfig {
        prefs: config.prefs.sanitized(),
        ..config.clone()
    };
    let prefs = &config.prefs;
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
            launch.headless,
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
            build_embedded_video_command(
                shm_file.as_ref().map(|file| file.path()),
                prefs.hwdec_mode,
                custom_config.as_deref(),
                launch,
            )?
        } else {
            build_external_mpv_command(prefs.hwdec_mode, custom_config.as_deref(), launch)
        };
        if let Some(timeout) = launch.ipc_read_timeout {
            ipc.set_read_timeout(Some(timeout))?;
        }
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
    let sub_temp_dirs = Arc::new(Mutex::new(Vec::new()));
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
                sub_temp_dirs: Arc::clone(&sub_temp_dirs),
                controls,
                embedded,
                counters,
                native_handle: native_handle.clone(),
            },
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
    drop(sub_temp_dirs);
    if let Some(handle) = reader_thread {
        let _ = handle.join();
    }
    outcome
}
