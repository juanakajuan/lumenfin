use super::{
    Control, ControlAction, Event, PlaybackConfig, PlaybackState, PlayerStats, Track,
    shm::{PipeCounters, embedded_render_mode, native_render_mode},
    subtitles::{SubtitleCoordinator, spawn_subtitle_loader},
};
use crate::addon::Stream;
use serde::Deserialize;
use serde_json::json;
use std::{
    borrow::Cow,
    io::{self, BufRead, BufReader, BufWriter, Write},
    os::unix::net::UnixStream,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

const QUIT_WAIT_TIMEOUT: Duration = Duration::from_millis(250);
const QUIT_POLL_INTERVAL: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub(super) enum ObservedProp {
    Duration = 1,
    TimePos = 2,
    Pause = 3,
    Volume = 4,
    Mute = 5,
    Speed = 6,
    SubDelay = 7,
    SubScale = 8,
    TrackList = 9,
    ChapterList = 10,
    Dwidth = 11,
    Dheight = 12,
    ContainerFps = 13,
    VideoCodec = 14,
    HwdecCurrent = 15,
    PixelFormat = 16,
    FrameDropCount = 17,
    DecoderFrameDropCount = 18,
    EstimatedVfFps = 19,
    Avsync = 20,
    DemuxerCacheDuration = 21,
    VideoBitrate = 22,
    AudioBitrate = 23,
}

const OBSERVED_PROP_TABLE: &[(ObservedProp, &str)] = &[
    (ObservedProp::Duration, "duration"),
    (ObservedProp::TimePos, "time-pos"),
    (ObservedProp::Pause, "pause"),
    (ObservedProp::Volume, "volume"),
    (ObservedProp::Mute, "mute"),
    (ObservedProp::Speed, "speed"),
    (ObservedProp::SubDelay, "sub-delay"),
    (ObservedProp::SubScale, "sub-scale"),
    (ObservedProp::TrackList, "track-list"),
    (ObservedProp::ChapterList, "chapter-list"),
    (ObservedProp::Dwidth, "dwidth"),
    (ObservedProp::Dheight, "dheight"),
    (ObservedProp::ContainerFps, "container-fps"),
    (ObservedProp::VideoCodec, "video-codec"),
    (ObservedProp::HwdecCurrent, "hwdec-current"),
    (ObservedProp::PixelFormat, "video-params/pixelformat"),
    (ObservedProp::FrameDropCount, "frame-drop-count"),
    (
        ObservedProp::DecoderFrameDropCount,
        "decoder-frame-drop-count",
    ),
    (ObservedProp::EstimatedVfFps, "estimated-vf-fps"),
    (ObservedProp::Avsync, "avsync"),
    (ObservedProp::DemuxerCacheDuration, "demuxer-cache-duration"),
    (ObservedProp::VideoBitrate, "video-bitrate"),
    (ObservedProp::AudioBitrate, "audio-bitrate"),
];

impl ObservedProp {
    pub(super) const STARTUP_COUNT: usize = 18;

    pub(super) fn startup_entries() -> &'static [(Self, &'static str)] {
        &OBSERVED_PROP_TABLE[..Self::STARTUP_COUNT]
    }

    pub(super) fn telemetry_entries() -> &'static [(Self, &'static str)] {
        &OBSERVED_PROP_TABLE[Self::STARTUP_COUNT..]
    }

    pub(super) const fn id(self) -> u64 {
        self as u64
    }

    pub(super) fn from_mpv_name(name: &str) -> Option<Self> {
        OBSERVED_PROP_TABLE
            .iter()
            .find_map(|&(prop, mpv_name)| (mpv_name == name).then_some(prop))
    }
}

pub(super) fn write_command(
    ipc: &mut impl Write,
    command: serde_json::Value,
    request_id: Option<u64>,
) -> io::Result<()> {
    match request_id {
        Some(id) => writeln!(ipc, "{}", json!({"command": command, "request_id": id})),
        None => writeln!(ipc, "{}", json!({"command": command})),
    }
}

pub(super) fn send(
    ipc: &Mutex<UnixStream>,
    command: serde_json::Value,
    request_id: Option<u64>,
) -> io::Result<()> {
    let mut guard = ipc.lock().unwrap_or_else(|e| e.into_inner());
    write_command(&mut *guard, command, request_id)
}

