use crate::{
    addon::Meta,
    store::{Data, Entry, TitleRating},
};
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::Read,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use url::Url;

const LINK: &str = "https://link.stremio.com/api/v2";
const API: &str = "https://api.strem.io/api";
const LIKES_API: &str = "https://likes.stremio.com/api";
const FAILURE: &str = "Stremio did not accept the request. Check your account link and connection.";

#[derive(Deserialize, Clone)]
pub struct Link {
    pub code: String,
    pub link: Url,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    auth_key: String,
}

fn de_default_on_null<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn de_optional_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(val) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(None);
    };
    Ok(val.as_str().map(str::to_owned))
}

fn de_lossy_bool<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(val) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(false);
    };
    Ok(match val {
        Value::Bool(b) => b,
        Value::Number(n) => {
            n.as_i64().is_some_and(|v| v != 0) || n.as_f64().is_some_and(|v| v != 0.0)
        }
        _ => false,
    })
}

fn default_datetime() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::UNIX_EPOCH
}

fn de_datetime<'de, D>(deserializer: D) -> Result<chrono::DateTime<chrono::Utc>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(val) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(default_datetime());
    };
    Ok(match val {
        Value::String(s) => chrono::DateTime::parse_from_rfc3339(s.trim())
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .unwrap_or_else(|_| default_datetime()),
        Value::Number(n) => {
            if let Some(ms) = n.as_i64() {
                chrono::DateTime::from_timestamp_millis(ms).unwrap_or_else(default_datetime)
            } else if let Some(ms) = n.as_f64().filter(|v| v.is_finite()) {
                chrono::DateTime::from_timestamp_millis(ms.round() as i64)
                    .unwrap_or_else(default_datetime)
            } else {
                default_datetime()
            }
        }
        _ => default_datetime(),
    })
}

fn de_lossy_u64<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(val) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(0);
    };
    Ok(match val {
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                u
            } else if let Some(i) = n.as_i64() {
                u64::try_from(i).unwrap_or(0)
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() && f >= 0.0 {
                    f.round().min(u64::MAX as f64) as u64
                } else {
                    0
                }
            } else {
                0
            }
        }
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map_or(0, |f| f.round().min(u64::MAX as f64) as u64),
        _ => 0,
    })
}

fn de_lossy_u32<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(val) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(0);
    };
    Ok(match val {
        Value::Bool(b) => u32::from(b),
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                u32::try_from(u).unwrap_or(u32::MAX)
            } else if let Some(i) = n.as_i64() {
                u32::try_from(i).unwrap_or(0)
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() && f >= 0.0 {
                    f.round().min(f64::from(u32::MAX)) as u32
                } else {
                    0
                }
            } else {
                0
            }
        }
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map_or(0, |f| f.round().min(f64::from(u32::MAX)) as u32),
        _ => 0,
    })
}

#[derive(Deserialize)]
pub struct Record {
    #[serde(rename = "_id", default, deserialize_with = "de_default_on_null")]
    id: String,
    #[serde(rename = "type", default, deserialize_with = "de_default_on_null")]
    kind: String,
    #[serde(default, deserialize_with = "de_default_on_null")]
    name: String,
    #[serde(default, deserialize_with = "de_optional_string")]
    poster: Option<String>,
    #[serde(default, deserialize_with = "de_lossy_bool")]
    removed: bool,
    #[serde(default, deserialize_with = "de_lossy_bool")]
    temp: bool,
    #[serde(
        rename = "_mtime",
        default = "default_datetime",
        deserialize_with = "de_datetime"
    )]
    modified: chrono::DateTime<chrono::Utc>,
    #[serde(default, deserialize_with = "de_default_on_null")]
    state: State,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct State {
    #[serde(default, deserialize_with = "de_lossy_u64")]
    time_offset: u64,
    #[serde(default, deserialize_with = "de_lossy_u64")]
    duration: u64,
    #[serde(default, deserialize_with = "de_lossy_u32")]
    flagged_watched: u32,
    #[serde(rename = "video_id", default, deserialize_with = "de_optional_string")]
    video: Option<String>,
    #[serde(default, deserialize_with = "de_lossy_u32")]
    times_watched: u32,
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
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| err.as_str())?;
    sanitize_api_error(raw)
}

