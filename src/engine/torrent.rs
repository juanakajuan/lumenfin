use super::http::CancelSignal;
use crate::store::TorrentProfile;
use librqbit::{
    AddTorrent, AddTorrentOptions, ManagedTorrent, Session as RqSession, api::TorrentIdOrHash,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

pub(super) type ManagedTorrentHandle = Arc<ManagedTorrent>;
type ResolvedFileKey = (String, Option<usize>, Vec<String>);
type ResolvedFileInfo = (usize, String, u64);

pub(super) const DIR_SIZE_CACHE_TTL: Duration = Duration::from_secs(15);

const VIDEO_EXTS: &[&str] = &[
    "mkv", "mp4", "m4v", "webm", "avi", "mov", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg", "ogv",
];

pub(super) struct EngineState {
    pub(super) profile: TorrentProfile,
    pub(super) cache_limit_bytes: Option<u64>,
    pub(super) active_hash: Option<String>,
    pub(super) active_file: Option<String>,
    pub(super) lru: VecDeque<String>,
    pub(super) handles: HashMap<String, ManagedTorrentHandle>,
    pub(super) selected_files: HashMap<String, usize>,
    pub(super) resolved_files: HashMap<ResolvedFileKey, ResolvedFileInfo>,
    pub(super) init_locks: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
    pub(super) cached_dir_size: Option<(Instant, u64)>,
}

impl EngineState {
    pub(super) fn new(profile: TorrentProfile, cache_limit_bytes: Option<u64>) -> Self {
        Self {
            profile,
            cache_limit_bytes,
            active_hash: None,
            active_file: None,
            lru: VecDeque::new(),
            handles: HashMap::new(),
            selected_files: HashMap::new(),
            resolved_files: HashMap::new(),
            init_locks: HashMap::new(),
            cached_dir_size: None,
        }
    }

    pub(super) fn invalidate_hash(&mut self, hash: &str) {
        self.selected_files.remove(hash);
        self.resolved_files.retain(|(h, _, _), _| h != hash);
        self.cached_dir_size = None;
    }

    pub(super) fn touch_lru(&mut self, hash: &str) {
        self.lru.retain(|h| h != hash);
        self.lru.push_back(hash.to_owned());
    }

    pub(super) fn lock_for(&mut self, hash: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.init_locks
            .entry(hash.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    pub(super) fn prune_init_locks(&mut self) {
        self.init_locks
            .retain(|_, lock| Arc::strong_count(lock) > 1);
    }
}

pub(super) struct TorrentRequest<'a> {
    pub(super) info_hash: &'a str,
    pub(super) explicit_idx: Option<usize>,
    pub(super) trackers: &'a [String],
    pub(super) file_must_include: &'a [String],
    pub(super) initial_peers: &'a [SocketAddr],
}

pub(super) struct PreparedTorrentFile {
    pub(super) handle: ManagedTorrentHandle,
    pub(super) file_id: usize,
    pub(super) file_name: String,
    pub(super) file_len: u64,
}

pub(super) fn hex_info_hash(handle: &ManagedTorrentHandle) -> String {
    handle.info_hash().as_string()
}

pub(super) fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                total = total.saturating_add(dir_size(&p));
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn is_video_filename(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    ext.as_deref().is_some_and(|e| VIDEO_EXTS.contains(&e))
}

pub(super) fn mime_for_filename(name: &str) -> &'static str {
    crate::media_id::mime_for_path_or_url(name, "application/octet-stream")
}

pub(super) fn select_target_file(
    files: &[(usize, String, u64)],
    explicit_idx: Option<usize>,
    file_must_include: &[String],
) -> Option<(usize, String, u64)> {
    if files.is_empty() {
        return None;
    }
    if let Some(idx) = explicit_idx
        && let Some(found) = files.iter().find(|(i, _, _)| *i == idx)
    {
        return Some(found.clone());
    }

    let video_files: Vec<&(usize, String, u64)> = files
        .iter()
        .filter(|(_, name, _)| is_video_filename(name))
        .collect();
    let pool: Vec<&(usize, String, u64)> = if video_files.is_empty() {
        files.iter().collect()
    } else {
        video_files
    };

    if !file_must_include.is_empty() {
        let matchers: Vec<(Option<regex::Regex>, String)> = file_must_include
            .iter()
            .filter(|s| !s.trim().is_empty())
            .map(|pat| {
                let re = regex::RegexBuilder::new(pat)
                    .case_insensitive(true)
                    .size_limit(256 * 1024)
                    .build()
                    .ok();
                (re, pat.to_ascii_lowercase())
            })
            .collect();
        if !matchers.is_empty() {
            let matching: Vec<&(usize, String, u64)> = pool
                .iter()
                .copied()
                .filter(|(_, name, _)| {
                    let lower = name.to_ascii_lowercase();
                    matchers.iter().any(|(re, lit)| {
                        re.as_ref().is_some_and(|r| r.is_match(name)) || lower.contains(lit)
                    })
                })
                .collect();
            if let Some(best) = matching.into_iter().max_by_key(|(_, _, len)| *len) {
                return Some(best.clone());
            }
        }
    }

    let non_sample: Vec<&(usize, String, u64)> = pool
        .iter()
        .copied()
        .filter(|(_, name, _)| !name.to_ascii_lowercase().contains("sample"))
        .collect();
    let candidates = if non_sample.is_empty() {
        pool
    } else {
        non_sample
    };
    candidates
        .into_iter()
        .max_by_key(|(_, _, len)| *len)
        .cloned()
}

async fn cleanup_dead_handle(
    session: &Arc<RqSession>,
    state: &Arc<Mutex<EngineState>>,
    info_hash: &str,
    handle: &ManagedTorrentHandle,
) {
    if let Ok(mut st) = state.lock()
        && st
            .handles
            .get(info_hash)
            .is_some_and(|h| Arc::ptr_eq(h, handle))
    {
        st.invalidate_hash(info_hash);
        st.handles.remove(info_hash);
        st.selected_files.remove(info_hash);
        st.lru.retain(|h| h != info_hash);
        if st.active_hash.as_deref() == Some(info_hash) {
            st.active_hash = None;
            st.active_file = None;
        }
    }
    let _ = session.delete(TorrentIdOrHash::Id(handle.id()), true).await;
}

async fn ensure_initialized_handle(
    session: &Arc<RqSession>,
    state: &Arc<Mutex<EngineState>>,
    cancel: &mut CancelSignal<'_>,
    info_hash: &str,
    trackers: &[String],
    initial_peers: &[SocketAddr],
) -> Result<(ManagedTorrentHandle, bool), String> {
    let (existing_handle, peer_limit) = {
        let st = state
            .lock()
            .map_err(|_| "Engine lock poisoned".to_owned())?;
        (st.handles.get(info_hash).cloned(), st.profile.peer_limit())
    };

    let (handle, newly_added) = if let Some(h) = existing_handle {
        let _ = session.unpause(&h).await;
        (h, false)
    } else {
        let mut magnet = format!("magnet:?xt=urn:btih:{info_hash}");
        for tr in trackers {
            magnet.push_str("&tr=");
            for chunk in url::form_urlencoded::byte_serialize(tr.as_bytes()) {
                magnet.push_str(chunk);
            }
        }
        let opts = AddTorrentOptions {
            paused: false,
            overwrite: true,
            sub_folder: Some(info_hash.to_owned()),
            peer_limit: Some(peer_limit),
            trackers: if trackers.is_empty() {
                None
            } else {
                Some(trackers.to_vec())
            },
            initial_peers: if initial_peers.is_empty() {
                None
            } else {
                Some(initial_peers.to_vec())
            },
            ..Default::default()
        };
        let added = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("Client disconnected".to_owned()),
            res = session.add_torrent(AddTorrent::from_url(magnet), Some(opts)) => {
                res.map_err(|e| format!("Failed to start torrent {info_hash}: {e}"))?
            }
        };
        let h = added
            .into_handle()
            .ok_or_else(|| "Torrent returned no handle.".to_owned())?;
        if let Ok(mut st) = state.lock() {
            st.handles.insert(info_hash.to_owned(), h.clone());
        }
        (h, true)
    };

    let start_wait = Instant::now();
    let init_res = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            if newly_added {
                cleanup_dead_handle(session, state, info_hash, &handle).await;
            }
            return Err("Client disconnected".to_owned());
        }
        res = tokio::time::timeout(Duration::from_secs(45), handle.wait_until_initialized()) => res,
    };

    match init_res {
        Ok(Ok(())) => Ok((handle, newly_added)),
        Ok(Err(e)) => {
            cleanup_dead_handle(session, state, info_hash, &handle).await;
            Err(format!("Torrent initialization failed: {e}"))
        }
        Err(_) => {
            cleanup_dead_handle(session, state, info_hash, &handle).await;
            Err(format!(
                "Timed out waiting for torrent peers/metadata after {}s.",
                start_wait.elapsed().as_secs()
            ))
        }
    }
}