fn send_stats_telemetry(ipc: &Mutex<UnixStream>, enabled: bool) -> io::Result<()> {
    let mut guard = ipc.lock().unwrap_or_else(|e| e.into_inner());
    let mut writer = BufWriter::new(&mut *guard);
    for &(prop, name) in ObservedProp::telemetry_entries() {
        let cmd = if enabled {
            json!(["observe_property", prop.id(), name])
        } else {
            json!(["unobserve_property", prop.id()])
        };
        write_command(&mut writer, cmd, None)?;
    }
    writer.flush()
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum IpcData<'a> {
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

    pub(super) fn into_tracks(self) -> Option<Vec<Track>> {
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

    pub(super) fn into_chapters(self) -> Option<Vec<crate::skip_segments::MediaChapter>> {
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
pub(super) struct IpcMessage<'a> {
    pub(super) request_id: Option<u64>,
    #[serde(borrow)]
    pub(super) error: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub(super) event: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub(super) name: Option<Cow<'a, str>>,
    #[serde(borrow)]
    pub(super) reason: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    pub(super) data: Option<IpcData<'a>>,
}

pub(super) fn shutdown_child(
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

pub(super) struct SessionRuntime {
    pub(super) ipc_reader: UnixStream,
    pub(super) ipc_writer: Arc<Mutex<UnixStream>>,
    pub(super) session_done: Arc<AtomicBool>,
    pub(super) controls: Receiver<Control>,
    pub(super) embedded: bool,
    pub(super) counters: Arc<PipeCounters>,
    pub(super) native_handle: Option<wayland_video::WaylandVideoHandle>,
}

struct SessionTracker {
    duration: f64,
    last_progress: Option<f64>,
    state: PlaybackState,
    stats: PlayerStats,
    last_shm: bool,
    loaded: bool,
    playing: bool,
    embedded: bool,
    counters: Arc<PipeCounters>,
    native_handle: Option<wayland_video::WaylandVideoHandle>,
}

impl SessionTracker {
    fn new(
        config: &PlaybackConfig,
        embedded: bool,
        counters: Arc<PipeCounters>,
        native_handle: Option<wayland_video::WaylandVideoHandle>,
    ) -> Self {
        let prefs = &config.prefs;
        let last_shm = counters.shm.load(Ordering::Relaxed);
        let mut tracker = Self {
            duration: 0.0,
            last_progress: None,
            state: PlaybackState {
                volume: prefs.volume,
                speed: prefs.playback_speed,
                sub_scale: prefs.mpv_sub_scale(),
                ..Default::default()
            },
            stats: PlayerStats::default(),
            last_shm,
            loaded: false,
            playing: false,
            embedded,
            counters,
            native_handle,
        };
        tracker.refresh_render_mode(true);
        tracker
    }

    fn refresh_render_mode(&mut self, force: bool) {
        if self.native_handle.is_some() {
            if force {
                self.stats.render_mode = native_render_mode(&self.stats.hwdec);
            }
        } else if self.embedded {
            let shm_now = self.counters.shm.load(Ordering::Relaxed);
            if force || shm_now != self.last_shm {
                self.last_shm = shm_now;
                self.stats.render_mode = embedded_render_mode(shm_now, &self.stats.hwdec);
            }
        } else if force {
            self.stats.render_mode = "External mpv".into();
        }
    }

    fn apply_property_change(
        &mut self,
        prop: ObservedProp,
        data: Option<IpcData<'_>>,
        emit: &mut impl FnMut(Event),
    ) {
        let mut state_changed = false;
        match prop {
            ObservedProp::Duration => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64).filter(|n| *n >= 0.) {
                    self.duration = v;
                }
            }
            ObservedProp::TimePos => {
                if let Some(value) = data.as_ref().and_then(IpcData::as_f64).filter(|n| *n >= 0.)
                    && self.playing
                    && self
                        .last_progress
                        .is_none_or(|prev| (value - prev).abs() >= 0.5)
                {
                    emit(Event::Progress(value, self.duration));
                    self.last_progress = Some(value);
                    self.stats.pipe_received = self.counters.received.load(Ordering::Relaxed);
                    self.stats.pipe_drops = self.counters.drops.load(Ordering::Relaxed);
                    self.stats.pipe_copy_us = self.counters.copy_us.load(Ordering::Relaxed);
                    self.refresh_render_mode(false);
                    emit(Event::Stats(self.stats.clone()));
                }
            }
            ObservedProp::Pause => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_bool) {
                    self.state.paused = v;
                    state_changed = true;
                    if let Some(handle) = &self.native_handle {
                        handle.reset_telemetry_gap();
                    }
                }
            }
            ObservedProp::Volume => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.state.volume = v;
                    state_changed = true;
                }
            }
            ObservedProp::Mute => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_bool) {
                    self.state.muted = v;
                    state_changed = true;
                }
            }
            ObservedProp::Speed => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.state.speed = v;
                    state_changed = true;
                    if let Some(handle) = &self.native_handle {
                        handle.set_target_fps(self.stats.container_fps * self.state.speed);
                    }
                }
            }
            ObservedProp::SubDelay => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.state.sub_delay = v;
                    state_changed = true;
                }
            }
            ObservedProp::SubScale => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.state.sub_scale = v;
                    state_changed = true;
                }
            }
            ObservedProp::TrackList => {
                if let Some(tracks) = data.and_then(IpcData::into_tracks) {
                    self.state.tracks = tracks;
                    state_changed = true;
                }
            }
            ObservedProp::ChapterList => {
                if let Some(chapters) = data.and_then(IpcData::into_chapters) {
                    self.state.chapters = chapters;
                    state_changed = true;
                }
            }
            ObservedProp::Dwidth => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_u64) {
                    self.stats.width = u32::try_from(v).unwrap_or(0);
                }
            }
            ObservedProp::Dheight => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_u64) {
                    self.stats.height = u32::try_from(v).unwrap_or(0);
                }
            }
            ObservedProp::ContainerFps => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.stats.container_fps = v;
                    if let Some(handle) = &self.native_handle {
                        handle.set_target_fps(self.stats.container_fps * self.state.speed);
                    }
                }
            }
            ObservedProp::EstimatedVfFps => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.stats.vf_fps = v;
                }
            }
            ObservedProp::VideoCodec => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_str) {
                    self.stats.codec = v.to_owned();
                }
            }
            ObservedProp::HwdecCurrent => {
                let next_hwdec = data
                    .as_ref()
                    .and_then(IpcData::as_str)
                    .filter(|s| !s.is_empty() && *s != "no")
                    .unwrap_or("software");
                if self.stats.hwdec != next_hwdec {
                    self.stats.hwdec = next_hwdec.to_owned();
                    self.refresh_render_mode(true);
                }
            }
            ObservedProp::PixelFormat => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_str) {
                    self.stats.pixel_format = v.to_owned();
                }
            }
            ObservedProp::FrameDropCount => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_u64) {
                    self.stats.mpv_vo_drops = v;
                }
            }
            ObservedProp::DecoderFrameDropCount => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_u64) {
                    self.stats.mpv_decoder_drops = v;
                }
            }
            ObservedProp::Avsync => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.stats.avsync_ms = v * 1000.0;
                }
            }
            ObservedProp::DemuxerCacheDuration => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.stats.cache_secs = v;
                }
            }
            ObservedProp::VideoBitrate => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.stats.video_bitrate_kbps = v / 1000.0;
                }
            }
            ObservedProp::AudioBitrate => {
                if let Some(v) = data.as_ref().and_then(IpcData::as_f64) {
                    self.stats.audio_bitrate_kbps = v / 1000.0;
                }
            }
        }
        if state_changed && self.loaded {
            emit(Event::State(self.state.clone()));
        }
    }
}

