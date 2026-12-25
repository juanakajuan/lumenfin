use super::types::{
    AuthResponse, ChangePasswordResponse, ClearHistoryResponse, CloudAccountExport, LibraryRecord,
    ListItemRecord, ListRecord, ProgressPutResponse, ProgressRecord, PushAck, PushBatchFailure,
    PushPayload, RatingRecord, ReleaseNotificationRecord, RevokeSessionResponse,
    RevokeSessionsResponse, SessionInfo, SessionsListResponse, SyncAccount, SyncPullResponse,
    SyncPushResponse, normalize_email, normalize_server_url, validate_password_change,
    validate_registration,
};
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;
use std::{borrow::Cow, sync::OnceLock, time::Duration};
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

#[derive(Deserialize)]
#[serde(untagged)]
enum ApiErrorValue {
    Text(String),
    Object {
        #[serde(default)]
        message: Option<String>,
    },
    Other(serde::de::IgnoredAny),
}

impl ApiErrorValue {
    fn into_sanitized(self) -> Option<String> {
        match self {
            Self::Text(raw) => sanitize_api_error(&raw),
            Self::Object { message: Some(raw) } => sanitize_api_error(&raw),
            Self::Object { message: None } | Self::Other(_) => None,
        }
    }
}

#[derive(Deserialize)]
struct ApiErrorEnvelope {
    #[serde(default)]
    error: Option<ApiErrorValue>,
}

fn extract_api_error_from_bytes(buf: &[u8]) -> Option<String> {
    if buf.is_empty() {
        return None;
    }
    serde_json::from_slice::<ApiErrorEnvelope>(buf)
        .ok()
        .and_then(|env| env.error)
        .and_then(ApiErrorValue::into_sanitized)
}

struct TopLevelMapAccess<'a, A> {
    map: A,
    api_error: &'a mut Option<String>,
}

impl<'de, A> serde::de::MapAccess<'de> for TopLevelMapAccess<'_, A>
where
    A: serde::de::MapAccess<'de>,
{
    type Error = A::Error;

    fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
    where
        K: serde::de::DeserializeSeed<'de>,
    {
        while let Some(key) = self.map.next_key::<Cow<'de, str>>()? {
            if key == "error" {
                let err_val = self.map.next_value::<ApiErrorValue>()?;
                if let Some(msg) = err_val.into_sanitized() {
                    *self.api_error = Some(msg);
                    return Err(serde::de::Error::custom("api error"));
                }
                continue;
            }
            return seed
                .deserialize(serde::de::value::StrDeserializer::<Self::Error>::new(&key))
                .map(Some);
        }
        Ok(None)
    }

    fn next_value_seed<V>(&mut self, seed: V) -> Result<V::Value, Self::Error>
    where
        V: serde::de::DeserializeSeed<'de>,
    {
        self.map.next_value_seed(seed)
    }
}

struct TopLevelMapVisitor<'a, V> {
    inner: V,
    api_error: &'a mut Option<String>,
}

impl<'de, V> serde::de::Visitor<'de> for TopLevelMapVisitor<'_, V>
where
    V: serde::de::Visitor<'de>,
{
    type Value = V::Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.expecting(formatter)
    }

    fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        self.inner.visit_map(TopLevelMapAccess {
            map,
            api_error: self.api_error,
        })
    }
}

struct TopLevelErrorCheck<'a, D> {
    inner: D,
    api_error: &'a mut Option<String>,
}

impl<'de, D> serde::Deserializer<'de> for TopLevelErrorCheck<'_, D>
where
    D: serde::Deserializer<'de>,
{
    type Error = D::Error;

    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: serde::de::Visitor<'de>,
    {
        self.inner.deserialize_any(TopLevelMapVisitor {
            inner: visitor,
            api_error: self.api_error,
        })
    }

    fn deserialize_map<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: serde::de::Visitor<'de>,
    {
        self.inner.deserialize_map(TopLevelMapVisitor {
            inner: visitor,
            api_error: self.api_error,
        })
    }

    fn deserialize_struct<V>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: serde::de::Visitor<'de>,
    {
        self.inner.deserialize_struct(
            name,
            fields,
            TopLevelMapVisitor {
                inner: visitor,
                api_error: self.api_error,
            },
        )
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct enum identifier ignored_any
    }
}