async fn resolve_and_select_file(
    session: &Arc<RqSession>,
    state: &Arc<Mutex<EngineState>>,
    cancel: &mut CancelSignal<'_>,
    info_hash: &str,
    handle: &ManagedTorrentHandle,
    explicit_idx: Option<usize>,
    file_must_include: &[String],
) -> Result<(usize, String, u64), String> {
    let cache_key = (
        info_hash.to_owned(),
        explicit_idx,
        file_must_include.to_vec(),
    );
    let cached_file = state
        .lock()
        .ok()
        .and_then(|st| st.resolved_files.get(&cache_key).cloned());
    let (file_id, file_name, file_len) = if let Some(found) = cached_file {
        found
    } else {
        let files: Vec<(usize, String, u64)> = handle
            .with_metadata(|meta| {
                meta.file_infos
                    .iter()
                    .enumerate()
                    .map(|(i, fi)| {
                        (
                            i,
                            fi.relative_filename.to_string_lossy().into_owned(),
                            fi.len,
                        )
                    })
                    .collect()
            })
            .map_err(|e| format!("Torrent metadata unavailable: {e}"))?;

        let found = select_target_file(&files, explicit_idx, file_must_include)
            .ok_or_else(|| "Torrent contains no playable files.".to_owned())?;
        if let Ok(mut st) = state.lock()
            && st
                .handles
                .get(info_hash)
                .is_some_and(|h| Arc::ptr_eq(h, handle))
        {
            st.resolved_files.insert(cache_key, found.clone());
        }
        found
    };

    if cancel.is_cancelled_now().await {
        return Err("Client disconnected".to_owned());
    }

    let already_selected = state
        .lock()
        .ok()
        .is_some_and(|st| st.selected_files.get(info_hash) == Some(&file_id));
    if !already_selected {
        let mut only = HashSet::new();
        only.insert(file_id);
        let update_res = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("Client disconnected".to_owned()),
            res = session.update_only_files(handle, &only) => res,
        };
        if update_res.is_ok()
            && let Ok(mut st) = state.lock()
            && st
                .handles
                .get(info_hash)
                .is_some_and(|h| Arc::ptr_eq(h, handle))
        {
            st.selected_files.insert(info_hash.to_owned(), file_id);
        }
    }

    Ok((file_id, file_name, file_len))
}

