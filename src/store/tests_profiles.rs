use super::{persistence::FILE, *};
use crate::{
    addon::{Addon, Meta},
    profiles::{
        CloneAddonsMode, CloneAddonsResult, PinCode, ProfileAvatarColor, ProfileId,
        ProfileLockTimeout, ProfileMeta,
    },
};
use std::{fs, path::PathBuf};
use url::Url;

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

fn sample_addon(name: &str, url: &str) -> Addon {
    Addon {
        name: name.into(),
        url: Url::parse(url).unwrap(),
        version: Some("1.0.0".into()),
        description: None,
        logo: None,
        types: vec!["movie".into()],
        configurable: false,
        catalogs: vec![],
        resources: vec![],
    }
}

#[test]
fn legacy_profile_json_migrates_and_normalizes_invariants() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("legacy");
    fs::create_dir_all(&dir).unwrap();
    let legacy_json = r#"{
        "addons": [],
        "library": [{"id":"tt100","kind":"movie","name":"Legacy Film","poster":null,"background":null,"description":null,"year":null,"rating":null,"genres":[],"videos":[],"runtime":null,"cast":[],"trailer":null}],
        "history": [],
        "language": "eng",
        "autoplay": true,
        "seek_seconds": 0,
        "ui_scale": 130,
        "nav_style": "Standard"
    }"#;
    fs::write(dir.join(FILE), legacy_json).unwrap();

    let loaded = Data::read(&dir).unwrap();
    assert_eq!(loaded.active_profile_id, ProfileId::main());
    assert_eq!(loaded.profiles.len(), 1);
    assert_eq!(loaded.active_profile().name, "Main Profile");
    assert!(loaded.active_profile().is_admin);
    assert!(loaded.profiles[0].payload.is_none());
    assert!(loaded.library_migrated_v2);
    assert!(loaded.library.is_empty());
    assert!(loaded.is_in_watch_later("movie", "tt100"));
    assert_eq!(
        loaded.saved_meta("movie", "tt100").map(|m| m.name.as_str()),
        Some("Legacy Film")
    );
    assert!(loaded.autoplay);
    assert_eq!(loaded.seek_seconds, 10);
    assert_eq!(loaded.ui_scale, 130);
    assert_eq!(loaded.nav_style, NavStyle::Standard);

    let mut dirty = Data {
        active_profile_id: ProfileId::parse("missing").unwrap(),
        profiles: vec![
            StoredProfile {
                meta: ProfileMeta {
                    id: ProfileId::parse("p1").unwrap(),
                    name: "   ".into(),
                    avatar_color: ProfileAvatarColor::Ocean,
                    is_admin: false,
                    pin_hash: None,
                    lock_timeout: ProfileLockTimeout::Never,
                },
                payload: Some(std::sync::Arc::new(ProfilePayload {
                    seek_seconds: -5,
                    player_prefs: PlayerPrefs {
                        volume: 999.0,
                        ..PlayerPrefs::default()
                    },
                    ..ProfilePayload::default()
                })),
            },
            StoredProfile {
                meta: ProfileMeta {
                    id: ProfileId::parse("p1").unwrap(),
                    name: "Duplicate".into(),
                    avatar_color: ProfileAvatarColor::Rose,
                    is_admin: false,
                    pin_hash: None,
                    lock_timeout: ProfileLockTimeout::Never,
                },
                payload: None,
            },
            StoredProfile {
                meta: ProfileMeta {
                    id: ProfileId::parse("p2").unwrap(),
                    name: "Guest".into(),
                    avatar_color: ProfileAvatarColor::Emerald,
                    is_admin: false,
                    pin_hash: None,
                    lock_timeout: ProfileLockTimeout::Never,
                },
                payload: Some(std::sync::Arc::new(ProfilePayload {
                    seek_seconds: 0,
                    player_prefs: PlayerPrefs {
                        volume: 250.0,
                        ..PlayerPrefs::default()
                    },
                    ..ProfilePayload::default()
                })),
            },
        ],
        ..Data::default()
    };
    dirty.normalize_profiles();

    assert_eq!(dirty.profiles.len(), 2);
    assert_eq!(dirty.active_profile_id.as_str(), "p1");
    assert_eq!(dirty.profiles[0].meta.name, "Profile 1");
    assert!(dirty.profiles[0].meta.is_admin);
    assert!(dirty.profiles[0].payload.is_none());
    assert_eq!(dirty.seek_seconds, 10);
    assert_eq!(dirty.player_prefs.volume, VOLUME_MAX);
    let inactive = dirty.profiles[1].payload.as_ref().unwrap();
    assert_eq!(inactive.seek_seconds, 10);
    assert_eq!(inactive.player_prefs.volume, VOLUME_MAX);
}

