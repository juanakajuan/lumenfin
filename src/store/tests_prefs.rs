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
fn player_prefs_sanitizes_bounds_and_mpv_helpers() {
    let dirty = PlayerPrefs {
        secondary_sub_language: " SPA ".into(),
        secondary_audio_language: " JPN ".into(),
        sub_size_pct: 999,
        sub_offset_pct: 99,
        sub_color: "not-a-hex".into(),
        sub_bg_color: "#151515cc".into(),
        sub_outline_color: "bad".into(),
        sub_bold: true,
        sub_font: SubtitleFontFamily::Serif,
        sub_outline_thickness: SubtitleOutlineThickness::Thick,
        sub_drop_shadow: false,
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
    assert_eq!(clean.sub_font, SubtitleFontFamily::Serif);
    assert_eq!(clean.sub_outline_thickness, SubtitleOutlineThickness::Thick);
    assert!(!clean.sub_drop_shadow);
    assert_eq!(clean.playback_speed, PLAYBACK_SPEED_DEFAULT);
    assert_eq!(clean.volume, VOLUME_MAX);
    assert_eq!(clean.next_video_countdown_secs, NEXT_VIDEO_COUNTDOWN_MAX);

    assert_eq!(clean.mpv_slang("eng"), "eng,spa");
    assert_eq!(clean.mpv_slang("spa"), "spa");
    assert_eq!(clean.mpv_slang(""), "spa");
    assert_eq!(clean.mpv_alang("eng"), "eng,jpn");
    assert_eq!(clean.mpv_sub_pos(), 70);
    assert_eq!(clean.mpv_sub_scale(), 2.0);
    assert_eq!(clean.mpv_sub_ass_override(), "force");
    assert_eq!(clean.mpv_sub_back_color(), "#CC151515");

    let default_prefs = PlayerPrefs::default();
    assert_eq!(default_prefs.mpv_sub_pos(), 90);
    assert_eq!(default_prefs.mpv_sub_scale(), 1.0);
    assert_eq!(default_prefs.mpv_sub_ass_override(), "no");
    assert_eq!(default_prefs.mpv_sub_back_color(), "#BD000000");
    assert_eq!(default_prefs.mpv_sub_border_style(), "outline-and-shadow");
    assert_eq!(default_prefs.mpv_sub_border_size(), 1.85);
    assert_eq!(default_prefs.mpv_sub_shadow_offset(), 1.5);
    assert_eq!(default_prefs.mpv_sub_font(), "sans-serif");
    assert_eq!(default_prefs.mpv_slang(""), "");
}

#[test]
fn subtitle_presets_match_ios_and_preserve_layout() {
    let mut prefs = PlayerPrefs {
        sub_size_pct: 125,
        sub_offset_pct: 20,
        ..Default::default()
    };
    assert!(prefs.subtitle_preset_active(SubtitleStylePreset::Classic));

    prefs.apply_subtitle_preset(SubtitleStylePreset::Cinema);
    assert_eq!(prefs.sub_color, "#F6D32D");
    assert_eq!(prefs.sub_size_pct, 125);
    assert_eq!(prefs.sub_offset_pct, 20);
    assert_eq!(prefs.mpv_sub_border_size(), 1.85);
    assert_eq!(prefs.mpv_sub_border_style(), "outline-and-shadow");
    assert_eq!(prefs.mpv_sub_back_color(), "#BD000000");
    assert!(prefs.subtitle_preset_active(SubtitleStylePreset::Cinema));

    prefs.apply_subtitle_preset(SubtitleStylePreset::Boxed);
    assert_eq!(
        prefs.subtitle_background_color(),
        SubtitleBackgroundColor::TranslucentBlack
    );
    assert_eq!(prefs.subtitle_background_opacity_pct(), 65);
    assert_eq!(prefs.mpv_sub_border_style(), "background-box");
    assert_eq!(prefs.mpv_sub_border_size(), 1.15);
    assert_eq!(prefs.mpv_sub_shadow_offset(), 1.5);
    assert_eq!(prefs.mpv_sub_back_color(), "#A6000000");
    assert!(prefs.subtitle_preset_active(SubtitleStylePreset::Boxed));

    prefs.apply_subtitle_preset(SubtitleStylePreset::Minimal);
    assert_eq!(prefs.sub_font, SubtitleFontFamily::Rounded);
    assert_eq!(prefs.sub_font.mpv_font(), "Cantarell");
    assert_eq!(prefs.sub_outline_thickness, SubtitleOutlineThickness::None);
    assert!(!prefs.subtitle_outline_enabled());
    assert_eq!(prefs.mpv_sub_border_size(), 0.0);
    assert_eq!(prefs.sub_bg_color, "#00000000");
    assert_eq!(prefs.mpv_sub_border_style(), "outline-and-shadow");
    assert!(prefs.subtitle_preset_active(SubtitleStylePreset::Minimal));

    prefs.sub_drop_shadow = false;
    assert_eq!(prefs.mpv_sub_back_color(), "#00000000");
    assert_eq!(prefs.mpv_sub_shadow_offset(), 0.0);

    prefs.reset_subtitle_style();
    assert_eq!(prefs.sub_size_pct, 100);
    assert_eq!(prefs.sub_offset_pct, 10);
    assert!(prefs.subtitle_preset_active(SubtitleStylePreset::Classic));
    assert!(!prefs.subtitle_style_customized());
}

#[test]
fn subtitle_background_selection_and_opacity_follow_ios_defaults() {
    let mut prefs = PlayerPrefs::default();
    assert_eq!(
        prefs.subtitle_background_color(),
        SubtitleBackgroundColor::None
    );
    assert_eq!(prefs.subtitle_background_opacity_pct(), 0);

    prefs.set_subtitle_background_color(SubtitleBackgroundColor::TranslucentBlack);
    assert_eq!(prefs.sub_bg_color, "#0000008C");
    assert_eq!(prefs.subtitle_background_opacity_pct(), 55);

    prefs.set_subtitle_background_color(SubtitleBackgroundColor::Charcoal);
    assert_eq!(prefs.sub_bg_color, "#1515158C");
    assert_eq!(
        prefs.subtitle_background_color(),
        SubtitleBackgroundColor::Charcoal
    );

    prefs.set_subtitle_background_color(SubtitleBackgroundColor::SolidBlack);
    assert_eq!(prefs.subtitle_background_opacity_pct(), SUB_BG_OPACITY_MAX);
    assert_eq!(
        prefs.subtitle_background_color(),
        SubtitleBackgroundColor::SolidBlack
    );

    prefs.set_subtitle_background_color(SubtitleBackgroundColor::SolidBlack);
    prefs.set_subtitle_background_color(SubtitleBackgroundColor::TranslucentBlack);
    assert_eq!(
        prefs.subtitle_background_color(),
        SubtitleBackgroundColor::TranslucentBlack
    );

    prefs.set_subtitle_background_opacity_pct(0);
    assert_eq!(prefs.sub_bg_color, "#00000000");
    prefs.set_subtitle_background_opacity_pct(40);
    assert_eq!(prefs.sub_bg_color, "#00000066");
    assert_eq!(prefs.subtitle_background_opacity_pct(), 40);
}

#[test]
fn hwdec_mode_maps_embedded_and_external_mpv_values() {
    for (mode, expected_embedded, expected_external) in [
        (HwdecMode::Auto, "auto-copy-safe", "auto-safe"),
        (HwdecMode::Off, "no", "no"),
        (HwdecMode::Vaapi, "vaapi-copy", "vaapi"),
        (HwdecMode::Nvdec, "nvdec-copy", "nvdec"),
    ] {
        assert_eq!(mode.mpv_embedded_value(), expected_embedded);
        assert_eq!(mode.mpv_external_value(), expected_external);
    }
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