fn deserialize_checked_json<T: DeserializeOwned>(buf: &[u8]) -> Result<T, String> {
    let mut de = serde_json::Deserializer::from_slice(buf);
    let mut api_error = None;
    let parsed = T::deserialize(TopLevelErrorCheck {
        inner: &mut de,
        api_error: &mut api_error,
    });
    if let Some(msg) = api_error {
        return Err(msg);
    }
    match parsed {
        Ok(value) => de.end().map(|()| value).map_err(|_| FAILURE.to_owned()),
        Err(_) => Err(extract_api_error_from_bytes(buf).unwrap_or_else(|| FAILURE.to_owned())),
    }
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

    fn read_response_bytes(req: RequestBuilder) -> Result<Vec<u8>, String> {
        let res = req.send().map_err(|_| FAILURE.to_owned())?;
        let status_ok = res.status().is_success();
        let buf =
            crate::http::read_bounded_bytes(res, MAX_SYNC_BYTES).map_err(|_| FAILURE.to_owned())?;
        if !status_ok {
            return Err(extract_api_error_from_bytes(&buf).unwrap_or_else(|| FAILURE.to_owned()));
        }
        Ok(buf)
    }

    fn send_json<T: DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, String> {
        let buf = Self::read_response_bytes(self.authed(req))?;
        deserialize_checked_json(&buf)
    }

    fn send_empty(&self, req: RequestBuilder) -> Result<(), String> {
        let buf = Self::read_response_bytes(self.authed(req))?;
        if let Some(msg) = extract_api_error_from_bytes(&buf) {
            return Err(msg);
        }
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
    authenticated_account(api.base, auth)
}

fn authenticated_account(server_url: String, auth: AuthResponse) -> Result<SyncAccount, String> {
    if auth.token.trim().is_empty() || auth.account.id.trim().is_empty() {
        return Err(FAILURE.to_owned());
    }
    Ok(SyncAccount {
        server_url,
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
    authenticated_account(api.base, auth)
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

pub const PUSH_BATCH_CHUNK_SIZE: usize = 500;
const PUSH_BATCH_MAX_BYTES: usize = 512 * 1024;

#[derive(Serialize)]
struct PushChunk<'a> {
    lists: &'a [ListRecord],
    list_items: &'a [ListItemRecord],
    release_notifications: &'a [ReleaseNotificationRecord],
    ratings: &'a [RatingRecord],
    library: &'a [LibraryRecord],
    progress: &'a [ProgressRecord],
}

fn estimated_opt_len(opt: &Option<String>) -> usize {
    opt.as_ref().map_or(4, |s| s.len() + 2)
}

fn estimated_list_bytes(r: &ListRecord) -> usize {
    96 + r.id.len() + r.name.len()
}

fn estimated_list_item_bytes(r: &ListItemRecord) -> usize {
    128 + r.list_id.len() + r.kind.len() + r.meta_id.len() + r.title.len() + estimated_opt_len(&r.poster)
}

fn estimated_release_notification_bytes(r: &ReleaseNotificationRecord) -> usize {
    112 + r.kind.len() + r.meta_id.len() + r.title.len() + estimated_opt_len(&r.poster)
}

fn estimated_rating_bytes(r: &RatingRecord) -> usize {
    112 + r.kind.len() + r.meta_id.len() + r.title.len() + estimated_opt_len(&r.poster)
}

fn estimated_library_bytes(r: &LibraryRecord) -> usize {
    112 + r.kind.len() + r.meta_id.len() + r.title.len() + estimated_opt_len(&r.poster)
}

fn estimated_progress_bytes(r: &ProgressRecord) -> usize {
    192 + r.kind.len()
        + r.meta_id.len()
        + r.video_id.len()
        + r.title.len()
        + estimated_opt_len(&r.poster)
}

fn take_records_bounded<'a, T>(
    records: &mut &'a [T],
    remaining_items: &mut usize,
    chunk_items: &mut usize,
    chunk_bytes: &mut usize,
    estimate_bytes: fn(&T) -> usize,
) -> &'a [T] {
    let mut take = 0usize;
    let limit = (*remaining_items).min(records.len());
    while take < limit {
        let est = estimate_bytes(&records[take]);
        if *chunk_items > 0 && (*chunk_bytes).saturating_add(est) > PUSH_BATCH_MAX_BYTES {
            break;
        }
        *chunk_items += 1;
        *chunk_bytes = (*chunk_bytes).saturating_add(est);
        take += 1;
    }
    let (chunk, rest) = records.split_at(take);
    *records = rest;
    *remaining_items -= take;
    chunk
}

pub fn push_batch_resumable(
    account: &SyncAccount,
    payload: &PushPayload,
) -> Result<(SyncPushResponse, PushAck), Box<PushBatchFailure>> {
    let api = match SyncClient::from_account(account) {
        Ok(api) => api,
        Err(error) => {
            return Err(Box::new(PushBatchFailure {
                error,
                partial: SyncPushResponse::default(),
                ack: PushAck::default(),
                remaining: payload.clone(),
                succeeded_chunks: 0,
            }));
        }
    };
    let mut lists = payload.lists.as_slice();
    let mut list_items = payload.list_items.as_slice();
    let mut release_notifications = payload.release_notifications.as_slice();
    let mut ratings = payload.ratings.as_slice();
    let mut library = payload.library.as_slice();
    let mut progress = payload.progress.as_slice();
    let mut combined = SyncPushResponse::default();
    let mut ack = PushAck::default();
    let mut succeeded_chunks = 0usize;

    while !(lists.is_empty()
        && list_items.is_empty()
        && release_notifications.is_empty()
        && ratings.is_empty()
        && library.is_empty()
        && progress.is_empty())
    {
        let start_lists = lists;
        let start_list_items = list_items;
        let start_release_notifications = release_notifications;
        let start_ratings = ratings;
        let start_library = library;
        let start_progress = progress;

        let mut remaining_items = PUSH_BATCH_CHUNK_SIZE;
        let mut chunk_items = 0usize;
        let mut chunk_bytes = 128usize;
        let chunk = PushChunk {
            lists: take_records_bounded(
                &mut lists,
                &mut remaining_items,
                &mut chunk_items,
                &mut chunk_bytes,
                estimated_list_bytes,
            ),
            list_items: take_records_bounded(
                &mut list_items,
                &mut remaining_items,
                &mut chunk_items,
                &mut chunk_bytes,
                estimated_list_item_bytes,
            ),
            release_notifications: take_records_bounded(
                &mut release_notifications,
                &mut remaining_items,
                &mut chunk_items,
                &mut chunk_bytes,
                estimated_release_notification_bytes,
            ),
            ratings: take_records_bounded(
                &mut ratings,
                &mut remaining_items,
                &mut chunk_items,
                &mut chunk_bytes,
                estimated_rating_bytes,
            ),
            library: take_records_bounded(
                &mut library,
                &mut remaining_items,
                &mut chunk_items,
                &mut chunk_bytes,
                estimated_library_bytes,
            ),
            progress: take_records_bounded(
                &mut progress,
                &mut remaining_items,
                &mut chunk_items,
                &mut chunk_bytes,
                estimated_progress_bytes,
            ),
        };
        let resp: SyncPushResponse = match api.post_json("/v1/sync/push", &chunk) {
            Ok(resp) => resp,
            Err(error) => {
                return Err(Box::new(PushBatchFailure {
                    error,
                    partial: combined,
                    ack,
                    remaining: PushPayload {
                        lists: start_lists.to_vec(),
                        list_items: start_list_items.to_vec(),
                        release_notifications: start_release_notifications.to_vec(),
                        ratings: start_ratings.to_vec(),
                        library: start_library.to_vec(),
                        progress: start_progress.to_vec(),
                    },
                    succeeded_chunks,
                }));
            }
        };
        succeeded_chunks += 1;
        ack.record_chunk(
            chunk.lists,
            chunk.list_items,
            chunk.release_notifications,
            chunk.ratings,
            chunk.progress,
        );
        combined.cursor = combined.cursor.max(resp.cursor);
        combined.applied_progress += resp.applied_progress;
        combined.applied_library += resp.applied_library;
        combined.applied_lists += resp.applied_lists;
        combined.applied_list_items += resp.applied_list_items;
        combined.applied_release_notifications += resp.applied_release_notifications;
        combined.applied_ratings += resp.applied_ratings;
    }
    ack.complete = true;
    Ok((combined, ack))
}

#[cfg(test)]
pub fn push_batch(
    account: &SyncAccount,
    payload: &PushPayload,
) -> Result<SyncPushResponse, String> {
    push_batch_resumable(account, payload)
        .map(|(resp, _)| resp)
        .map_err(|failure| failure.error)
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
