mod http;
mod magnet;
#[cfg(test)]
mod tests;
mod torrent;

pub use magnet::{magnet_to_engine_url, torrent_url};

use crate::store::TorrentProfile;
use http::handle_http_connection;
use librqbit::{DhtSessionConfig, Session as RqSession, SessionOptions, api::TorrentIdOrHash};
use std::{
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tokio::{net::TcpListener, runtime::Runtime, sync::watch};
use torrent::{DIR_SIZE_CACHE_TTL, EngineState, dir_size, enforce_cache_limit, hex_info_hash};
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

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
const RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(400);

impl TorrentProfile {
    pub fn peer_limit(self) -> usize {
        match self {
            Self::Soft => 35,
            Self::Default => 60,
            Self::Fast => 120,
            Self::UltraFast => 220,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct EngineStats {
    pub online: bool,
    pub endpoint: String,
    pub cache_bytes_used: u64,
    pub active_torrents: usize,
    pub peers_live: u32,
    pub peers_seeders: u32,
    pub download_mbps: f64,
    pub upload_mbps: f64,
    pub active_file: Option<String>,
    pub active_progress_pct: Option<f64>,
    pub error: Option<String>,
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
                        let conn_shutdown = shutdown_rx.clone();
                        tokio::spawn(async move {
                            let _ = handle_http_connection(stream, sess, st, cache, conn_shutdown).await;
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

    pub fn url_for_torrent(
        &self,
        info_hash: &str,
        file_idx: Option<usize>,
        trackers: &[String],
        file_filters: &[String],
    ) -> Url {
        torrent_url(
            &self.base_url(),
            info_hash,
            file_idx,
            trackers,
            file_filters,
        )
    }

    pub fn resolve_stream_source(
        &self,
        source: &crate::addon::StreamSource,
    ) -> Result<Url, String> {
        match source {
            crate::addon::StreamSource::Direct(url) => Ok(url.clone()),
            crate::addon::StreamSource::Torrent {
                info_hash,
                file_idx,
                trackers,
                file_filters,
            } => Ok(self.url_for_torrent(info_hash, *file_idx, trackers, file_filters)),
            crate::addon::StreamSource::External(_) => {
                Err("External streams cannot be played directly.".to_owned())
            }
        }
    }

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
        let active_hash = if let Ok(mut st) = self.state.lock() {
            st.cache_limit_bytes = limit;
            st.active_hash.clone()
        } else {
            None
        };
        let session = self.session.clone();
        let state = self.state.clone();
        let cache_dir = self.cache_dir.clone();
        if let Ok(guard) = self.runtime.lock()
            && let Some(rt) = guard.as_ref()
        {
            rt.spawn(async move {
                enforce_cache_limit(&session, &state, &cache_dir, active_hash.as_deref()).await;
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
                st.selected_files.clear();
                st.resolved_files.clear();
                st.cached_dir_size = Some((Instant::now(), 0));
                st.lru.clear();
                st.active_hash = None;
                st.active_file = None;
                st.prune_init_locks();
            }
            let _ = tokio::task::spawn_blocking(move || {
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
            })
            .await;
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
            download_mbps,
            upload_mbps,
            active_progress_pct,
        ) = self.session.with_torrents(|torrents| {
            let mut active_torrents = 0usize;
            let mut peers_live = 0u32;
            let mut peers_seeders = 0u32;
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
                download_mbps,
                upload_mbps,
                active_progress_pct,
            )
        });

        let cached_bytes = self.state.lock().ok().and_then(|st| {
            st.cached_dir_size
                .filter(|(at, _)| at.elapsed() < DIR_SIZE_CACHE_TTL)
                .map(|(_, bytes)| bytes)
        });
        let cache_bytes_used = match cached_bytes {
            Some(bytes) => bytes,
            None => {
                let bytes = dir_size(&self.cache_dir);
                if let Ok(mut st) = self.state.lock() {
                    st.cached_dir_size = Some((Instant::now(), bytes));
                }
                bytes
            }
        };

        EngineStats {
            online: true,
            endpoint: self.endpoint(),
            cache_bytes_used,
            active_torrents,
            peers_live,
            peers_seeders,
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
            shutdown_runtime_with_timeout(
                rt,
                self.session.clone(),
                self.cache_dir.clone(),
                clear_on_exit,
            );
        }
    }

    #[cfg(test)]
    pub(super) fn shutdown_fast(&self) {
        let _ = self.shutdown_tx.send(true);
        if let Ok(mut guard) = self.runtime.lock()
            && let Some(rt) = guard.take()
        {
            stop_session_without_sleep(&self.session);
            rt.shutdown_timeout(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
pub(super) fn stop_session_without_sleep(session: &librqbit::Session) {
    session.cancellation_token().cancel();
}

fn shutdown_runtime_with_timeout(
    rt: tokio::runtime::Runtime,
    session: Arc<librqbit::Session>,
    cache_dir: PathBuf,
    clear_on_exit: bool,
) {
    let _ = thread::spawn(move || {
        rt.block_on(async move {
            let _ = tokio::time::timeout(SHUTDOWN_TIMEOUT, async {
                if clear_on_exit {
                    let ids: Vec<usize> =
                        session.with_torrents(|it| it.map(|(id, _)| id).collect());
                    for id in ids {
                        let _ = session.delete(TorrentIdOrHash::Id(id), true).await;
                    }
                    session.stop().await;
                    let dir = cache_dir.clone();
                    let _ = tokio::task::spawn_blocking(move || fs::remove_dir_all(dir)).await;
                } else {
                    session.stop().await;
                }
            })
            .await;
        });
        rt.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
    })
    .join();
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
