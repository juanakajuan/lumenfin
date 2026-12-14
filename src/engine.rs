use crate::store::TorrentProfile;
use librqbit::{
    AddTorrent, AddTorrentOptions, DhtSessionConfig, ManagedTorrent, Session as RqSession,
    SessionOptions, api::TorrentIdOrHash,
};

type ManagedTorrentHandle = Arc<ManagedTorrent>;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::SeekFrom,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    runtime::Runtime,
    sync::watch,
};
use url::Url;

const DEFAULT_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://tracker.dler.org:6969/announce",
    "http://tracker.opentrackr.org:1337/announce",
];

const VIDEO_EXTS: &[&str] = &[
    "mkv", "mp4", "m4v", "webm", "avi", "mov", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg", "ogv",
];

#[derive(Clone, Debug, Default)]
pub struct EngineStats {
    pub online: bool,
    pub endpoint: String,
    pub cache_dir: String,
    pub cache_bytes_used: u64,
    pub active_torrents: usize,
    pub peers_live: u32,
    pub peers_seeders: u32,
    pub peers_seen: u32,
    pub download_mbps: f64,
    pub upload_mbps: f64,
    pub active_file: Option<String>,
    pub active_progress_pct: Option<f64>,
    pub error: Option<String>,
}

struct EngineState {
    profile: TorrentProfile,
    cache_limit_bytes: Option<u64>,
    active_hash: Option<String>,
    active_file: Option<String>,
    /// Most-recently-used torrent info hashes (back = newest).
    lru: VecDeque<String>,
    /// Map info_hash -> librqbit handle.
    handles: HashMap<String, ManagedTorrentHandle>,
    /// Per-hash mutex so concurrent HTTP probes from mpv don't race torrent initialization.
    init_locks: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
}

impl EngineState {
    fn new(profile: TorrentProfile, cache_limit_bytes: Option<u64>) -> Self {
        Self {
            profile,
            cache_limit_bytes,
            active_hash: None,
            active_file: None,
            lru: VecDeque::new(),
            handles: HashMap::new(),
            init_locks: HashMap::new(),
        }
    }

    fn touch_lru(&mut self, hash: &str) {
        self.lru.retain(|h| h != hash);
        self.lru.push_back(hash.to_owned());
    }

    fn lock_for(&mut self, hash: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.init_locks
            .entry(hash.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }
}

pub struct StreamingEngine {
    bind_addr: SocketAddr,
    cache_dir: PathBuf,
    session: Arc<RqSession>,
    state: Arc<Mutex<EngineState>>,
    shutdown_tx: watch::Sender<bool>,
    runtime: Mutex<Option<Runtime>>,
}

impl StreamingEngine {
    pub fn start(
        cache_dir: PathBuf,
        profile: TorrentProfile,
        cache_size_gb: Option<u32>,
    ) -> Result<Arc<Self>, String> {
        Self::start_with_dht(cache_dir, profile, cache_size_gb, true)
    }