fn send_startup_batch(
    ipc_writer: &Mutex<UnixStream>,
    stream_url: &str,
    start: f64,
    config: &PlaybackConfig,
    headers: &[String],
) -> io::Result<u64> {
    let mut next_request_id = 1u64;
    let mut guard = ipc_writer.lock().unwrap_or_else(|e| e.into_inner());
    let mut writer = BufWriter::new(&mut *guard);
    let mut send_startup = |command: serde_json::Value| -> io::Result<()> {
        let id = next_request_id;
        next_request_id += 1;
        write_command(&mut writer, command, Some(id))
    };
    if !headers.is_empty() {
        send_startup(json!(["set_property", "http-header-fields", headers]))?;
    }
    if start.is_finite() && start > 0.0 {
        send_startup(json!(["set_property", "start", start.to_string()]))?;
    }
    for cmd in config.startup_commands() {
        send_startup(cmd)?;
    }
    for &(prop, name) in ObservedProp::startup_entries() {
        send_startup(json!(["observe_property", prop.id(), name]))?;
    }
    send_startup(json!(["loadfile", stream_url]))?;
    writer.flush()?;
    Ok(next_request_id - 1)
}

fn spawn_control_forwarder(
    controls: Receiver<Control>,
    ipc_writer: Arc<Mutex<UnixStream>>,
    session_done: Arc<AtomicBool>,
    sub_coordinator: Arc<Mutex<SubtitleCoordinator>>,
    user_selected_sub: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        while let Ok(command) = controls.recv() {
            if session_done.load(Ordering::Acquire) {
                break;
            }
            if matches!(command, Control::SelectSub(_) | Control::Subtitle) {
                sub_coordinator
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .mark_user_selected();
            }
            let write_res = match command.into_action() {
                ControlAction::Telemetry(enabled) => send_stats_telemetry(&ipc_writer, enabled),
                ControlAction::Ipc(payload) => send(&ipc_writer, payload, None),
                ControlAction::AddSubtitles(subs) => {
                    let batch = sub_coordinator
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .on_add_subtitles(subs);
                    if let Some(batch) = batch {
                        spawn_subtitle_loader(
                            batch,
                            Arc::clone(&ipc_writer),
                            Arc::clone(&session_done),
                            Arc::clone(&user_selected_sub),
                        );
                    }
                    Ok(())
                }
            };
            if write_res.is_err() {
                break;
            }
        }
    });
}