#[test]
fn multi_profile_lifecycle_isolates_per_profile_data_and_preserves_device_settings() {
    let mut data = Data::default();
    let cinemeta = sample_addon("Cinemeta", crate::CINEMA);
    let extra = sample_addon("Custom Addon", "https://addons.example/manifest.json");
    data.install(cinemeta);
    data.install(extra);
    let sci_fi = data.create_custom_list("Sci-Fi", 1_000).unwrap();
    let main_movie = Meta {
        id: "tt1".into(),
        kind: "movie".into(),
        name: "Main Movie".into(),
        ..Default::default()
    };
    assert!(data.add_to_list(LIST_WATCH_LATER, main_movie.clone(), 1_100));
    assert!(data.add_to_list(&sci_fi.id, main_movie, 1_200));
    data.add_local_file(Meta {
        id: "file:///tmp/main.mkv".into(),
        kind: "local".into(),
        name: "main.mkv".into(),
        local: Some(PathBuf::from("/tmp/main.mkv")),
        ..Default::default()
    });
    data.record(entry("tt1", 120.0));
    data.language = "eng".into();
    data.autoplay = true;
    data.player_prefs.volume = 75.0;
    data.sync_account = Some(crate::sync::SyncAccount {
        server_url: "https://sync.example".into(),
        account_id: "acc_main".into(),
        email: "main@example.com".into(),
        token: "tok_main".into(),
        cursor: 5,
        last_synced_at_ms: 1000,
        ratings_backfilled: true,
        dirty_initialized: true,
        dirty: Default::default(),
    });
    data.ui_scale = 120;
    data.nav_style = NavStyle::Standard;
    data.window = WindowState {
        width: 1400.0,
        height: 900.0,
        maximized: true,
    };

    let kids = data
        .create_profile("Kids", ProfileAvatarColor::Emerald, false)
        .unwrap();
    let partner = data
        .create_profile("Partner", ProfileAvatarColor::Rose, true)
        .unwrap();
    assert!(
        data.create_profile("kids", ProfileAvatarColor::Amber, false)
            .is_err()
    );
    assert_eq!(data.profile_counts(&ProfileId::main()), (2, 1, 2));
    assert_eq!(data.profile_counts(&kids.id), (0, 0, 1));
    assert_eq!(data.profile_counts(&partner.id), (0, 0, 2));

    data.update_profile(&kids.id, "KIDS Room", ProfileAvatarColor::Cyan)
        .unwrap();
    assert_eq!(data.profile_meta(&kids.id).unwrap().name, "KIDS Room");
    assert_eq!(
        data.profile_meta(&kids.id).unwrap().avatar_color,
        ProfileAvatarColor::Cyan
    );
    assert!(
        data.update_profile(&kids.id, "partner", ProfileAvatarColor::Cyan)
            .is_err()
    );

    assert!(!data.switch_profile(&ProfileId::main()).unwrap());
    assert!(data.switch_profile(&kids.id).unwrap());
    assert_eq!(data.active_profile_id, kids.id);
    assert_eq!(data.addons.len(), 1);
    assert_eq!(data.addons[0].url.as_str(), crate::CINEMA);
    assert!(data.list_items.is_empty());
    assert!(data.custom_lists.is_empty());
    assert!(data.saved_metas.is_empty());
    assert!(data.local_files.is_empty());
    assert!(data.library_migrated_v2);
    assert!(data.history.is_empty());
    assert!(data.sync_account.is_none());
    assert_eq!(data.player_prefs.volume, VOLUME_DEFAULT);
    assert_eq!(data.ui_scale, 120);
    assert_eq!(data.nav_style, NavStyle::Standard);
    assert!(data.window.maximized);

    let cartoons = data.create_custom_list("Cartoons", 2_000).unwrap();
    assert!(data.add_to_list(
        &cartoons.id,
        Meta {
            id: "tt_kids".into(),
            kind: "movie".into(),
            name: "Cartoon".into(),
            ..Default::default()
        },
        2_100,
    ));
    data.language = "spa".into();
    data.player_prefs.volume = 50.0;
    data.ui_scale = 140;

    let dir = tempfile::tempdir().unwrap();
    data.write(dir.path()).unwrap();
    let mut reloaded = Data::read(dir.path()).unwrap();
    assert_eq!(reloaded.active_profile_id, kids.id);
    assert_eq!(reloaded.active_custom_lists().len(), 1);
    assert!(reloaded.is_in_list(&cartoons.id, "movie", "tt_kids"));
    assert_eq!(reloaded.total_saved_titles_count(), 1);
    assert_eq!(reloaded.language, "spa");
    assert_eq!(reloaded.player_prefs.volume, 50.0);
    assert_eq!(reloaded.ui_scale, 140);

    assert!(reloaded.switch_profile(&ProfileId::main()).unwrap());
    assert!(reloaded.is_in_watch_later("movie", "tt1"));
    assert!(reloaded.is_in_list(&sci_fi.id, "movie", "tt1"));
    assert_eq!(reloaded.local_files.len(), 1);
    assert_eq!(reloaded.total_saved_titles_count(), 2);
    assert_eq!(reloaded.history.len(), 1);
    assert_eq!(reloaded.addons.len(), 2);
    assert_eq!(reloaded.language, "eng");
    assert_eq!(reloaded.player_prefs.volume, 75.0);
    assert_eq!(
        reloaded.sync_account.as_ref().unwrap().email,
        "main@example.com"
    );
    assert_eq!(reloaded.ui_scale, 140);
    assert_eq!(reloaded.nav_style, NavStyle::Standard);
}

