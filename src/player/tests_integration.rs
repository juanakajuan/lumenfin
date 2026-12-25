use super::{
    config::{LaunchOptions, build_embedded_video_command, build_external_mpv_command},
    ipc::{SessionRuntime, send, session, shutdown_child},
    shm::{PipeCounters, create_shm_file, frames},
    *,
};
use crate::store::{AudioChannels, AudioLeveler, HwdecMode, PlayerPrefs};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::{
        fd::OwnedFd,
        unix::{fs::PermissionsExt, net::UnixStream},
    },
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use url::Url;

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
    let sub_gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let sub_gate_srv = Arc::clone(&sub_gate);
    let post_seek_seen = Arc::new(AtomicBool::new(false));
    let post_seek_flag = Arc::clone(&post_seek_seen);
    let requests = Arc::new(Mutex::new(Vec::<(String, bool)>::new()));
    let recorded = Arc::clone(&requests);
    let seg_wav = Arc::new(make_wav_bytes(10));
    let base_for_srv = base_url.clone();

    let server_thread = thread::spawn(move || {
        let mut workers = Vec::new();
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
                let (lock, cvar) = &*sub_gate_srv;
                *lock.lock().unwrap() = true;
                cvar.notify_all();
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
            } else if let Some(seg_num) = path
                .strip_prefix("/seg")
                .and_then(|s| s.strip_suffix(".wav"))
                .and_then(|n| n.parse::<u32>().ok())
            {
                let sub_ready = *sub_gate_srv.0.lock().unwrap();
                if sub_ready && seg_num >= 40 {
                    post_seek_flag.store(true, Ordering::Release);
                }
                if !sub_ready && seg_num >= 3 {
                    let gate = Arc::clone(&sub_gate_srv);
                    let stop = Arc::clone(&stop_flag);
                    let wav = Arc::clone(&seg_wav);
                    workers.push(thread::spawn(move || {
                        let (lock, cvar) = &*gate;
                        let guard = lock.lock().unwrap();
                        let _ = cvar.wait_timeout_while(
                            guard,
                            Duration::from_secs(3),
                            |ready| !*ready && !stop.load(Ordering::Acquire),
                        );
                        let _ = write!(
                            socket,
                            "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            wav.len()
                        );
                        let _ = socket.write_all(&wav);
                    }));
                } else {
                    let _ = write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        seg_wav.len()
                    );
                    let _ = socket.write_all(&seg_wav);
                }
            } else {
                let _ = write!(
                    socket,
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        }
        for worker in workers {
            let _ = worker.join();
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
    sub_gate.1.notify_all();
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
        build_external_mpv_command(hwdec_mode, custom_config, LaunchOptions::for_test(false)),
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
        build_embedded_video_command(
            None,
            hwdec_mode,
            custom_config,
            LaunchOptions::for_test(true),
        )
        .unwrap(),
        Some(b"LF2\n"),
        commands,
    )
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

#[test]
fn late_add_subtitles_attaches_live_respects_manual_off_and_streams_past_stalled_url() {
    use crate::addon::Subtitle;

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let stop_server = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop_server);
    let release_stall = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let release_srv = Arc::clone(&release_stall);

    let server_thread = thread::spawn(move || {
        let mut workers = Vec::new();
        while !stop_flag.load(Ordering::Acquire) {
            let Ok((mut socket, _)) = server.accept() else {
                break;
            };
            if stop_flag.load(Ordering::Acquire) {
                break;
            }
            let stop_w = Arc::clone(&stop_flag);
            let rel_w = Arc::clone(&release_srv);
            workers.push(thread::spawn(move || {
                let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
                let req_lines: Vec<String> = BufReader::new(&socket)
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect();
                let path = req_lines
                    .first()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or_default();
                if path == "/stall.vtt" {
                    let (lock, cvar) = &*rel_w;
                    let guard = lock.lock().unwrap();
                    let _ = cvar.wait_timeout_while(guard, Duration::from_secs(10), |done| {
                        !*done && !stop_w.load(Ordering::Acquire)
                    });
                    return;
                }
                let body = "WEBVTT\r\n\r\n00:00:00.000 --> 00:00:10.000\r\nHello\r\n";
                let _ = write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/vtt\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
            }));
        }
        for w in workers {
            let _ = w.join();
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let wav_path = dir.path().join("late_subs.wav");
    std::fs::write(&wav_path, make_wav_bytes(6)).unwrap();
    let stream = Stream {
        binge_group: None,
        name: "clip".into(),
        description: String::new(),
        label: "clip".into(),
        source: crate::addon::StreamSource::Direct(Url::from_file_path(&wav_path).unwrap()),
        informational: false,
        headers: Default::default(),
        subtitles: vec![],
    };

    let (tx, rx) = std::sync::mpsc::channel();
    let mut sent_late = false;
    let mut saw_selected_eng = false;
    let mut saw_fast_auto_past_stall = false;
    let mut sent_at = None;
    let mut fast_attached_elapsed = None;
    play(
        stream.clone(),
        0.0,
        PlaybackConfig {
            language: "eng".into(),
            ..Default::default()
        },
        None,
        rx,
        |e| {
            if let Event::State(state) = &e {
                if !sent_late {
                    sent_late = true;
                    sent_at = Some(Instant::now());
                    let _ = tx.send(Control::AddSubtitles(vec![
                        Subtitle {
                            lang: "eng".into(),
                            url: Url::parse(&format!("{base_url}/eng.vtt")).unwrap(),
                        },
                        Subtitle {
                            lang: "fra".into(),
                            url: Url::parse(&format!("{base_url}/stall.vtt")).unwrap(),
                        },
                        Subtitle {
                            lang: "spa".into(),
                            url: Url::parse(&format!("{base_url}/spa.vtt")).unwrap(),
                        },
                    ]));
                }
                let has_selected_eng = state
                    .tracks
                    .iter()
                    .any(|t| t.kind == "sub" && t.lang == "eng" && t.selected);
                let has_spa = state
                    .tracks
                    .iter()
                    .any(|t| t.kind == "sub" && t.lang == "spa");
                if has_selected_eng {
                    saw_selected_eng = true;
                }
                if has_spa && !saw_fast_auto_past_stall {
                    saw_fast_auto_past_stall = true;
                    fast_attached_elapsed = sent_at.map(|t| t.elapsed());
                }
                if saw_selected_eng && saw_fast_auto_past_stall {
                    let _ = tx.send(Control::Stop);
                }
            }
        },
    );
    assert!(saw_selected_eng, "late preferred subtitle was not auto-selected");
    assert!(
        saw_fast_auto_past_stall,
        "fast auto subtitle did not attach while sibling URL stalled"
    );
    assert!(
        fast_attached_elapsed.is_some_and(|d| d < Duration::from_secs(3)),
        "fast auto subtitle waited on stalled sibling: {fast_attached_elapsed:?}"
    );

    let (tx2, rx2) = std::sync::mpsc::channel();
    let mut sent_manual_off = false;
    let mut saw_late_unselected = false;
    play(
        stream,
        0.0,
        PlaybackConfig {
            language: "eng".into(),
            ..Default::default()
        },
        None,
        rx2,
        |e| {
            if let Event::State(state) = &e {
                if !sent_manual_off {
                    sent_manual_off = true;
                    let _ = tx2.send(Control::SelectSub(None));
                    let _ = tx2.send(Control::AddSubtitles(vec![Subtitle {
                        lang: "eng".into(),
                        url: Url::parse(&format!("{base_url}/eng2.vtt")).unwrap(),
                    }]));
                }
                if let Some(sub) = state
                    .tracks
                    .iter()
                    .find(|t| t.kind == "sub" && t.lang == "eng")
                {
                    assert!(
                        !sub.selected,
                        "late subtitle overrode manual SelectSub(None): {state:?}"
                    );
                    saw_late_unselected = true;
                    let _ = tx2.send(Control::Stop);
                }
            }
        },
    );
    assert!(
        saw_late_unselected,
        "late subtitle was not added to track list after manual off"
    );

    stop_server.store(true, Ordering::Release);
    *release_stall.0.lock().unwrap() = true;
    release_stall.1.notify_all();
    let _ = std::net::TcpStream::connect(addr);
    server_thread.join().unwrap();
}

#[cfg(feature = "live-torbox")]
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
