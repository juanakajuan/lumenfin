use super::{
    persistence::{FILE, format_path_with_tilde},
    *,
};
use crate::{
    addon::Meta,
    profiles::{ProfileAvatarColor, ProfileId},
};
use std::{fs, os::unix::fs::MetadataExt, path::Path};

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
        times_watched: 0,
        watch_periods: None,
        last_stream: None,
        updated_at: 0,
    }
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

#[test]
fn css_hex_converts_to_mpv_argb_and_gpui_rgba() {
    assert_eq!(crate::player::css_hex_to_mpv_argb("#000000B3"), "#B3000000");
    assert_eq!(crate::player::css_hex_to_mpv_argb("#00000000"), "#00000000");
    assert_eq!(crate::player::css_hex_to_mpv_argb("#000000FF"), "#FF000000");
    assert_eq!(crate::player::css_hex_to_mpv_argb("#151515cc"), "#CC151515");
    assert_eq!(crate::player::css_hex_to_mpv_argb("#f6c700"), "#F6C700");
    assert_eq!(crate::player::css_hex_to_mpv_argb("invalid"), "#FFFFFF");

    assert_eq!(parse_css_hex_rgba("#000000B3"), Some(0x000000B3));
    assert_eq!(parse_css_hex_rgba("#FFFFFF"), Some(0xFFFFFFFF));
    assert_eq!(parse_css_hex_rgba("#F6C700"), Some(0xF6C700FF));
    assert_eq!(parse_css_hex_rgba("#00000000"), Some(0x00000000));
    assert_eq!(parse_css_hex_rgba("nope"), None);
}