#[expect(
    clippy::too_many_arguments,
    reason = "Phase helper passes session/state/cache context and resolved torrent metadata explicitly without a wrapper struct."
)]
async fn activate_and_evict(
    session: &Arc<RqSession>,
    state: &Arc<Mutex<EngineState>>,
    cache_dir: &Path,
    cancel: &mut CancelSignal<'_>,
    info_hash: &str,
    handle: &ManagedTorrentHandle,
    file_name: &str,
    newly_added: bool,
) -> Result<(), String> {
    if cancel.is_cancelled_now().await {
        return Err("Client disconnected".to_owned());
    }

    let (to_pause, switched_hash): (Vec<ManagedTorrentHandle>, bool) = {
        let mut st = state
            .lock()
            .map_err(|_| "Engine lock poisoned".to_owned())?;
        if !st
            .handles
            .get(info_hash)
            .is_some_and(|h| Arc::ptr_eq(h, handle))
        {
            return Err("Torrent was removed from cache.".to_owned());
        }
        let switched_hash = st.active_hash.as_deref() != Some(info_hash);
        st.touch_lru(info_hash);
        st.active_hash = Some(info_hash.to_owned());
        st.active_file = Some(file_name.to_owned());
        if newly_added || switched_hash {
            st.cached_dir_size = None;
        }
        let to_pause = if switched_hash {
            st.handles
                .iter()
                .filter(|(h, _)| h.as_str() != info_hash)
                .map(|(_, handle)| handle.clone())
                .collect()
        } else {
            Vec::new()
        };
        (to_pause, switched_hash)
    };
    for old in to_pause {
        let _ = session.pause(&old).await;
    }

    if newly_added || switched_hash {
        enforce_cache_limit(session, state, cache_dir, Some(info_hash)).await;
    }

    Ok(())
}