#[derive(Deserialize)]
struct ApiEnvelope<T> {
    error: Option<Value>,
    result: Option<T>,
}

fn extract_api_error_value(err: &Value) -> Option<String> {
    let raw = err
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| err.as_str())?;
    sanitize_api_error(raw)
}

fn parse_api_response<T: DeserializeOwned>(bytes: &[u8], status_ok: bool) -> Result<T, String> {
    if status_ok && let Ok(envelope) = serde_json::from_slice::<ApiEnvelope<T>>(bytes) {
        if let Some(err) = envelope.error.as_ref()
            && let Some(message) = extract_api_error_value(err)
        {
            return Err(message);
        }
        if let Some(result) = envelope.result {
            return Ok(result);
        }
        return Err(FAILURE.to_owned());
    }
    let val: Value = serde_json::from_slice(bytes).map_err(|_| FAILURE.to_owned())?;
    if let Some(message) = extract_api_error(&val) {
        return Err(message);
    }
    Err(FAILURE.to_owned())
}

fn client() -> Result<Client, String> {
    static SHARED: OnceLock<Result<Client, String>> = OnceLock::new();
    SHARED
        .get_or_init(|| {
            Client::builder()
                .timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| FAILURE.into())
        })
        .clone()
}

fn request<T: DeserializeOwned>(req: RequestBuilder) -> Result<T, String> {
    const MAX_API_BYTES: u64 = 32 * 1024 * 1024;
    let res = req.send().map_err(|_| FAILURE.to_owned())?;
    let status_ok = res.status().is_success();
    let mut buf = Vec::new();
    res.take(MAX_API_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|_| FAILURE.to_owned())?;
    if buf.len() as u64 > MAX_API_BYTES {
        return Err(FAILURE.to_owned());
    }
    parse_api_response(&buf, status_ok)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OAuthProvider {
    Facebook,
    Apple,
}

impl OAuthProvider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Facebook => "Facebook",
            Self::Apple => "Apple",
        }
    }
}

pub fn begin() -> Result<Link, String> {
    let link: Link = request(client()?.get(format!("{LINK}/create?type=Create")))?;
    let trusted = link.link.host_str().is_some_and(|h| {
        h == "stremio.com"
            || h.ends_with(".stremio.com")
            || h == "strem.io"
            || h.ends_with(".strem.io")
    });
    if !trusted || link.link.scheme() != "https" || link.code.is_empty() {
        return Err("Invalid sign-in link.".into());
    }
    Ok(link)
}

pub fn finish(code: &str) -> Result<Account, String> {
    let account: Account = request(
        client()?
            .get(format!("{LINK}/read"))
            .query(&[("type", "Read"), ("code", code)]),
    )?;
    if account.auth_key.is_empty() {
        return Err(FAILURE.into());
    }
    Ok(account)
}

pub fn login(email: &str, password: &str) -> Result<Account, String> {
    login_at(API, email, password)
}

fn login_at(base: &str, email: &str, password: &str) -> Result<Account, String> {
    let body = serde_json::to_vec(&json!({
        "type": "Login",
        "email": email.trim(),
        "password": password,
        "facebook": false,
    }))
    .map_err(|_| FAILURE.to_owned())?;
    let account: Account = request(
        client()?
            .post(format!("{base}/login"))
            .header("Content-Type", "application/json")
            .body(body),
    )?;
    if account.auth_key.is_empty() {
        return Err(FAILURE.into());
    }
    Ok(account)
}

pub fn register(email: &str, password: &str) -> Result<Account, String> {
    register_at(API, email, password)
}

fn register_at(base: &str, email: &str, password: &str) -> Result<Account, String> {
    let body = serde_json::to_vec(&json!({
        "type": "Register",
        "email": email.trim(),
        "password": password,
        "gdpr_consent": {
            "tos": true,
            "privacy": true,
            "marketing": false,
            "from": "desktop",
        },
    }))
    .map_err(|_| FAILURE.to_owned())?;
    let account: Account = request(
        client()?
            .post(format!("{base}/register"))
            .header("Content-Type", "application/json")
            .body(body),
    )?;
    if account.auth_key.is_empty() {
        return Err(FAILURE.into());
    }
    Ok(account)
}

