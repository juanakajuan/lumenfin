use super::{
    config::{LaunchOptions, build_external_mpv_command, resolve_custom_mpv_config_path},
    ipc::{IpcData, IpcMessage, ObservedProp},
    shm::{
        FrameProtocol, PipeCounters, SHM_SLOT_HEADER_BYTES, SHM_SLOT_TRAILER_BYTES, SHM_SLOTS,
        create_shm_file, embedded_render_mode, native_render_mode, negotiate_protocol, pump_frames,
        shm_done_stamp, shm_trailer_rel_offset,
    },
    *,
};
use crate::store::{AudioChannels, AudioLeveler, HwdecMode, PlayerPrefs};
use serde_json::json;
use std::{
    fs::File,
    io::{self, Write},
    os::unix::fs::{FileExt, PermissionsExt},
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
use url::Url;

#[test]
fn observed_props_have_contiguous_ids_and_round_trip() {
    let mut all = Vec::new();
    all.extend_from_slice(ObservedProp::startup_entries());
    all.extend_from_slice(ObservedProp::telemetry_entries());
    for (idx, &(prop, name)) in all.iter().enumerate() {
        assert_eq!(prop.id(), (idx + 1) as u64);
        assert_eq!(ObservedProp::from_mpv_name(name), Some(prop));
    }
    assert_eq!(ObservedProp::from_mpv_name("unknown-prop"), None);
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
    assert!(custom_explicit_cmds.contains(&json!(["set_property", "audio-channels", "stereo"])));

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
        json!([
            "set_property",
            "sub-scale",
            crate::store::SUB_SIZE_MAX as f64 / 100.0
        ])
    );
    assert_eq!(
        Control::SetSubScale(0.1).command(),
        json!([
            "set_property",
            "sub-scale",
            crate::store::SUB_SIZE_MIN as f64 / 100.0
        ])
    );
    assert_eq!(
        Control::SetSubScale(f64::NAN).command(),
        json!([
            "set_property",
            "sub-scale",
            crate::store::SUB_SIZE_DEFAULT as f64 / 100.0
        ])
    );
    let external_cmd =
        build_external_mpv_command(HwdecMode::Auto, None, LaunchOptions::for_test(false));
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

fn push_lf3_desc(wire: &mut Vec<u8>, slot: u32, width: u32, height: u32, offset: u64, seq: u32) {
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
fn late_subtitles_attach_via_ipc_and_respect_preferences_and_dedup() {
    use super::subtitles::SubtitleAttachmentManager;
    use crate::addon::Subtitle;
    use std::{
        io::{BufRead, BufReader},
        os::unix::net::UnixStream,
        sync::{Arc, Mutex, atomic::AtomicBool},
    };
    use url::Url;

    let (writer, reader) = UnixStream::pair().unwrap();
    reader
        .set_read_timeout(Some(std::time::Duration::from_secs(1)))
        .unwrap();
    let ipc_writer = Arc::new(Mutex::new(writer));
    let session_done = Arc::new(AtomicBool::new(false));
    let temp_dirs = Arc::new(Mutex::new(Vec::new()));

    let mut manager = SubtitleAttachmentManager::new(false, "eng", "spa");

    let early_sub = Subtitle {
        lang: "spa".into(),
        url: Url::parse("https://subs.example/es.vtt").unwrap(),
    };
    manager
        .on_late_subtitles(
            vec![early_sub.clone()],
            &ipc_writer,
            &session_done,
            &temp_dirs,
        )
        .unwrap();

    manager
        .on_file_loaded(&[], &ipc_writer, &session_done, &temp_dirs)
        .unwrap();

    let late_eng = Subtitle {
        lang: "eng".into(),
        url: Url::parse("https://subs.example/en.vtt").unwrap(),
    };
    let late_fra = Subtitle {
        lang: "fra".into(),
        url: Url::parse("https://subs.example/fr.vtt").unwrap(),
    };
    manager
        .on_late_subtitles(
            vec![early_sub, late_eng.clone(), late_fra],
            &ipc_writer,
            &session_done,
            &temp_dirs,
        )
        .unwrap();

    manager.mark_user_selected_sub();
    let late_eng_2 = Subtitle {
        lang: "eng".into(),
        url: Url::parse("https://subs.example/en2.vtt").unwrap(),
    };
    manager
        .on_late_subtitles(vec![late_eng, late_eng_2], &ipc_writer, &session_done, &temp_dirs)
        .unwrap();

    drop(ipc_writer);
    let commands: Vec<serde_json::Value> = BufReader::new(reader)
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(&l.unwrap()).unwrap()["command"].clone())
        .collect();

    assert_eq!(
        commands,
        vec![
            json!(["sub-add", "https://subs.example/es.vtt", "select", "spa", "spa"]),
            json!(["sub-add", "https://subs.example/en.vtt", "select", "eng", "eng"]),
            json!(["sub-add", "https://subs.example/fr.vtt", "auto", "fra", "fra"]),
            json!(["sub-add", "https://subs.example/en2.vtt", "auto", "eng", "eng"]),
        ]
    );
}
