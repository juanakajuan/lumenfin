use crate::{
    addon::Meta,
    store::{
        CustomList, Data, Entry, LIST_FOLLOWING, LIST_WATCH_LATER, ListMembership,
        ReleaseNotificationState, is_builtin_list_id, library_key, list_item_key,
    },
};
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{io::Read, sync::OnceLock, time::Duration};
use url::Url;

pub const DEFAULT_SYNC_URL: &str = "https://lumenfin-sync.juanix.workers.dev";

const FAILURE: &str =
    "Sync server did not accept the request. Check your server URL and connection.";
const MAX_SYNC_BYTES: u64 = 16 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PushPayload {
    pub progress: Vec<ProgressRecord>,
    pub library: Vec<LibraryRecord>,
    pub lists: Vec<ListRecord>,
    pub list_items: Vec<ListItemRecord>,
    pub release_notifications: Vec<ReleaseNotificationRecord>,
}

impl PushPayload {
    pub fn is_empty(&self) -> bool {
        self.progress.is_empty()
            && self.library.is_empty()
            && self.lists.is_empty()
            && self.list_items.is_empty()
            && self.release_notifications.is_empty()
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
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MergeSummary {
    pub progress_updated: usize,
    pub progress_removed: usize,
    pub library_added: usize,
    pub library_removed: usize,
    pub lists_updated: usize,
    pub list_items_added: usize,
    pub list_items_removed: usize,
    pub release_notifications_added: usize,
    pub release_notifications_rearmed: usize,
    pub release_notifications_removed: usize,
}

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "[::1]"))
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
        "http" if is_loopback_host(host) => {}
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

fn normalize_email(raw: &str) -> Result<String, String> {
    let email = raw.trim().to_ascii_lowercase();
    let Some((local, domain)) = email.split_once('@') else {
        return Err("Enter a valid email address.".to_owned());
    };
    if local.is_empty() || domain.is_empty() || !domain.contains('.') || domain.contains('@') {
        return Err("Enter a valid email address.".to_owned());
    }
    Ok(email)
}

fn sanitize_api_error(raw: &str) -> Option<String> {
    let mut collapsed = String::new();
    for word in raw.split_whitespace() {
        let clean: String = word.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() {
            continue;
        }
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(&clean);
    }
    if collapsed.is_empty() {
        return None;
    }
    let lower = collapsed.to_ascii_lowercase();
    if lower.starts_with("<!doctype") || lower.starts_with("<html") {
        return None;
    }
    const MAX_CHARS: usize = 160;
    if collapsed.chars().count() > MAX_CHARS {
        let truncated: String = collapsed.chars().take(MAX_CHARS - 1).collect();
        Some(format!("{truncated}…"))
    } else {
        Some(collapsed)
    }
}

fn extract_api_error(val: &Value) -> Option<String> {
    let err = val.get("error")?;
    let raw = err
        .as_str()
        .or_else(|| err.get("message").and_then(Value::as_str))?;
    sanitize_api_error(raw)
}

fn parse_json_response<T: DeserializeOwned>(bytes: &[u8], status_ok: bool) -> Result<T, String> {
    if !status_ok {
        if let Ok(val) = serde_json::from_slice::<Value>(bytes)
            && let Some(msg) = extract_api_error(&val)
        {
            return Err(msg);
        }
        return Err(FAILURE.to_owned());
    }
    if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
        if let Some(msg) = extract_api_error(&val) {
            return Err(msg);
        }
        return serde_json::from_value(val).map_err(|_| FAILURE.to_owned());
    }
    Err(FAILURE.to_owned())
}

fn shared_client(loopback: bool) -> Result<Client, String> {
    static REMOTE: OnceLock<Result<Client, String>> = OnceLock::new();
    static LOOPBACK: OnceLock<Result<Client, String>> = OnceLock::new();
    let slot = if loopback { &LOOPBACK } else { &REMOTE };
    slot.get_or_init(|| {
        let mut builder = Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none());
        if loopback {
            builder = builder.no_proxy();
        }
        builder.build().map_err(|_| FAILURE.to_owned())
    })
    .clone()
}

fn client_for(base_url: &str) -> Result<Client, String> {
    let loopback = Url::parse(base_url).is_ok_and(|u| is_loopback_host(u.host_str()));
    shared_client(loopback)
}

fn send_json<T: DeserializeOwned>(req: RequestBuilder) -> Result<T, String> {
    let res = req.send().map_err(|_| FAILURE.to_owned())?;
    let status_ok = res.status().is_success();
    let mut buf = Vec::new();
    res.take(MAX_SYNC_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|_| FAILURE.to_owned())?;
    if buf.len() as u64 > MAX_SYNC_BYTES {
        return Err(FAILURE.to_owned());
    }
    parse_json_response(&buf, status_ok)
}

fn send_empty(req: RequestBuilder) -> Result<(), String> {
    let res = req.send().map_err(|_| FAILURE.to_owned())?;
    let status_ok = res.status().is_success();
    let mut buf = Vec::new();
    res.take(MAX_SYNC_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|_| FAILURE.to_owned())?;
    if buf.len() as u64 > MAX_SYNC_BYTES {
        return Err(FAILURE.to_owned());
    }
    if !status_ok {
        if let Ok(val) = serde_json::from_slice::<Value>(&buf)
            && let Some(msg) = extract_api_error(&val)
        {
            return Err(msg);
        }
        return Err(FAILURE.to_owned());
    }
    if !buf.is_empty()
        && let Ok(val) = serde_json::from_slice::<Value>(&buf)
        && let Some(msg) = extract_api_error(&val)
    {
        return Err(msg);
    }
    Ok(())
}

fn require_token(account: &SyncAccount) -> Result<&str, String> {
    let token = account.token.trim();
    if token.is_empty() {
        return Err("Sign in to your sync account first.".to_owned());
    }
    Ok(token)
}

pub fn register(
    server_url: &str,
    email: &str,
    password: &str,
    confirm_password: &str,
) -> Result<SyncAccount, String> {
    let base = normalize_server_url(server_url)?;
    let email = normalize_email(email)?;
    if password.len() < 8 {
        return Err("Password must be at least 8 characters.".to_owned());
    }
    if password != confirm_password {
        return Err("Passwords do not match.".to_owned());
    }
    let body = serde_json::to_vec(&json!({
        "email": email,
        "password": password,
        "confirm_password": confirm_password,
    }))
    .map_err(|_| FAILURE.to_owned())?;
    let auth: AuthResponse = send_json(
        client_for(&base)?
            .post(format!("{base}/v1/auth/register"))
            .header("Content-Type", "application/json")
            .body(body),
    )?;
    if auth.token.trim().is_empty() || auth.account.id.trim().is_empty() {
        return Err(FAILURE.to_owned());
    }
    Ok(SyncAccount {
        server_url: base,
        account_id: auth.account.id,
        email: auth.account.email,
        token: auth.token,
        cursor: 0,
        last_synced_at_ms: 0,
    })
}

pub fn login(server_url: &str, email: &str, password: &str) -> Result<SyncAccount, String> {
    let base = normalize_server_url(server_url)?;
    let email = normalize_email(email)?;
    if password.is_empty() {
        return Err("Enter your password.".to_owned());
    }
    let body = serde_json::to_vec(&json!({
        "email": email,
        "password": password,
    }))
    .map_err(|_| FAILURE.to_owned())?;
    let auth: AuthResponse = send_json(
        client_for(&base)?
            .post(format!("{base}/v1/auth/login"))
            .header("Content-Type", "application/json")
            .body(body),
    )?;
    if auth.token.trim().is_empty() || auth.account.id.trim().is_empty() {
        return Err(FAILURE.to_owned());
    }
    Ok(SyncAccount {
        server_url: base,
        account_id: auth.account.id,
        email: auth.account.email,
        token: auth.token,
        cursor: 0,
        last_synced_at_ms: 0,
    })
}

pub fn logout(account: &SyncAccount) -> Result<(), String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    send_empty(
        client_for(&base)?
            .post(format!("{base}/v1/auth/logout"))
            .header("Authorization", format!("Bearer {token}")),
    )
}

pub fn push_progress(
    account: &SyncAccount,
    record: &ProgressRecord,
) -> Result<ProgressPutResponse, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    let body = serde_json::to_vec(record).map_err(|_| FAILURE.to_owned())?;
    send_json(
        client_for(&base)?
            .put(format!("{base}/v1/sync/progress"))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(body),
    )
}

const PUSH_BATCH_CHUNK_SIZE: usize = 20;