pub(super) async fn prepare_torrent_file(
    session: &Arc<RqSession>,
    state: &Arc<Mutex<EngineState>>,
    cache_dir: &Path,
    cancel: &mut CancelSignal<'_>,
    req: TorrentRequest<'_>,
) -> Result<PreparedTorrentFile, String> {
    let TorrentRequest {
        info_hash,
        explicit_idx,
        trackers,
        file_must_include,
        initial_peers,
    } = req;
    if cancel.is_cancelled_now().await {
        return Err("Client disconnected".to_owned());
    }
    let init_lock = state
        .lock()
        .map_err(|_| "Engine lock poisoned".to_owned())?
        .lock_for(info_hash);
    let _guard = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err("Client disconnected".to_owned()),
        guard = init_lock.lock() => guard,
    };

    if cancel.is_cancelled_now().await {
        return Err("Client disconnected".to_owned());
    }

    let (handle, newly_added) =
        ensure_initialized_handle(session, state, cancel, info_hash, trackers, initial_peers)
            .await?;
    let (file_id, file_name, file_len) = resolve_and_select_file(
        session,
        state,
        cancel,
        info_hash,
        &handle,
        explicit_idx,
        file_must_include,
    )
    .await?;
    activate_and_evict(
        session,
        state,
        cache_dir,
        cancel,
        info_hash,
        &handle,
        &file_name,
        newly_added,
    )
    .await?;

    Ok(PreparedTorrentFile {
        handle,
        file_id,
        file_name,
        file_len,
    })
}

async fn dir_size_async(path: PathBuf) -> u64 {
    tokio::task::spawn_blocking(move || dir_size(&path))
        .await
        .unwrap_or(0)
}

async fn remove_path_async(path: PathBuf) {
    let _ = tokio::task::spawn_blocking(move || {
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    })
    .await;
}

pub(super) fn evict_untracked_entries(
    cache_dir: &Path,
    max_bytes: u64,
    protected: &HashSet<String>,
) {
    let mut used = dir_size(cache_dir);
    if used <= max_bytes {
        return;
    }
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    let mut untracked: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if protected.contains(&name) {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        untracked.push((mtime, entry.path()));
    }
    untracked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    for (_, path) in untracked {
        if used <= max_bytes {
            break;
        }
        let entry_bytes = if path.is_dir() {
            dir_size(&path)
        } else {
            path.metadata().map(|m| m.len()).unwrap_or(0)
        };
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
        used = used.saturating_sub(entry_bytes);
    }
}

pub(super) async fn enforce_cache_limit(
    session: &Arc<RqSession>,
    state: &Arc<Mutex<EngineState>>,
    cache_dir: &Path,
    keep_hash: Option<&str>,
) {
    let limit = match state.lock() {
        Ok(mut st) => {
            st.prune_init_locks();
            st.cache_limit_bytes
        }
        Err(_) => return,
    };
    let Some(max_bytes) = limit else {
        return;
    };

    loop {
        let used = dir_size_async(cache_dir.to_path_buf()).await;
        if used <= max_bytes {
            return;
        }
        let victim = state.lock().ok().and_then(|mut st| {
            let pos = st.lru.iter().position(|h| {
                keep_hash.is_none_or(|k| h != k) && st.active_hash.as_deref() != Some(h.as_str())
            })?;
            let hash = st.lru.remove(pos)?;
            st.invalidate_hash(&hash);
            let handle = st.handles.remove(&hash)?;
            Some((hash, handle))
        });
        let Some((victim_hash, handle)) = victim else {
            break;
        };
        let _ = session.delete(TorrentIdOrHash::Id(handle.id()), true).await;
        remove_path_async(cache_dir.join(&victim_hash)).await;
    }

    let protected: HashSet<String> = {
        let mut set = HashSet::new();
        if let Some(k) = keep_hash {
            set.insert(k.to_owned());
        }
        if let Ok(mut st) = state.lock() {
            st.prune_init_locks();
            if let Some(ref active) = st.active_hash {
                set.insert(active.clone());
            }
            for hash in st.handles.keys() {
                set.insert(hash.clone());
            }
        }
        set
    };

    let dir = cache_dir.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        evict_untracked_entries(&dir, max_bytes, &protected);
    })
    .await;
}