    fn start_with_dht(
        cache_dir: PathBuf,
        profile: TorrentProfile,
        cache_size_gb: Option<u32>,
        enable_dht: bool,
    ) -> Result<Arc<Self>, String> {
        fs::create_dir_all(&cache_dir)
            .map_err(|e| format!("Cannot create torrent cache directory: {e}"))?;

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .thread_name("lumenfin-engine")
            .enable_all()
            .build()
            .map_err(|e| format!("Cannot start streaming runtime: {e}"))?;

        let cache_limit_bytes = cache_size_gb.map(|gb| u64::from(gb) * 1024 * 1024 * 1024);
        let peer_limit = profile.peer_limit();

        let (session, listener, bind_addr) = runtime.block_on(async {
            let mut opts = SessionOptions {
                dht: if enable_dht {
                    Some(DhtSessionConfig {
                        persistence: None,
                        ..Default::default()
                    })
                } else {
                    None
                },
                fastresume: cache_limit_bytes != Some(0),
                persistence: None,
                peer_limit: Some(peer_limit),
                disable_local_service_discovery: !enable_dht,
                client_name_and_version: Some("Lumenfin 0.1.0".into()),
                ..Default::default()
            };
            if enable_dht {
                for tr in DEFAULT_TRACKERS {
                    if let Ok(u) = Url::parse(tr) {
                        opts.trackers.insert(u);
                    }
                }
            }
            let session = RqSession::new_with_opts(cache_dir.clone(), opts)
                .await
                .map_err(|e| format!("Cannot initialize BitTorrent session: {e}"))?;
            let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
                .await
                .map_err(|e| format!("Cannot bind local HTTP streaming server: {e}"))?;
            let bind_addr = listener
                .local_addr()
                .map_err(|e| format!("Cannot inspect local server address: {e}"))?;
            Ok::<_, String>((session, listener, bind_addr))
        })?;

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let state = Arc::new(Mutex::new(EngineState::new(profile, cache_limit_bytes)));

        let srv_session = session.clone();
        let srv_state = state.clone();
        let srv_cache = cache_dir.clone();
        runtime.spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else {
                            continue;
                        };
                        let sess = srv_session.clone();
                        let st = srv_state.clone();
                        let cache = srv_cache.clone();
                        tokio::spawn(async move {
                            let _ = handle_http_connection(stream, sess, st, cache).await;
                        });
                    }
                }
            }
        });

        Ok(Arc::new(Self {
            bind_addr,
            cache_dir,
            session,
            state,
            shutdown_tx,
            runtime: Mutex::new(Some(runtime)),
        }))
    }

    pub fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}", self.bind_addr.port())
    }

    pub fn base_url(&self) -> Url {
        Url::parse(&format!("{}/", self.endpoint())).expect("valid localhost URL")
    }

    /// Rewrites canonical Stremio P2P URLs (`http://127.0.0.1:11470/<40hex>/<idx>?...`)
    /// to our live built-in Rust HTTP range streaming endpoint. Direct HTTP/HTTPS/Debrid
    /// URLs pass through unchanged.
    pub fn resolve_playback_url(&self, raw: &Url) -> Url {
        if let Some(rewritten) = rewrite_local_torrent_url(raw, &self.base_url()) {
            rewritten
        } else {
            raw.clone()
        }
    }

    /// Parses a `magnet:?xt=urn:btih:...` URI into a playable localhost HTTP stream URL
    /// served by our built-in Rust torrent engine.
    pub fn resolve_magnet(&self, magnet: &str) -> Result<Url, String> {
        magnet_to_engine_url(magnet, &self.base_url())
    }

    pub fn set_profile(&self, profile: TorrentProfile) {
        if let Ok(mut st) = self.state.lock() {
            st.profile = profile;
        }
    }

    pub fn set_cache_size_gb(&self, cache_size_gb: Option<u32>) {
        let limit = cache_size_gb.map(|gb| u64::from(gb) * 1024 * 1024 * 1024);
        if let Ok(mut st) = self.state.lock() {
            st.cache_limit_bytes = limit;
        }
        let session = self.session.clone();
        let state = self.state.clone();
        let cache_dir = self.cache_dir.clone();
        if let Ok(guard) = self.runtime.lock()
            && let Some(rt) = guard.as_ref()
        {
            rt.spawn(async move {
                enforce_cache_limit(&session, &state, &cache_dir, None).await;
            });
        }
    }

    pub fn clear_cache(&self) -> Result<(), String> {
        let session = self.session.clone();
        let state = self.state.clone();
        let cache_dir = self.cache_dir.clone();
        let guard = self
            .runtime
            .lock()
            .map_err(|_| "Engine state unavailable.".to_owned())?;
        let Some(rt) = guard.as_ref() else {
            return Err("Streaming engine is stopped.".into());
        };
        rt.block_on(async move {
            let ids: Vec<usize> = session.with_torrents(|it| it.map(|(id, _)| id).collect());
            for id in ids {
                let _ = session.delete(TorrentIdOrHash::Id(id), true).await;
            }
            if let Ok(mut st) = state.lock() {
                st.handles.clear();
                st.lru.clear();
                st.active_hash = None;
                st.active_file = None;
            }
            // Remove any leftover files inside cache_dir without deleting the directory itself.
            if let Ok(entries) = fs::read_dir(&cache_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        let _ = fs::remove_dir_all(path);
                    } else {
                        let _ = fs::remove_file(path);
                    }
                }
            }
        });
        Ok(())
    }

    pub fn stats(&self) -> EngineStats {
        let (active_hash, active_file) = self
            .state
            .lock()
            .map(|st| (st.active_hash.clone(), st.active_file.clone()))
            .unwrap_or((None, None));

        let (
            active_torrents,
            peers_live,
            peers_seeders,
            peers_seen,
            download_mbps,
            upload_mbps,
            active_progress_pct,
        ) = self.session.with_torrents(|torrents| {
            let mut active_torrents = 0usize;
            let mut peers_live = 0u32;
            let mut peers_seeders = 0u32;
            let mut peers_seen = 0u32;
            let mut download_mbps = 0.0f64;
            let mut upload_mbps = 0.0f64;
            let mut active_progress_pct = None;
            for (_id, handle) in torrents {
                active_torrents += 1;
                let st = handle.stats();
                if let Some(live) = &st.live {
                    peers_live = peers_live.saturating_add(live.snapshot.peer_stats.live);
                    peers_seeders =
                        peers_seeders.saturating_add(live.snapshot.peer_stats.live_seeders);
                    peers_seen = peers_seen.saturating_add(live.snapshot.peer_stats.seen);
                    download_mbps += live.download_speed.mbps;
                    upload_mbps += live.upload_speed.mbps;
                }
                if let Some(ref ah) = active_hash {
                    let h_str = hex_info_hash(handle);
                    if h_str == *ah && st.total_bytes > 0 {
                        active_progress_pct =
                            Some((st.progress_bytes as f64 / st.total_bytes as f64) * 100.0);
                    }
                }
            }
            (
                active_torrents,
                peers_live,
                peers_seeders,
                peers_seen,
                download_mbps,
                upload_mbps,
                active_progress_pct,
            )
        });

        EngineStats {
            online: true,
            endpoint: self.endpoint(),
            cache_dir: self.cache_dir.display().to_string(),
            cache_bytes_used: dir_size(&self.cache_dir),
            active_torrents,
            peers_live,
            peers_seeders,
            peers_seen,
            download_mbps,
            upload_mbps,
            active_file,
            active_progress_pct,
            error: None,
        }
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
        let clear_on_exit = self
            .state
            .lock()
            .ok()
            .is_some_and(|st| st.cache_limit_bytes == Some(0));
        if let Ok(mut guard) = self.runtime.lock()
            && let Some(rt) = guard.take()
        {
            let session = self.session.clone();
            let cache_dir = self.cache_dir.clone();
            // Run shutdown with a short timeout on a helper thread so exiting the app never hangs.
            let _ = thread::spawn(move || {
                rt.block_on(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(2), async {
                        if clear_on_exit {
                            let ids: Vec<usize> =
                                session.with_torrents(|it| it.map(|(id, _)| id).collect());
                            for id in ids {
                                let _ = session.delete(TorrentIdOrHash::Id(id), true).await;
                            }
                            let _ = fs::remove_dir_all(&cache_dir);
                        } else {
                            session.stop().await;
                        }
                    })
                    .await;
                });
                rt.shutdown_timeout(Duration::from_millis(400));
            })
            .join();
        }
    }
}