#[test]
fn profile_pin_operations_and_validation_across_inactive_profiles() {
    let mut data = Data::default();
    let main_id = ProfileId::main();
    let pin1 = PinCode::parse("1234").unwrap();
    let pin2 = PinCode::parse("5678").unwrap();
    let wrong = PinCode::parse("0000").unwrap();

    assert!(!data.verify_profile_pin(&main_id, &pin1));
    assert!(data.change_profile_pin(&main_id, &pin1, &pin2).is_err());
    assert!(data.remove_profile_pin(&main_id, &pin1).is_err());

    data.set_profile_pin(&main_id, &pin1).unwrap();
    assert!(data.set_profile_pin(&main_id, &pin2).is_err());
    assert!(data.verify_profile_pin(&main_id, &pin1));
    assert!(!data.verify_profile_pin(&main_id, &wrong));

    data.set_profile_lock_timeout(&main_id, ProfileLockTimeout::Minutes15)
        .unwrap();
    assert_eq!(
        data.active_profile().lock_timeout,
        ProfileLockTimeout::Minutes15
    );

    assert!(data.change_profile_pin(&main_id, &wrong, &pin2).is_err());
    data.change_profile_pin(&main_id, &pin1, &pin2).unwrap();
    assert!(!data.verify_profile_pin(&main_id, &pin1));
    assert!(data.verify_profile_pin(&main_id, &pin2));

    assert!(data.remove_profile_pin(&main_id, &wrong).is_err());
    data.remove_profile_pin(&main_id, &pin2).unwrap();
    assert!(!data.active_profile().has_pin());

    let guest = data
        .create_profile("Guest", ProfileAvatarColor::Amber, false)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    data.profiles
        .iter_mut()
        .find(|p| p.meta.id == guest.id)
        .unwrap()
        .meta
        .pin_hash = Some(serde_json::from_value(serde_json::json!("bad$hash")).unwrap());
    assert!(data.write(dir.path()).is_err());

    data.profiles
        .iter_mut()
        .find(|p| p.meta.id == guest.id)
        .unwrap()
        .meta
        .pin_hash = None;
    std::sync::Arc::make_mut(
        data.profiles
            .iter_mut()
            .find(|p| p.meta.id == guest.id)
            .unwrap()
            .payload
            .as_mut()
            .unwrap(),
    )
    .history
    .push(entry("tt_bad", f64::NAN));
    assert!(data.write(dir.path()).is_err());
}