pub(super) fn session(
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
    let startup_max_request_id =
        send_startup_batch(&ipc_writer, stream_url.as_str(), start, config, &headers)?;

    let user_selected_sub = Arc::new(AtomicBool::new(false));
    let sub_coordinator = Arc::new(Mutex::new(SubtitleCoordinator::new(
        &config.language,
        &config.prefs.secondary_sub_language,
        Arc::clone(&user_selected_sub),
    )));

    spawn_control_forwarder(
        controls,
        Arc::clone(&ipc_writer),
        Arc::clone(&session_done),
        Arc::clone(&sub_coordinator),
        Arc::clone(&user_selected_sub),
    );

    let mut tracker = SessionTracker::new(config, embedded, counters, native_handle);
    let mut reader = BufReader::new(ipc_reader);
    let mut line = String::with_capacity(512);
    let outcome = loop {
        line.clear();
        if let Err(err) = reader.read_line(&mut line) {
            break Err(err);
        }
        if line.is_empty() {
            break Ok(Event::Error("The player closed unexpectedly.".into()));
        }
        let msg: IpcMessage<'_> = match serde_json::from_str(&line) {
            Ok(msg) => msg,
            Err(err) => break Err(err.into()),
        };
        let is_startup_reply = msg
            .request_id
            .is_some_and(|id| (1..=startup_max_request_id).contains(&id));
        if !tracker.loaded
            && is_startup_reply
            && msg.error.as_deref().is_some_and(|e| e != "success")
        {
            break Ok(Event::Error("mpv rejected the stream settings.".into()));
        }
        match msg.event.as_deref() {
            Some("file-loaded") => {
                if !tracker.loaded {
                    tracker.loaded = true;
                    let batch = sub_coordinator
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .on_file_loaded(&stream.subtitles);
                    if let Some(batch) = batch {
                        spawn_subtitle_loader(
                            batch,
                            Arc::clone(&ipc_writer),
                            Arc::clone(&session_done),
                            Arc::clone(&user_selected_sub),
                        );
                    }
                }
                emit(Event::State(tracker.state.clone()));
            }
            Some("playback-restart") => tracker.playing = true,
            Some("property-change") => {
                if let Some(prop) = msg.name.as_deref().and_then(ObservedProp::from_mpv_name) {
                    tracker.apply_property_change(prop, msg.data, emit);
                    if prop == ObservedProp::TrackList {
                        sub_coordinator
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .observe_tracks(&tracker.state.tracks);
                    }
                }
            }
            Some("end-file") => match msg.reason.as_deref() {
                Some("eof") if tracker.loaded => break Ok(Event::Ended),
                Some("redirect") => continue,
                Some("stop" | "quit") => break Ok(Event::Stopped),
                _ => {
                    break Ok(Event::Error(
                        "Playback failed. Try a different stream.".into(),
                    ));
                }
            },
            Some("shutdown") => break Ok(Event::Stopped),
            _ => {}
        }
    };
    *sub_temp_dir = sub_coordinator
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .temp_dir();
    outcome
}