pub fn poll_link(code: &str, cancel: &AtomicBool) -> Option<Result<Account, String>> {
    const MAX_ATTEMPTS: usize = 60;
    const POLL_STEP: Duration = Duration::from_millis(250);
    const POLL_STEPS_PER_CHECK: usize = 12;

    for _ in 0..MAX_ATTEMPTS {
        for _ in 0..POLL_STEPS_PER_CHECK {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            thread::sleep(POLL_STEP);
        }
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if let Ok(account) = finish(code) {
            return Some(Ok(account));
        }
    }
    if cancel.load(Ordering::Relaxed) {
        None
    } else {
        Some(Err(
            "Browser sign-in timed out. Click Finish or start sign-in again.".to_owned(),
        ))
    }
}

pub fn supports_community_ratings(kind: &str, id: &str) -> bool {
    matches!(kind, "movie" | "series")
        && (id.starts_with("tt") || id.starts_with("tmdb") || id.starts_with("kitsu"))
}

#[derive(Deserialize)]
struct LikesStatusResponse {
    status: Option<String>,
}

fn parse_likes_status(raw: Option<&str>) -> Option<TitleRating> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "liked" => Some(TitleRating::Liked),
        "loved" => Some(TitleRating::Loved),
        _ => None,
    }
}

fn likes_status_str(rating: Option<TitleRating>) -> Option<&'static str> {
    match rating {
        Some(TitleRating::Liked) => Some("liked"),
        Some(TitleRating::Loved) => Some("loved"),
        None => None,
    }
}

impl Account {
    fn get<T: DeserializeOwned>(&self) -> Result<T, String> {
        self.post("datastoreGet", json!({"ids":[],"all":true}))
    }
    fn post<T: DeserializeOwned>(&self, method: &str, mut data: Value) -> Result<T, String> {
        data["authKey"] = json!(self.auth_key);
        data["collection"] = json!("libraryItem");
        let body = serde_json::to_vec(&data).map_err(|_| FAILURE)?;
        request(
            client()?
                .post(format!("{API}/{method}"))
                .header("Content-Type", "application/json")
                .body(body),
        )
    }
    pub fn download(&self) -> Result<Vec<Record>, String> {
        self.get()
    }
    pub fn upload_new(&self, library: Vec<Meta>) -> Result<usize, String> {
        let known: Vec<Record> = self.get()?;
        let changes = additions(&known, &library);
        self.put(&changes)?;
        Ok(changes.len())
    }
    pub fn get_rating(&self, kind: &str, id: &str) -> Result<Option<TitleRating>, String> {
        if !supports_community_ratings(kind, id) {
            return Ok(None);
        }
        self.get_rating_at(LIKES_API, kind, id)
    }
    fn get_rating_at(
        &self,
        base: &str,
        kind: &str,
        id: &str,
    ) -> Result<Option<TitleRating>, String> {
        let res = client()?
            .get(format!("{base}/get_status"))
            .query(&[
                ("authToken", self.auth_key.as_str()),
                ("mediaId", id),
                ("mediaType", kind),
            ])
            .send()
            .map_err(|_| FAILURE.to_owned())?;
        if !res.status().is_success() {
            return Err(FAILURE.to_owned());
        }
        let parsed: LikesStatusResponse = res.json().map_err(|_| FAILURE.to_owned())?;
        Ok(parse_likes_status(parsed.status.as_deref()))
    }
    pub fn set_rating(
        &self,
        kind: &str,
        id: &str,
        rating: Option<TitleRating>,
    ) -> Result<(), String> {
        if !supports_community_ratings(kind, id) {
            return Ok(());
        }
        self.set_rating_at(LIKES_API, kind, id, rating)
    }
    fn set_rating_at(
        &self,
        base: &str,
        kind: &str,
        id: &str,
        rating: Option<TitleRating>,
    ) -> Result<(), String> {
        let body = serde_json::to_vec(&json!({
            "authToken": self.auth_key,
            "mediaId": id,
            "mediaType": kind,
            "status": likes_status_str(rating),
        }))
        .map_err(|_| FAILURE.to_owned())?;
        let res = client()?
            .post(format!("{base}/send"))
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .map_err(|_| FAILURE.to_owned())?;
        if !res.status().is_success() {
            return Err(FAILURE.to_owned());
        }
        Ok(())
    }
    fn put(&self, changes: &[Value]) -> Result<(), String> {
        if !changes.is_empty() {
            #[derive(Deserialize)]
            struct Success {
                success: bool,
            }
            let result: Success = self.post("datastorePut", json!({"changes":changes}))?;
            if !result.success {
                return Err(FAILURE.into());
            }
        }
        Ok(())
    }
}