impl Drop for StreamingEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn default_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("lumenfin")
        .join("torrents")
}

pub fn is_local_torrent_url(url: &Url) -> bool {
    extract_torrent_route(url).is_some()
}

fn is_valid_hex_hash(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Extracts `(info_hash_lowercase, file_idx_str)` if a URL is either:
/// - `http://127.0.0.1:11470/<40hex>/<idx>` (Stremio canonical torrent URL)
/// - `http://127.0.0.1:<port>/torrent/<40hex>/<idx>` (Lumenfin built-in engine URL)
fn extract_torrent_route(url: &Url) -> Option<(String, String)> {
    if url.scheme() != "http" {
        return None;
    }
    let host = url.host_str()?;
    if host != "127.0.0.1" && host != "localhost" {
        return None;
    }
    let segs: Vec<&str> = url.path_segments()?.collect();
    match segs.as_slice() {
        ["torrent", hash, idx] if is_valid_hex_hash(hash) => {
            Some((hash.to_ascii_lowercase(), (*idx).to_owned()))
        }
        [hash, idx] if is_valid_hex_hash(hash) => {
            Some((hash.to_ascii_lowercase(), (*idx).to_owned()))
        }
        _ => None,
    }
}

pub fn rewrite_local_torrent_url(raw: &Url, engine_base: &Url) -> Option<Url> {
    let (hash, idx) = extract_torrent_route(raw)?;
    let mut target = engine_base.clone();
    target
        .path_segments_mut()
        .ok()?
        .clear()
        .extend(["torrent", hash.as_str(), idx.as_str()]);
    target.set_query(raw.query());
    Some(target)
}

pub fn magnet_to_engine_url(magnet: &str, engine_base: &Url) -> Result<Url, String> {
    let trimmed = magnet.trim();
    let parsed = Url::parse(trimmed).map_err(|_| "Invalid magnet link.".to_owned())?;
    if parsed.scheme() != "magnet" {
        return Err("Not a magnet link.".into());
    }
    let mut info_hash: Option<String> = None;
    let mut trackers: Vec<String> = Vec::new();
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "xt" => {
                if let Some(rest) = v
                    .strip_prefix("urn:btih:")
                    .or_else(|| v.strip_prefix("URN:BTIH:"))
                {
                    if is_valid_hex_hash(rest) {
                        info_hash = Some(rest.to_ascii_lowercase());
                    } else if let Some(hex) = decode_base32_btih(rest) {
                        info_hash = Some(hex);
                    }
                }
            }
            "tr" if !v.trim().is_empty() => trackers.push(v.into_owned()),
            _ => {}
        }
    }
    let hash = info_hash
        .ok_or_else(|| "Magnet link is missing a valid BitTorrent infoHash.".to_owned())?;
    let mut out = engine_base.clone();
    out.path_segments_mut()
        .map_err(|_| "Invalid engine base URL.".to_owned())?
        .clear()
        .extend(["torrent", hash.as_str(), "-1"]);
    if !trackers.is_empty() {
        let mut qp = out.query_pairs_mut();
        for tr in trackers {
            qp.append_pair("tr", &tr);
        }
    }
    Ok(out)
}

