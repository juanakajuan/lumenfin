use super::{Track, ipc::send};
use crate::addon::Subtitle;
use serde_json::json;
use std::{
    collections::HashSet,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SubSelectionRank {
    None = 0,
    Fallback = 1,
    Secondary = 2,
    Primary = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PlannedSubtitle {
    pub(super) idx: usize,
    pub(super) url: url::Url,
    pub(super) mode: &'static str,
    pub(super) lang: String,
}

pub(super) struct PlannedBatch {
    pub(super) items: Vec<PlannedSubtitle>,
    pub(super) temp_dir: Arc<tempfile::TempDir>,
}

pub(super) struct SubtitleCoordinator {
    primary_lang: String,
    secondary_lang: String,
    loaded: bool,
    user_selected_sub: Arc<AtomicBool>,
    selected_rank: SubSelectionRank,
    seen_urls: HashSet<String>,
    pending_subs: Vec<Subtitle>,
    temp_dir: Option<Arc<tempfile::TempDir>>,
    next_file_idx: usize,
}

impl SubtitleCoordinator {
    pub(super) fn new(
        primary_lang: &str,
        secondary_lang: &str,
        user_selected_sub: Arc<AtomicBool>,
    ) -> Self {
        Self {
            primary_lang: primary_lang.trim().to_owned(),
            secondary_lang: secondary_lang.trim().to_owned(),
            loaded: false,
            user_selected_sub,
            selected_rank: SubSelectionRank::None,
            seen_urls: HashSet::new(),
            pending_subs: Vec::new(),
            temp_dir: None,
            next_file_idx: 0,
        }
    }

    fn lang_rank(&self, lang: &str) -> SubSelectionRank {
        let lang = lang.trim();
        if !self.primary_lang.is_empty() && self.primary_lang.eq_ignore_ascii_case(lang) {
            SubSelectionRank::Primary
        } else if !self.secondary_lang.is_empty() && self.secondary_lang.eq_ignore_ascii_case(lang)
        {
            SubSelectionRank::Secondary
        } else if self.primary_lang.is_empty() && self.secondary_lang.is_empty() {
            SubSelectionRank::Fallback
        } else {
            SubSelectionRank::None
        }
    }

    pub(super) fn mark_user_selected(&self) {
        self.user_selected_sub.store(true, Ordering::Release);
    }

    pub(super) fn observe_tracks(&mut self, tracks: &[Track]) {
        if self.user_selected_sub.load(Ordering::Acquire) {
            return;
        }
        for track in tracks {
            if track.kind == "sub" && track.selected {
                let rank = self.lang_rank(&track.lang);
                if rank > self.selected_rank {
                    self.selected_rank = rank;
                }
            }
        }
    }

    pub(super) fn plan_items(&mut self, subs: &[Subtitle]) -> Vec<PlannedSubtitle> {
        let mut candidates = Vec::new();
        for subtitle in subs {
            if !matches!(subtitle.url.scheme(), "http" | "https") {
                continue;
            }
            if !self.seen_urls.insert(subtitle.url.as_str().to_owned()) {
                continue;
            }
            candidates.push(subtitle);
        }
        if candidates.is_empty() {
            return Vec::new();
        }
        let best_batch_rank = candidates
            .iter()
            .map(|s| self.lang_rank(&s.lang))
            .max()
            .unwrap_or(SubSelectionRank::None);
        let allow_select =
            !self.user_selected_sub.load(Ordering::Acquire) && best_batch_rank > self.selected_rank;
        let mut selected_one = false;
        let mut planned = Vec::with_capacity(candidates.len());
        for subtitle in candidates {
            let mode = if allow_select
                && !selected_one
                && self.lang_rank(&subtitle.lang) == best_batch_rank
            {
                selected_one = true;
                self.selected_rank = best_batch_rank;
                "select"
            } else {
                "auto"
            };
            let idx = self.next_file_idx;
            self.next_file_idx += 1;
            planned.push(PlannedSubtitle {
                idx,
                url: subtitle.url.clone(),
                mode,
                lang: subtitle.lang.clone(),
            });
        }
        planned
    }

    fn make_batch(&mut self, items: Vec<PlannedSubtitle>) -> Option<PlannedBatch> {
        if items.is_empty() {
            return None;
        }
        let temp_dir = if let Some(dir) = &self.temp_dir {
            Arc::clone(dir)
        } else {
            let dir = Arc::new(
                tempfile::Builder::new()
                    .prefix("lumenfin-subs-")
                    .tempdir()
                    .ok()?,
            );
            self.temp_dir = Some(Arc::clone(&dir));
            dir
        };
        Some(PlannedBatch { items, temp_dir })
    }

    pub(super) fn on_file_loaded(&mut self, initial_subs: &[Subtitle]) -> Option<PlannedBatch> {
        if self.loaded {
            return None;
        }
        self.loaded = true;
        let mut combined = Vec::with_capacity(initial_subs.len() + self.pending_subs.len());
        combined.extend_from_slice(initial_subs);
        combined.append(&mut self.pending_subs);
        let items = self.plan_items(&combined);
        self.make_batch(items)
    }

    pub(super) fn on_add_subtitles(&mut self, subs: Vec<Subtitle>) -> Option<PlannedBatch> {
        if !self.loaded {
            self.pending_subs.extend(subs);
            return None;
        }
        let items = self.plan_items(&subs);
        self.make_batch(items)
    }

    pub(super) fn temp_dir(&self) -> Option<Arc<tempfile::TempDir>> {
        self.temp_dir.clone()
    }
}

fn subtitle_http_client() -> Option<reqwest::blocking::Client> {
    static CLIENT: OnceLock<Option<reqwest::blocking::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| crate::http::external(Duration::from_secs(15)).ok())
        .clone()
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

fn send_sub_add(
    ipc_writer: &Mutex<UnixStream>,
    sub: &DownloadedSubtitle,
    user_selected_sub: &AtomicBool,
) -> bool {
    let Some(path_str) = sub.path.to_str() else {
        return true;
    };
    let mode = if sub.mode == "select" && user_selected_sub.load(Ordering::Acquire) {
        "auto"
    } else {
        sub.mode
    };
    send(
        ipc_writer,
        json!(["sub-add", path_str, mode, sub.lang, sub.lang]),
        None,
    )
    .is_ok()
}

pub(super) fn spawn_subtitle_loader(
    batch: PlannedBatch,
    ipc_writer: Arc<Mutex<UnixStream>>,
    session_done: Arc<AtomicBool>,
    user_selected_sub: Arc<AtomicBool>,
) {
    let (selected, auto): (Vec<_>, Vec<_>) = batch
        .items
        .into_iter()
        .partition(|item| item.mode == "select");
    let worker_dir = batch.temp_dir;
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
                && !send_sub_add(&ipc_writer, &downloaded, &user_selected_sub)
            {
                return;
            }
        }
        if auto.is_empty() || session_done.load(Ordering::Acquire) {
            return;
        }
        let worker_count = auto.len().min(MAX_PARALLEL_SUBTITLE_DOWNLOADS);
        if worker_count <= 1 {
            for item in &auto {
                if session_done.load(Ordering::Acquire) {
                    return;
                }
                if let Some(downloaded) =
                    download_subtitle(&client, item, worker_dir.path(), &session_done)
                    && !send_sub_add(&ipc_writer, &downloaded, &user_selected_sub)
                {
                    return;
                }
            }
            return;
        }
        let next_index = AtomicUsize::new(0);
        let ipc_failed = AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..worker_count {
                let client = &client;
                let auto = &auto;
                let worker_dir = worker_dir.path();
                let session_done = &session_done;
                let user_selected_sub = &user_selected_sub;
                let ipc_writer = &ipc_writer;
                let next_index = &next_index;
                let ipc_failed = &ipc_failed;
                scope.spawn(move || {
                    loop {
                        if session_done.load(Ordering::Acquire)
                            || ipc_failed.load(Ordering::Acquire)
                        {
                            break;
                        }
                        let idx = next_index.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = auto.get(idx) else {
                            break;
                        };
                        if let Some(downloaded) =
                            download_subtitle(client, item, worker_dir, session_done)
                            && !send_sub_add(ipc_writer, &downloaded, user_selected_sub)
                        {
                            ipc_failed.store(true, Ordering::Release);
                            break;
                        }
                    }
                });
            }
        });
    });
}