fn additions(known: &[Record], library: &[Meta]) -> Vec<Value> {
    let mut ids: HashSet<_> = known.iter().map(|m| m.id.as_str()).collect();
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    library
        .iter()
        .filter(|m| {
            m.local.is_none()
                && matches!(m.kind.as_str(), "series" | "movie")
                && m.id
                    .strip_prefix("tt")
                    .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                && ids.insert(&m.id)
        })
        .map(|m| {
            json!({
                "_id":m.id, "_ctime":now, "_mtime":now, "type":m.kind, "name":m.name,
                "posterShape":"poster", "removed":false, "temp":false,
                "state":{
                    "timeWatched":0, "timeOffset":0, "overallTimeWatched":0, "timesWatched":0,
                    "flaggedWatched":0, "duration":0, "noNotif":false
                },
                "behaviorHints":{}
            })
        })
        .collect()
}

pub fn merge(data: &mut Data, mut records: Vec<Record>) -> (usize, usize) {
    records.sort_by_key(|m| std::cmp::Reverse(m.modified));
    let mut ids: HashSet<(String, String)> = data
        .library
        .iter()
        .map(|m| (m.kind.clone(), m.id.clone()))
        .collect();
    let mut viewed: HashSet<(String, String)> = data
        .history
        .iter()
        .map(|e| (e.meta.kind.clone(), e.video_id.clone()))
        .collect();
    let (mut titles, mut progress) = (0, 0);
    for r in records {
        if r.id.is_empty() || r.name.is_empty() || r.kind.is_empty() || r.kind == "local" {
            continue;
        }
        let meta = Meta {
            id: r.id.clone(),
            name: r.name,
            kind: r.kind,
            poster: r
                .poster
                .filter(|s| Url::parse(s).is_ok_and(|u| u.scheme() == "https")),
            ..Default::default()
        };
        if !r.removed && !r.temp && ids.insert((meta.kind.clone(), meta.id.clone())) {
            data.library.push(meta.clone());
            titles += 1;
        }
        let video_id = r.state.video.filter(|v| !v.is_empty()).unwrap_or(r.id);
        let watched = r.state.flagged_watched > 0
            || (r.state.time_offset == 0 && meta.kind == "movie" && r.state.times_watched > 0);
        if (watched || r.state.time_offset > 0)
            && viewed.insert((meta.kind.clone(), video_id.clone()))
        {
            data.history.push(Entry {
                meta,
                video_id,
                watched,
                times_watched: r.state.times_watched.max(u32::from(watched)),
                position: Duration::from_millis(r.state.time_offset).as_secs_f64(),
                duration: Duration::from_millis(r.state.duration).as_secs_f64(),
                last_stream: None,
                updated_at: r.modified.timestamp_millis(),
            });
            progress += 1;
        }
    }
    (titles, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Vec<Record> {
        serde_json::from_value(json!([{"_id":"tt01","name":"Series","type":"series","removed":false,"temp":false,"_mtime":"2025-10-12T01:00:00Z","state":{"video_id":"tt01:3:9","timeOffset":9234,"duration":60895}},{"_id":"tt02","name":"Deleted","type":"movie","removed":true,"temp":false,"_mtime":"2025-10-12T01:00:00Z","state":{}}])).unwrap()
    }
    #[test]
    #[ignore = "Requests an unapproved public device code without signing in"]
    fn public_device_code() {
        let link = begin().unwrap();
        assert!(!link.code.is_empty());
        assert_eq!(link.link.scheme(), "https");
    }

    #[test]
    fn preserves_local_progress_and_removed_titles() {
        let mut data = Data::default();
        assert_eq!(merge(&mut data, sample()), (1, 1));
        assert_eq!(data.history[0].video_id, "tt01:3:9");
        assert_eq!(data.history[0].position, 9.234);
        data.history[0].position = 20.;
        assert_eq!(merge(&mut data, sample()), (0, 0));
        assert_eq!(data.history[0].position, 20.);
    }
    #[test]
    fn exports_only_new_imdb_ids() {
        let library = ["tt01", "tt02", "file:///local", "tt03", "tt03"].map(|id| Meta {
            id: id.into(),
            kind: "movie".into(),
            poster: Some("https://private.invalid/token".into()),
            ..Default::default()
        });
        let changes = additions(&sample(), &library);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0]["_id"], "tt03");
        assert!(!changes[0].to_string().contains("token"));
    }

    #[test]
    fn deserializes_records_with_missing_null_and_float_fields() {
        let records: Vec<Record> = serde_json::from_value(json!([
            {
                "_id": "tt100",
                "type": "movie",
                "name": "Float Movie",
                "poster": null,
                "removed": null,
                "temp": null,
                "_mtime": null,
                "state": {
                    "timeOffset": 9234.6,
                    "duration": 60895.2,
                    "flaggedWatched": 1.0,
                    "timesWatched": 2.0,
                    "video_id": null
                }
            },
            {
                "_id": "tt200",
                "type": "series",
                "name": "Sparse Show",
                "state": null
            },
            {
                "_id": "tt300"
            }
        ]))
        .unwrap();

        assert_eq!(records.len(), 3);
        assert_eq!(records[0].state.time_offset, 9235);
        assert_eq!(records[0].state.duration, 60895);
        assert_eq!(records[0].state.flagged_watched, 1);
        assert_eq!(records[0].state.times_watched, 2);
        assert!(!records[0].removed);
        assert!(!records[0].temp);
        assert_eq!(records[1].state.time_offset, 0);
        assert_eq!(records[2].name, "");
    }

    #[test]
    fn extracts_and_sanitizes_stremio_api_errors() {
        let err_200: Result<Value, String> = parse_api_response(
            br#"{"error":{"code":1,"message":"Invalid\r\n  authKey\tprovided"}}"#,
            true,
        );
        assert_eq!(err_200.unwrap_err(), "Invalid authKey provided");

        let err_401: Result<Value, String> =
            parse_api_response(br#"{"error":{"message":"Session expired"}}"#, false);
        assert_eq!(err_401.unwrap_err(), "Session expired");

        let err_html: Result<Value, String> =
            parse_api_response(br#"{"error":{"message":"<html>502</html>"}}"#, false);
        assert_eq!(err_html.unwrap_err(), FAILURE);

        let err_empty: Result<Value, String> =
            parse_api_response(br#"{"error":{"message":"   "}}"#, true);
        assert_eq!(err_empty.unwrap_err(), FAILURE);

        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let task = std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Write};
            let (mut conn, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&conn);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            for l in reader.lines() {
                if l.unwrap().is_empty() {
                    break;
                }
            }
            let body = r#"{"error":{"message":"Link code expired"}}"#;
            write!(
                conn,
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let http = Client::builder().no_proxy().build().unwrap();
        let live_err: Result<Account, String> = request(http.get(format!("http://{addr}/read")));
        task.join().unwrap();
        match live_err {
            Err(msg) => assert_eq!(msg, "Link code expired"),
            Ok(_) => panic!("expected API error"),
        }
    }

    #[test]
    fn merge_respects_flagged_watched_with_offset_and_keys_by_kind() {
        let records: Vec<Record> = serde_json::from_value(json!([
            {
                "_id": "tt777",
                "type": "movie",
                "name": "Same ID Movie",
                "_mtime": "2025-10-12T02:00:00Z",
                "state": {
                    "timeOffset": 45000,
                    "duration": 90000,
                    "flaggedWatched": 1
                }
            },
            {
                "_id": "tt777",
                "type": "series",
                "name": "Same ID Series",
                "_mtime": "2025-10-12T01:00:00Z",
                "state": {
                    "video_id": "tt777",
                    "timeOffset": 12000,
                    "duration": 60000,
                    "flaggedWatched": 0
                }
            }
        ]))
        .unwrap();

        let mut data = Data::default();
        assert_eq!(merge(&mut data, records), (2, 2));
        assert_eq!(data.library.len(), 2);
        assert_eq!(data.history.len(), 2);

        let movie_hist = data.history_entry("movie", "tt777").unwrap();
        assert!(movie_hist.watched);
        assert_eq!(movie_hist.position, 45.0);

        let series_hist = data.history_entry("series", "tt777").unwrap();
        assert!(!series_hist.watched);
        assert_eq!(series_hist.position, 12.0);
    }

    #[test]
    fn ratings_api_gets_and_sends_like_love_status() {
        use std::io::{BufRead, BufReader, Read as _, Write};
        assert!(supports_community_ratings("movie", "tt0133093"));
        assert!(supports_community_ratings("series", "tmdb:123"));
        assert!(!supports_community_ratings("local", "file:///a.mp4"));

        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let (mut conn1, _) = server.accept().unwrap();
            let mut r1 = BufReader::new(&conn1);
            let mut req_line = String::new();
            r1.read_line(&mut req_line).unwrap();
            assert!(req_line.contains("GET /get_status?"));
            assert!(req_line.contains("authToken=secret-key"));
            assert!(req_line.contains("mediaId=tt0133093"));
            assert!(req_line.contains("mediaType=movie"));
            for line in r1.lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            let body1 = r#"{"status":"loved"}"#;
            write!(
                conn1,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body1}",
                body1.len()
            )
            .unwrap();

            let (mut conn2, _) = server.accept().unwrap();
            let mut r2 = BufReader::new(&conn2);
            let mut req_line2 = String::new();
            r2.read_line(&mut req_line2).unwrap();
            assert!(req_line2.starts_with("POST /send "));
            let mut content_len = 0usize;
            for line in r2.by_ref().lines() {
                let l = line.unwrap();
                if l.is_empty() {
                    break;
                }
                if let Some(rest) = l.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_len = rest.trim().parse().unwrap_or(0);
                }
            }
            let mut payload = vec![0u8; content_len];
            r2.read_exact(&mut payload).unwrap();
            let parsed: Value = serde_json::from_slice(&payload).unwrap();
            assert_eq!(parsed["authToken"], "secret-key");
            assert_eq!(parsed["mediaId"], "tt0133093");
            assert_eq!(parsed["mediaType"], "movie");
            assert_eq!(parsed["status"], "liked");
            let body2 = r#"{"message":"ok"}"#;
            write!(
                conn2,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body2}",
                body2.len()
            )
            .unwrap();
        });

        let account = Account {
            auth_key: "secret-key".into(),
        };
        let base = format!("http://{addr}");
        let fetched = account.get_rating_at(&base, "movie", "tt0133093").unwrap();
        assert_eq!(fetched, Some(TitleRating::Loved));
        account
            .set_rating_at(&base, "movie", "tt0133093", Some(TitleRating::Liked))
            .unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn email_login_and_register_send_stremio_payloads_and_parse_auth_key() {
        use std::io::{BufRead, BufReader, Read as _, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            for expected_path in ["/login", "/register"] {
                let (mut conn, _) = server.accept().unwrap();
                let mut reader = BufReader::new(&conn);
                let mut req_line = String::new();
                reader.read_line(&mut req_line).unwrap();
                assert!(req_line.contains(&format!("POST {expected_path} ")));
                let mut content_len = 0usize;
                for line in reader.by_ref().lines() {
                    let l = line.unwrap();
                    if l.is_empty() {
                        break;
                    }
                    if let Some(rest) = l.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_len = rest.trim().parse().unwrap_or(0);
                    }
                }
                let mut payload = vec![0u8; content_len];
                reader.read_exact(&mut payload).unwrap();
                let parsed: Value = serde_json::from_slice(&payload).unwrap();
                assert_eq!(parsed["email"], "user@example.com");
                assert_eq!(parsed["password"], "hunter22");
                if expected_path == "/login" {
                    assert_eq!(parsed["type"], "Login");
                    assert_eq!(parsed["facebook"], false);
                } else {
                    assert_eq!(parsed["type"], "Register");
                    assert_eq!(parsed["gdpr_consent"]["tos"], true);
                }
                let body = r#"{"result":{"authKey":"stremio-auth-token-123"}}"#;
                write!(
                    conn,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });

        let base = format!("http://{addr}");
        let logged_in = login_at(&base, " user@example.com ", "hunter22").unwrap();
        assert_eq!(logged_in.auth_key, "stremio-auth-token-123");
        let registered = register_at(&base, "user@example.com", "hunter22").unwrap();
        assert_eq!(registered.auth_key, "stremio-auth-token-123");
        worker.join().unwrap();
    }
}