pub fn push_batch(
    account: &SyncAccount,
    progress: &[ProgressRecord],
    library: &[LibraryRecord],
    lists: &[ListRecord],
    list_items: &[ListItemRecord],
    release_notifications: &[ReleaseNotificationRecord],
) -> Result<SyncPushResponse, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    let client = client_for(&base)?;
    let endpoint = format!("{base}/v1/sync/push");
    let total = progress.len()
        + library.len()
        + lists.len()
        + list_items.len()
        + release_notifications.len();

    if total <= PUSH_BATCH_CHUNK_SIZE {
        let body = serde_json::to_vec(&json!({
            "progress": progress,
            "library": library,
            "lists": lists,
            "list_items": list_items,
            "release_notifications": release_notifications,
        }))
        .map_err(|_| FAILURE.to_owned())?;
        return send_json(
            client
                .post(&endpoint)
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(body),
        );
    }

    let mut list_offset = 0usize;
    let mut list_item_offset = 0usize;
    let mut release_notification_offset = 0usize;
    let mut library_offset = 0usize;
    let mut progress_offset = 0usize;
    let mut combined = SyncPushResponse::default();

    while list_offset < lists.len()
        || list_item_offset < list_items.len()
        || release_notification_offset < release_notifications.len()
        || library_offset < library.len()
        || progress_offset < progress.len()
    {
        let mut remaining = PUSH_BATCH_CHUNK_SIZE;

        let list_take = remaining.min(lists.len() - list_offset);
        let list_slice = &lists[list_offset..list_offset + list_take];
        list_offset += list_take;
        remaining -= list_take;

        let list_item_take = remaining.min(list_items.len() - list_item_offset);
        let list_item_slice = &list_items[list_item_offset..list_item_offset + list_item_take];
        list_item_offset += list_item_take;
        remaining -= list_item_take;

        let release_take = remaining.min(release_notifications.len() - release_notification_offset);
        let release_slice = &release_notifications
            [release_notification_offset..release_notification_offset + release_take];
        release_notification_offset += release_take;
        remaining -= release_take;

        let library_take = remaining.min(library.len() - library_offset);
        let library_slice = &library[library_offset..library_offset + library_take];
        library_offset += library_take;
        remaining -= library_take;

        let progress_take = remaining.min(progress.len() - progress_offset);
        let progress_slice = &progress[progress_offset..progress_offset + progress_take];
        progress_offset += progress_take;

        let body = serde_json::to_vec(&json!({
            "progress": progress_slice,
            "library": library_slice,
            "lists": list_slice,
            "list_items": list_item_slice,
            "release_notifications": release_slice,
        }))
        .map_err(|_| FAILURE.to_owned())?;
        let resp: SyncPushResponse = send_json(
            client
                .post(&endpoint)
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(body),
        )?;
        combined.cursor = combined.cursor.max(resp.cursor);
        combined.applied_progress += resp.applied_progress;
        combined.applied_library += resp.applied_library;
        combined.applied_lists += resp.applied_lists;
        combined.applied_list_items += resp.applied_list_items;
        combined.applied_release_notifications += resp.applied_release_notifications;
    }

    Ok(combined)
}

pub fn pull_since(account: &SyncAccount, since: i64) -> Result<SyncPullResponse, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    send_json(
        client_for(&base)?
            .get(format!("{base}/v1/sync/pull"))
            .query(&[("since", since.max(0))])
            .header("Authorization", format!("Bearer {token}")),
    )
}

pub fn change_password(
    account: &SyncAccount,
    current_password: &str,
    new_password: &str,
    confirm_password: &str,
    revoke_other_sessions: bool,
) -> Result<ChangePasswordResponse, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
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
    let body = serde_json::to_vec(&json!({
        "current_password": current_password,
        "new_password": new_password,
        "confirm_password": confirm_password,
        "revoke_other_sessions": revoke_other_sessions,
    }))
    .map_err(|_| FAILURE.to_owned())?;
    send_json(
        client_for(&base)?
            .post(format!("{base}/v1/auth/password"))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(body),
    )
}

pub fn list_sessions(account: &SyncAccount) -> Result<Vec<SessionInfo>, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    let response: SessionsListResponse = send_json(
        client_for(&base)?
            .get(format!("{base}/v1/auth/sessions"))
            .header("Authorization", format!("Bearer {token}")),
    )?;
    Ok(response.sessions)
}

pub fn revoke_other_sessions(account: &SyncAccount) -> Result<RevokeSessionsResponse, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    send_json(
        client_for(&base)?
            .delete(format!("{base}/v1/auth/sessions"))
            .header("Authorization", format!("Bearer {token}")),
    )
}

pub fn revoke_session(
    account: &SyncAccount,
    session_id: &str,
) -> Result<RevokeSessionResponse, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    if session_id.len() != 24 || !session_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid session ID.".to_owned());
    }
    let normalized_id = session_id.to_ascii_lowercase();
    send_json(
        client_for(&base)?
            .delete(format!("{base}/v1/auth/sessions/{normalized_id}"))
            .header("Authorization", format!("Bearer {token}")),
    )
}

pub fn clear_cloud_history(account: &SyncAccount) -> Result<ClearHistoryResponse, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    send_json(
        client_for(&base)?
            .post(format!("{base}/v1/sync/history/clear"))
            .header("Authorization", format!("Bearer {token}")),
    )
}

pub fn export_cloud_account(account: &SyncAccount) -> Result<CloudAccountExport, String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    send_json(
        client_for(&base)?
            .get(format!("{base}/v1/account/export"))
            .header("Authorization", format!("Bearer {token}")),
    )
}

pub fn delete_account(account: &SyncAccount, password: &str) -> Result<(), String> {
    let base = normalize_server_url(&account.server_url)?;
    let token = require_token(account)?;
    if password.is_empty() {
        return Err("Enter your password to confirm account deletion.".to_owned());
    }
    if password.len() > 128 {
        return Err("Password is too long.".to_owned());
    }
    let body = serde_json::to_vec(&json!({
        "password": password,
    }))
    .map_err(|_| FAILURE.to_owned())?;
    send_empty(
        client_for(&base)?
            .delete(format!("{base}/v1/account"))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(body),
    )
}

fn secs_to_ms(secs: f64) -> u64 {
    if !secs.is_finite() || secs <= 0.0 {
        0
    } else {
        (secs * 1000.0).round().min(u64::MAX as f64) as u64
    }
}

fn sanitize_poster(poster: Option<String>) -> Option<String> {
    poster.filter(|s| {
        Url::parse(s).is_ok_and(|u| {
            u.scheme() == "https" || (u.scheme() == "http" && is_loopback_host(u.host_str()))
        })
    })
}

pub fn entry_to_record(entry: &Entry) -> ProgressRecord {
    let meta_id = if entry.meta.id.is_empty() {
        entry.video_id.clone()
    } else {
        entry.meta.id.clone()
    };
    ProgressRecord {
        kind: entry.meta.kind.clone(),
        meta_id,
        video_id: entry.video_id.clone(),
        title: entry.meta.name.clone(),
        poster: entry.meta.poster.clone(),
        position_ms: secs_to_ms(entry.position),
        duration_ms: secs_to_ms(entry.duration),
        watched: entry.watched,
        times_watched: entry.times_watched,
        updated_at_ms: entry.updated_at,
        removed: false,
    }
}

pub fn build_lists_push_payload(data: &Data) -> (Vec<ListRecord>, Vec<ListItemRecord>) {
    let lists = data
        .custom_lists
        .iter()
        .filter(|list| !list.id.is_empty() && !is_builtin_list_id(&list.id))
        .map(|list| ListRecord {
            id: list.id.clone(),
            name: list.name.clone(),
            position: list.position,
            removed: list.removed,
            updated_at_ms: list.updated_at_ms,
        })
        .collect();

    let list_items = data
        .list_items
        .values()
        .filter(|item| {
            !item.list_id.is_empty()
                && !item.kind.is_empty()
                && item.kind != "local"
                && !item.meta_id.is_empty()
        })
        .map(|item| {
            let (title, poster) = if item.removed {
                (String::new(), None)
            } else if let Some(meta) = data.saved_meta(&item.kind, &item.meta_id) {
                (meta.name.clone(), meta.poster.clone())
            } else if let Some(entry) = data
                .history
                .iter()
                .find(|e| e.meta.kind == item.kind && e.meta.id == item.meta_id)
            {
                (entry.meta.name.clone(), entry.meta.poster.clone())
            } else {
                (String::new(), None)
            };
            ListItemRecord {
                list_id: item.list_id.clone(),
                kind: item.kind.clone(),
                meta_id: item.meta_id.clone(),
                title,
                poster,
                removed: item.removed,
                updated_at_ms: item.updated_at_ms,
            }
        })
        .collect();

    (lists, list_items)
}