fn decode_base32_btih(input: &str) -> Option<String> {
    if input.len() != 32 {
        return None;
    }
    let mut bits = 0u64;
    let mut bit_count = 0u32;
    let mut bytes = Vec::with_capacity(20);
    for ch in input.bytes() {
        let val = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a',
            b'2'..=b'7' => ch - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | u64::from(val);
        bit_count += 5;
        if bit_count >= 8 {
            bit_count -= 8;
            bytes.push(((bits >> bit_count) & 0xff) as u8);
        }
    }
    if bytes.len() != 20 {
        return None;
    }
    let mut hex = String::with_capacity(40);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Some(hex)
}

fn hex_info_hash(handle: &ManagedTorrentHandle) -> String {
    handle.info_hash().as_string()
}

fn dir_size(path: &Path) -> u64 {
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

#[derive(Debug, PartialEq, Eq)]
enum ByteRange {
    Full,
    Partial { start: u64, end_inclusive: u64 },
    Unsatisfiable,
}

fn parse_range_header(header: Option<&str>, total_len: u64) -> ByteRange {
    let Some(raw) = header else {
        return ByteRange::Full;
    };
    let Some(spec) = raw.trim().strip_prefix("bytes=") else {
        return ByteRange::Full;
    };
    // Only handle the first range if multiple are comma-separated.
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((start_s, end_s)) = first.split_once('-') else {
        return ByteRange::Unsatisfiable;
    };
    if total_len == 0 {
        return ByteRange::Unsatisfiable;
    }
    let start_s = start_s.trim();
    let end_s = end_s.trim();
    if start_s.is_empty() {
        // Suffix range: bytes=-N
        let Ok(suffix) = end_s.parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if suffix == 0 {
            return ByteRange::Unsatisfiable;
        }
        let start = total_len.saturating_sub(suffix);
        ByteRange::Partial {
            start,
            end_inclusive: total_len - 1,
        }
    } else {
        let Ok(start) = start_s.parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if start >= total_len {
            return ByteRange::Unsatisfiable;
        }
        let end_inclusive = if end_s.is_empty() {
            total_len - 1
        } else {
            let Ok(end) = end_s.parse::<u64>() else {
                return ByteRange::Unsatisfiable;
            };
            if end < start {
                return ByteRange::Unsatisfiable;
            }
            end.min(total_len - 1)
        };
        ByteRange::Partial {
            start,
            end_inclusive,
        }
    }
}

fn is_video_filename(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    ext.as_deref().is_some_and(|e| VIDEO_EXTS.contains(&e))
}

fn mime_for_filename(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("mkv") => "video/x-matroska",
        Some("mp4" | "m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("avi") => "video/x-msvideo",
        Some("mov") => "video/quicktime",
        Some("ts" | "m2ts") => "video/mp2t",
        Some("wmv") => "video/x-ms-wmv",
        Some("flv") => "video/x-flv",
        Some("mpg" | "mpeg") => "video/mpeg",
        Some("ogv") => "video/ogg",
        _ => "application/octet-stream",
    }
}

fn select_target_file(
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

    // Prefer non-sample video files when available.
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

fn normalize_tracker(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix("tracker:").unwrap_or(trimmed).trim();
    if stripped.starts_with("dht:") {
        return None;
    }
    let parsed = Url::parse(stripped).ok()?;
    match parsed.scheme() {
        "udp" | "http" | "https" | "ws" | "wss" => Some(parsed.to_string()),
        _ => None,
    }
}

async fn write_simple_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

async fn handle_http_connection(
    mut stream: TcpStream,
    session: Arc<RqSession>,
    state: Arc<Mutex<EngineState>>,
    cache_dir: PathBuf,
) -> Result<(), String> {
    let (method, target, range_header) = {
        let mut reader = BufReader::new(&mut stream);
        let mut request_line = String::new();
        let read =
            tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut request_line))
                .await
                .map_err(|_| "HTTP request timeout".to_owned())?
                .map_err(|e| format!("HTTP read error: {e}"))?;
        if read == 0 {
            return Ok(());
        }
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_owned();
        let target = parts.next().unwrap_or("").to_owned();

        let mut range_header = None;
        let mut header_bytes = request_line.len();
        loop {
            let mut line = String::new();
            let n = reader
                .read_line(&mut line)
                .await
                .map_err(|e| format!("HTTP header error: {e}"))?;
            header_bytes += n;
            if n == 0 || line == "\r\n" || line == "\n" || header_bytes > 16 * 1024 {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.trim().eq_ignore_ascii_case("range")
            {
                range_header = Some(value.trim().to_owned());
            }
        }
        (method, target, range_header)
    };

    if method != "GET" && method != "HEAD" {
        let _ = write_simple_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            b"Method not allowed",
        )
        .await;
        return Ok(());
    }

    let full_url = Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|_| "Malformed request path".to_owned())?;

    if full_url.path() == "/health" {
        let body = br#"{"ok":true,"engine":"lumenfin-rust"}"#;
        let _ = write_simple_response(&mut stream, "200 OK", "application/json", body).await;
        return Ok(());
    }

    let Some((info_hash, idx_str)) = extract_torrent_route(&full_url) else {
        let _ =
            write_simple_response(&mut stream, "404 Not Found", "text/plain", b"Not found").await;
        return Ok(());
    };

    let explicit_idx: Option<usize> = if idx_str == "-1" {
        None
    } else {
        match idx_str.parse::<usize>() {
            Ok(i) => Some(i),
            Err(_) => {
                let _ = write_simple_response(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain",
                    b"Invalid file index",
                )
                .await;
                return Ok(());
            }
        }
    };

    let mut trackers: Vec<String> = Vec::new();
    let mut file_must_include: Vec<String> = Vec::new();
    let mut initial_peers: Vec<SocketAddr> = Vec::new();
    for (k, v) in full_url.query_pairs() {
        match k.as_ref() {
            "tr" => {
                if let Some(tr) = normalize_tracker(&v) {
                    trackers.push(tr);
                }
            }
            "f" => file_must_include.push(v.into_owned()),
            // Allow loopback-only peer hint for deterministic local testing.
            "peer" => {
                if let Ok(addr) = v.parse::<SocketAddr>()
                    && addr.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST)
                {
                    initial_peers.push(addr);
                }
            }
            _ => {}
        }
    }

    let (handle, file_id, file_name, file_len) = match prepare_torrent_file(
        &session,
        &state,
        &cache_dir,
        &info_hash,
        explicit_idx,
        &trackers,
        &file_must_include,
        &initial_peers,
    )
    .await
    {
        Ok(res) => res,
        Err(e) => {
            let _ = write_simple_response(
                &mut stream,
                "503 Service Unavailable",
                "text/plain",
                e.as_bytes(),
            )
            .await;
            return Err(e);
        }
    };

    let mime = mime_for_filename(&file_name);
    let range = parse_range_header(range_header.as_deref(), file_len);
    let (status_line, start, length, content_range_hdr) = match range {
        ByteRange::Unsatisfiable => {
            let hdr = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{file_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(hdr.as_bytes()).await;
            return Ok(());
        }
        ByteRange::Full => ("200 OK", 0u64, file_len, None),
        ByteRange::Partial {
            start,
            end_inclusive,
        } => (
            "206 Partial Content",
            start,
            end_inclusive - start + 1,
            Some(format!(
                "Content-Range: bytes {start}-{end_inclusive}/{file_len}\r\n"
            )),
        ),
    };

    let mut headers = format!(
        "HTTP/1.1 {status_line}\r\nAccept-Ranges: bytes\r\nContent-Type: {mime}\r\nContent-Length: {length}\r\nConnection: close\r\n"
    );
    if let Some(cr) = content_range_hdr {
        headers.push_str(&cr);
    }
    headers.push_str("\r\n");
    if stream.write_all(headers.as_bytes()).await.is_err() {
        return Ok(());
    }
    if method == "HEAD" || length == 0 {
        let _ = stream.flush().await;
        return Ok(());
    }

    let mut file_stream = match handle.stream(file_id).await {
        Ok(fs) => fs,
        Err(e) => return Err(format!("Cannot open torrent stream: {e}")),
    };
    if start > 0
        && let Err(e) = file_stream.seek(SeekFrom::Start(start)).await
    {
        return Err(format!("Seek failed: {e}"));
    }

    let mut remaining = length;
    let mut buf = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let want = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
        let n = match file_stream.read(&mut buf[..want]).await {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        if stream.write_all(&buf[..n]).await.is_err() {
            // Player closed connection on seek/stop — normal for mpv.
            break;
        }
        remaining -= n as u64;
    }
    let _ = stream.flush().await;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn prepare_torrent_file(
    session: &Arc<RqSession>,
    state: &Arc<Mutex<EngineState>>,
    cache_dir: &Path,
    info_hash: &str,
    explicit_idx: Option<usize>,
    trackers: &[String],
    file_must_include: &[String],
    initial_peers: &[SocketAddr],
) -> Result<(ManagedTorrentHandle, usize, String, u64), String> {
    let init_lock = state
        .lock()
        .map_err(|_| "Engine lock poisoned".to_owned())?
        .lock_for(info_hash);
    let _guard = init_lock.lock().await;

    let (existing_handle, peer_limit, switched_hash) = {
        let st = state
            .lock()
            .map_err(|_| "Engine lock poisoned".to_owned())?;
        (
            st.handles.get(info_hash).cloned(),
            st.profile.peer_limit(),
            st.active_hash.as_deref() != Some(info_hash),
        )
    };

    let handle = if let Some(h) = existing_handle {
        let _ = session.unpause(&h).await;
        h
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
        let added = session
            .add_torrent(AddTorrent::from_url(magnet), Some(opts))
            .await
            .map_err(|e| format!("Failed to start torrent {info_hash}: {e}"))?;
        let h = added
            .into_handle()
            .ok_or_else(|| "Torrent returned no handle.".to_owned())?;
        if let Ok(mut st) = state.lock() {
            st.handles.insert(info_hash.to_owned(), h.clone());
        }
        h
    };

    // Wait for torrent metadata from peers/DHT/trackers (45s ceiling).
    let start_wait = Instant::now();
    tokio::time::timeout(Duration::from_secs(45), handle.wait_until_initialized())
        .await
        .map_err(|_| {
            format!(
                "Timed out waiting for torrent peers/metadata after {}s.",
                start_wait.elapsed().as_secs()
            )
        })?
        .map_err(|e| format!("Torrent initialization failed: {e}"))?;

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

    let (file_id, file_name, file_len) =
        select_target_file(&files, explicit_idx, file_must_include)
            .ok_or_else(|| "Torrent contains no playable files.".to_owned())?;

    // Download only the selected video file instead of an entire season pack.
    let mut only = HashSet::new();
    only.insert(file_id);
    let _ = session.update_only_files(&handle, &only).await;

    // Pause other idle torrents when switching streams so bandwidth stays on the active video.
    let to_pause: Vec<ManagedTorrentHandle> = {
        let mut st = state
            .lock()
            .map_err(|_| "Engine lock poisoned".to_owned())?;
        st.touch_lru(info_hash);
        st.active_hash = Some(info_hash.to_owned());
        st.active_file = Some(file_name.clone());
        if switched_hash {
            st.handles
                .iter()
                .filter(|(h, _)| h.as_str() != info_hash)
                .map(|(_, handle)| handle.clone())
                .collect()
        } else {
            Vec::new()
        }
    };
    for old in to_pause {
        let _ = session.pause(&old).await;
    }

    enforce_cache_limit(session, state, cache_dir, Some(info_hash)).await;

    Ok((handle, file_id, file_name, file_len))
}

async fn enforce_cache_limit(
    session: &Arc<RqSession>,
    state: &Arc<Mutex<EngineState>>,
    cache_dir: &Path,
    keep_hash: Option<&str>,
) {
    let limit = match state.lock() {
        Ok(st) => st.cache_limit_bytes,
        Err(_) => return,
    };
    let Some(max_bytes) = limit else {
        return;
    };

    loop {
        let used = dir_size(cache_dir);
        if used <= max_bytes {
            break;
        }
        let victim = state.lock().ok().and_then(|mut st| {
            let pos = st
                .lru
                .iter()
                .position(|h| keep_hash.is_none_or(|k| h != k))?;
            let hash = st.lru.remove(pos)?;
            let handle = st.handles.remove(&hash)?;
            Some((hash, handle))
        });
        let Some((victim_hash, handle)) = victim else {
            break;
        };
        let _ = session.delete(TorrentIdOrHash::Id(handle.id()), true).await;
        let _ = fs::remove_dir_all(cache_dir.join(&victim_hash));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librqbit::{
        CreateTorrentOptions, ListenerOptions, create_torrent, spawn_utils::BlockingSpawner,
    };

    #[test]
    fn rewrites_stremio_local_and_magnet_urls() {
        let base = Url::parse("http://127.0.0.1:41234/").unwrap();
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let stremio_url = Url::parse(&format!(
            "http://127.0.0.1:11470/{hash}/2?tr=tracker%3Audp%3A%2F%2Fexample.com%3A80&f=S01E02"
        ))
        .unwrap();
        let rewritten = rewrite_local_torrent_url(&stremio_url, &base).unwrap();
        assert_eq!(
            rewritten.as_str(),
            format!(
                "http://127.0.0.1:41234/torrent/{hash}/2?tr=tracker%3Audp%3A%2F%2Fexample.com%3A80&f=S01E02"
            )
        );
        assert!(is_local_torrent_url(&stremio_url));
        assert!(is_local_torrent_url(&rewritten));
        assert!(!is_local_torrent_url(
            &Url::parse("https://cdn.example.org/video.mp4").unwrap()
        ));

        let magnet_hex = format!("magnet:?xt=urn:btih:{hash}&tr=udp://tracker.test:1337/announce");
        let resolved = magnet_to_engine_url(&magnet_hex, &base).unwrap();
        assert_eq!(resolved.path(), format!("/torrent/{hash}/-1"));

        // Base32 BTIH (32 'A's = 20 zero bytes = 40 '0's)
        let magnet_b32 = "magnet:?xt=urn:btih:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let resolved_b32 = magnet_to_engine_url(magnet_b32, &base).unwrap();
        assert_eq!(
            resolved_b32.path(),
            "/torrent/0000000000000000000000000000000000000000/-1"
        );
    }

    #[test]
    fn parses_http_ranges_correctly() {
        assert_eq!(parse_range_header(None, 1000), ByteRange::Full);
        assert_eq!(
            parse_range_header(Some("bytes=0-99"), 1000),
            ByteRange::Partial {
                start: 0,
                end_inclusive: 99
            }
        );
        assert_eq!(
            parse_range_header(Some("bytes=500-"), 1000),
            ByteRange::Partial {
                start: 500,
                end_inclusive: 999
            }
        );
        assert_eq!(
            parse_range_header(Some("bytes=-200"), 1000),
            ByteRange::Partial {
                start: 800,
                end_inclusive: 999
            }
        );
        assert_eq!(
            parse_range_header(Some("bytes=1000-1050"), 1000),
            ByteRange::Unsatisfiable
        );
    }

    #[test]
    fn selects_best_video_file_and_respects_filters() {
        let files = vec![
            (0, "README.txt".into(), 2048),
            (1, "Show.S01E01.sample.mkv".into(), 50_000),
            (2, "Show.S01E01.1080p.mkv".into(), 400_000),
            (3, "Show.S01E02.1080p.mkv".into(), 500_000),
        ];
        // Largest non-sample video when no filter
        assert_eq!(select_target_file(&files, None, &[]).unwrap().0, 3);
        // Explicit fileIdx wins
        assert_eq!(select_target_file(&files, Some(1), &[]).unwrap().0, 1);
        // fileMustInclude regex selects matching episode
        assert_eq!(
            select_target_file(&files, None, &["S01E01.*1080p".into()])
                .unwrap()
                .0,
            2
        );
    }

    #[test]
    fn streams_local_torrent_over_http_with_range_seeking() {
        // 1. Create a real multi-file torrent on disk (README + synthetic MKV video).
        let seed_dir = tempfile::tempdir().unwrap();
        let payload: Vec<u8> = (0u32..32_768)
            .map(|i| ((i.wrapping_mul(31) ^ (i >> 3)) & 0xff) as u8)
            .collect();
        fs::write(seed_dir.path().join("README.txt"), b"ignore me").unwrap();
        fs::write(seed_dir.path().join("movie.mkv"), &payload).unwrap();

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();

        let (seeder, peer_addr, info_hash) = rt.block_on(async {
            let torrent = create_torrent(
                seed_dir.path(),
                CreateTorrentOptions {
                    name: Some("test-movie"),
                    piece_length: Some(4096),
                    ..Default::default()
                },
                &BlockingSpawner::new(1),
            )
            .await
            .unwrap();
            let info_hash = torrent.info_hash().as_string();
            let seeder = RqSession::new_with_opts(
                seed_dir.path().into(),
                SessionOptions {
                    dht: None,
                    disable_trackers: true,
                    disable_local_service_discovery: true,
                    persistence: None,
                    listen: Some(ListenerOptions {
                        listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
            let handle = seeder
                .add_torrent(
                    AddTorrent::from_bytes(torrent.as_bytes().unwrap()),
                    Some(AddTorrentOptions {
                        paused: false,
                        output_folder: Some(seed_dir.path().to_string_lossy().into_owned()),
                        overwrite: true,
                        ..Default::default()
                    }),
                )
                .await
                .unwrap()
                .into_handle()
                .unwrap();
            handle.wait_until_completed().await.unwrap();
            let peer_addr = seeder.listen_addr().unwrap();
            (seeder, peer_addr, info_hash)
        });

        // 2. Start our built-in Rust StreamingEngine in a fresh cache dir (no Stremio!).
        let cache_dir = tempfile::tempdir().unwrap();
        let engine = StreamingEngine::start_with_dht(
            cache_dir.path().to_path_buf(),
            TorrentProfile::Default,
            Some(2),
            false,
        )
        .unwrap();

        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap();

        // Health endpoint
        let health = client
            .get(format!("{}/health", engine.endpoint()))
            .send()
            .unwrap();
        assert_eq!(health.status(), 200);

        // Stream via canonical Stremio-style URL rewritten to our engine!
        let stremio_style = Url::parse(&format!(
            "http://127.0.0.1:11470/{info_hash}/-1?peer={peer_addr}"
        ))
        .unwrap();
        let stream_url = engine.resolve_playback_url(&stremio_style);

        // HEAD check (verifies auto-selection of movie.mkv, Accept-Ranges, Content-Length, MIME)
        let head = client.head(stream_url.clone()).send().unwrap();
        assert_eq!(head.status(), 200);
        assert_eq!(head.headers().get("accept-ranges").unwrap(), "bytes");
        assert_eq!(
            head.headers().get("content-type").unwrap(),
            "video/x-matroska"
        );
        assert_eq!(
            head.headers().get("content-length").unwrap(),
            &payload.len().to_string()
        );

        // Mid-file HTTP Range seek request (just like libmpv seeking!)
        let partial = client
            .get(stream_url.clone())
            .header("Range", "bytes=5000-12999")
            .send()
            .unwrap();
        assert_eq!(partial.status(), 206);
        assert_eq!(
            partial.headers().get("content-range").unwrap(),
            &format!("bytes 5000-12999/{}", payload.len())
        );
        let partial_bytes = partial.bytes().unwrap();
        assert_eq!(partial_bytes.as_ref(), &payload[5000..=12999]);

        // Suffix HTTP Range request (mpv probing MKV Cues / MP4 moov atom at end of file!)
        let tail = client
            .get(stream_url.clone())
            .header("Range", "bytes=-1024")
            .send()
            .unwrap();
        assert_eq!(tail.status(), 206);
        assert_eq!(
            tail.bytes().unwrap().as_ref(),
            &payload[payload.len() - 1024..]
        );

        // Full GET verification
        let full = client.get(stream_url).send().unwrap();
        assert_eq!(full.status(), 200);
        assert_eq!(full.bytes().unwrap().as_ref(), payload.as_slice());

        // Verify live EngineStats
        let stats = engine.stats();
        assert!(stats.online);
        assert_eq!(stats.active_torrents, 1);
        assert_eq!(stats.active_file.as_deref(), Some("movie.mkv"));

        // Clear cache works cleanly
        engine.clear_cache().unwrap();
        assert_eq!(engine.stats().active_torrents, 0);

        engine.shutdown();
        rt.block_on(async { seeder.stop().await });
    }
}
