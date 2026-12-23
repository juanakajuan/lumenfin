use crate::{
    addon::{Addon, Meta},
    store::{CustomList, Data, Entry, ListMembership, PlayerPrefs, ProfilePayload},
    sync::{CloudAccountExport, SyncAccount},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, File},
    hint::black_box,
    io::{BufWriter, Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

pub const MAIN_PROFILE_ID: &str = "main";
pub const PROFILE_NAME_MAX_CHARS: usize = 32;
pub const ACCOUNT_EXPORT_SCHEMA_VERSION: u32 = 1;
pub const ACCOUNT_EXPORT_FILE: &str = "lumenfin-account-export.json";

const PIN_HASH_SCHEME: &str = "pbkdf2_sha256";
const PIN_HASH_ITERATIONS: u32 = 10_000;
const PIN_HASH_MAX_ITERATIONS: u32 = 200_000;
const PIN_SALT_LEN: usize = 16;
const PIN_DERIVED_LEN: usize = 32;

static FALLBACK_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

const SHA256_INIT: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

#[derive(Clone, Copy)]
struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffer_len: usize,
    total_len: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: SHA256_INIT,
            buffer: [0u8; 64],
            buffer_len: 0,
            total_len: 0,
        }
    }

    fn digest(data: &[u8]) -> [u8; 32] {
        let mut hasher = Self::new();
        hasher.update(data);
        hasher.finalize()
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);

        if self.buffer_len > 0 {
            let take = (64 - self.buffer_len).min(data.len());
            self.buffer[self.buffer_len..self.buffer_len + take].copy_from_slice(&data[..take]);
            self.buffer_len += take;
            data = &data[take..];
            if self.buffer_len == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buffer_len = 0;
            }
        }

        let (chunks, remainder) = data.as_chunks::<64>();
        for block in chunks {
            self.compress(block);
        }

        if !remainder.is_empty() {
            self.buffer[..remainder.len()].copy_from_slice(remainder);
            self.buffer_len = remainder.len();
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buffer[self.buffer_len] = 0x80;
        self.buffer_len += 1;

        if self.buffer_len > 56 {
            self.buffer[self.buffer_len..64].fill(0);
            let block = self.buffer;
            self.compress(&block);
            self.buffer_len = 0;
        }

        self.buffer[self.buffer_len..56].fill(0);
        self.buffer[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);

        let mut out = [0u8; 32];
        for (idx, word) in self.state.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

#[derive(Clone, Copy)]
struct HmacSha256 {
    inner_base: Sha256,
    outer_base: Sha256,
}

impl HmacSha256 {
    fn new(key: &[u8]) -> Self {
        let mut key_block = [0u8; 64];
        if key.len() > 64 {
            let hashed = Sha256::digest(key);
            key_block[..32].copy_from_slice(&hashed);
        } else {
            key_block[..key.len()].copy_from_slice(key);
        }

        let mut ipad = [0u8; 64];
        let mut opad = [0u8; 64];
        for i in 0..64 {
            ipad[i] = key_block[i] ^ 0x36;
            opad[i] = key_block[i] ^ 0x5c;
        }

        let mut inner_base = Sha256::new();
        inner_base.update(&ipad);
        let mut outer_base = Sha256::new();
        outer_base.update(&opad);

        Self {
            inner_base,
            outer_base,
        }
    }

    fn mac(&self, data: &[u8]) -> [u8; 32] {
        let mut inner = self.inner_base;
        inner.update(data);
        let inner_hash = inner.finalize();

        let mut outer = self.outer_base;
        outer.update(&inner_hash);
        outer.finalize()
    }

    fn mac_two(&self, first: &[u8], second: &[u8]) -> [u8; 32] {
        let mut inner = self.inner_base;
        inner.update(first);
        inner.update(second);
        let inner_hash = inner.finalize();

        let mut outer = self.outer_base;
        outer.update(&inner_hash);
        outer.finalize()
    }
}

fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    let hmac = HmacSha256::new(password);
    let mut block_index = 1u32;

    for chunk in out.chunks_mut(32) {
        let mut u = hmac.mac_two(salt, &block_index.to_be_bytes());
        let mut acc = u;
        for _ in 1..iterations {
            u = hmac.mac(&u);
            for (dst, src) in acc.iter_mut().zip(u.iter()) {
                *dst ^= *src;
            }
        }
        chunk.copy_from_slice(&acc[..chunk.len()]);
        block_index = block_index.wrapping_add(1);
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&a, &b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    black_box(diff) == 0
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_hex_array<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let bytes = hex.as_bytes();
    if bytes.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (idx, dst) in out.iter_mut().enumerate() {
        let hi = hex_nibble(bytes[idx * 2])?;
        let lo = hex_nibble(bytes[idx * 2 + 1])?;
        *dst = (hi << 4) | lo;
    }
    Some(out)
}

fn fill_os_random(out: &mut [u8]) -> Result<(), String> {
    let mut file = File::open("/dev/urandom")
        .map_err(|_| "Cannot access OS random number generator.".to_owned())?;
    file.read_exact(out)
        .map_err(|_| "Cannot read OS random bytes.".to_owned())
}

fn fallback_random_8() -> [u8; 8] {
    let seq = FALLBACK_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u128, |d| d.as_nanos());
    let pid = std::process::id();

    let mut hasher = Sha256::new();
    hasher.update(&seq.to_be_bytes());
    hasher.update(&nanos.to_be_bytes());
    hasher.update(&pid.to_be_bytes());
    let digest = hasher.finalize();

    let mut out = [0u8; 8];
    out.copy_from_slice(&digest[..8]);
    out
}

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
    if fill_os_random(&mut raw).is_err() {
        raw = fallback_random_8();
    }
    format!("{prefix}_{}", bytes_to_hex(&raw))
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
        fill_os_random(&mut salt)?;
        let mut derived = [0u8; PIN_DERIVED_LEN];
        pbkdf2_hmac_sha256(pin.as_bytes(), &salt, PIN_HASH_ITERATIONS, &mut derived);
        Ok(Self(format!(
            "{PIN_HASH_SCHEME}${PIN_HASH_ITERATIONS}${}${}",
            bytes_to_hex(&salt),
            bytes_to_hex(&derived)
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
        let salt = decode_hex_array::<PIN_SALT_LEN>(salt_hex)
            .ok_or_else(|| "Invalid PIN hash salt.".to_owned())?;
        let expected = decode_hex_array::<PIN_DERIVED_LEN>(hash_hex)
            .ok_or_else(|| "Invalid PIN hash digest.".to_owned())?;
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
        pbkdf2_hmac_sha256(pin.as_bytes(), &salt, iterations, &mut actual);
        constant_time_eq(&actual, &expected)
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

fn export_active_profile(meta: &ProfileMeta, data: &Data) -> ExportProfileSummary {
    ExportProfileSummary {
        id: meta.id.clone(),
        name: meta.name.clone(),
        avatar_color: meta.avatar_color,
        is_admin: meta.is_admin,
        pin_locked: meta.has_pin(),
        lock_timeout: meta.lock_timeout,
        sync_account: data.sync_account.as_ref().map(ExportSyncSummary::from),
        addons: data.addons.clone(),
        library: data.all_saved_metas().cloned().collect(),
        custom_lists: data.custom_lists.clone(),
        list_items: data.list_items.clone(),
        local_files: data.local_files.clone(),
        history: data.history.clone(),
        search_history: data.search_history.clone(),
        language: data.language.clone(),
        autoplay: data.autoplay,
        show_spotlight: data.show_spotlight,
        blur_unwatched: data.blur_unwatched,
        show_player_clock: data.show_player_clock,
        show_player_stats: data.show_player_stats,
        skip_segments_enabled: data.skip_segments_enabled,
        seek_seconds: data.seek_seconds,
        player_prefs: data.player_prefs.clone(),
    }
}

fn export_inactive_profile(
    meta: &ProfileMeta,
    payload: Option<&ProfilePayload>,
) -> ExportProfileSummary {
    let default_payload;
    let payload = match payload {
        Some(existing) => existing,
        None => {
            default_payload = ProfilePayload::default();
            &default_payload
        }
    };
    ExportProfileSummary {
        id: meta.id.clone(),
        name: meta.name.clone(),
        avatar_color: meta.avatar_color,
        is_admin: meta.is_admin,
        pin_locked: meta.has_pin(),
        lock_timeout: meta.lock_timeout,
        sync_account: payload.sync_account.as_ref().map(ExportSyncSummary::from),
        addons: payload.addons.clone(),
        library: payload
            .saved_metas
            .values()
            .chain(payload.local_files.iter())
            .cloned()
            .collect(),
        custom_lists: payload.custom_lists.clone(),
        list_items: payload.list_items.clone(),
        local_files: payload.local_files.clone(),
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
    let profiles = if data.profiles.is_empty() {
        vec![export_active_profile(&ProfileMeta::main_default(), data)]
    } else {
        data.profiles
            .iter()
            .map(|stored| {
                if stored.meta.id == data.active_profile_id {
                    export_active_profile(&stored.meta, data)
                } else {
                    export_inactive_profile(&stored.meta, stored.payload.as_ref())
                }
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

    let mut tmp = NamedTempFile::new_in(dir).map_err(|_| failure)?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| failure)?;
    {
        let mut writer = BufWriter::new(&mut tmp);
        serde_json::to_writer_pretty(&mut writer, export).map_err(|_| failure)?;
        writer.flush().map_err(|_| failure)?;
    }
    tmp.as_file().sync_all().map_err(|_| failure)?;
    let target = dir.join(ACCOUNT_EXPORT_FILE);
    tmp.persist(&target).map_err(|_| failure)?;
    if let Ok(folder) = File::open(dir) {
        let _ = folder.sync_all();
    }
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
    fn sha256_matches_fips_180_4_vectors() {
        assert_eq!(
            bytes_to_hex(&Sha256::digest(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            bytes_to_hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            bytes_to_hex(&Sha256::digest(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        let mut streamed = Sha256::new();
        for chunk in b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq".chunks(7) {
            streamed.update(chunk);
        }
        assert_eq!(
            bytes_to_hex(&streamed.finalize()),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn hmac_sha256_matches_rfc_4231_vectors() {
        let key1 = [0x0bu8; 20];
        assert_eq!(
            bytes_to_hex(&HmacSha256::new(&key1).mac(b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );

        assert_eq!(
            bytes_to_hex(&HmacSha256::new(b"Jefe").mac(b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );

        let key6 = [0xaau8; 131];
        assert_eq!(
            bytes_to_hex(
                &HmacSha256::new(&key6)
                    .mac(b"Test Using Larger Than Block-Size Key - Hash Key First")
            ),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn pbkdf2_hmac_sha256_matches_standard_vectors() {
        let mut out32 = [0u8; 32];

        pbkdf2_hmac_sha256(b"password", b"salt", 1, &mut out32);
        assert_eq!(
            bytes_to_hex(&out32),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );

        pbkdf2_hmac_sha256(b"password", b"salt", 2, &mut out32);
        assert_eq!(
            bytes_to_hex(&out32),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );

        pbkdf2_hmac_sha256(b"password", b"salt", 4096, &mut out32);
        assert_eq!(
            bytes_to_hex(&out32),
            "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
        );

        let mut out40 = [0u8; 40];
        pbkdf2_hmac_sha256(
            b"passwordPASSWORDpassword",
            b"saltSALTsaltSALTsaltSALTsaltSALTsalt",
            4096,
            &mut out40,
        );
        assert_eq!(
            bytes_to_hex(&out40),
            "348c89dbcbd32b2f32d814b8116e84cf2b17347ebc1800181c4e2a1fb8dd53e1c635518c7dac47e9"
        );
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
