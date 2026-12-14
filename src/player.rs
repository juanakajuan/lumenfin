use crate::{
    addon::Stream,
    store::{PlayerPrefs, css_hex_to_mpv_argb},
};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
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
        let mut cmds = Vec::with_capacity(10);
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
}
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Command, Stdio},
    time::Duration,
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

fn read_frame(output: &mut impl Read) -> io::Result<image::RgbaImage> {
    let mut bytes = [0; 4];
    output.read_exact(&mut bytes)?;
    let width = u32::from_be_bytes(bytes);
    output.read_exact(&mut bytes)?;
    let height = u32::from_be_bytes(bytes);
    if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) || width * height > 8192 * 4320
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut frame = image::RgbaImage::new(width, height);
    output.read_exact(frame.as_mut())?;
    Ok(frame)
}

fn frames(
    mut output: std::process::ChildStdout,
    tx: VideoSink,
    counters: Arc<PipeCounters>,
) -> io::Result<()> {
    let mut header = [0; 4];
    output.read_exact(&mut header)?;
    if &header != b"LF2\n" {
        return Err(io::ErrorKind::InvalidData.into());
    }
    std::thread::spawn(move || {
        while !tx.is_closed() {
            let Ok(frame) = read_frame(&mut output) else {
                break;
            };
            counters.received.fetch_add(1, Ordering::Relaxed);
            if let Err(async_channel::TrySendError::Full(_)) = tx.try_send(frame) {
                counters.drops.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
    Ok(())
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
    let mut command = if video.is_some() {
        let helper = std::env::current_exe()?.with_file_name("lumenfin-video");
        let mut child = if helper.is_file() {
            Command::new(helper)
        } else {
            Command::new(env!("LUMENFIN_RENDERER"))
        };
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
    let outcome = (|| {
        if let Some(sink) = video {
            frames(
                child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?,
                sink,
                counters.clone(),
            )?;
        }
        session(
            &mut ipc, stream, start, config, headers, controls, embedded, counters, emit,
        )
    })();
    drop(ipc);
    let _ = child.kill();
    child.wait()?;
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
            "Embedded SW Pipe".into()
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
