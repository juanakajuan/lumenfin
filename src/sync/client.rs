use super::types::{
    AuthResponse, ChangePasswordResponse, ClearHistoryResponse, CloudAccountExport, LibraryRecord,
    ListItemRecord, ListRecord, ProgressPutResponse, ProgressRecord, RatingRecord,
    ReleaseNotificationRecord, RevokeSessionResponse, RevokeSessionsResponse, SessionInfo,
    SessionsListResponse, SyncAccount, SyncPullResponse, SyncPushResponse, normalize_email,
    normalize_server_url, validate_password_change, validate_registration,
};
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{sync::OnceLock, time::Duration};
use url::Url;

pub(super) const FAILURE: &str =
    "Sync server did not accept the request. Check your server URL and connection.";
const MAX_SYNC_BYTES: u64 = 16 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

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

fn shared_client(loopback: bool) -> Result<Client, String> {
    static REMOTE: OnceLock<Result<Client, String>> = OnceLock::new();
    static LOOPBACK: OnceLock<Result<Client, String>> = OnceLock::new();
    let slot = if loopback { &LOOPBACK } else { &REMOTE };
    slot.get_or_init(|| {
        crate::http::no_redirect(REQUEST_TIMEOUT, loopback).map_err(|_| FAILURE.to_owned())
    })
    .clone()
}

fn client_for(base_url: &str) -> Result<Client, String> {
    let loopback = Url::parse(base_url).is_ok_and(|u| crate::http::is_loopback_url(&u));
    shared_client(loopback)
}

struct SyncClient {
    client: Client,
    base: String,
    token: Option<String>,
}

impl SyncClient {
    fn unauthenticated(server_url: &str) -> Result<Self, String> {
        let base = normalize_server_url(server_url)?;
        let client = client_for(&base)?;
        Ok(Self {
            client,
            base,
            token: None,
        })
    }

    fn from_account(account: &SyncAccount) -> Result<Self, String> {
        let base = normalize_server_url(&account.server_url)?;
        let token = require_token(account)?.to_owned();
        let client = client_for(&base)?;
        Ok(Self {
            client,
            base,
            token: Some(token),
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn authed(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.token {
            Some(token) => req.header("Authorization", format!("Bearer {token}")),
            None => req,
        }
    }

    fn read_checked_response(req: RequestBuilder) -> Result<Vec<u8>, String> {
        let res = req.send().map_err(|_| FAILURE.to_owned())?;
        let status_ok = res.status().is_success();
        let buf =
            crate::http::read_bounded_bytes(res, MAX_SYNC_BYTES).map_err(|_| FAILURE.to_owned())?;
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
        Ok(buf)
    }

    fn send_json<T: DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, String> {
        let buf = Self::read_checked_response(self.authed(req))?;
        serde_json::from_slice(&buf).map_err(|_| FAILURE.to_owned())
    }

    fn send_empty(&self, req: RequestBuilder) -> Result<(), String> {
        Self::read_checked_response(self.authed(req))?;
        Ok(())
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        self.send_json(self.client.get(self.url(path)))
    }

    fn get_query<T: DeserializeOwned, Q: Serialize + ?Sized>(
        &self,
        path: &str,
        query: &Q,
    ) -> Result<T, String> {
        self.send_json(self.client.get(self.url(path)).query(query))
    }

    fn post_json<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, String> {
        let encoded = serde_json::to_vec(body).map_err(|_| FAILURE.to_owned())?;
        self.send_json(
            self.client
                .post(self.url(path))
                .header("Content-Type", "application/json")
                .body(encoded),
        )
    }

    fn post_no_body<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        self.send_json(self.client.post(self.url(path)))
    }

    fn post_empty(&self, path: &str) -> Result<(), String> {
        self.send_empty(self.client.post(self.url(path)))
    }

    fn put_json<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, String> {
        let encoded = serde_json::to_vec(body).map_err(|_| FAILURE.to_owned())?;
        self.send_json(
            self.client
                .put(self.url(path))
                .header("Content-Type", "application/json")
                .body(encoded),
        )
    }

    fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        self.send_json(self.client.delete(self.url(path)))
    }

    fn delete_json_empty<B: Serialize>(&self, path: &str, body: &B) -> Result<(), String> {
        let encoded = serde_json::to_vec(body).map_err(|_| FAILURE.to_owned())?;
        self.send_empty(
            self.client
                .delete(self.url(path))
                .header("Content-Type", "application/json")
                .body(encoded),
        )
    }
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
    let api = SyncClient::unauthenticated(server_url)?;
    let email = validate_registration(email, password, confirm_password)?;
    let auth: AuthResponse = api.post_json(
        "/v1/auth/register",
        &json!({
            "email": email,
            "password": password,
            "confirm_password": confirm_password,
        }),
    )?;
    if auth.token.trim().is_empty() || auth.account.id.trim().is_empty() {
        return Err(FAILURE.to_owned());
    }
    Ok(SyncAccount {
        server_url: api.base,
        account_id: auth.account.id,
        email: auth.account.email,
        token: auth.token,
        cursor: 0,
        last_synced_at_ms: 0,
        ratings_backfilled: false,
    })
}

pub fn login(server_url: &str, email: &str, password: &str) -> Result<SyncAccount, String> {
    let api = SyncClient::unauthenticated(server_url)?;
    let email = normalize_email(email)?;
    if password.is_empty() {
        return Err("Enter your password.".to_owned());
    }
    let auth: AuthResponse = api.post_json(
        "/v1/auth/login",
        &json!({
            "email": email,
            "password": password,
        }),
    )?;
    if auth.token.trim().is_empty() || auth.account.id.trim().is_empty() {
        return Err(FAILURE.to_owned());
    }
    Ok(SyncAccount {
        server_url: api.base,
        account_id: auth.account.id,
        email: auth.account.email,
        token: auth.token,
        cursor: 0,
        last_synced_at_ms: 0,
        ratings_backfilled: false,
    })
}

pub fn logout(account: &SyncAccount) -> Result<(), String> {
    SyncClient::from_account(account)?.post_empty("/v1/auth/logout")
}

pub fn push_progress(
    account: &SyncAccount,
    record: &ProgressRecord,
) -> Result<ProgressPutResponse, String> {
    SyncClient::from_account(account)?.put_json("/v1/sync/progress", record)
}

const PUSH_BATCH_CHUNK_SIZE: usize = 20;

pub fn push_batch(
    account: &SyncAccount,
    progress: &[ProgressRecord],
    library: &[LibraryRecord],
    lists: &[ListRecord],
    list_items: &[ListItemRecord],
    release_notifications: &[ReleaseNotificationRecord],
    ratings: &[RatingRecord],
) -> Result<SyncPushResponse, String> {
    let api = SyncClient::from_account(account)?;
    let total = progress.len()
        + library.len()
        + lists.len()
        + list_items.len()
        + release_notifications.len()
        + ratings.len();

    if total <= PUSH_BATCH_CHUNK_SIZE {
        return api.post_json(
            "/v1/sync/push",
            &json!({
                "progress": progress,
                "library": library,
                "lists": lists,
                "list_items": list_items,
                "release_notifications": release_notifications,
                "ratings": ratings,
            }),
        );
    }

    let mut list_offset = 0usize;
    let mut list_item_offset = 0usize;
    let mut release_notification_offset = 0usize;
    let mut rating_offset = 0usize;
    let mut library_offset = 0usize;
    let mut progress_offset = 0usize;
    let mut combined = SyncPushResponse::default();

    while list_offset < lists.len()
        || list_item_offset < list_items.len()
        || release_notification_offset < release_notifications.len()
        || rating_offset < ratings.len()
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

        let rating_take = remaining.min(ratings.len() - rating_offset);
        let rating_slice = &ratings[rating_offset..rating_offset + rating_take];
        rating_offset += rating_take;
        remaining -= rating_take;

        let library_take = remaining.min(library.len() - library_offset);
        let library_slice = &library[library_offset..library_offset + library_take];
        library_offset += library_take;
        remaining -= library_take;

        let progress_take = remaining.min(progress.len() - progress_offset);
        let progress_slice = &progress[progress_offset..progress_offset + progress_take];
        progress_offset += progress_take;

        let resp: SyncPushResponse = api.post_json(
            "/v1/sync/push",
            &json!({
                "progress": progress_slice,
                "library": library_slice,
                "lists": list_slice,
                "list_items": list_item_slice,
                "release_notifications": release_slice,
                "ratings": rating_slice,
            }),
        )?;
        combined.cursor = combined.cursor.max(resp.cursor);
        combined.applied_progress += resp.applied_progress;
        combined.applied_library += resp.applied_library;
        combined.applied_lists += resp.applied_lists;
        combined.applied_list_items += resp.applied_list_items;
        combined.applied_release_notifications += resp.applied_release_notifications;
        combined.applied_ratings += resp.applied_ratings;
    }