fn resolve_title_and_poster(data: &Data, kind: &str, meta_id: &str) -> (String, Option<String>) {
    if let Some(meta) = data.saved_meta(kind, meta_id) {
        (meta.name.clone(), meta.poster.clone())
    } else if let Some(entry) = data
        .history
        .iter()
        .find(|e| e.meta.kind == kind && e.meta.id == meta_id)
    {
        (entry.meta.name.clone(), entry.meta.poster.clone())
    } else {
        (String::new(), None)
    }
}

pub fn build_release_notifications_push_payload(data: &Data) -> Vec<ReleaseNotificationRecord> {
    let mut records = Vec::new();
    for state in data.release_notification_states.values() {
        if state.kind.is_empty() || state.kind == "local" || state.meta_id.is_empty() {
            continue;
        }
        let (title, poster) = if state.removed {
            (String::new(), None)
        } else {
            resolve_title_and_poster(data, &state.kind, &state.meta_id)
        };
        records.push(ReleaseNotificationRecord {
            kind: state.kind.clone(),
            meta_id: state.meta_id.clone(),
            title,
            poster,
            removed: state.removed,
            updated_at_ms: state.updated_at_ms,
        });
    }
    for key in &data.release_notifications {
        if data.release_notification_states.contains_key(key) {
            continue;
        }
        let Some((kind, meta_id)) = key.split_once(':') else {
            continue;
        };
        if kind.is_empty() || kind == "local" || meta_id.is_empty() {
            continue;
        }
        let (title, poster) = resolve_title_and_poster(data, kind, meta_id);
        records.push(ReleaseNotificationRecord {
            kind: kind.to_owned(),
            meta_id: meta_id.to_owned(),
            title,
            poster,
            removed: false,
            updated_at_ms: 0,
        });
    }
    records
}

pub fn build_push_payload(data: &Data) -> PushPayload {
    let progress = data
        .history
        .iter()
        .filter(|entry| {
            entry.meta.local.is_none()
                && !entry.meta.kind.is_empty()
                && entry.meta.kind != "local"
                && !entry.video_id.is_empty()
        })
        .map(entry_to_record)
        .collect();

    let mut library = Vec::new();
    if !data.library_migrated_v2 {
        for meta in &data.library {
            if meta.local.is_some()
                || meta.kind.is_empty()
                || meta.kind == "local"
                || meta.id.is_empty()
            {
                continue;
            }
            let key = library_key(&meta.kind, &meta.id);
            let updated_at_ms = data.library_updated_at.get(&key).copied().unwrap_or(0);
            library.push(LibraryRecord {
                kind: meta.kind.clone(),
                meta_id: meta.id.clone(),
                title: meta.name.clone(),
                poster: meta.poster.clone(),
                removed: false,
                updated_at_ms,
            });
        }

        for (key, &removed_at_ms) in &data.library_removed {
            let Some((kind, meta_id)) = key.split_once(':') else {
                continue;
            };
            if kind.is_empty() || kind == "local" || meta_id.is_empty() {
                continue;
            }
            let has_newer_live = data
                .library
                .iter()
                .any(|m| m.kind == kind && m.id == meta_id)
                && data.library_updated_at.get(key).copied().unwrap_or(0) >= removed_at_ms;
            if has_newer_live {
                continue;
            }
            library.push(LibraryRecord {
                kind: kind.to_owned(),
                meta_id: meta_id.to_owned(),
                title: String::new(),
                poster: None,
                removed: true,
                updated_at_ms: removed_at_ms,
            });
        }
    }

    let (lists, list_items) = build_lists_push_payload(data);
    let release_notifications = build_release_notifications_push_payload(data);

    PushPayload {
        progress,
        library,
        lists,
        list_items,
        release_notifications,
    }
}

fn ensure_remote_saved_meta(
    data: &mut Data,
    kind: &str,
    meta_id: &str,
    title: String,
    poster: Option<String>,
) {
    let clean_poster = sanitize_poster(poster);
    if let Some(existing) = data.saved_meta_mut(kind, meta_id) {
        if existing.name.is_empty() && !title.is_empty() {
            existing.name = title;
        }
        if existing.poster.is_none() {
            existing.poster = clean_poster;
        }
    } else {
        data.upsert_saved_meta(Meta {
            id: meta_id.to_owned(),
            kind: kind.to_owned(),
            name: title,
            poster: clean_poster,
            ..Default::default()
        });
    }
}

