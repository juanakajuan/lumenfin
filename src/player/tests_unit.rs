use super::{
    config::resolve_custom_mpv_config_path,
    ipc::{IpcData, IpcMessage},
    shm::{
        FrameProtocol, PipeCounters, SHM_SLOT_HEADER_BYTES, SHM_SLOT_TRAILER_BYTES, SHM_SLOTS,
        create_shm_file, negotiate_protocol, pump_frames, shm_done_stamp, shm_trailer_rel_offset,
    },
    *,
};
use crate::store::{AudioChannels, AudioLeveler, PlayerPrefs};
use serde_json::json;
use std::{
    fs::File,
    io,
    os::unix::fs::{FileExt, PermissionsExt},
    path::PathBuf,
    sync::atomic::Ordering,
};
use url::Url;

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
            sub_bg_color: "#000000B3".into(),
            ass_styling: false,
            audio_leveler: AudioLeveler::Medium,
            audio_channels: AudioChannels::Surround51,
            ..Default::default()
        },
        ..Default::default()
    };
    let cmds = cfg.startup_commands();
    assert!(cmds.contains(&json!(["set_property", "slang", ["eng", "spa"]])));
    assert!(cmds.contains(&json!(["set_property", "alang", ["eng", "jpn"]])));
    assert!(cmds.contains(&json!(["set_property", "sub-pos", 80])));
    assert!(cmds.contains(&json!(["set_property", "sub-font", "sans-serif"])));
    assert!(cmds.contains(&json!(["set_property", "sub-back-color", "#B3000000"])));
    assert!(cmds.contains(&json!(["set_property", "sub-border-size", 1.85])));
    assert!(cmds.contains(&json!([
        "set_property",
        "sub-border-style",
        "background-box"
    ])));
    assert!(cmds.contains(&json!(["set_property", "sub-shadow-offset", 1.5])));
    assert!(cmds.contains(&json!(["set_property", "sub-ass-override", "force"])));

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
    assert!(custom_explicit_cmds.iter().any(|cmd| cmd[1] == "af"));
    assert!(custom_explicit_cmds.contains(&json!(["set_property", "audio-channels", "stereo"])));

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
    assert_eq!(
        Control::SetSubDelay(120.0).command(),
        json!(["set_property", "sub-delay", 60.0])
    );
    assert_eq!(
        Control::SetSubDelay(f64::NAN).command(),
        json!(["set_property", "sub-delay", 0.0])
    );
    assert_eq!(
        Control::SetSubBackColor("#151515CC".into()).command(),
        json!(["set_property", "sub-back-color", "#CC151515"])
    );
    assert_eq!(
        Control::SetSubFont("serif").command(),
        json!(["set_property", "sub-font", "serif"])
    );
    assert_eq!(
        Control::SetSubBorderSize(1.15).command(),
        json!(["set_property", "sub-border-size", 1.15])
    );
    assert_eq!(
        Control::SetSubBorderStyle("background-box").command(),
        json!(["set_property", "sub-border-style", "background-box"])
    );
    assert_eq!(
        Control::SetSubShadowOffset(1.5).command(),
        json!(["set_property", "sub-shadow-offset", 1.5])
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
        Control::SetAudioChannels(AudioChannels::Auto).command(),
        json!(["set_property", "audio-channels", "auto-safe"])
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
        .on_late_subtitles(
            vec![late_eng, late_eng_2],
            &ipc_writer,
            &session_done,
            &temp_dirs,
        )
        .unwrap();

    drop(ipc_writer);
    let commands: Vec<serde_json::Value> = BufReader::new(reader)
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(&l.unwrap()).unwrap()["command"].clone())
        .collect();

    assert_eq!(
        commands,
        vec![
            json!([
                "sub-add",
                "https://subs.example/es.vtt",
                "select",
                "spa",
                "spa"
            ]),
            json!([
                "sub-add",
                "https://subs.example/en.vtt",
                "select",
                "eng",
                "eng"
            ]),
            json!([
                "sub-add",
                "https://subs.example/fr.vtt",
                "auto",
                "fra",
                "fra"
            ]),
            json!([
                "sub-add",
                "https://subs.example/en2.vtt",
                "auto",
                "eng",
                "eng"
            ]),
        ]
    );
}