    Ok(combined)
}

pub fn pull_since(account: &SyncAccount, since: i64) -> Result<SyncPullResponse, String> {
    SyncClient::from_account(account)?.get_query("/v1/sync/pull", &[("since", since.max(0))])
}

pub fn change_password(
    account: &SyncAccount,
    current_password: &str,
    new_password: &str,
    confirm_password: &str,
    revoke_other_sessions: bool,
) -> Result<ChangePasswordResponse, String> {
    let api = SyncClient::from_account(account)?;
    validate_password_change(current_password, new_password, confirm_password)?;
    api.post_json(
        "/v1/auth/password",
        &json!({
            "current_password": current_password,
            "new_password": new_password,
            "confirm_password": confirm_password,
            "revoke_other_sessions": revoke_other_sessions,
        }),
    )
}

pub fn list_sessions(account: &SyncAccount) -> Result<Vec<SessionInfo>, String> {
    let response: SessionsListResponse =
        SyncClient::from_account(account)?.get("/v1/auth/sessions")?;
    Ok(response.sessions)
}

pub fn revoke_other_sessions(account: &SyncAccount) -> Result<RevokeSessionsResponse, String> {
    SyncClient::from_account(account)?.delete("/v1/auth/sessions")
}

pub fn revoke_session(
    account: &SyncAccount,
    session_id: &str,
) -> Result<RevokeSessionResponse, String> {
    let api = SyncClient::from_account(account)?;
    if session_id.len() != 24 || !session_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid session ID.".to_owned());
    }
    let normalized_id = session_id.to_ascii_lowercase();
    api.delete(&format!("/v1/auth/sessions/{normalized_id}"))
}

pub fn clear_cloud_history(account: &SyncAccount) -> Result<ClearHistoryResponse, String> {
    SyncClient::from_account(account)?.post_no_body("/v1/sync/history/clear")
}

pub fn export_cloud_account(account: &SyncAccount) -> Result<CloudAccountExport, String> {
    SyncClient::from_account(account)?.get("/v1/account/export")
}

pub fn delete_account(account: &SyncAccount, password: &str) -> Result<(), String> {
    let api = SyncClient::from_account(account)?;
    if password.is_empty() {
        return Err("Enter your password to confirm account deletion.".to_owned());
    }
    if password.len() > 128 {
        return Err("Password is too long.".to_owned());
    }
    api.delete_json_empty(
        "/v1/account",
        &json!({
            "password": password,
        }),
    )
}