pub fn merge_remote(
    data: &mut Data,
    progress: Vec<ProgressRecord>,
    library: Vec<LibraryRecord>,
    lists: Vec<ListRecord>,
    list_items: Vec<ListItemRecord>,
    release_notifications: Vec<ReleaseNotificationRecord>,
) -> MergeSummary {
    let mut summary = MergeSummary::default();
    let had_remote_lists_or_items = !lists.is_empty() || !list_items.is_empty();

    for rec in lists {
        if rec.id.is_empty() || is_builtin_list_id(&rec.id) {
            continue;
        }
        if let Some(existing) = data.custom_lists.iter_mut().find(|l| l.id == rec.id) {
            if rec.updated_at_ms > existing.updated_at_ms {
                let became_removed = rec.removed;
                let removed_ts = rec.updated_at_ms;
                let list_id = rec.id.clone();
                existing.name = rec.name;
                existing.position = rec.position;
                existing.removed = rec.removed;
                existing.updated_at_ms = rec.updated_at_ms;
                summary.lists_updated += 1;
                if became_removed {
                    let mut affected = Vec::new();
                    for item in data.list_items.values_mut() {
                        if item.list_id == list_id
                            && !item.removed
                            && item.updated_at_ms <= removed_ts
                        {
                            item.removed = true;
                            item.updated_at_ms = removed_ts;
                            affected.push((item.kind.clone(), item.meta_id.clone()));
                        }
                    }
                    for (kind, meta_id) in affected {
                        data.prune_saved_meta_if_orphaned(&kind, &meta_id);
                    }
                }
            }
        } else {
            let active = !rec.removed;
            data.custom_lists.push(CustomList {
                id: rec.id,
                name: rec.name,
                position: rec.position,
                updated_at_ms: rec.updated_at_ms,
                removed: rec.removed,
            });
            if active {
                summary.lists_updated += 1;
            }
        }
    }

    for rec in list_items {
        if rec.list_id.is_empty()
            || rec.kind.is_empty()
            || rec.kind == "local"
            || rec.meta_id.is_empty()
        {
            continue;
        }
        let key = list_item_key(&rec.list_id, &rec.kind, &rec.meta_id);
        let existing = data.list_items.get(&key).cloned();
        if let Some(local) = &existing
            && rec.updated_at_ms <= local.updated_at_ms
        {
            continue;
        }
        let was_active = existing.as_ref().is_some_and(|m| !m.removed);

        if rec.removed {
            let added_at_ms = existing
                .as_ref()
                .map_or(rec.updated_at_ms, |m| m.added_at_ms);
            data.list_items.insert(
                key,
                ListMembership {
                    list_id: rec.list_id,
                    kind: rec.kind.clone(),
                    meta_id: rec.meta_id.clone(),
                    added_at_ms,
                    updated_at_ms: rec.updated_at_ms,
                    removed: true,
                },
            );
            data.prune_saved_meta_if_orphaned(&rec.kind, &rec.meta_id);
            if was_active {
                summary.list_items_removed += 1;
            }
        } else {
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
            let added_at_ms = existing
                .as_ref()
                .filter(|m| !m.removed && m.added_at_ms > 0)
                .map_or(rec.updated_at_ms, |m| m.added_at_ms);
            data.list_items.insert(
                key,
                ListMembership {
                    list_id: rec.list_id,
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    added_at_ms,
                    updated_at_ms: rec.updated_at_ms,
                    removed: false,
                },
            );
            if !was_active {
                summary.list_items_added += 1;
            }
        }
    }

    for rec in release_notifications {
        if rec.kind.is_empty() || rec.kind == "local" || rec.meta_id.is_empty() {
            continue;
        }
        let key = library_key(&rec.kind, &rec.meta_id);
        if let Some(local) = data.release_notification_states.get(&key)
            && rec.updated_at_ms <= local.updated_at_ms
        {
            continue;
        }
        if !data.release_notification_states.contains_key(&key)
            && data.release_notifications.contains(&key)
            && rec.updated_at_ms == 0
            && !rec.removed
        {
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
            data.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    updated_at_ms: 0,
                    removed: false,
                },
            );
            continue;
        }

        if rec.removed {
            let was_active = data.release_notifications.remove(&key);
            data.notified_releases.remove(&key);
            data.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: rec.kind.clone(),
                    meta_id: rec.meta_id.clone(),
                    updated_at_ms: rec.updated_at_ms,
                    removed: true,
                },
            );
            data.prune_saved_meta_if_orphaned(&rec.kind, &rec.meta_id);
            if was_active {
                summary.release_notifications_removed += 1;
            }
        } else {
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
            let was_active = !data.release_notifications.insert(key.clone());
            let was_notified = data.notified_releases.remove(&key);
            data.release_notification_states.insert(
                key,
                ReleaseNotificationState {
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    updated_at_ms: rec.updated_at_ms,
                    removed: false,
                },
            );
            if !was_active {
                summary.release_notifications_added += 1;
            } else if was_notified {
                summary.release_notifications_rearmed += 1;
            }
        }
    }

    for rec in progress {
        if rec.kind.is_empty() || rec.kind == "local" || rec.video_id.is_empty() {
            continue;
        }
        let existing_idx = data
            .history
            .iter()
            .position(|e| e.meta.kind == rec.kind && e.video_id == rec.video_id);

        if rec.removed {
            if let Some(idx) = existing_idx
                && rec.updated_at_ms > data.history[idx].updated_at
            {
                data.history.remove(idx);
                summary.progress_removed += 1;
            }
            continue;
        }

        let position = rec.position_ms as f64 / 1000.0;
        let duration = rec.duration_ms as f64 / 1000.0;

        if let Some(idx) = existing_idx {
            let existing = &mut data.history[idx];
            if rec.updated_at_ms <= existing.updated_at {
                continue;
            }
            if existing.meta.id == rec.meta_id {
                if existing.meta.name.is_empty() && !rec.title.is_empty() {
                    existing.meta.name = rec.title;
                }
                if existing.meta.poster.is_none() {
                    existing.meta.poster = sanitize_poster(rec.poster);
                }
            } else {
                existing.meta = Meta {
                    id: rec.meta_id,
                    kind: rec.kind,
                    name: rec.title,
                    poster: sanitize_poster(rec.poster),
                    ..Default::default()
                };
            }
            existing.position = position;
            existing.duration = duration;
            existing.watched = rec.watched;
            existing.times_watched = rec.times_watched;
            existing.updated_at = rec.updated_at_ms;
            summary.progress_updated += 1;
        } else {
            let meta = data
                .saved_meta(&rec.kind, &rec.meta_id)
                .cloned()
                .unwrap_or_else(|| Meta {
                    id: rec.meta_id,
                    kind: rec.kind,
                    name: rec.title,
                    poster: sanitize_poster(rec.poster),
                    ..Default::default()
                });
            data.history.push(Entry {
                meta,
                video_id: rec.video_id,
                position,
                duration,
                watched: rec.watched,
                times_watched: rec.times_watched,
                last_stream: None,
                updated_at: rec.updated_at_ms,
            });
            summary.progress_updated += 1;
        }
    }

    if !had_remote_lists_or_items {
        for rec in library {
            if rec.removed || rec.kind.is_empty() || rec.kind == "local" || rec.meta_id.is_empty() {
                continue;
            }
            let has_local_item = data
                .list_items
                .values()
                .any(|item| item.kind == rec.kind && item.meta_id == rec.meta_id);
            if has_local_item {
                continue;
            }
            let is_series = rec.kind == "series" || rec.kind == "anime";
            let target_list = if is_series
                && (data
                    .history
                    .iter()
                    .any(|entry| entry.meta.kind == rec.kind && entry.meta.id == rec.meta_id)
                    || data
                        .episode_notifications
                        .contains(&library_key(&rec.kind, &rec.meta_id)))
            {
                LIST_FOLLOWING
            } else if !is_series
                && data.history.iter().any(|entry| {
                    entry.watched
                        && entry.meta.kind == rec.kind
                        && (entry.video_id == rec.meta_id || entry.meta.id == rec.meta_id)
                })
            {
                crate::store::LIST_FAVORITES
            } else {
                LIST_WATCH_LATER
            };
            ensure_remote_saved_meta(data, &rec.kind, &rec.meta_id, rec.title, rec.poster);
            let key = list_item_key(target_list, &rec.kind, &rec.meta_id);
            data.list_items.insert(
                key,
                ListMembership {
                    list_id: target_list.to_owned(),
                    kind: rec.kind,
                    meta_id: rec.meta_id,
                    added_at_ms: rec.updated_at_ms,
                    updated_at_ms: rec.updated_at_ms,
                    removed: false,
                },
            );
            summary.list_items_added += 1;
        }
    }

    data.history
        .sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{addon::Video, store::SavedStream};
    use std::{
        collections::BTreeMap,
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    fn spawn_mock_server(
        expected_method: &'static str,
        expected_target: &'static str,
        status_line: &'static str,
        response_body: &'static str,
    ) -> (String, thread::JoinHandle<(String, String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(conn.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            let mut content_length = 0usize;
            let mut auth_header = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if trimmed.is_empty() {
                    break;
                }
                if let Some((name, val)) = trimmed.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        content_length = val.trim().parse().unwrap_or(0);
                    } else if name.eq_ignore_ascii_case("authorization") {
                        auth_header = val.trim().to_owned();
                    }
                }
            }
            let mut body_bytes = vec![0u8; content_length];
            if content_length > 0 {
                reader.read_exact(&mut body_bytes).unwrap();
            }
            let body = String::from_utf8(body_bytes).unwrap();
            let req_parts: Vec<&str> = request_line.split_whitespace().collect();
            assert_eq!(req_parts[0], expected_method);
            assert_eq!(req_parts[1], expected_target);

            write!(
                conn,
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            )
            .unwrap();
            (request_line, auth_header, body)
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn normalize_server_url_enforces_scheme_and_strips_trailing_slash() {
        assert_eq!(
            normalize_server_url(DEFAULT_SYNC_URL).unwrap(),
            DEFAULT_SYNC_URL
        );
        assert_eq!(
            normalize_server_url("https://sync.lumenfin.app///").unwrap(),
            "https://sync.lumenfin.app"
        );
        assert_eq!(
            normalize_server_url("  http://127.0.0.1:8787/ ").unwrap(),
            "http://127.0.0.1:8787"
        );
        assert_eq!(
            normalize_server_url("http://localhost:8787").unwrap(),
            "http://localhost:8787"
        );
        assert!(normalize_server_url("").is_err());
        assert!(normalize_server_url("http://sync.lumenfin.app").is_err());
        assert!(normalize_server_url("ftp://sync.lumenfin.app").is_err());
        assert!(normalize_server_url("https://user:pass@sync.lumenfin.app").is_err());
    }

    #[test]
    fn exact_position_roundtrip_preserves_29m30s_and_unwatched_flag() {
        let entry = Entry {
            meta: Meta {
                id: "tt1234567".into(),
                kind: "series".into(),
                name: "Test Show".into(),
                poster: Some("https://img.example/poster.jpg".into()),
                ..Default::default()
            },
            video_id: "tt1234567:1:3".into(),
            position: 1770.0,
            duration: 1800.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 1_700_000_000_000,
        };

        let record = entry_to_record(&entry);
        assert_eq!(record.position_ms, 1_770_000);
        assert_eq!(record.duration_ms, 1_800_000);
        assert!(!record.watched);
        assert_eq!(record.updated_at_ms, 1_700_000_000_000);

        let mut data = Data::default();
        let summary = merge_remote(&mut data, vec![record], vec![], vec![], vec![], vec![]);
        assert_eq!(summary.progress_updated, 1);
        assert_eq!(data.history.len(), 1);
        let merged = &data.history[0];
        assert_eq!(merged.video_id, "tt1234567:1:3");
        assert_eq!(merged.position, 1770.0);
        assert_eq!(merged.duration, 1800.0);
        assert!(!merged.watched);
        assert_eq!(merged.updated_at, 1_700_000_000_000);
    }

    #[test]
    fn lww_merge_preserves_last_stream_and_rich_meta_and_blocks_older_remote() {
        let saved_stream = SavedStream {
            url: Url::parse("https://cdn.example/stream.mkv").unwrap(),
            name: "1080p".into(),
            description: "Show.S01E01.mkv".into(),
            label: "1080p\nShow.S01E01.mkv".into(),
            binge_group: Some("group-a".into()),
            headers: BTreeMap::new(),
            provider_url: None,
        };
        let mut data = Data::default();
        data.history.push(Entry {
            meta: Meta {
                id: "tt555".into(),
                kind: "series".into(),
                name: "Rich Show".into(),
                description: Some("Full synopsis".into()),
                background: Some("https://img.example/bg.jpg".into()),
                videos: vec![Video {
                    id: "tt555:1:1".into(),
                    title: "Pilot".into(),
                    season: 1,
                    episode: 1,
                    ..Default::default()
                }],
                ..Default::default()
            },
            video_id: "tt555:1:1".into(),
            position: 600.0,
            duration: 1800.0,
            watched: false,
            times_watched: 0,
            last_stream: Some(saved_stream.clone()),
            updated_at: 2_000,
        });

        let older_remote = ProgressRecord {
            kind: "series".into(),
            meta_id: "tt555".into(),
            video_id: "tt555:1:1".into(),
            title: "Rich Show".into(),
            poster: None,
            position_ms: 100_000,
            duration_ms: 1_800_000,
            watched: true,
            times_watched: 1,
            updated_at_ms: 1_500,
            removed: false,
        };
        let summary = merge_remote(
            &mut data,
            vec![older_remote],
            vec![],
            vec![],
            vec![],
            vec![],
        );
        assert_eq!(summary.progress_updated, 0);
        assert_eq!(data.history[0].position, 600.0);
        assert!(!data.history[0].watched);

        let newer_remote = ProgressRecord {
            kind: "series".into(),
            meta_id: "tt555".into(),
            video_id: "tt555:1:1".into(),
            title: "Rich Show".into(),
            poster: Some("https://img.example/poster.jpg".into()),
            position_ms: 1_770_000,
            duration_ms: 1_800_000,
            watched: false,
            times_watched: 0,
            updated_at_ms: 3_000,
            removed: false,
        };
        let summary = merge_remote(
            &mut data,
            vec![newer_remote],
            vec![],
            vec![],
            vec![],
            vec![],
        );
        assert_eq!(summary.progress_updated, 1);
        let updated = &data.history[0];
        assert_eq!(updated.position, 1770.0);
        assert!(!updated.watched);
        assert_eq!(updated.updated_at, 3_000);
        assert_eq!(updated.last_stream.as_ref(), Some(&saved_stream));
        assert_eq!(updated.meta.description.as_deref(), Some("Full synopsis"));
        assert_eq!(updated.meta.videos.len(), 1);
        assert_eq!(
            updated.meta.poster.as_deref(),
            Some("https://img.example/poster.jpg")
        );
    }

    #[test]
    fn merge_sorts_history_descending_and_handles_tombstones() {
        let mut data = Data::default();
        let records = vec![
            ProgressRecord {
                kind: "movie".into(),
                meta_id: "tt1".into(),
                video_id: "tt1".into(),
                title: "Older".into(),
                poster: None,
                position_ms: 50_000,
                duration_ms: 100_000,
                watched: false,
                times_watched: 0,
                updated_at_ms: 1_000,
                removed: false,
            },
            ProgressRecord {
                kind: "movie".into(),
                meta_id: "tt2".into(),
                video_id: "tt2".into(),
                title: "Newest".into(),
                poster: None,
                position_ms: 20_000,
                duration_ms: 100_000,
                watched: false,
                times_watched: 0,
                updated_at_ms: 5_000,
                removed: false,
            },
        ];
        let list_items = vec![ListItemRecord {
            list_id: LIST_WATCH_LATER.into(),
            kind: "movie".into(),
            meta_id: "tt1".into(),
            title: "Older".into(),
            poster: Some("https://img.example/1.jpg".into()),
            removed: false,
            updated_at_ms: 1_000,
        }];
        let first = merge_remote(&mut data, records, vec![], vec![], list_items, vec![]);
        assert_eq!(first.progress_updated, 2);
        assert_eq!(first.list_items_added, 1);
        assert_eq!(data.history[0].video_id, "tt2");
        assert_eq!(data.history[1].video_id, "tt1");
        assert!(data.is_in_watch_later("movie", "tt1"));

        let remove_prog = vec![ProgressRecord {
            kind: "movie".into(),
            meta_id: "tt1".into(),
            video_id: "tt1".into(),
            title: String::new(),
            poster: None,
            position_ms: 0,
            duration_ms: 0,
            watched: false,
            times_watched: 0,
            updated_at_ms: 6_000,
            removed: true,
        }];
        let remove_item = vec![ListItemRecord {
            list_id: LIST_WATCH_LATER.into(),
            kind: "movie".into(),
            meta_id: "tt1".into(),
            title: String::new(),
            poster: None,
            removed: true,
            updated_at_ms: 6_000,
        }];
        let second = merge_remote(&mut data, remove_prog, vec![], vec![], remove_item, vec![]);
        assert_eq!(second.progress_removed, 1);
        assert_eq!(second.list_items_removed, 1);
        assert_eq!(data.history.len(), 1);
        assert_eq!(data.history[0].video_id, "tt2");
        assert!(!data.is_in_watch_later("movie", "tt1"));
        assert!(data.saved_meta("movie", "tt1").is_none());

        let payload = build_push_payload(&data);
        assert_eq!(payload.progress.len(), 1);
        assert_eq!(payload.progress[0].video_id, "tt2");
        assert!(payload.library.is_empty());
        assert_eq!(payload.list_items.len(), 1);
        assert!(payload.list_items[0].removed);
        assert_eq!(payload.list_items[0].updated_at_ms, 6_000);
    }

    #[test]
    fn http_register_login_push_progress_pull_and_errors() {
        let (url, handle) = spawn_mock_server(
            "POST",
            "/v1/auth/register",
            "201 Created",
            r#"{"account":{"id":"acc_1","email":"user@example.com","created_at_ms":1000},"token":"tok_abc","expires_at_ms":999999}"#,
        );
        let account = register(&url, " User@Example.com ", "supersecret", "supersecret").unwrap();
        let (_, _, body) = handle.join().unwrap();
        assert!(body.contains(r#""email":"user@example.com""#));
        assert_eq!(account.account_id, "acc_1");
        assert_eq!(account.token, "tok_abc");

        let (url, handle) = spawn_mock_server(
            "POST",
            "/v1/auth/login",
            "200 OK",
            r#"{"account":{"id":"acc_1","email":"user@example.com","created_at_ms":1000},"token":"tok_login","expires_at_ms":999999}"#,
        );
        let logged_in = login(&url, "user@example.com", "supersecret").unwrap();
        handle.join().unwrap();
        assert_eq!(logged_in.token, "tok_login");

        let (url, handle) = spawn_mock_server(
            "PUT",
            "/v1/sync/progress",
            "200 OK",
            r#"{"cursor":42,"applied":true,"record":{"kind":"series","meta_id":"tt999","video_id":"tt999:2:5","title":"Show","poster":null,"position_ms":1770000,"duration_ms":1800000,"watched":false,"times_watched":0,"updated_at_ms":9000,"removed":false}}"#,
        );
        let acc = SyncAccount {
            server_url: url,
            ..logged_in
        };
        let rec = ProgressRecord {
            kind: "series".into(),
            meta_id: "tt999".into(),
            video_id: "tt999:2:5".into(),
            title: "Show".into(),
            poster: None,
            position_ms: 1_770_000,
            duration_ms: 1_800_000,
            watched: false,
            times_watched: 0,
            updated_at_ms: 9_000,
            removed: false,
        };
        let put_res = push_progress(&acc, &rec).unwrap();
        let (_, auth, body) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_login");
        assert!(body.contains(r#""position_ms":1770000"#));
        assert!(put_res.applied);
        assert_eq!(put_res.cursor, 42);
        assert_eq!(put_res.record.as_ref(), Some(&rec));

        let (url, handle) = spawn_mock_server(
            "GET",
            "/v1/sync/pull?since=42",
            "200 OK",
            r#"{"cursor":43,"progress":[{"kind":"series","meta_id":"tt999","video_id":"tt999:2:5","title":"Show","poster":null,"position_ms":1770000,"duration_ms":1800000,"watched":false,"times_watched":0,"updated_at_ms":9000,"removed":false}],"library":[]}"#,
        );
        let pull_acc = SyncAccount {
            server_url: url,
            ..acc.clone()
        };
        let pulled = pull_since(&pull_acc, 42).unwrap();
        let (_, auth, _) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_login");
        assert_eq!(pulled.cursor, 43);
        assert_eq!(pulled.progress.len(), 1);
        assert_eq!(pulled.progress[0].position_ms, 1_770_000);
        assert!(!pulled.progress[0].watched);

        let (url, handle) = spawn_mock_server(
            "POST",
            "/v1/sync/push",
            "200 OK",
            r#"{"cursor":44,"applied_progress":1,"applied_library":1,"applied_lists":1,"applied_list_items":1,"applied_release_notifications":1}"#,
        );
        let batch_acc = SyncAccount {
            server_url: url,
            ..acc.clone()
        };
        let lib_rec = LibraryRecord {
            kind: "series".into(),
            meta_id: "tt999".into(),
            title: "Show".into(),
            poster: None,
            removed: false,
            updated_at_ms: 9_000,
        };
        let list_rec = ListRecord {
            id: "list_abc".into(),
            name: "Sci-Fi".into(),
            position: 0,
            removed: false,
            updated_at_ms: 9_000,
        };
        let item_rec = ListItemRecord {
            list_id: "list_abc".into(),
            kind: "series".into(),
            meta_id: "tt999".into(),
            title: "Show".into(),
            poster: None,
            removed: false,
            updated_at_ms: 9_000,
        };
        let release_rec = ReleaseNotificationRecord {
            kind: "movie".into(),
            meta_id: "tt_release".into(),
            title: "Upcoming".into(),
            poster: Some("https://img.example/upcoming.jpg".into()),
            removed: false,
            updated_at_ms: 9_100,
        };
        let batch_res = push_batch(
            &batch_acc,
            &[rec],
            &[lib_rec],
            &[list_rec],
            &[item_rec],
            &[release_rec],
        )
        .unwrap();
        let (_, auth, body) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_login");
        assert!(body.contains(r#""progress""#));
        assert!(body.contains(r#""library""#));
        assert!(body.contains(r#""lists""#));
        assert!(body.contains(r#""list_items""#));
        assert!(body.contains(r#""release_notifications""#));
        assert_eq!(batch_res.applied_progress, 1);
        assert_eq!(batch_res.applied_library, 1);
        assert_eq!(batch_res.applied_lists, 1);
        assert_eq!(batch_res.applied_list_items, 1);
        assert_eq!(batch_res.applied_release_notifications, 1);
        assert_eq!(batch_res.cursor, 44);

        let (url, handle) =
            spawn_mock_server("POST", "/v1/auth/logout", "200 OK", r#"{"ok":true}"#);
        let logout_acc = SyncAccount {
            server_url: url,
            ..acc
        };
        logout(&logout_acc).unwrap();
        let (_, auth, _) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_login");

        let (url, handle) = spawn_mock_server(
            "POST",
            "/v1/auth/login",
            "401 Unauthorized",
            r#"{"error":"Invalid\r\n  email or password"}"#,
        );
        let err = login(&url, "user@example.com", "wrongpass").unwrap_err();
        handle.join().unwrap();
        assert_eq!(err, "Invalid email or password");

        let (url, handle) = spawn_mock_server(
            "POST",
            "/v1/auth/login",
            "502 Bad Gateway",
            r#"{"error":"<html>502 Bad Gateway</html>"}"#,
        );
        let err = login(&url, "user@example.com", "wrongpass").unwrap_err();
        handle.join().unwrap();
        assert_eq!(err, FAILURE);
    }

    #[test]
    fn http_account_management_endpoints_and_validation() {
        let base_account = |server_url: String| SyncAccount {
            server_url,
            account_id: "acc_1".into(),
            email: "user@example.com".into(),
            token: "tok_active".into(),
            cursor: 10,
            last_synced_at_ms: 1_000,
        };

        let offline = base_account("http://127.0.0.1:9".into());
        assert!(change_password(&offline, "", "newpass123", "newpass123", true).is_err());
        assert!(change_password(&offline, "oldpass123", "short", "short", true).is_err());
        let too_long = "x".repeat(129);
        assert!(change_password(&offline, "oldpass123", &too_long, &too_long, true).is_err());
        assert!(change_password(&offline, "oldpass123", "newpass123", "otherpass", true).is_err());
        assert!(
            change_password(&offline, "samepass12", "samepass12", "samepass12", false).is_err()
        );
        assert!(revoke_session(&offline, "short").is_err());
        assert!(revoke_session(&offline, "zzzzzzzzzzzzzzzzzzzzzzzz").is_err());
        assert!(revoke_session(&offline, "../123456789012345678901").is_err());
        assert!(delete_account(&offline, "").is_err());
        assert!(delete_account(&offline, &too_long).is_err());

        let (url, handle) = spawn_mock_server(
            "POST",
            "/v1/auth/password",
            "200 OK",
            r#"{"ok":true,"revoked_sessions":2}"#,
        );
        let res = change_password(
            &base_account(url),
            "oldpass123",
            "newpass456",
            "newpass456",
            true,
        )
        .unwrap();
        let (_, auth, body) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_active");
        assert!(body.contains(r#""current_password":"oldpass123""#));
        assert!(body.contains(r#""new_password":"newpass456""#));
        assert!(body.contains(r#""confirm_password":"newpass456""#));
        assert!(body.contains(r#""revoke_other_sessions":true"#));
        assert_eq!(
            res,
            ChangePasswordResponse {
                ok: true,
                revoked_sessions: 2,
            }
        );

        let (url, handle) = spawn_mock_server(
            "POST",
            "/v1/auth/password",
            "401 Unauthorized",
            r#"{"error":"Current password is incorrect"}"#,
        );
        let err = change_password(
            &base_account(url),
            "wrongpass1",
            "newpass456",
            "newpass456",
            false,
        )
        .unwrap_err();
        handle.join().unwrap();
        assert_eq!(err, "Current password is incorrect");

        let (url, handle) = spawn_mock_server(
            "GET",
            "/v1/auth/sessions",
            "200 OK",
            r#"{"sessions":[{"id":"0123456789abcdef01234567","created_at_ms":1000,"expires_at_ms":9000,"current":true},{"id":"fedcba9876543210fedcba98","created_at_ms":500,"expires_at_ms":8500,"current":false}]}"#,
        );
        let sessions = list_sessions(&base_account(url)).unwrap();
        let (_, auth, _) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_active");
        assert_eq!(sessions.len(), 2);
        assert!(sessions[0].current);
        assert_eq!(sessions[0].id, "0123456789abcdef01234567");
        assert!(!sessions[1].current);

        let (url, handle) = spawn_mock_server(
            "DELETE",
            "/v1/auth/sessions",
            "200 OK",
            r#"{"ok":true,"revoked_sessions":3}"#,
        );
        let revoked_all = revoke_other_sessions(&base_account(url)).unwrap();
        let (_, auth, _) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_active");
        assert_eq!(
            revoked_all,
            RevokeSessionsResponse {
                ok: true,
                revoked_sessions: 3,
            }
        );

        let (url, handle) = spawn_mock_server(
            "DELETE",
            "/v1/auth/sessions/0123456789abcdef01234567",
            "200 OK",
            r#"{"ok":true,"revoked_current":false}"#,
        );
        let revoked_one = revoke_session(&base_account(url), "0123456789ABCDEF01234567").unwrap();
        let (_, auth, _) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_active");
        assert_eq!(
            revoked_one,
            RevokeSessionResponse {
                ok: true,
                revoked_current: false,
            }
        );

        let (url, handle) = spawn_mock_server(
            "DELETE",
            "/v1/auth/sessions/fedcba9876543210fedcba98",
            "404 Not Found",
            r#"{"error":"Session not found"}"#,
        );
        let err = revoke_session(&base_account(url), "fedcba9876543210fedcba98").unwrap_err();
        handle.join().unwrap();
        assert_eq!(err, "Session not found");

        let (url, handle) = spawn_mock_server(
            "POST",
            "/v1/sync/history/clear",
            "200 OK",
            r#"{"ok":true,"cleared":14,"cursor":88}"#,
        );
        let cleared = clear_cloud_history(&base_account(url)).unwrap();
        let (_, auth, _) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_active");
        assert_eq!(
            cleared,
            ClearHistoryResponse {
                ok: true,
                cleared: 14,
                cursor: 88,
            }
        );

        let (url, handle) = spawn_mock_server(
            "GET",
            "/v1/account/export",
            "200 OK",
            r#"{"exported_at_ms":1700000005000,"account":{"id":"acc_1","email":"user@example.com","created_at_ms":1600000000000},"cursor":88,"active_sessions":2,"progress":[{"kind":"movie","meta_id":"tt1","video_id":"tt1","title":"Film","poster":null,"position_ms":1000,"duration_ms":2000,"watched":false,"times_watched":0,"updated_at_ms":5000,"removed":false}],"library":[{"kind":"movie","meta_id":"tt1","title":"Film","poster":null,"removed":false,"updated_at_ms":5000}]}"#,
        );
        let exported = export_cloud_account(&base_account(url)).unwrap();
        let (_, auth, _) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_active");
        assert_eq!(exported.exported_at_ms, 1_700_000_005_000);
        assert_eq!(exported.account.id, "acc_1");
        assert_eq!(exported.cursor, 88);
        assert_eq!(exported.active_sessions, 2);
        assert_eq!(exported.progress.len(), 1);
        assert_eq!(exported.library.len(), 1);

        let (url, handle) = spawn_mock_server("DELETE", "/v1/account", "200 OK", r#"{"ok":true}"#);
        delete_account(&base_account(url), "supersecret").unwrap();
        let (_, auth, body) = handle.join().unwrap();
        assert_eq!(auth, "Bearer tok_active");
        assert_eq!(body, r#"{"password":"supersecret"}"#);

        let (url, handle) = spawn_mock_server(
            "DELETE",
            "/v1/account",
            "401 Unauthorized",
            r#"{"error":"Invalid password"}"#,
        );
        let err = delete_account(&base_account(url), "wrongpass").unwrap_err();
        handle.join().unwrap();
        assert_eq!(err, "Invalid password");
    }

    #[test]
    fn lists_and_list_items_lww_roundtrip_and_legacy_library_fallback() {
        let mut device_a = Data::default();
        let sci_fi = device_a.create_custom_list("Sci-Fi", 1_000).unwrap();
        let rich_movie = Meta {
            id: "tt_dune".into(),
            kind: "movie".into(),
            name: "Dune".into(),
            poster: Some("https://img.example/dune.jpg".into()),
            description: Some("Desert planet".into()),
            ..Default::default()
        };
        assert!(device_a.add_to_list(&sci_fi.id, rich_movie, 1_100));
        assert!(device_a.add_to_list(
            LIST_FOLLOWING,
            Meta {
                id: "tt_andor".into(),
                kind: "series".into(),
                name: "Andor".into(),
                ..Default::default()
            },
            1_200,
        ));
        device_a.add_local_file(Meta {
            id: "file:///tmp/local.mkv".into(),
            kind: "local".into(),
            name: "local.mkv".into(),
            local: Some(std::path::PathBuf::from("/tmp/local.mkv")),
            ..Default::default()
        });

        let payload_a = build_push_payload(&device_a);
        assert!(payload_a.library.is_empty());
        assert_eq!(payload_a.lists.len(), 1);
        assert_eq!(payload_a.lists[0].name, "Sci-Fi");
        assert_eq!(payload_a.list_items.len(), 2);

        let mut device_b = Data::default();
        device_b.upsert_saved_meta(Meta {
            id: "tt_dune".into(),
            kind: "movie".into(),
            name: "Dune".into(),
            poster: Some("https://img.example/local-hd.jpg".into()),
            description: Some("Local full description".into()),
            ..Default::default()
        });
        let pull_summary = merge_remote(
            &mut device_b,
            payload_a.progress,
            payload_a.library,
            payload_a.lists,
            payload_a.list_items,
            payload_a.release_notifications,
        );
        assert_eq!(pull_summary.lists_updated, 1);
        assert_eq!(pull_summary.list_items_added, 2);
        assert!(device_b.is_in_list(&sci_fi.id, "movie", "tt_dune"));
        assert!(device_b.is_following("series", "tt_andor"));
        assert_eq!(
            device_b
                .saved_meta("movie", "tt_dune")
                .and_then(|m| m.description.as_deref()),
            Some("Local full description")
        );
        assert_eq!(
            device_b
                .saved_meta("movie", "tt_dune")
                .and_then(|m| m.poster.as_deref()),
            Some("https://img.example/local-hd.jpg")
        );

        let stale = merge_remote(
            &mut device_b,
            vec![],
            vec![],
            vec![ListRecord {
                id: sci_fi.id.clone(),
                name: "Stale Name".into(),
                position: 0,
                removed: false,
                updated_at_ms: 900,
            }],
            vec![ListItemRecord {
                list_id: sci_fi.id.clone(),
                kind: "movie".into(),
                meta_id: "tt_dune".into(),
                title: String::new(),
                poster: None,
                removed: true,
                updated_at_ms: 1_000,
            }],
            vec![],
        );
        assert_eq!(stale.lists_updated, 0);
        assert_eq!(stale.list_items_removed, 0);
        assert_eq!(device_b.custom_list_by_id(&sci_fi.id).unwrap().name, "Sci-Fi");
        assert!(device_b.is_in_list(&sci_fi.id, "movie", "tt_dune"));

        assert!(device_a.delete_custom_list(&sci_fi.id, 3_000));
        let payload_delete = build_push_payload(&device_a);
        let delete_summary = merge_remote(
            &mut device_b,
            vec![],
            vec![],
            payload_delete.lists,
            payload_delete.list_items,
            vec![],
        );
        assert_eq!(delete_summary.lists_updated, 1);
        assert!(device_b.custom_list_by_id(&sci_fi.id).is_none());
        assert!(!device_b.is_in_list(&sci_fi.id, "movie", "tt_dune"));
        assert!(device_b.saved_meta("movie", "tt_dune").is_none());

        let mut fresh = Data::default();
        let legacy_summary = merge_remote(
            &mut fresh,
            vec![ProgressRecord {
                kind: "series".into(),
                meta_id: "tt_legacy_show".into(),
                video_id: "tt_legacy_show:1:1".into(),
                title: "Legacy Show".into(),
                poster: None,
                position_ms: 300_000,
                duration_ms: 1_800_000,
                watched: false,
                times_watched: 0,
                updated_at_ms: 2_000,
                removed: false,
            }],
            vec![
                LibraryRecord {
                    kind: "series".into(),
                    meta_id: "tt_legacy_show".into(),
                    title: "Legacy Show".into(),
                    poster: None,
                    removed: false,
                    updated_at_ms: 1_500,
                },
                LibraryRecord {
                    kind: "movie".into(),
                    meta_id: "tt_legacy_movie".into(),
                    title: "Legacy Movie".into(),
                    poster: Some("https://img.example/legacy.jpg".into()),
                    removed: false,
                    updated_at_ms: 1_600,
                },
                LibraryRecord {
                    kind: "movie".into(),
                    meta_id: "tt_removed_legacy".into(),
                    title: String::new(),
                    poster: None,
                    removed: true,
                    updated_at_ms: 1_700,
                },
            ],
            vec![],
            vec![],
            vec![],
        );
        assert_eq!(legacy_summary.list_items_added, 2);
        assert!(fresh.is_following("series", "tt_legacy_show"));
        assert!(fresh.is_in_watch_later("movie", "tt_legacy_movie"));
        assert!(!fresh.is_in_watch_later("movie", "tt_removed_legacy"));

        let mut fresh_watched = Data::default();
        let summary_watched = merge_remote(
            &mut fresh_watched,
            vec![
                ProgressRecord {
                    kind: "movie".into(),
                    meta_id: "tt_done_movie".into(),
                    video_id: "tt_done_movie".into(),
                    title: "Done Movie".into(),
                    poster: None,
                    position_ms: 5_000,
                    duration_ms: 5_000,
                    watched: true,
                    times_watched: 1,
                    updated_at_ms: 2_000,
                    removed: false,
                },
                ProgressRecord {
                    kind: "anime".into(),
                    meta_id: "kitsu:99".into(),
                    video_id: "kitsu:99:1".into(),
                    title: "Legacy Anime".into(),
                    poster: None,
                    position_ms: 60_000,
                    duration_ms: 1_400_000,
                    watched: false,
                    times_watched: 0,
                    updated_at_ms: 2_100,
                    removed: false,
                },
            ],
            vec![
                LibraryRecord {
                    kind: "movie".into(),
                    meta_id: "tt_done_movie".into(),
                    title: "Done Movie".into(),
                    poster: None,
                    removed: false,
                    updated_at_ms: 2_200,
                },
                LibraryRecord {
                    kind: "anime".into(),
                    meta_id: "kitsu:99".into(),
                    title: "Legacy Anime".into(),
                    poster: None,
                    removed: false,
                    updated_at_ms: 2_300,
                },
            ],
            vec![],
            vec![],
            vec![],
        );
        assert_eq!(summary_watched.list_items_added, 2);
        assert!(fresh_watched.is_in_favorites("movie", "tt_done_movie"));
        assert!(!fresh_watched.is_in_watch_later("movie", "tt_done_movie"));
        assert!(fresh_watched.is_following("anime", "kitsu:99"));
    }

    #[test]
    fn push_batch_chunks_large_payloads_lists_first() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut seen = Vec::new();
            for chunk_idx in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = vec![0u8; 65536];
                let mut total = 0usize;
                loop {
                    let n = stream.read(&mut buf[total..]).unwrap();
                    if n == 0 {
                        break;
                    }
                    total += n;
                    let text = String::from_utf8_lossy(&buf[..total]);
                    if let Some(sep) = text.find("\r\n\r\n") {
                        let headers = &text[..sep];
                        let content_len = headers
                            .lines()
                            .find_map(|line| {
                                let (k, v) = line.split_once(':')?;
                                k.eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if total >= sep + 4 + content_len {
                            let body_slice = &buf[sep + 4..sep + 4 + content_len];
                            let parsed: Value = serde_json::from_slice(body_slice).unwrap();
                            let p = parsed["progress"].as_array().unwrap().len();
                            let lib = parsed["library"].as_array().unwrap().len();
                            let l = parsed["lists"].as_array().unwrap().len();
                            let li = parsed["list_items"].as_array().unwrap().len();
                            let rn = parsed["release_notifications"].as_array().unwrap().len();
                            seen.push((l, li, rn, lib, p));
                            let resp_body = serde_json::to_string(&json!({
                                "cursor": (chunk_idx + 1) * 10,
                                "applied_progress": p,
                                "applied_library": lib,
                                "applied_lists": l,
                                "applied_list_items": li,
                                "applied_release_notifications": rn,
                            }))
                            .unwrap();
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                resp_body.len(),
                                resp_body
                            );
                            stream.write_all(resp.as_bytes()).unwrap();
                            break;
                        }
                    }
                }
            }
            seen
        });

        let account = SyncAccount {
            server_url: format!("http://{addr}"),
            account_id: "acc_chunk".into(),
            email: "chunk@example.com".into(),
            token: "tok_chunk".into(),
            cursor: 1,
            last_synced_at_ms: 0,
        };
        let progress: Vec<ProgressRecord> = (0..25)
            .map(|i| ProgressRecord {
                kind: "series".into(),
                meta_id: "tt1".into(),
                video_id: format!("tt1:1:{}", i + 1),
                title: format!("Ep {}", i + 1),
                poster: None,
                position_ms: 1_000,
                duration_ms: 2_000,
                watched: true,
                times_watched: 1,
                updated_at_ms: 1_000 + i as i64,
                removed: false,
            })
            .collect();
        let lists = vec![ListRecord {
            id: "list_a".into(),
            name: "Sci-Fi".into(),
            position: 0,
            removed: false,
            updated_at_ms: 5_000,
        }];
        let list_items: Vec<ListItemRecord> = (0..3)
            .map(|i| ListItemRecord {
                list_id: LIST_WATCH_LATER.into(),
                kind: "movie".into(),
                meta_id: format!("tt_wl_{i}"),
                title: format!("Movie {i}"),
                poster: None,
                removed: false,
                updated_at_ms: 6_000 + i as i64,
            })
            .collect();

        let release_notifications: Vec<ReleaseNotificationRecord> = (0..2)
            .map(|i| ReleaseNotificationRecord {
                kind: "movie".into(),
                meta_id: format!("tt_rel_{i}"),
                title: format!("Release {i}"),
                poster: None,
                removed: false,
                updated_at_ms: 7_000 + i as i64,
            })
            .collect();

        let resp = push_batch(
            &account,
            &progress,
            &[],
            &lists,
            &list_items,
            &release_notifications,
        )
        .unwrap();
        let seen = handle.join().unwrap();
        assert_eq!(resp.cursor, 20);
        assert_eq!(resp.applied_progress, 25);
        assert_eq!(resp.applied_lists, 1);
        assert_eq!(resp.applied_list_items, 3);
        assert_eq!(resp.applied_release_notifications, 2);
        assert_eq!(seen, vec![(1, 3, 2, 0, 14), (0, 0, 0, 0, 11)]);
    }

    #[test]
    fn release_notifications_payload_and_lww_merge_roundtrip() {
        let mut device_a = Data::default();
        device_a.upsert_saved_meta(Meta {
            id: "tt_active".into(),
            kind: "movie".into(),
            name: "Active Movie".into(),
            poster: Some("https://img.example/active.jpg".into()),
            ..Default::default()
        });
        assert!(device_a.toggle_release_notifications_at("movie", "tt_active", 2_000));

        assert!(device_a.toggle_release_notifications_at("movie", "tt_tombstone", 2_100));
        assert!(!device_a.toggle_release_notifications_at("movie", "tt_tombstone", 2_200));

        device_a.history.push(Entry {
            meta: Meta {
                id: "tt_legacy".into(),
                kind: "movie".into(),
                name: "Legacy From History".into(),
                poster: Some("https://img.example/legacy.jpg".into()),
                ..Default::default()
            },
            video_id: "tt_legacy".into(),
            position: 0.0,
            duration: 0.0,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 1_000,
        });
        device_a
            .release_notifications
            .insert(library_key("movie", "tt_legacy"));
        device_a
            .release_notifications
            .insert(library_key("local", "file:///tmp/skip.mkv"));

        let payload = build_push_payload(&device_a);
        assert!(!payload.is_empty());
        assert_eq!(payload.release_notifications.len(), 3);
        let active_rec = payload
            .release_notifications
            .iter()
            .find(|r| r.meta_id == "tt_active")
            .unwrap();
        assert_eq!(active_rec.title, "Active Movie");
        assert_eq!(
            active_rec.poster.as_deref(),
            Some("https://img.example/active.jpg")
        );
        assert!(!active_rec.removed);
        assert_eq!(active_rec.updated_at_ms, 2_000);

        let tombstone_rec = payload
            .release_notifications
            .iter()
            .find(|r| r.meta_id == "tt_tombstone")
            .unwrap();
        assert!(tombstone_rec.removed);
        assert!(tombstone_rec.title.is_empty());
        assert!(tombstone_rec.poster.is_none());
        assert_eq!(tombstone_rec.updated_at_ms, 2_200);

        let legacy_rec = payload
            .release_notifications
            .iter()
            .find(|r| r.meta_id == "tt_legacy")
            .unwrap();
        assert_eq!(legacy_rec.title, "Legacy From History");
        assert_eq!(
            legacy_rec.poster.as_deref(),
            Some("https://img.example/legacy.jpg")
        );
        assert!(!legacy_rec.removed);
        assert_eq!(legacy_rec.updated_at_ms, 0);

        let mut only_release = PushPayload::default();
        assert!(only_release.is_empty());
        only_release.release_notifications.push(active_rec.clone());
        assert!(!only_release.is_empty());

        let mut device_b = Data::default();
        device_b
            .release_notifications
            .insert(library_key("movie", "tt_legacy"));
        device_b
            .notified_releases
            .insert(library_key("movie", "tt_legacy"));

        let summary = merge_remote(
            &mut device_b,
            vec![],
            vec![],
            vec![],
            vec![],
            payload.release_notifications.clone(),
        );
        assert_eq!(summary.release_notifications_added, 1);
        assert_eq!(summary.release_notifications_removed, 0);
        assert!(device_b.release_notifications_enabled("movie", "tt_active"));
        assert!(!device_b.release_notifications_enabled("movie", "tt_tombstone"));
        assert!(device_b.release_notifications_enabled("movie", "tt_legacy"));
        assert!(device_b.release_notified("movie", "tt_legacy"));
        assert_eq!(
            device_b
                .release_notification_metas()
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["tt_active", "tt_legacy"]
        );

        let stale_disable = merge_remote(
            &mut device_b,
            vec![],
            vec![],
            vec![],
            vec![],
            vec![ReleaseNotificationRecord {
                kind: "movie".into(),
                meta_id: "tt_active".into(),
                title: String::new(),
                poster: None,
                removed: true,
                updated_at_ms: 2_000,
            }],
        );
        assert_eq!(stale_disable.release_notifications_removed, 0);
        assert!(device_b.release_notifications_enabled("movie", "tt_active"));

        device_b
            .notified_releases
            .insert(library_key("movie", "tt_active"));
        let re_enable = merge_remote(
            &mut device_b,
            vec![],
            vec![],
            vec![],
            vec![],
            vec![ReleaseNotificationRecord {
                kind: "movie".into(),
                meta_id: "tt_active".into(),
                title: "Active Movie".into(),
                poster: Some("https://img.example/active.jpg".into()),
                removed: false,
                updated_at_ms: 3_000,
            }],
        );
        assert_eq!(re_enable.release_notifications_added, 0);
        assert_eq!(re_enable.release_notifications_rearmed, 1);
        assert!(!device_b.release_notified("movie", "tt_active"));
        assert_eq!(
            device_b
                .release_notification_states
                .get(&library_key("movie", "tt_active"))
                .unwrap()
                .updated_at_ms,
            3_000
        );

        let disable = merge_remote(
            &mut device_b,
            vec![],
            vec![],
            vec![],
            vec![],
            vec![ReleaseNotificationRecord {
                kind: "movie".into(),
                meta_id: "tt_active".into(),
                title: String::new(),
                poster: None,
                removed: true,
                updated_at_ms: 4_000,
            }],
        );
        assert_eq!(disable.release_notifications_removed, 1);
        assert!(!device_b.release_notifications_enabled("movie", "tt_active"));
        assert!(device_b.saved_meta("movie", "tt_active").is_none());
    }
}
