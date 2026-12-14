use crate::{
    addon::Meta,
    store::{Data, Entry},
};
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{collections::HashSet, io::Read, time::Duration};
use url::Url;

const LINK: &str = "https://link.stremio.com/api/v2";
const API: &str = "https://api.strem.io/api";
const FAILURE: &str = "Stremio did not accept the request. Check your account link and connection.";

#[derive(Deserialize)]
struct Response<T> {
    result: T,
}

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

#[derive(Deserialize)]
pub struct Record {
    #[serde(rename = "_id")]
    id: String,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    poster: Option<String>,
    removed: bool,
    temp: bool,
    #[serde(rename = "_mtime")]
    modified: chrono::DateTime<chrono::Utc>,
    state: State,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct State {
    time_offset: u64,
    duration: u64,
    flagged_watched: u32,
    #[serde(rename = "video_id")]
    video: Option<String>,
    times_watched: u32,
}

fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| FAILURE.into())
}

fn request<T: DeserializeOwned>(req: RequestBuilder) -> Result<T, String> {
    let res = req
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| FAILURE)?;
    serde_json::from_reader::<_, Response<T>>(res.take(32 * 1024 * 1024))
        .map(|v| v.result)
        .map_err(|_| FAILURE.into())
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
    let mut ids: HashSet<String> = data.library.iter().map(|m| m.id.clone()).collect();
    let mut viewed: HashSet<String> = data.history.iter().map(|e| e.video_id.clone()).collect();
    let (mut titles, mut progress) = (0, 0);
    for r in records {
        if r.id.is_empty() || r.name.is_empty() || r.kind == "local" {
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
        if !r.removed && !r.temp && ids.insert(r.id.clone()) {
            data.library.push(meta.clone());
            titles += 1;
        }
        let video_id = r.state.video.filter(|v| !v.is_empty()).unwrap_or(r.id);
        let watched = r.state.time_offset == 0
            && (r.state.flagged_watched > 0 || (meta.kind == "movie" && r.state.times_watched > 0));
        if (watched || r.state.time_offset > 0) && viewed.insert(video_id.clone()) {
            data.history.push(Entry {
                meta,
                video_id,
                watched,
                position: Duration::from_millis(r.state.time_offset).as_secs_f64(),
                duration: Duration::from_millis(r.state.duration).as_secs_f64(),
                last_stream: None,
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
}