#[test]
fn player_prefs_defaults_round_trip_clamping_and_mpv_helpers() {
    let legacy = r#"{"addons":[],"library":[],"history":[],"language":"eng","autoplay":true}"#;
    let parsed: Data = serde_json::from_str(legacy).unwrap();
    assert_eq!(parsed.player_prefs, PlayerPrefs::default());

    let partial: PlayerPrefs = serde_json::from_str(r#"{"sub_bold":true}"#).unwrap();
    assert!(partial.sub_bold);
    assert!(partial.ass_styling);
    assert_eq!(partial.sub_size_pct, 100);
    assert_eq!(partial.sub_offset_pct, 10);
    assert_eq!(partial.sub_color, "#FFFFFF");
    assert_eq!(partial.sub_bg_color, "#000000B3");
    assert_eq!(partial.sub_outline_color, "#000000");
    assert_eq!(partial.playback_speed, 1.0);
    assert_eq!(partial.volume, VOLUME_DEFAULT);
    assert_eq!(partial.next_video_countdown_secs, 10);
    assert_eq!(partial.audio_leveler, AudioLeveler::Off);
    assert_eq!(partial.audio_channels, AudioChannels::Auto);
    assert_eq!(partial.hwdec_mode, HwdecMode::Auto);
    assert!(!partial.pause_on_minimize);
    assert!(!partial.custom_mpv_config);

    let dirty = PlayerPrefs {
        secondary_sub_language: " SPA ".into(),
        secondary_audio_language: " JPN ".into(),
        sub_size_pct: 999,
        sub_offset_pct: 99,
        sub_color: "not-a-hex".into(),
        sub_bg_color: "#151515cc".into(),
        sub_outline_color: "bad".into(),
        sub_bold: true,
        ass_styling: false,
        playback_speed: f64::NAN,
        volume: 250.0,
        next_video_countdown_secs: 120,
        audio_leveler: AudioLeveler::Medium,
        audio_channels: AudioChannels::Surround51,
        hwdec_mode: HwdecMode::Vaapi,
        pause_on_minimize: true,
        custom_mpv_config: true,
    };
    let clean = dirty.sanitized();
    assert_eq!(clean.secondary_sub_language, "spa");
    assert_eq!(clean.secondary_audio_language, "jpn");
    assert_eq!(clean.sub_size_pct, SUB_SIZE_MAX);
    assert_eq!(clean.sub_offset_pct, SUB_OFFSET_MAX);
    assert_eq!(clean.sub_color, "#FFFFFF");
    assert_eq!(clean.sub_bg_color, "#151515CC");
    assert_eq!(clean.sub_outline_color, "#000000");
    assert_eq!(clean.playback_speed, PLAYBACK_SPEED_DEFAULT);
    assert_eq!(clean.volume, VOLUME_MAX);
    assert_eq!(clean.next_video_countdown_secs, NEXT_VIDEO_COUNTDOWN_MAX);
    assert_eq!(clean.audio_leveler, AudioLeveler::Medium);
    assert_eq!(clean.audio_channels, AudioChannels::Surround51);
    assert_eq!(clean.hwdec_mode, HwdecMode::Vaapi);
    assert!(clean.pause_on_minimize);
    assert!(clean.custom_mpv_config);

    assert_eq!(clean.mpv_slang("eng"), "eng,spa");
    assert_eq!(clean.mpv_slang("spa"), "spa");
    assert_eq!(clean.mpv_slang(""), "spa");
    assert_eq!(clean.mpv_alang("eng"), "eng,jpn");
    assert_eq!(clean.mpv_sub_pos(), 70);
    assert_eq!(clean.mpv_sub_scale(), 2.0);
    assert_eq!(clean.mpv_sub_ass_override(), "force");
    assert_eq!(clean.mpv_sub_back_color(), "#CC151515");
    assert_eq!(clean.mpv_af(), AudioLeveler::Medium.mpv_af());
    assert_eq!(clean.audio_channels.mpv_value(), "5.1");

    let default_prefs = PlayerPrefs::default();
    assert_eq!(default_prefs.mpv_sub_pos(), 90);
    assert_eq!(default_prefs.mpv_sub_scale(), 1.0);
    assert_eq!(default_prefs.mpv_sub_ass_override(), "no");
    assert_eq!(default_prefs.mpv_sub_back_color(), "#B3000000");
    assert_eq!(default_prefs.mpv_slang(""), "");
    assert_eq!(default_prefs.mpv_af(), "");
    assert_eq!(default_prefs.audio_channels.mpv_value(), "auto-safe");
    assert_eq!(default_prefs.audio_channels, AudioChannels::Auto);
    assert_eq!(default_prefs.hwdec_mode, HwdecMode::Auto);
    assert!(!default_prefs.pause_on_minimize);
    assert!(!default_prefs.custom_mpv_config);
}

#[test]
fn audio_channels_defaults_serde_round_trip_and_mpv_values() {
    assert_eq!(AudioChannels::default(), AudioChannels::Auto);
    assert_eq!(
        AudioChannels::ALL,
        [
            AudioChannels::Auto,
            AudioChannels::Stereo,
            AudioChannels::Surround51,
            AudioChannels::Surround71,
        ]
    );

    for (channels, expected_json, expected_label, expected_mpv) in [
        (AudioChannels::Auto, r#""auto""#, "Auto", "auto-safe"),
        (AudioChannels::Stereo, r#""stereo""#, "Stereo", "stereo"),
        (AudioChannels::Surround51, r#""5.1""#, "5.1", "5.1"),
        (AudioChannels::Surround71, r#""7.1""#, "7.1", "7.1"),
    ] {
        assert_eq!(serde_json::to_string(&channels).unwrap(), expected_json);
        assert_eq!(
            serde_json::from_str::<AudioChannels>(expected_json).unwrap(),
            channels
        );
        assert_eq!(channels.label(), expected_label);
        assert!(!channels.description().is_empty());
        assert_eq!(channels.mpv_value(), expected_mpv);
    }

    let prefs: PlayerPrefs = serde_json::from_str(r#"{"audio_channels":"7.1"}"#).unwrap();
    assert_eq!(prefs.audio_channels, AudioChannels::Surround71);
    assert_eq!(prefs.audio_channels.mpv_value(), "7.1");
}

#[test]
fn hwdec_mode_defaults_serde_round_trip_and_mpv_values() {
    assert_eq!(HwdecMode::default(), HwdecMode::Auto);
    assert_eq!(
        HwdecMode::ALL,
        [
            HwdecMode::Auto,
            HwdecMode::Off,
            HwdecMode::Vaapi,
            HwdecMode::Nvdec,
        ]
    );

    for (mode, expected_json, expected_label, expected_embedded, expected_external) in [
        (
            HwdecMode::Auto,
            r#""auto""#,
            "Auto",
            "auto-copy-safe",
            "auto-safe",
        ),
        (HwdecMode::Off, r#""off""#, "Off", "no", "no"),
        (
            HwdecMode::Vaapi,
            r#""vaapi""#,
            "VA-API",
            "vaapi-copy",
            "vaapi",
        ),
        (
            HwdecMode::Nvdec,
            r#""nvdec""#,
            "NVDEC",
            "nvdec-copy",
            "nvdec",
        ),
    ] {
        assert_eq!(serde_json::to_string(&mode).unwrap(), expected_json);
        assert_eq!(
            serde_json::from_str::<HwdecMode>(expected_json).unwrap(),
            mode
        );
        assert_eq!(mode.label(), expected_label);
        assert!(!mode.description().is_empty());
        assert_eq!(mode.mpv_embedded_value(), expected_embedded);
        assert_eq!(mode.mpv_external_value(), expected_external);
    }

    let prefs: PlayerPrefs = serde_json::from_str(
        r#"{"hwdec_mode":"nvdec","pause_on_minimize":true,"custom_mpv_config":true}"#,
    )
    .unwrap();
    assert_eq!(prefs.hwdec_mode, HwdecMode::Nvdec);
    assert!(prefs.pause_on_minimize);
    assert!(prefs.custom_mpv_config);

    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let mut data = Data::default();
    data.player_prefs.audio_channels = AudioChannels::Stereo;
    data.player_prefs.hwdec_mode = HwdecMode::Nvdec;
    data.player_prefs.pause_on_minimize = true;
    data.player_prefs.custom_mpv_config = true;
    data.write(&dir).unwrap();

    let reloaded = Data::read(&dir).unwrap();
    assert_eq!(reloaded.player_prefs.audio_channels, AudioChannels::Stereo);
    assert_eq!(reloaded.player_prefs.hwdec_mode, HwdecMode::Nvdec);
    assert!(reloaded.player_prefs.pause_on_minimize);
    assert!(reloaded.player_prefs.custom_mpv_config);
}

#[test]
fn ensure_custom_mpv_config_file_creates_privately_is_idempotent_and_rejects_bad_paths() {
    let root = tempfile::tempdir().unwrap();
    let nested_dir = root.path().join("config").join("lumenfin");
    let conf_path = nested_dir.join("mpv.conf");

    crate::player::ensure_custom_mpv_config_file(&conf_path).unwrap();
    assert_eq!(fs::metadata(&nested_dir).unwrap().mode() & 0o777, 0o700);
    assert_eq!(fs::metadata(&conf_path).unwrap().mode() & 0o777, 0o600);
    assert_eq!(
        fs::read_to_string(&conf_path).unwrap(),
        "# Lumenfin custom mpv.conf\n# Applied on next playback.\n"
    );

    let user_edit = "# custom\nvolume=75\nhwdec=vaapi-copy\n";
    fs::write(&conf_path, user_edit).unwrap();
    let original_ino = fs::metadata(&conf_path).unwrap().ino();

    crate::player::ensure_custom_mpv_config_file(&conf_path).unwrap();
    assert_eq!(fs::read_to_string(&conf_path).unwrap(), user_edit);
    assert_eq!(fs::metadata(&conf_path).unwrap().ino(), original_ino);

    assert!(crate::player::ensure_custom_mpv_config_file(Path::new("lumenfin/mpv.conf")).is_err());
    assert!(crate::player::ensure_custom_mpv_config_file(&nested_dir).is_err());

    if let Some(default_path) = crate::player::custom_mpv_config_path() {
        assert!(default_path.is_absolute());
        assert!(default_path.ends_with(Path::new("lumenfin").join("mpv.conf")));
    }
}

#[test]
fn format_path_with_tilde_shortens_only_home_descendants() {
    let home = Path::new("/home/alice");
    assert_eq!(
        format_path_with_tilde(Path::new("/etc/mpv/mpv.conf"), Some(home)),
        "/etc/mpv/mpv.conf"
    );
    assert_eq!(
        format_path_with_tilde(
            Path::new("/home/alice/.config/lumenfin/mpv.conf"),
            Some(home)
        ),
        "~/.config/lumenfin/mpv.conf"
    );
    assert_eq!(format_path_with_tilde(home, Some(home)), "~");
    assert_eq!(
        format_path_with_tilde(Path::new("/home/alice-sibling/mpv.conf"), Some(home)),
        "/home/alice-sibling/mpv.conf"
    );
    assert_eq!(
        format_path_with_tilde(Path::new("/home/alice/.config/lumenfin/mpv.conf"), None),
        "/home/alice/.config/lumenfin/mpv.conf"
    );
}

#[test]
fn audio_leveler_defaults_serde_round_trip_and_mpv_filters() {
    assert_eq!(AudioLeveler::default(), AudioLeveler::Off);

    for (leveler, expected_json, expected_af) in [
        (AudioLeveler::Off, r#""off""#, ""),
        (
            AudioLeveler::Light,
            r#""light""#,
            "lavfi=[acompressor=threshold=-20dB:ratio=2.5:attack=25:release=350:makeup=1.6:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]",
        ),
        (
            AudioLeveler::Medium,
            r#""medium""#,
            "lavfi=[acompressor=threshold=-24dB:ratio=4:attack=25:release=350:makeup=2.5:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]",
        ),
        (
            AudioLeveler::Strong,
            r#""strong""#,
            "lavfi=[acompressor=threshold=-28dB:ratio=6:attack=25:release=350:makeup=3.5:knee=6:link=maximum,equalizer=f=2500:t=o:w=1.5:g=2.5,alimiter=limit=0.85:attack=5:release=50:level=disabled]",
        ),
    ] {
        assert_eq!(serde_json::to_string(&leveler).unwrap(), expected_json);
        assert_eq!(
            serde_json::from_str::<AudioLeveler>(expected_json).unwrap(),
            leveler
        );
        assert_eq!(leveler.mpv_af(), expected_af);
    }

    let prefs: PlayerPrefs = serde_json::from_str(r#"{"audio_leveler":"strong"}"#).unwrap();
    assert_eq!(prefs.audio_leveler, AudioLeveler::Strong);
    assert_eq!(prefs.mpv_af(), AudioLeveler::Strong.mpv_af());

    let missing: PlayerPrefs = serde_json::from_str(r#"{}"#).unwrap();
    assert_eq!(missing.audio_leveler, AudioLeveler::Off);
}

#[test]
fn volume_sanitizes_updates_and_persists_across_restarts() {
    assert_eq!(sanitize_volume(-5.0), 0.0);
    assert_eq!(sanitize_volume(250.0), VOLUME_MAX);
    assert_eq!(sanitize_volume(f64::NAN), VOLUME_DEFAULT);
    assert_eq!(sanitize_volume(f64::INFINITY), VOLUME_DEFAULT);
    let neg_zero = sanitize_volume(-0.0);
    assert_eq!(neg_zero.to_bits(), 0.0_f64.to_bits());

    let mut prefs = PlayerPrefs::default();
    assert!(!prefs.update_volume(100.0));
    assert!(!prefs.update_volume(100.005));
    assert!(prefs.update_volume(42.0));
    assert_eq!(prefs.volume, 42.0);
    assert!(!prefs.update_volume(42.004));
    assert!(prefs.update_volume(250.0));
    assert_eq!(prefs.volume, VOLUME_MAX);
    assert!(prefs.update_volume(-5.0));
    assert_eq!(prefs.volume.to_bits(), 0.0_f64.to_bits());
    assert!(prefs.update_volume(f64::NAN));
    assert_eq!(prefs.volume, VOLUME_DEFAULT);

    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let mut data = Data::default();
    assert!(data.player_prefs.update_volume(37.0));
    data.write(&dir).unwrap();

    let reloaded = Data::read(&dir).unwrap();
    assert_eq!(reloaded.player_prefs.volume, 37.0);
}

#[test]
fn shared_playback_and_subtitle_bounds_are_consistent() {
    const {
        assert!(SUB_SIZE_MIN < SUB_SIZE_MAX);
        assert!(SUB_SIZE_STEP > 0);
    }
    assert!(!PLAYBACK_SPEED_PRESETS.is_empty());
    assert!(PLAYBACK_SPEED_PRESETS.contains(&PLAYBACK_SPEED_DEFAULT));
    for &preset in PLAYBACK_SPEED_PRESETS {
        assert!((PLAYBACK_SPEED_MIN..=PLAYBACK_SPEED_MAX).contains(&preset));
    }
    assert!((SUB_SIZE_MIN..=SUB_SIZE_MAX).contains(&SUB_SIZE_DEFAULT));
}

#[test]
fn spotlight_autoplay_persists_false_and_defaults_true_when_omitted() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let mut data = Data::default();
    assert!(data.spotlight_autoplay);
    data.spotlight_autoplay = false;
    data.write(&dir).unwrap();
    let reloaded = Data::read(&dir).unwrap();
    assert!(!reloaded.spotlight_autoplay);
}

#[test]
fn discord_settings_default_on_legacy_json_and_round_trip() {
    let legacy = r#"{"addons":[],"library":[],"history":[],"language":"eng","autoplay":false}"#;
    let parsed: Data = serde_json::from_str(legacy).unwrap();
    assert!(!parsed.discord_rich_presence);
    assert!(parsed.discord_client_id.is_empty());

    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let mut data = Data {
        discord_rich_presence: true,
        discord_client_id: "1234567890123456789".into(),
        ..Data::default()
    };
    data.write(&dir).unwrap();

    let reloaded = Data::read(&dir).unwrap();
    assert!(reloaded.discord_rich_presence);
    assert_eq!(reloaded.discord_client_id, "1234567890123456789");

    data.discord_rich_presence = false;
    data.discord_client_id.clear();
    data.write(&dir).unwrap();

    let cleared = Data::read(&dir).unwrap();
    assert!(!cleared.discord_rich_presence);
    assert!(cleared.discord_client_id.is_empty());
}

#[test]
fn profile_saver_coalesces_writes_and_reports_errors() {
    use std::sync::mpsc;

    let dir = tempfile::tempdir().unwrap();
    let save_dir = dir.path().to_path_buf();
    let (tx, rx) = mpsc::channel();
    let saver = ProfileSaver::with_writer(
        move |data| data.write(&save_dir),
        move |err| {
            let _ = tx.send(err);
        },
    );

    let first = Data {
        active: std::sync::Arc::new(ProfilePayload {
            language: "fra".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let second = Data {
        active: std::sync::Arc::new(ProfilePayload {
            language: "jpn".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    saver.enqueue(first);
    saver.enqueue(second);
    saver.flush().unwrap();

    let loaded = Data::read(dir.path()).unwrap();
    assert_eq!(loaded.language, "jpn");
    assert!(rx.try_recv().is_err());

    let (err_tx, err_rx) = mpsc::channel();
    let failing = ProfileSaver::with_writer(
        |_| Err("disk full".into()),
        move |err| {
            let _ = err_tx.send(err);
        },
    );
    failing.enqueue(Data::default());
    assert_eq!(failing.flush().unwrap_err(), "disk full");
    assert_eq!(err_rx.recv().unwrap(), "disk full");
}

#[test]
fn skip_segments_enabled_defaults_true_and_round_trips() {
    let legacy_json = r#"{
        "addons": [],
        "library": [],
        "history": [],
        "language": "",
        "autoplay": false
    }"#;
    let legacy: Data = serde_json::from_str(legacy_json).unwrap();
    assert!(legacy.skip_segments_enabled);

    let dir = tempfile::tempdir().unwrap();
    let mut data = Data::default();
    assert!(data.skip_segments_enabled);
    data.skip_segments_enabled = false;
    let guest = data
        .create_profile("Guest", ProfileAvatarColor::Ocean, false)
        .unwrap();
    data.switch_profile(&guest.id).unwrap();
    assert!(data.skip_segments_enabled);
    data.switch_profile(&ProfileId::main()).unwrap();
    assert!(!data.skip_segments_enabled);

    data.write(dir.path()).unwrap();
    let reloaded = Data::read(dir.path()).unwrap();
    assert!(!reloaded.skip_segments_enabled);
}

#[test]
fn legacy_profile_with_removed_fields_loads_and_drops_them() {
    let mut raw = serde_json::to_value(Data::default()).unwrap();
    let obj = raw.as_object_mut().unwrap();
    obj.insert(
        "account".into(),
        serde_json::json!({ "authKey": "legacy-secret-token" }),
    );
    obj.insert(
        "title_ratings".into(),
        serde_json::json!({ "movie::tt0133093": "liked" }),
    );

    let parsed: Data = serde_json::from_value(raw).unwrap();
    let reserialized = serde_json::to_string(&parsed).unwrap();
    assert!(!reserialized.contains("legacy-secret-token"));
    assert!(!reserialized.contains("title_ratings"));
    assert!(!reserialized.contains("\"account\""));
}

#[cfg(unix)]
#[test]
fn data_write_sets_owner_only_permissions_on_profile_file() {
    let dir = tempfile::tempdir().unwrap();
    let data = Data::default();
    data.write(dir.path()).unwrap();
    let mode = fs::symlink_metadata(dir.path().join(FILE)).unwrap().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn flattened_data_preserves_top_level_profile_json_schema() {
    let raw_json = serde_json::json!({
        "active_profile_id": "main",
        "profiles": [
            {
                "id": "main",
                "name": "Main Profile",
                "avatar_color": "accent",
                "is_admin": true,
                "pin_hash": null,
                "lock_timeout": "never"
            }
        ],
        "sync_account": null,
        "addons": [],
        "library": [],
        "library_updated_at": {},
        "library_removed": {},
        "custom_lists": [],
        "list_items": {},
        "saved_metas": {},
        "local_files": [],
        "library_migrated_v2": true,
        "history": [],
        "language": "spa",
        "autoplay": true,
        "external_player": false,
        "nav_style": "Standard",
        "show_spotlight": false,
        "spotlight_autoplay": false,
        "blur_unwatched": true,
        "show_player_clock": true,
        "show_player_stats": true,
        "skip_segments_enabled": false,
        "seek_seconds": 15,
        "search_history": ["dune"],
        "episode_notifications": [],
        "notified_episodes": [],
        "release_notifications": [],
        "notified_releases": [],
        "dismissed_server_warning": true,
        "theme_id": "monochrome",
        "interface_language": "en",
        "ui_scale": 110,
        "window": { "width": 1280.0, "height": 820.0, "maximized": false },
        "torrent_profile": "Fast",
        "cache_size_gb": 4,
        "player_prefs": PlayerPrefs::default(),
        "discord_rich_presence": true,
        "discord_client_id": "123456789012345678",
        "downloads": []
    });

    let parsed: Data = serde_json::from_value(raw_json).unwrap();
    assert_eq!(parsed.language, "spa");
    assert!(parsed.autoplay);
    assert!(!parsed.show_spotlight);
    assert!(parsed.blur_unwatched);
    assert_eq!(parsed.seek_seconds, 15);
    assert_eq!(parsed.search_history, vec!["dune"]);
    assert_eq!(parsed.nav_style, NavStyle::Standard);
    assert_eq!(parsed.ui_scale, 110);

    let reserialized = serde_json::to_value(&parsed).unwrap();
    let obj = reserialized.as_object().unwrap();
    assert!(!obj.contains_key("active"));
    assert_eq!(obj.get("language"), Some(&serde_json::json!("spa")));
    assert_eq!(obj.get("autoplay"), Some(&serde_json::json!(true)));
    assert_eq!(obj.get("show_spotlight"), Some(&serde_json::json!(false)));
    assert_eq!(obj.get("seek_seconds"), Some(&serde_json::json!(15)));
    assert_eq!(
        obj.get("search_history"),
        Some(&serde_json::json!(["dune"]))
    );
    assert_eq!(obj.get("ui_scale"), Some(&serde_json::json!(110)));
    assert_eq!(obj.get("nav_style"), Some(&serde_json::json!("Standard")));
}

#[test]
fn season_posters_round_trip_on_active_and_inactive_profiles() {
    use crate::addon::Meta;
    use std::collections::BTreeMap;

    let mut data = Data::default();
    let series = Meta {
        id: "tt0903747".into(),
        kind: "series".into(),
        name: "Breaking Bad".into(),
        season_posters: BTreeMap::from([
            (1, "https://img.example/s1.jpg".into()),
            (2, "https://img.example/s2.jpg".into()),
        ]),
        ..Default::default()
    };
    data.add_to_list(LIST_FOLLOWING, series.clone(), 1_000);

    let guest = data
        .create_profile("Guest", ProfileAvatarColor::Ocean, false)
        .unwrap();
    data.switch_profile(&guest.id).unwrap();
    let guest_series = Meta {
        id: "tt0944947".into(),
        kind: "series".into(),
        name: "Game of Thrones".into(),
        season_posters: BTreeMap::from([(8, "https://img.example/got-s8.jpg".into())]),
        ..Default::default()
    };
    data.add_to_list(LIST_FOLLOWING, guest_series, 2_000);
    data.switch_profile(&ProfileId::main()).unwrap();

    let dir = tempfile::tempdir().unwrap();
    data.write(dir.path()).unwrap();

    let mut reloaded = Data::read(dir.path()).unwrap();
    assert_eq!(
        reloaded
            .saved_meta("series", "tt0903747")
            .unwrap()
            .season_posters,
        BTreeMap::from([
            (1, "https://img.example/s1.jpg".into()),
            (2, "https://img.example/s2.jpg".into()),
        ])
    );

    reloaded.switch_profile(&guest.id).unwrap();
    assert_eq!(
        reloaded
            .saved_meta("series", "tt0944947")
            .unwrap()
            .season_posters,
        BTreeMap::from([(8, "https://img.example/got-s8.jpg".into())])
    );
}
