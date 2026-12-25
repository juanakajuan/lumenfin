use crate::store::{StarRating, library_key, list_item_key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use url::Url;

pub const DEFAULT_SYNC_URL: &str = "https://lumenfin-sync.juanix.workers.dev";

pub fn progress_sync_key(kind: &str, video_id: &str) -> String {
    format!("{kind}:{video_id}")
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSyncChanges {
    #[serde(default, skip_serializing_if = "is_false")]
    pub full_push_needed: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub lists: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub list_items: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub release_notifications: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub ratings: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub progress: BTreeMap<String, ProgressRecord>,
}

impl PendingSyncChanges {
    pub fn is_empty(&self) -> bool {
        !self.full_push_needed && !self.has_granular_changes()
    }

    pub fn has_granular_changes(&self) -> bool {
        !self.lists.is_empty()
            || !self.list_items.is_empty()
            || !self.release_notifications.is_empty()
            || !self.ratings.is_empty()
            || !self.progress.is_empty()
    }

    pub fn clear(&mut self) {
        self.full_push_needed = false;
        self.lists.clear();
        self.list_items.clear();
        self.release_notifications.clear();
        self.ratings.clear();
        self.progress.clear();
    }

    pub fn mark_list(&mut self, list_id: String) {
        if !list_id.is_empty() {
            self.lists.insert(list_id);
        }
    }

    pub fn mark_list_item(&mut self, key: String) {
        if !key.is_empty() {
            self.list_items.insert(key);
        }
    }

    pub fn mark_release_notification(&mut self, key: String) {
        if !key.is_empty() {
            self.release_notifications.insert(key);
        }
    }

    pub fn mark_rating(&mut self, key: String) {
        if !key.is_empty() {
            self.ratings.insert(key);
        }
    }

    pub fn mark_progress(&mut self, record: ProgressRecord) {
        if record.kind.is_empty() || record.kind == "local" || record.video_id.is_empty() {
            return;
        }
        let key = progress_sync_key(&record.kind, &record.video_id);
        match self.progress.get(&key) {
            Some(existing) if existing.updated_at_ms > record.updated_at_ms => {}
            _ => {
                self.progress.insert(key, record);
            }
        }
    }

    pub fn record_remaining(&mut self, remaining: &PushPayload) {
        self.full_push_needed = false;
        for list in &remaining.lists {
            self.mark_list(list.id.clone());
        }
        for item in &remaining.list_items {
            self.mark_list_item(list_item_key(&item.list_id, &item.kind, &item.meta_id));
        }
        for notif in &remaining.release_notifications {
            self.mark_release_notification(library_key(&notif.kind, &notif.meta_id));
        }
        for rating in &remaining.ratings {
            self.mark_rating(library_key(&rating.kind, &rating.meta_id));
        }
        for rec in &remaining.progress {
            self.mark_progress(rec.clone());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PushAck {
    pub was_full_push: bool,
    pub complete: bool,
    pub lists: Vec<(String, i64)>,
    pub list_items: Vec<(String, i64)>,
    pub release_notifications: Vec<(String, i64)>,
    pub ratings: Vec<(String, i64)>,
    pub progress: Vec<(String, i64)>,
}

impl PushAck {
    pub fn from_single_progress(record: &ProgressRecord) -> Self {
        Self {
            was_full_push: false,
            complete: true,
            progress: vec![(
                progress_sync_key(&record.kind, &record.video_id),
                record.updated_at_ms,
            )],
            ..Default::default()
        }
    }

    pub fn record_chunk(
        &mut self,
        lists: &[ListRecord],
        list_items: &[ListItemRecord],
        release_notifications: &[ReleaseNotificationRecord],
        ratings: &[RatingRecord],
        progress: &[ProgressRecord],
    ) {
        self.lists
            .extend(lists.iter().map(|r| (r.id.clone(), r.updated_at_ms)));
        self.list_items.extend(list_items.iter().map(|r| {
            (
                list_item_key(&r.list_id, &r.kind, &r.meta_id),
                r.updated_at_ms,
            )
        }));
        self.release_notifications
            .extend(release_notifications.iter().map(|r| {
                (library_key(&r.kind, &r.meta_id), r.updated_at_ms)
            }));
        self.ratings
            .extend(ratings.iter().map(|r| (library_key(&r.kind, &r.meta_id), r.updated_at_ms)));
        self.progress.extend(progress.iter().map(|r| {
            (
                progress_sync_key(&r.kind, &r.video_id),
                r.updated_at_ms,
            )
        }));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushBatchFailure {
    pub error: String,
    pub partial: SyncPushResponse,
    pub ack: PushAck,
    pub remaining: PushPayload,
    pub succeeded_chunks: usize,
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
