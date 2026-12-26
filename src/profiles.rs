use crate::{
    addon::{Addon, Meta},
    store::{CustomList, Data, Entry, ListMembership, PlayerPrefs, ProfilePayload, TitleRating},
    sync::{CloudAccountExport, SyncAccount},
};
use pbkdf2::pbkdf2_hmac;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{
    collections::BTreeMap,
    fmt, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

pub const MAIN_PROFILE_ID: &str = "main";
pub const PROFILE_NAME_MAX_CHARS: usize = 32;
pub const ACCOUNT_EXPORT_SCHEMA_VERSION: u32 = 1;
pub const ACCOUNT_EXPORT_FILE: &str = "lumenfin-account-export.json";

const PIN_HASH_SCHEME: &str = "pbkdf2_sha256";
const PIN_HASH_ITERATIONS: u32 = 10_000;
const PIN_HASH_MAX_ITERATIONS: u32 = 200_000;
const PIN_SALT_LEN: usize = 16;
const PIN_DERIVED_LEN: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProfileId(String);

impl Default for ProfileId {
    fn default() -> Self {
        Self::main()
    }
}

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ProfileId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl ProfileId {
    pub fn main() -> Self {
        Self(MAIN_PROFILE_ID.to_owned())
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw.is_empty() || raw.len() > 64 {
            return Err("Profile ID must be between 1 and 64 characters.".to_owned());
        }
        if !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(
                "Profile ID may contain only ASCII letters, digits, hyphens, and underscores."
                    .to_owned(),
            );
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn generate() -> Self {
        Self(generate_random_hex_id("prof"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub(crate) fn generate_random_hex_id(prefix: &str) -> String {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("OS random number generator unavailable");
    format!("{prefix}_{}", hex::encode(raw))
}

#[derive(Clone, PartialEq, Eq)]
pub struct PinCode([u8; 4]);

impl fmt::Debug for PinCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PinCode(****)")
    }
}

impl PinCode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let bytes = raw.as_bytes();
        if bytes.len() != 4 || !bytes.iter().all(u8::is_ascii_digit) {
            return Err("PIN must be exactly 4 digits.".to_owned());
        }
        Ok(Self([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn as_bytes(&self) -> &[u8; 4] {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PinHash(String);

impl PinHash {
    pub fn from_pin(pin: &PinCode) -> Result<Self, String> {
        let mut salt = [0u8; PIN_SALT_LEN];
        getrandom::fill(&mut salt).map_err(|_| "Cannot read OS random bytes.".to_owned())?;
        let mut derived = [0u8; PIN_DERIVED_LEN];
        pbkdf2_hmac::<Sha256>(pin.as_bytes(), &salt, PIN_HASH_ITERATIONS, &mut derived);
        Ok(Self(format!(
            "{PIN_HASH_SCHEME}${PIN_HASH_ITERATIONS}${}${}",
            hex::encode(salt),
            hex::encode(derived)
        )))
    }

    fn parse_parts(&self) -> Result<(u32, [u8; PIN_SALT_LEN], [u8; PIN_DERIVED_LEN]), String> {
        let mut parts = self.0.split('$');
        let Some(scheme) = parts.next() else {
            return Err("Invalid PIN hash format.".to_owned());
        };
        let Some(iter_raw) = parts.next() else {
            return Err("Invalid PIN hash format.".to_owned());
        };
        let Some(salt_hex) = parts.next() else {
            return Err("Invalid PIN hash format.".to_owned());
        };
        let Some(hash_hex) = parts.next() else {
            return Err("Invalid PIN hash format.".to_owned());
        };
        if parts.next().is_some() || scheme != PIN_HASH_SCHEME {
            return Err("Invalid PIN hash scheme.".to_owned());
        }
        if iter_raw.is_empty() || !iter_raw.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Invalid PIN hash iteration count.".to_owned());
        }
        let iterations: u32 = iter_raw
            .parse()
            .map_err(|_| "Invalid PIN hash iteration count.".to_owned())?;
        if !(1..=PIN_HASH_MAX_ITERATIONS).contains(&iterations) {
            return Err("PIN hash iteration count is out of range.".to_owned());
        }
        let mut salt = [0u8; PIN_SALT_LEN];
        hex::decode_to_slice(salt_hex, &mut salt)
            .map_err(|_| "Invalid PIN hash salt.".to_owned())?;
        let mut expected = [0u8; PIN_DERIVED_LEN];
        hex::decode_to_slice(hash_hex, &mut expected)
            .map_err(|_| "Invalid PIN hash digest.".to_owned())?;
        Ok((iterations, salt, expected))
    }

    pub fn validate_format(&self) -> Result<(), String> {
        self.parse_parts().map(|_| ())
    }

    pub fn verify(&self, pin: &PinCode) -> bool {
        let Ok((iterations, salt, expected)) = self.parse_parts() else {
            return false;
        };
        let mut actual = [0u8; PIN_DERIVED_LEN];
        pbkdf2_hmac::<Sha256>(pin.as_bytes(), &salt, iterations, &mut actual);
        bool::from(actual.ct_eq(&expected))
    }

    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileAvatarColor {
    #[default]
    Accent,
    Ocean,
    Emerald,
    Amber,
    Rose,
    Cyan,
    Indigo,
    Slate,
}

impl ProfileAvatarColor {
    pub const ALL: [Self; 8] = [
        Self::Accent,
        Self::Ocean,
        Self::Emerald,
        Self::Amber,
        Self::Rose,
        Self::Cyan,
        Self::Indigo,
        Self::Slate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Accent => "Accent",
            Self::Ocean => "Ocean",
            Self::Emerald => "Emerald",
            Self::Amber => "Amber",
            Self::Rose => "Rose",
            Self::Cyan => "Cyan",
            Self::Indigo => "Indigo",
            Self::Slate => "Slate",
        }
    }

    pub fn hex(self) -> u32 {
        match self {
            Self::Accent => 0x7B5BF5,
            Self::Ocean => 0x2563EB,
            Self::Emerald => 0x059669,
            Self::Amber => 0xD97706,
            Self::Rose => 0xE11D48,
            Self::Cyan => 0x0891B2,
            Self::Indigo => 0x4F46E5,
            Self::Slate => 0x64748B,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileLockTimeout {
    #[default]
    Never,
    Minutes5,
    Minutes15,
    Minutes30,
    Hour1,
}

impl ProfileLockTimeout {
    pub const ALL: [Self; 5] = [
        Self::Never,
        Self::Minutes5,
        Self::Minutes15,
        Self::Minutes30,
        Self::Hour1,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => "Never",
            Self::Minutes5 => "5 min",
            Self::Minutes15 => "15 min",
            Self::Minutes30 => "30 min",
            Self::Hour1 => "1 hour",
        }
    }

    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::Never => None,
            Self::Minutes5 => Some(Duration::from_secs(5 * 60)),
            Self::Minutes15 => Some(Duration::from_secs(15 * 60)),
            Self::Minutes30 => Some(Duration::from_secs(30 * 60)),
            Self::Hour1 => Some(Duration::from_secs(60 * 60)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileMeta {
    pub id: ProfileId,
    pub name: String,
    #[serde(default)]
    pub avatar_color: ProfileAvatarColor,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default)]
    pub pin_hash: Option<PinHash>,
    #[serde(default)]
    pub lock_timeout: ProfileLockTimeout,
}

impl ProfileMeta {
    pub fn main_default() -> Self {
        Self {
            id: ProfileId::main(),
            name: "Main Profile".to_owned(),
            avatar_color: ProfileAvatarColor::default(),
            is_admin: true,
            pin_hash: None,
            lock_timeout: ProfileLockTimeout::default(),
        }
    }

    pub fn has_pin(&self) -> bool {
        self.pin_hash.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockReason {
    AppLaunch,
    InactivityTimeout,
    ManualLock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileLockState {
    Unlocked {
        last_activity: Instant,
    },
    Locked {
        profile_id: ProfileId,
        reason: LockReason,
    },
}

impl ProfileLockState {
    pub fn initial_for(active: &ProfileMeta, now: Instant) -> Self {
        if active.has_pin() {
            Self::Locked {
                profile_id: active.id.clone(),
                reason: LockReason::AppLaunch,
            }
        } else {
            Self::Unlocked { last_activity: now }
        }
    }

    pub fn is_locked(&self) -> bool {
        matches!(self, Self::Locked { .. })
    }

    pub fn locked_reason(&self) -> Option<LockReason> {
        match self {
            Self::Locked { reason, .. } => Some(*reason),
            Self::Unlocked { .. } => None,
        }
    }

    pub fn record_activity(&mut self, now: Instant) {
        if let Self::Unlocked { last_activity } = self {
            *last_activity = now;
        }
    }

    pub fn lock_manual(&mut self, profile_id: ProfileId) {
        *self = Self::Locked {
            profile_id,
            reason: LockReason::ManualLock,
        };
    }

    pub fn unlock(&mut self, now: Instant) {
        *self = Self::Unlocked { last_activity: now };
    }

    pub fn check_inactivity(
        &mut self,
        active: &ProfileMeta,
        actively_playing: bool,
        now: Instant,
    ) -> bool {
        let Self::Unlocked { last_activity } = self else {
            return false;
        };
        if !active.has_pin() {
            return false;
        }
        if actively_playing {
            *last_activity = now;
            return false;
        }
        let Some(timeout) = active.lock_timeout.duration() else {
            return false;
        };
        if now.saturating_duration_since(*last_activity) >= timeout {
            *self = Self::Locked {
                profile_id: active.id.clone(),
                reason: LockReason::InactivityTimeout,
            };
            return true;
        }
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloneAddonsMode {
    Merge,
    Replace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CloneAddonsResult {
    pub copied: usize,
    pub updated: usize,
    pub total: usize,
}

pub fn validate_profile_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Profile name cannot be empty.".to_owned());
    }
    if trimmed.chars().count() > PROFILE_NAME_MAX_CHARS {
        return Err(format!(
            "Profile name must be {PROFILE_NAME_MAX_CHARS} characters or fewer."
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Profile name cannot contain control characters.".to_owned());
    }
    Ok(trimmed.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSyncSummary {
    pub server_url: String,
    pub account_id: String,
    pub email: String,
    pub cursor: i64,
    pub last_synced_at_ms: i64,
}

impl From<&SyncAccount> for ExportSyncSummary {
    fn from(account: &SyncAccount) -> Self {
        Self {
            server_url: account.server_url.clone(),
            account_id: account.account_id.clone(),
            email: account.email.clone(),
            cursor: account.cursor,
            last_synced_at_ms: account.last_synced_at_ms,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ExportProfileSummary {
    pub id: ProfileId,
    pub name: String,
    pub avatar_color: ProfileAvatarColor,
    pub is_admin: bool,
    pub pin_locked: bool,
    pub lock_timeout: ProfileLockTimeout,
    pub sync_account: Option<ExportSyncSummary>,
    pub addons: Vec<Addon>,
    pub library: Vec<Meta>,
    #[serde(default)]
    pub custom_lists: Vec<CustomList>,
    #[serde(default)]
    pub list_items: BTreeMap<String, ListMembership>,
    #[serde(default)]
    pub local_files: Vec<Meta>,
    #[serde(default)]
    pub ratings: BTreeMap<String, TitleRating>,
    pub history: Vec<Entry>,
    pub search_history: Vec<String>,
    pub language: String,
    pub autoplay: bool,
    pub show_spotlight: bool,
    pub blur_unwatched: bool,
    pub show_player_clock: bool,
    pub show_player_stats: bool,
    pub skip_segments_enabled: bool,
    pub seek_seconds: i64,
    pub player_prefs: PlayerPrefs,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AccountExport {
    pub schema_version: u32,
    pub exported_at_ms: i64,
    pub active_profile_id: ProfileId,
    pub profiles: Vec<ExportProfileSummary>,
    pub cloud: Option<CloudAccountExport>,
}

fn export_profile(meta: &ProfileMeta, payload: &ProfilePayload) -> ExportProfileSummary {
    ExportProfileSummary {
        id: meta.id.clone(),
        name: meta.name.clone(),
        avatar_color: meta.avatar_color,
        is_admin: meta.is_admin,
        pin_locked: meta.has_pin(),
        lock_timeout: meta.lock_timeout,
        sync_account: payload.sync_account.as_ref().map(ExportSyncSummary::from),
        addons: payload.addons.clone(),
        library: payload.all_saved_metas().cloned().collect(),
        custom_lists: payload.custom_lists.clone(),
        list_items: payload.list_items.clone(),
        local_files: payload.local_files.clone(),
        ratings: payload.ratings.clone(),
        history: payload.history.clone(),
        search_history: payload.search_history.clone(),
        language: payload.language.clone(),
        autoplay: payload.autoplay,
        show_spotlight: payload.show_spotlight,
        blur_unwatched: payload.blur_unwatched,
        show_player_clock: payload.show_player_clock,
        show_player_stats: payload.show_player_stats,
        skip_segments_enabled: payload.skip_segments_enabled,
        seek_seconds: payload.seek_seconds,
        player_prefs: payload.player_prefs.clone(),
    }
}

pub fn build_account_export(
    data: &Data,
    cloud: Option<CloudAccountExport>,
    now_ms: i64,
) -> AccountExport {
    let default_payload = ProfilePayload::default();
    let profiles = if data.profiles.is_empty() {
        vec![export_profile(
            &ProfileMeta::main_default(),
            data.active.as_ref(),
        )]
    } else {
        data.profiles
            .iter()
            .map(|stored| {
                let payload = data.payload(&stored.meta.id).unwrap_or(&default_payload);
                export_profile(&stored.meta, payload)
            })
            .collect()
    };

    AccountExport {
        schema_version: ACCOUNT_EXPORT_SCHEMA_VERSION,
        exported_at_ms: now_ms,
        active_profile_id: data.active_profile_id.clone(),
        profiles,
        cloud,
    }
}

pub fn write_account_export(dir: &Path, export: &AccountExport) -> Result<PathBuf, String> {
    let failure = "Cannot export account data.";
    fs::create_dir_all(dir).map_err(|_| failure)?;
    let info = fs::metadata(dir).map_err(|_| failure)?;
    if !info.is_dir() {
        return Err(failure.to_owned());
    }

    let target = dir.join(ACCOUNT_EXPORT_FILE);
    crate::media_id::write_json_atomic(&target, export, true).map_err(|_| failure)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        addon::Addon,
        store::Entry,
        sync::{AccountPublic, CloudAccountExport, SyncAccount},
    };
    use std::os::unix::fs::MetadataExt;
    use url::Url;

    #[test]
    fn pin_hash_verifies_existing_disk_format_vector() {
        let salt = [0x01u8; PIN_SALT_LEN];
        let mut derived = [0u8; PIN_DERIVED_LEN];
        pbkdf2_hmac::<Sha256>(b"1234", &salt, 10_000, &mut derived);
        let serialized = format!(
            "pbkdf2_sha256$10000${}${}",
            hex::encode(salt),
            hex::encode(derived)
        );
        let parsed: PinHash = serde_json::from_value(serde_json::json!(serialized)).unwrap();
        assert!(parsed.verify(&PinCode::parse("1234").unwrap()));
        assert!(!parsed.verify(&PinCode::parse("4321").unwrap()));
    }

    #[test]
    fn profile_id_parse_generate_and_name_validation() {
        assert_eq!(ProfileId::main().as_str(), MAIN_PROFILE_ID);
        assert_eq!(
            ProfileId::parse("kids_room-1").unwrap().as_str(),
            "kids_room-1"
        );
        assert!(ProfileId::parse("").is_err());
        assert!(ProfileId::parse(&"a".repeat(65)).is_err());
        assert!(ProfileId::parse("bad id").is_err());
        assert!(ProfileId::parse("../escape").is_err());
        assert!(ProfileId::parse("café").is_err());

        let first = ProfileId::generate();
        let second = ProfileId::generate();
        assert!(first.as_str().starts_with("prof_"));
        assert_eq!(first.as_str().len(), 21);
        assert!(ProfileId::parse(first.as_str()).is_ok());
        assert_ne!(first, second);

        assert_eq!(validate_profile_name("  Kids  ").unwrap(), "Kids");
        assert!(validate_profile_name("   ").is_err());
        assert!(validate_profile_name(&"x".repeat(33)).is_err());
        assert!(validate_profile_name("Bad\nName").is_err());
        assert_eq!(
            validate_profile_name(&"é".repeat(32))
                .unwrap()
                .chars()
                .count(),
            32
        );
    }

    #[test]
    fn pin_code_and_pin_hash_verify_and_validate_format() {
        let pin_a = PinCode::parse("1234").unwrap();
        let pin_b = PinCode::parse("1235").unwrap();
        assert_eq!(format!("{pin_a:?}"), "PinCode(****)");
        assert!(PinCode::parse("123").is_err());
        assert!(PinCode::parse("12345").is_err());
        assert!(PinCode::parse("12a4").is_err());
        assert!(PinCode::parse("12 4").is_err());

        let hash1 = PinHash::from_pin(&pin_a).unwrap();
        let hash2 = PinHash::from_pin(&pin_a).unwrap();
        assert_ne!(hash1, hash2);
        assert!(hash1.as_str().starts_with("pbkdf2_sha256$10000$"));
        assert!(hash1.validate_format().is_ok());
        assert!(hash1.verify(&pin_a));
        assert!(!hash1.verify(&pin_b));

        for invalid in [
            "plain$10000$00112233445566778899aabbccddeeff$00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "pbkdf2_sha256$0$00112233445566778899aabbccddeeff$00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "pbkdf2_sha256$200001$00112233445566778899aabbccddeeff$00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "pbkdf2_sha256$10000$short$00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "pbkdf2_sha256$10000$00112233445566778899aabbccddeeff$short",
            "pbkdf2_sha256$10000$zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz$00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "pbkdf2_sha256$10000$00112233445566778899aabbccddeeff$00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff$extra",
        ] {
            let parsed: PinHash = serde_json::from_value(serde_json::json!(invalid)).unwrap();
            assert!(
                parsed.validate_format().is_err(),
                "expected invalid: {invalid}"
            );
            assert!(!parsed.verify(&pin_a));
        }
    }

    #[test]
    fn avatar_colors_and_lock_timeouts_metadata_and_serde() {
        assert_eq!(ProfileAvatarColor::default(), ProfileAvatarColor::Accent);
        assert_eq!(ProfileAvatarColor::ALL.len(), 8);
        for color in ProfileAvatarColor::ALL {
            assert!(!color.label().is_empty());
            assert_ne!(color.hex(), 0);
            let raw = serde_json::to_string(&color).unwrap();
            let back: ProfileAvatarColor = serde_json::from_str(&raw).unwrap();
            assert_eq!(back, color);
        }
        assert_eq!(ProfileAvatarColor::Accent.hex(), 0x7B5BF5);
        assert_eq!(ProfileAvatarColor::Slate.hex(), 0x64748B);

        assert_eq!(ProfileLockTimeout::default(), ProfileLockTimeout::Never);
        assert_eq!(ProfileLockTimeout::ALL.len(), 5);
        assert_eq!(ProfileLockTimeout::Never.duration(), None);
        assert_eq!(
            ProfileLockTimeout::Minutes5.duration(),
            Some(Duration::from_secs(300))
        );
        assert_eq!(
            ProfileLockTimeout::Minutes15.duration(),
            Some(Duration::from_secs(900))
        );
        assert_eq!(
            ProfileLockTimeout::Minutes30.duration(),
            Some(Duration::from_secs(1800))
        );
        assert_eq!(
            ProfileLockTimeout::Hour1.duration(),
            Some(Duration::from_secs(3600))
        );
        for timeout in ProfileLockTimeout::ALL {
            assert!(!timeout.label().is_empty());
            let raw = serde_json::to_string(&timeout).unwrap();
            let back: ProfileLockTimeout = serde_json::from_str(&raw).unwrap();
            assert_eq!(back, timeout);
        }
    }

    #[test]
    fn lock_state_machine_transitions() {
        let t0 = Instant::now();
        let unpinned = ProfileMeta::main_default();
        let state = ProfileLockState::initial_for(&unpinned, t0);
        assert!(!state.is_locked());
        assert_eq!(state.locked_reason(), None);

        let pin = PinCode::parse("4242").unwrap();
        let mut pinned = ProfileMeta::main_default();
        pinned.pin_hash = Some(PinHash::from_pin(&pin).unwrap());
        pinned.lock_timeout = ProfileLockTimeout::Minutes5;

        let mut state = ProfileLockState::initial_for(&pinned, t0);
        assert!(state.is_locked());
        assert_eq!(state.locked_reason(), Some(LockReason::AppLaunch));

        state.record_activity(t0 + Duration::from_secs(10));
        assert!(state.is_locked());
        assert!(!state.check_inactivity(&pinned, false, t0 + Duration::from_secs(600)));

        state.unlock(t0 + Duration::from_secs(20));
        assert!(!state.is_locked());
        assert_eq!(state.locked_reason(), None);

        assert!(!state.check_inactivity(&pinned, false, t0 + Duration::from_secs(200)));
        assert!(!state.is_locked());

        assert!(!state.check_inactivity(&pinned, true, t0 + Duration::from_secs(600)));
        assert!(!state.is_locked());

        assert!(!state.check_inactivity(&pinned, false, t0 + Duration::from_secs(899)));
        assert!(!state.is_locked());

        assert!(state.check_inactivity(&pinned, false, t0 + Duration::from_secs(900)));
        assert!(state.is_locked());
        assert_eq!(state.locked_reason(), Some(LockReason::InactivityTimeout));

        state.unlock(t0 + Duration::from_secs(1000));
        state.record_activity(t0 + Duration::from_secs(1200));
        assert!(!state.check_inactivity(&pinned, false, t0 + Duration::from_secs(1499)));
        assert!(state.check_inactivity(&pinned, false, t0 + Duration::from_secs(1500)));

        state.unlock(t0 + Duration::from_secs(2000));
        state.lock_manual(pinned.id.clone());
        assert!(state.is_locked());
        assert_eq!(state.locked_reason(), Some(LockReason::ManualLock));

        pinned.lock_timeout = ProfileLockTimeout::Never;
        state.unlock(t0 + Duration::from_secs(2100));
        assert!(!state.check_inactivity(&pinned, false, t0 + Duration::from_secs(99_999)));
    }

    #[test]
    fn account_export_omits_all_secrets_and_writes_0600_file() {
        let mut data = Data::default();
        let sync_token_main = "sync_bearer_token_secret_main_888";
        let sync_token_kids = "sync_bearer_token_secret_kids_777";

        data.sync_account = Some(SyncAccount {
            server_url: "https://sync.example".into(),
            account_id: "acc_main".into(),
            email: "main@example.com".into(),
            token: sync_token_main.into(),
            cursor: 17,
            last_synced_at_ms: 1_700_000_000_000,
            ratings_backfilled: true,
            dirty_initialized: true,
            dirty: Default::default(),
        });
        data.addons.push(Addon {
            name: "Cinemeta".into(),
            url: Url::parse("https://v3-cinemeta.strem.io/manifest.json").unwrap(),
            version: Some("1.0.0".into()),
            description: None,
            logo: None,
            types: vec!["movie".into()],
            configurable: false,
            catalogs: vec![],
            resources: vec![],
        });
        data.history.push(Entry {
            meta: Meta {
                id: "tt123".into(),
                kind: "movie".into(),
                name: "Sample Movie".into(),
                ..Default::default()
            },
            video_id: "tt123".into(),
            position: 42.0,
            duration: 120.0,
            watched: false,
            times_watched: 0,
            watch_periods: None,
            last_stream: None,
            updated_at: 1_700_000_000_500,
        });

        let main_id = ProfileId::main();
        let main_pin = PinCode::parse("1357").unwrap();
        data.set_profile_pin(&main_id, &main_pin).unwrap();
        let main_pin_hash = data
            .profile_meta(&main_id)
            .unwrap()
            .pin_hash
            .as_ref()
            .unwrap()
            .as_str()
            .to_owned();

        let kids = data
            .create_profile("Kids", ProfileAvatarColor::Emerald, false)
            .unwrap();
        let kids_pin = PinCode::parse("2468").unwrap();
        data.set_profile_pin(&kids.id, &kids_pin).unwrap();
        let kids_pin_hash = data
            .profile_meta(&kids.id)
            .unwrap()
            .pin_hash
            .as_ref()
            .unwrap()
            .as_str()
            .to_owned();

        data.switch_profile(&kids.id).unwrap();
        data.sync_account = Some(SyncAccount {
            server_url: "https://sync.example".into(),
            account_id: "acc_kids".into(),
            email: "kids@example.com".into(),
            token: sync_token_kids.into(),
            cursor: 3,
            last_synced_at_ms: 1_700_000_000_100,
            ratings_backfilled: true,
            dirty_initialized: true,
            dirty: Default::default(),
        });
        data.language = "spa".into();
        data.switch_profile(&main_id).unwrap();

        let cloud = CloudAccountExport {
            exported_at_ms: 1_700_000_001_000,
            account: AccountPublic {
                id: "acc_main".into(),
                email: "main@example.com".into(),
                created_at_ms: 1_600_000_000_000,
            },
            cursor: 17,
            active_sessions: 2,
            progress: vec![],
            library: vec![],
            lists: vec![],
            list_items: vec![],
            release_notifications: vec![],
            ratings: vec![],
        };

        let export = build_account_export(&data, Some(cloud), 1_700_000_002_000);
        assert_eq!(export.schema_version, ACCOUNT_EXPORT_SCHEMA_VERSION);
        assert_eq!(export.active_profile_id, main_id);
        assert_eq!(export.profiles.len(), 2);
        assert!(export.profiles[0].pin_locked);
        assert_eq!(
            export.profiles[0].sync_account.as_ref().unwrap().email,
            "main@example.com"
        );
        assert!(export.profiles[1].pin_locked);
        assert_eq!(export.profiles[1].language, "spa");
        assert_eq!(
            export.profiles[1].sync_account.as_ref().unwrap().email,
            "kids@example.com"
        );

        let dir = tempfile::tempdir().unwrap();
        let path = write_account_export(dir.path(), &export).unwrap();
        assert_eq!(path, dir.path().join(ACCOUNT_EXPORT_FILE));
        let meta = fs::metadata(&path).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o600);

        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains(sync_token_main));
        assert!(!raw.contains(sync_token_kids));
        assert!(!raw.contains(&main_pin_hash));
        assert!(!raw.contains(&kids_pin_hash));
        assert!(!raw.contains("pin_hash"));
        assert!(!raw.contains("\"token\""));
    }
}
