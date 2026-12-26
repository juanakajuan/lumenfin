use crate::store::StarRating;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use url::Url;

pub const DEFAULT_SYNC_URL: &str = "https://lumenfin-sync.juanix.workers.dev";

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

pub fn progress_dirty_key(kind: &str, video_id: &str) -> String {
    format!("{kind}:{video_id}")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingProgressRecord {
    pub seq: u64,
    pub record: ProgressRecord,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PushAck {
    pub full_push_seq: Option<u64>,
    pub mark_initialized: bool,
    pub progress: Vec<(String, u64)>,
    pub progress_overrides: Vec<(String, u64)>,
    pub lists: Vec<(String, u64)>,
    pub list_items: Vec<(String, u64)>,
    pub release_notifications: Vec<(String, u64)>,
    pub ratings: Vec<(String, u64)>,
}

impl PushAck {
    pub fn is_empty(&self) -> bool {
        self.full_push_seq.is_none()
            && !self.mark_initialized
            && self.progress.is_empty()
            && self.progress_overrides.is_empty()
            && self.lists.is_empty()
            && self.list_items.is_empty()
            && self.release_notifications.is_empty()
            && self.ratings.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDirtyState {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full_push: bool,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub full_push_seq: u64,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub next_seq: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub progress: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub progress_overrides: BTreeMap<String, PendingProgressRecord>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lists: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub list_items: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub release_notifications: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ratings: BTreeMap<String, u64>,
}

impl SyncDirtyState {
    pub fn is_empty(&self) -> bool {
        !self.full_push
            && self.progress.is_empty()
            && self.progress_overrides.is_empty()
            && self.lists.is_empty()
            && self.list_items.is_empty()
            && self.release_notifications.is_empty()
            && self.ratings.is_empty()
    }

    fn alloc_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.saturating_add(1);
        self.next_seq
    }

    pub fn mark_full_push(&mut self) {
        self.full_push = true;
        self.full_push_seq = self.alloc_seq();
    }

    pub fn mark_progress(&mut self, kind: &str, video_id: &str) {
        let key = progress_dirty_key(kind, video_id);
        let seq = self.alloc_seq();
        self.progress_overrides.remove(&key);
        self.progress.insert(key, seq);
    }

    pub fn mark_progress_override(&mut self, record: ProgressRecord) {
        let key = progress_dirty_key(&record.kind, &record.video_id);
        let seq = self.alloc_seq();
        self.progress.remove(&key);
        self.progress_overrides
            .insert(key, PendingProgressRecord { seq, record });
    }

    pub fn mark_list(&mut self, list_id: &str) {
        let seq = self.alloc_seq();
        self.lists.insert(list_id.to_owned(), seq);
    }

    pub fn mark_list_item(&mut self, key: &str) {
        let seq = self.alloc_seq();
        self.list_items.insert(key.to_owned(), seq);
    }

    pub fn mark_release_notification(&mut self, key: &str) {
        let seq = self.alloc_seq();
        self.release_notifications.insert(key.to_owned(), seq);
    }

    pub fn mark_rating(&mut self, key: &str) {
        let seq = self.alloc_seq();
        self.ratings.insert(key.to_owned(), seq);
    }

    pub fn clear_progress(&mut self) {
        self.progress.clear();
        self.progress_overrides.clear();
    }

    pub fn ack(&mut self, ack: &PushAck) -> bool {
        let mut changed = false;
        if let Some(seq) = ack.full_push_seq
            && self.full_push
            && self.full_push_seq <= seq
        {
            self.full_push = false;
            changed = true;
        }
        changed |= ack_seq_map(&mut self.progress, &ack.progress);
        for (key, seq) in &ack.progress_overrides {
            if self
                .progress_overrides
                .get(key)
                .is_some_and(|pending| pending.seq <= *seq)
            {
                self.progress_overrides.remove(key);
                changed = true;
            }
        }
        changed |= ack_seq_map(&mut self.lists, &ack.lists);
        changed |= ack_seq_map(&mut self.list_items, &ack.list_items);
        changed |= ack_seq_map(&mut self.release_notifications, &ack.release_notifications);
        changed |= ack_seq_map(&mut self.ratings, &ack.ratings);
        changed
    }
}

fn ack_seq_map(map: &mut BTreeMap<String, u64>, acked: &[(String, u64)]) -> bool {
    let mut changed = false;
    for (key, seq) in acked {
        if map.get(key).is_some_and(|cur| *cur <= *seq) {
            map.remove(key);
            changed = true;
        }
    }
    changed
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncAccount {
    pub server_url: String,
    pub account_id: String,
    pub email: String,
    pub token: String,
    #[serde(default)]
    pub cursor: i64,
    #[serde(default)]
    pub last_synced_at_ms: i64,
    #[serde(default)]
    pub ratings_backfilled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dirty_initialized: bool,
    #[serde(default, skip_serializing_if = "SyncDirtyState::is_empty")]
    pub dirty: SyncDirtyState,
}

impl SyncAccount {
    pub fn pull_cursor(&self) -> i64 {
        if self.ratings_backfilled {
            self.cursor
        } else {
            0
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressRecord {
    pub kind: String,
    pub meta_id: String,
    pub video_id: String,
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub watched: bool,
    #[serde(default)]
    pub times_watched: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_periods: Option<crate::store::WatchPeriods>,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryRecord {
    pub kind: String,
    pub meta_id: String,
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub removed: bool,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub position: i64,
    #[serde(default)]
    pub removed: bool,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListItemRecord {
    pub list_id: String,
    pub kind: String,
    pub meta_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub removed: bool,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseNotificationRecord {
    pub kind: String,
    pub meta_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub removed: bool,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RatingRecord {
    pub kind: String,
    pub meta_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    pub stars: Option<StarRating>,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PushPayload {
    pub progress: Vec<ProgressRecord>,
    pub library: Vec<LibraryRecord>,
    pub lists: Vec<ListRecord>,
    pub list_items: Vec<ListItemRecord>,
    pub release_notifications: Vec<ReleaseNotificationRecord>,
    pub ratings: Vec<RatingRecord>,
}

impl PushPayload {
    pub fn is_empty(&self) -> bool {
        self.progress.is_empty()
            && self.library.is_empty()
            && self.lists.is_empty()
            && self.list_items.is_empty()
            && self.release_notifications.is_empty()
            && self.ratings.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountPublic {
    pub id: String,
    pub email: String,
    #[serde(default)]
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthResponse {
    pub account: AccountPublic,
    pub token: String,
    #[serde(default)]
    pub expires_at_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressPutResponse {
    #[serde(default)]
    pub cursor: i64,
    #[serde(default)]
    pub applied: bool,
    #[serde(default)]
    pub record: Option<ProgressRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPushResponse {
    #[serde(default)]
    pub cursor: i64,
    #[serde(default)]
    pub applied_progress: usize,
    #[serde(default)]
    pub applied_library: usize,
    #[serde(default)]
    pub applied_lists: usize,
    #[serde(default)]
    pub applied_list_items: usize,
    #[serde(default)]
    pub applied_release_notifications: usize,
    #[serde(default)]
    pub applied_ratings: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPullResponse {
    #[serde(default)]
    pub cursor: i64,
    #[serde(default)]
    pub progress: Vec<ProgressRecord>,
    #[serde(default)]
    pub library: Vec<LibraryRecord>,
    #[serde(default)]
    pub lists: Vec<ListRecord>,
    #[serde(default)]
    pub list_items: Vec<ListItemRecord>,
    #[serde(default)]
    pub release_notifications: Vec<ReleaseNotificationRecord>,
    #[serde(default)]
    pub ratings: Vec<RatingRecord>,
}

impl SyncPullResponse {
    pub fn is_empty_delta(&self) -> bool {
        self.progress.is_empty()
            && self.library.is_empty()
            && self.lists.is_empty()
            && self.list_items.is_empty()
            && self.release_notifications.is_empty()
            && self.ratings.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    #[serde(default)]
    pub current: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionsListResponse {
    #[serde(default)]
    pub sessions: Vec<SessionInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangePasswordResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub revoked_sessions: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevokeSessionsResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub revoked_sessions: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevokeSessionResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub revoked_current: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClearHistoryResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub cleared: usize,
    #[serde(default)]
    pub cursor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudAccountExport {
    pub exported_at_ms: i64,
    pub account: AccountPublic,
    #[serde(default)]
    pub cursor: i64,
    #[serde(default)]
    pub active_sessions: usize,
    #[serde(default)]
    pub progress: Vec<ProgressRecord>,
    #[serde(default)]
    pub library: Vec<LibraryRecord>,
    #[serde(default)]
    pub lists: Vec<ListRecord>,
    #[serde(default)]
    pub list_items: Vec<ListItemRecord>,
    #[serde(default)]
    pub release_notifications: Vec<ReleaseNotificationRecord>,
    #[serde(default)]
    pub ratings: Vec<RatingRecord>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MergeSummary {
    pub progress_updated: usize,
    pub progress_removed: usize,
    pub lists_updated: usize,
    pub list_items_added: usize,
    pub list_items_removed: usize,
    pub release_notifications_added: usize,
    pub release_notifications_rearmed: usize,
    pub release_notifications_removed: usize,
    pub ratings_updated: usize,
}

impl MergeSummary {
    pub fn progress_changes(self) -> usize {
        self.progress_updated + self.progress_removed
    }

    pub fn list_changes(self) -> usize {
        self.lists_updated + self.list_items_added + self.list_items_removed
    }

    pub fn total_changes(self) -> usize {
        self.progress_changes()
            + self.list_changes()
            + self.ratings_updated
            + self.release_notifications_added
            + self.release_notifications_removed
            + self.release_notifications_rearmed
    }
}

pub fn normalize_server_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a sync server URL.".to_owned());
    }
    let parsed = Url::parse(trimmed)
        .map_err(|_| "Enter a valid https:// or localhost http:// sync server URL.".to_owned())?;
    if parsed.cannot_be_a_base()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(
            "Sync server URL must not contain credentials, query parameters, or fragments."
                .to_owned(),
        );
    }
    let host = parsed.host_str();
    match parsed.scheme() {
        "https" if host.is_some() => {}
        "http" if crate::http::is_loopback_url(&parsed) => {}
        "http" => {
            return Err(
                "Use https:// for remote sync servers (http:// is allowed only for localhost)."
                    .to_owned(),
            );
        }
        _ => {
            return Err("Sync server URL must use https:// (or http:// for localhost).".to_owned());
        }
    }
    let normalized = parsed.as_str().trim_end_matches('/').to_owned();
    Ok(normalized)
}

pub(super) fn normalize_email(raw: &str) -> Result<String, String> {
    let email = raw.trim().to_ascii_lowercase();
    let Some((local, domain)) = email.split_once('@') else {
        return Err("Enter a valid email address.".to_owned());
    };
    if local.is_empty() || domain.is_empty() || !domain.contains('.') || domain.contains('@') {
        return Err("Enter a valid email address.".to_owned());
    }
    Ok(email)
}

pub fn validate_registration(
    email: &str,
    password: &str,
    confirm_password: &str,
) -> Result<String, String> {
    let email = normalize_email(email)?;
    if password.len() < 8 {
        return Err("Password must be at least 8 characters.".to_owned());
    }
    if password != confirm_password {
        return Err("Passwords do not match.".to_owned());
    }
    Ok(email)
}

pub fn validate_password_change(
    current_password: &str,
    new_password: &str,
    confirm_password: &str,
) -> Result<(), String> {
    if current_password.is_empty() {
        return Err("Enter your current password.".to_owned());
    }
    if current_password.len() > 128 {
        return Err("Current password is too long.".to_owned());
    }
    if new_password.len() < 8 {
        return Err("New password must be at least 8 characters.".to_owned());
    }
    if new_password.len() > 128 {
        return Err("New password must be at most 128 characters.".to_owned());
    }
    if new_password != confirm_password {
        return Err("New passwords do not match.".to_owned());
    }
    if new_password == current_password {
        return Err("New password must be different from your current password.".to_owned());
    }
    Ok(())
}
