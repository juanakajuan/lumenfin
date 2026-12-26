use super::ipc::{send, write_command};
use crate::addon::Subtitle;
use serde_json::json;
use std::{
    collections::HashSet,
    io::{self, BufWriter, Write},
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
const SUBTITLE_CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const SUBTITLE_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(8);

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

pub(super) struct SubtitleAttachmentManager {
    file_loaded: bool,
    headers_non_empty: bool,
    primary_lang: String,
    secondary_lang: String,
    attached_urls: HashSet<String>,
    selected_primary: bool,
    selected_any: bool,
    user_selected_sub: bool,
    pending: Vec<Subtitle>,
    next_file_idx: usize,
}

impl SubtitleAttachmentManager {
    pub(super) fn new(headers_non_empty: bool, primary_lang: &str, secondary_lang: &str) -> Self {
        Self {
            file_loaded: false,
            headers_non_empty,
            primary_lang: primary_lang.trim().to_owned(),
            secondary_lang: secondary_lang.trim().to_owned(),
            attached_urls: HashSet::new(),
            selected_primary: false,
            selected_any: false,
            user_selected_sub: false,
            pending: Vec::new(),
            next_file_idx: 0,
        }
    }

    pub(super) fn mark_user_selected_sub(&mut self) {
        self.user_selected_sub = true;
    }

    pub(super) fn plan_batch(
        &mut self,
        incoming: &[Subtitle],
    ) -> Vec<(url::Url, &'static str, String)> {
        let mut unique = Vec::new();
        for subtitle in incoming {
            if !matches!(subtitle.url.scheme(), "http" | "https") {
                continue;
            }
            if self.attached_urls.insert(subtitle.url.as_str().to_owned()) {
                unique.push(subtitle);
            }
        }
        if unique.is_empty() {
            return Vec::new();
        }

        let can_select_primary = !self.user_selected_sub && !self.selected_primary;
        let can_select_fallback = !self.user_selected_sub && !self.selected_any;
        let has_primary_in_batch = !self.primary_lang.is_empty()
            && unique
                .iter()
                .any(|s| self.primary_lang.eq_ignore_ascii_case(&s.lang));

        let mut planned = Vec::with_capacity(unique.len());
        for subtitle in unique {
            let matches_primary = !self.primary_lang.is_empty()
                && self.primary_lang.eq_ignore_ascii_case(&subtitle.lang);
            let matches_secondary = !self.secondary_lang.is_empty()
                && self.secondary_lang.eq_ignore_ascii_case(&subtitle.lang);
            let should_select = if can_select_primary && matches_primary {
                !self.selected_primary
            } else if can_select_fallback && !has_primary_in_batch {
                if !self.secondary_lang.is_empty() {
                    !self.selected_any && matches_secondary
                } else {
                    !self.selected_any && self.primary_lang.is_empty()
                }
            } else {
                false
            };
            let mode = if should_select {
                self.selected_any = true;
                if matches_primary {
                    self.selected_primary = true;
                }
                "select"
            } else {
                "auto"
            };
            planned.push((subtitle.url.clone(), mode, subtitle.lang.clone()));
        }
        planned
    }

    fn dispatch_planned(
        &mut self,
        planned: Vec<(url::Url, &'static str, String)>,
        ipc_writer: &Arc<Mutex<UnixStream>>,
        session_done: &Arc<AtomicBool>,
        temp_dirs: &Arc<Mutex<Vec<Arc<tempfile::TempDir>>>>,
    ) -> io::Result<()> {
        if planned.is_empty() || session_done.load(Ordering::Acquire) {
            return Ok(());
        }
        if !self.headers_non_empty {
            let mut guard = ipc_writer.lock().unwrap_or_else(|e| e.into_inner());
            let mut writer = BufWriter::new(&mut *guard);
            for (url, mode, lang) in planned {
                write_command(
                    &mut writer,
                    json!(["sub-add", url.as_str(), mode, lang, lang]),
                    None,
                )?;
            }
            writer.flush()?;
        } else {
            let start_idx = self.next_file_idx;
            self.next_file_idx = self.next_file_idx.saturating_add(planned.len());
            if let Some(dir) = spawn_headerless_subtitle_loader_from(
                planned,
                start_idx,
                Arc::clone(ipc_writer),
                Arc::clone(session_done),
            ) {
                temp_dirs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(dir);
            }
        }
        Ok(())
    }

    pub(super) fn on_file_loaded(
        &mut self,
        initial: &[Subtitle],
        ipc_writer: &Arc<Mutex<UnixStream>>,
        session_done: &Arc<AtomicBool>,
        temp_dirs: &Arc<Mutex<Vec<Arc<tempfile::TempDir>>>>,
    ) -> io::Result<()> {
        if self.file_loaded {
            return Ok(());
        }
        self.file_loaded = true;
        let mut combined = Vec::with_capacity(initial.len() + self.pending.len());
        combined.extend_from_slice(initial);
        combined.append(&mut self.pending);
        let planned = self.plan_batch(&combined);
        self.dispatch_planned(planned, ipc_writer, session_done, temp_dirs)
    }

    pub(super) fn on_late_subtitles(
        &mut self,
        incoming: Vec<Subtitle>,
        ipc_writer: &Arc<Mutex<UnixStream>>,
        session_done: &Arc<AtomicBool>,
        temp_dirs: &Arc<Mutex<Vec<Arc<tempfile::TempDir>>>>,
    ) -> io::Result<()> {
        if incoming.is_empty() {
            return Ok(());
        }
        if !self.file_loaded {
            self.pending.extend(incoming);
            return Ok(());
        }
        let planned = self.plan_batch(&incoming);
        self.dispatch_planned(planned, ipc_writer, session_done, temp_dirs)
    }
}

fn subtitle_http_client() -> Option<reqwest::blocking::Client> {
    static CLIENT: OnceLock<Option<reqwest::blocking::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::http::external_with_connect_timeout(
                SUBTITLE_CONNECT_TIMEOUT,
                SUBTITLE_DOWNLOAD_TIMEOUT,
            )
            .ok()
        })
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

fn spawn_headerless_subtitle_loader_from(
    planned: Vec<(url::Url, &'static str, String)>,
    start_idx: usize,
    ipc_writer: Arc<Mutex<UnixStream>>,
    session_done: Arc<AtomicBool>,
) -> Option<Arc<tempfile::TempDir>> {
    if planned.is_empty() {
        return None;
    }
    let (selected, auto): (Vec<_>, Vec<_>) = planned
        .into_iter()
        .enumerate()
        .map(|(offset, (url, mode, lang))| PlannedSubtitle {
            idx: start_idx.saturating_add(offset),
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
        let downloaded_auto =
            crate::http::parallel_map_bounded(&auto, MAX_PARALLEL_SUBTITLE_DOWNLOADS, |item| {
                download_subtitle(&client, item, worker_dir.path(), &session_done)
            });
        for sub in downloaded_auto.into_iter().flatten() {
            if session_done.load(Ordering::Acquire) || !send_sub_add(&ipc_writer, &sub) {
                break;
            }
        }
    });
    Some(temp_dir)
}