#[test]
fn delete_profile_handles_last_inactive_and_active_profiles() {
    let mut data = Data::default();
    let main_id = ProfileId::main();
    assert!(data.delete_profile(&main_id).is_err());

    let guest = data
        .create_profile("Guest", ProfileAvatarColor::Ocean, false)
        .unwrap();
    let kids = data
        .create_profile("Kids", ProfileAvatarColor::Emerald, false)
        .unwrap();

    data.switch_profile(&guest.id).unwrap();
    data.language = "fra".into();
    data.switch_profile(&main_id).unwrap();

    assert!(!data.delete_profile(&kids.id).unwrap());
    assert_eq!(data.profiles.len(), 2);
    assert_eq!(data.active_profile_id, main_id);

    assert!(data.delete_profile(&main_id).unwrap());
    assert_eq!(data.profiles.len(), 1);
    assert_eq!(data.active_profile_id, guest.id);
    assert_eq!(data.language, "fra");
    assert!(data.active_profile().is_admin);
    assert!(data.profiles[0].payload.is_none());
    assert!(data.delete_profile(&guest.id).is_err());
}

#[test]
fn clone_addons_supports_merge_and_replace_across_active_and_inactive() {
    let mut data = Data::default();
    let main_id = ProfileId::main();
    let addon_a_v1 = sample_addon("Addon A v1", "https://a.example/manifest.json");
    let addon_a_v2 = sample_addon("Addon A v2", "https://a.example/manifest.json");
    let addon_b = sample_addon("Addon B", "https://b.example/manifest.json");
    let addon_c = sample_addon("Addon C", "https://c.example/manifest.json");

    data.addons = vec![addon_a_v2, addon_b];
    let target = data
        .create_profile("Target", ProfileAvatarColor::Indigo, false)
        .unwrap();
    let third = data
        .create_profile("Third", ProfileAvatarColor::Slate, false)
        .unwrap();

    data.switch_profile(&target.id).unwrap();
    data.addons = vec![addon_a_v1, addon_c];
    data.switch_profile(&main_id).unwrap();

    assert!(
        data.clone_addons(&main_id, &main_id, CloneAddonsMode::Merge)
            .is_err()
    );

    let merged = data
        .clone_addons(&main_id, &target.id, CloneAddonsMode::Merge)
        .unwrap();
    assert_eq!(
        merged,
        CloneAddonsResult {
            copied: 1,
            updated: 1,
            total: 3,
        }
    );

    data.switch_profile(&target.id).unwrap();
    assert_eq!(data.addons.len(), 3);
    assert_eq!(data.addons[0].name, "Addon A v2");
    assert_eq!(data.addons[1].name, "Addon C");
    assert_eq!(data.addons[2].name, "Addon B");
    data.switch_profile(&main_id).unwrap();

    let replaced = data
        .clone_addons(&target.id, &third.id, CloneAddonsMode::Replace)
        .unwrap();
    assert_eq!(
        replaced,
        CloneAddonsResult {
            copied: 3,
            updated: 0,
            total: 3,
        }
    );

    let back = data
        .clone_addons(&third.id, &main_id, CloneAddonsMode::Replace)
        .unwrap();
    assert_eq!(
        back,
        CloneAddonsResult {
            copied: 3,
            updated: 0,
            total: 3,
        }
    );
    assert_eq!(data.addons.len(), 3);
    assert_eq!(data.addons[1].name, "Addon C");
}
