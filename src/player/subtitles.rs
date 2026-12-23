use super::ipc::send;
use crate::addon::Stream;
use serde_json::json;
use std::{
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const MAX_SUBTITLE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PARALLEL_SUBTITLE_DOWNLOADS: usize = 4;

fn subtitle_extension(url: &url::Url) -> &str {
    url.path_segments()
        .and_then(|mut segments| segments.next_back())
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, ext)| ext)
        .filter(|ext| {
            (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .unwrap_or("srt")
}

pub(super) fn plan_external_subtitles(
    stream: &Stream,
    primary_lang: &str,
    secondary_lang: &str,
) -> Vec<(url::Url, &'static str, String)> {
    let primary_lang = primary_lang.trim();
    let has_primary_sub = !primary_lang.is_empty()
        && stream.subtitles.iter().any(|s| {
            matches!(s.url.scheme(), "http" | "https") && primary_lang.eq_ignore_ascii_case(&s.lang)
        });
    let mut preferred = false;
    let mut planned = Vec::new();
    for subtitle in &stream.subtitles {
        if !matches!(subtitle.url.scheme(), "http" | "https") {
            continue;
        }
        let matches_pref = if !primary_lang.is_empty() && has_primary_sub {
            primary_lang.eq_ignore_ascii_case(&subtitle.lang)
        } else if !secondary_lang.is_empty() {
            secondary_lang.eq_ignore_ascii_case(&subtitle.lang)
        } else {
            primary_lang.is_empty()
        };
        let mode = if !preferred && matches_pref {
            preferred = true;
            "select"
        } else {
            "auto"
        };
        planned.push((subtitle.url.clone(), mode, subtitle.lang.clone()));
    }
    planned
}

fn subtitle_http_client() -> Option<reqwest::blocking::Client> {
    static CLIENT: OnceLock<Option<reqwest::blocking::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| crate::http::external(Duration::from_secs(15)).ok())
        .clone()
}

struct PlannedSubtitle {
    idx: usize,
    url: url::Url,
    mode: &'static str,
    lang: String,
}

struct DownloadedSubtitle {
    path: PathBuf,
    mode: &'static str,
    lang: String,
}

fn download_subtitle(
    client: &reqwest::blocking::Client,
    item: &PlannedSubtitle,
    worker_dir: &Path,
    session_done: &AtomicBool,
) -> Option<DownloadedSubtitle> {
    if session_done.load(Ordering::Acquire) {
        return None;
    }
    let resp = client.get(item.url.as_str()).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = crate::http::read_bounded_bytes(resp, MAX_SUBTITLE_BYTES).ok()?;
    if body.is_empty() || session_done.load(Ordering::Acquire) {
        return None;
    }
    let ext = subtitle_extension(&item.url);
    let path = worker_dir.join(format!("sub-{}.{ext}", item.idx));
    std::fs::write(&path, &body).ok()?;
    Some(DownloadedSubtitle {
        path,
        mode: item.mode,
        lang: item.lang.clone(),
    })
}

fn send_sub_add(ipc_writer: &Mutex<UnixStream>, sub: &DownloadedSubtitle) -> bool {
    let Some(path_str) = sub.path.to_str() else {
        return true;
    };
    send(
        ipc_writer,
        json!(["sub-add", path_str, sub.mode, sub.lang, sub.lang]),
        None,
    )
    .is_ok()
}

pub(super) fn spawn_headerless_subtitle_loader(
    planned: Vec<(url::Url, &'static str, String)>,
    ipc_writer: Arc<Mutex<UnixStream>>,
    session_done: Arc<AtomicBool>,
) -> Option<Arc<tempfile::TempDir>> {
    if planned.is_empty() {
        return None;
    }
    let (selected, auto): (Vec<_>, Vec<_>) = planned
        .into_iter()
        .enumerate()
        .map(|(idx, (url, mode, lang))| PlannedSubtitle {
            idx,
            url,
            mode,
            lang,
        })
        .partition(|item| item.mode == "select");

    let temp_dir = Arc::new(
        tempfile::Builder::new()
            .prefix("lumenfin-subs-")
            .tempdir()
            .ok()?,
    );
    let worker_dir = Arc::clone(&temp_dir);
    std::thread::spawn(move || {
        let Some(client) = subtitle_http_client() else {
            return;
        };
        for item in &selected {
            if session_done.load(Ordering::Acquire) {
                return;
            }
            if let Some(downloaded) =
                download_subtitle(&client, item, worker_dir.path(), &session_done)
                && !send_sub_add(&ipc_writer, &downloaded)
            {
                return;
            }
        }
        if auto.is_empty() || session_done.load(Ordering::Acquire) {
            return;
        }
        let downloaded_auto = crate::http::parallel_map_bounded(
            &auto,
            MAX_PARALLEL_SUBTITLE_DOWNLOADS,
            |item| download_subtitle(&client, item, worker_dir.path(), &session_done),
        );
        for sub in downloaded_auto.into_iter().flatten() {
            if session_done.load(Ordering::Acquire) || !send_sub_add(&ipc_writer, &sub) {
                break;
            }
        }
    });
    Some(temp_dir)
}
