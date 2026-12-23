mod ipc;
mod presence;
#[cfg(test)]
mod tests;

#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::discord::EpisodeInfo re-export."
    )
)]
pub use crate::media_id::EpisodeInfo;
#[expect(
    unused_imports,
    reason = "Preserves crate::discord::ENV_IPC_SOCKET public constant export."
)]
pub use ipc::ENV_IPC_SOCKET;
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::discord::Opcode public export."
    )
)]
pub use ipc::Opcode;
pub use ipc::discover_socket_paths;
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::discord::MediaKind and WatchingMedia public exports."
    )
)]
pub use presence::{MediaKind, WatchingMedia};
pub use presence::{
    PresenceSnapshot, PublishedPresence, build_activity_payload, build_clear_payload,
    should_publish,
};

use ipc::{
    ConnectError, IPC_IO_TIMEOUT, IpcConnection, PollOutcome, SHUTDOWN_IO_TIMEOUT, SendError,
};
use presence::expected_start_epoch;
use std::{
    path::PathBuf,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const ENV_CLIENT_ID: &str = "LUMENFIN_DISCORD_CLIENT_ID";

const RECONNECT_INTERVAL: Duration = Duration::from_secs(5);
const MAX_RECONNECT_INTERVAL: Duration = Duration::from_secs(30);
const CONNECTED_POLL_INTERVAL: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientId(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientIdError {
    Empty,
    InvalidFormat,
}

impl ClientId {
    pub fn parse(raw: &str) -> Result<Self, ClientIdError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ClientIdError::Empty);
        }
        if !(17..=22).contains(&trimmed.len()) || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ClientIdError::InvalidFormat);
        }
        match trimmed.parse::<u64>() {
            Ok(id) if id > 0 => Ok(Self(trimmed.to_owned())),
            _ => Err(ClientIdError::InvalidFormat),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientIdSource {
    EnvOverride(ClientId),
    Configured(ClientId),
    InvalidEnvOverride,
    InvalidConfigured,
    Missing,
}

pub fn resolve_client_id(configured: &str, env_override: Option<&str>) -> ClientIdSource {
    if let Some(raw) = env_override {
        match ClientId::parse(raw) {
            Ok(id) => return ClientIdSource::EnvOverride(id),
            Err(ClientIdError::InvalidFormat) => return ClientIdSource::InvalidEnvOverride,
            Err(ClientIdError::Empty) => {}
        }
    }
    match ClientId::parse(configured) {
        Ok(id) => ClientIdSource::Configured(id),
        Err(ClientIdError::InvalidFormat) => ClientIdSource::InvalidConfigured,
        Err(ClientIdError::Empty) => ClientIdSource::Missing,
    }
}

pub fn current_client_id_source(configured: &str) -> ClientIdSource {
    let env_override = std::env::var(ENV_CLIENT_ID).ok();
    resolve_client_id(configured, env_override.as_deref())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Disabled,
    NeedsClientId,
    InvalidClientId,
    WaitingForDiscord,
    Connected,
    Error(String),
}

enum SocketSource {
    Auto,
    #[cfg(test)]
    Fixed(Vec<PathBuf>),
}

impl SocketSource {
    fn paths(&self) -> Vec<PathBuf> {
        match self {
            Self::Auto => discover_socket_paths(),
            #[cfg(test)]
            Self::Fixed(paths) => paths.clone(),
        }
    }
}

enum WorkerCommand {
    Configure {
        enabled: bool,
        source: ClientIdSource,
    },
    Update(PresenceSnapshot),
    Shutdown,
}

struct WorkerState {
    socket_source: SocketSource,
    retry_interval: Duration,
    poll_interval: Duration,
    on_status: Box<dyn Fn(Status) + Send + 'static>,
    enabled: bool,
    client_id: Option<ClientId>,
    snapshot: PresenceSnapshot,
    connection: Option<IpcConnection>,
    published: Option<(PublishedPresence, Instant)>,
    status: Status,
    next_retry_at: Option<Instant>,
    retry_failures: u32,
    nonce_counter: u64,
}

impl WorkerState {
    fn next_nonce(&mut self) -> String {
        self.nonce_counter = self.nonce_counter.wrapping_add(1);
        format!("lumenfin-{}-{}", std::process::id(), self.nonce_counter)
    }

    fn emit_status(&mut self, next: Status, force: bool) {
        if force || self.status != next {
            self.status = next.clone();
            (self.on_status)(next);
        }
    }

    fn clear_active_and_disconnect(&mut self, timeout: Duration) {
        if let Some(mut conn) = self.connection.take()
            && self.published.take().is_some()
        {
            let nonce = self.next_nonce();
            let payload = build_clear_payload(std::process::id(), &nonce);
            let _ = conn.send_activity(&payload, &nonce, timeout);
        }
        self.published = None;
    }

    fn can_retry_connect(&self) -> bool {
        self.enabled
            && self.client_id.is_some()
            && matches!(self.status, Status::WaitingForDiscord | Status::Error(_))
    }

    fn current_retry_delay(&self) -> Duration {
        let max_interval = self.retry_interval.max(MAX_RECONNECT_INTERVAL);
        let mult = match self.retry_failures {
            0 | 1 => 1u32,
            2 => 3u32,
            _ => 6u32,
        };
        if self.retry_interval < Duration::from_secs(1) {
            return self.retry_interval;
        }
        self.retry_interval.saturating_mul(mult).min(max_interval)
    }

    fn handle_configure(&mut self, enabled: bool, source: ClientIdSource) {
        self.retry_failures = 0;
        if !enabled {
            self.enabled = false;
            self.client_id = None;
            self.next_retry_at = None;
            self.clear_active_and_disconnect(IPC_IO_TIMEOUT);
            self.emit_status(Status::Disabled, true);
            return;
        }

        self.enabled = true;
        match source {
            ClientIdSource::Missing => {
                self.client_id = None;
                self.next_retry_at = None;
                self.clear_active_and_disconnect(IPC_IO_TIMEOUT);
                self.emit_status(Status::NeedsClientId, true);
            }
            ClientIdSource::InvalidConfigured | ClientIdSource::InvalidEnvOverride => {
                self.client_id = None;
                self.next_retry_at = None;
                self.clear_active_and_disconnect(IPC_IO_TIMEOUT);
                self.emit_status(Status::InvalidClientId, true);
            }
            ClientIdSource::Configured(id) | ClientIdSource::EnvOverride(id) => {
                let id_changed = self.client_id.as_ref() != Some(&id);
                if id_changed {
                    self.clear_active_and_disconnect(IPC_IO_TIMEOUT);
                    self.client_id = Some(id);
                }
                if self.connection.is_none() {
                    self.try_connect_and_sync(true);
                } else {
                    self.emit_status(Status::Connected, true);
                    self.sync_snapshot();
                }
            }
        }
    }

    fn handle_update(&mut self, snapshot: PresenceSnapshot) {
        let started_watching = matches!(self.snapshot, PresenceSnapshot::Idle)
            && matches!(snapshot, PresenceSnapshot::Watching(_));
        self.snapshot = snapshot;
        if !self.enabled || self.client_id.is_none() {
            return;
        }
        if self.connection.is_some() {
            self.sync_snapshot();
        } else if self.can_retry_connect()
            && (started_watching || self.next_retry_at.is_none_or(|t| Instant::now() >= t))
        {
            if started_watching {
                self.retry_failures = 0;
            }
            self.try_connect_and_sync(false);
        }
    }

    fn try_connect_and_sync(&mut self, force_notify: bool) {
        let Some(client_id) = self.client_id.clone() else {
            return;
        };
        let paths = self.socket_source.paths();
        match IpcConnection::connect(&paths, &client_id) {
            Ok(conn) => {
                self.connection = Some(conn);
                self.published = None;
                self.next_retry_at = None;
                self.retry_failures = 0;
                self.emit_status(Status::Connected, force_notify);
                self.sync_snapshot();
            }
            Err(ConnectError::NotRunning) => {
                self.connection = None;
                self.published = None;
                self.retry_failures = self.retry_failures.saturating_add(1);
                self.next_retry_at = Some(Instant::now() + self.current_retry_delay());
                self.emit_status(Status::WaitingForDiscord, force_notify);
            }
            Err(ConnectError::InvalidClientId) => {
                self.connection = None;
                self.published = None;
                self.next_retry_at = None;
                self.retry_failures = 0;
                self.emit_status(Status::InvalidClientId, force_notify);
            }
            Err(ConnectError::Protocol(msg)) => {
                self.connection = None;
                self.published = None;
                self.retry_failures = self.retry_failures.saturating_add(1);
                self.next_retry_at = Some(Instant::now() + self.current_retry_delay());
                self.emit_status(Status::Error(msg), force_notify);
            }
        }
    }

    fn sync_snapshot(&mut self) {
        if self.connection.is_none() {
            return;
        }
        let now_epoch = chrono::Utc::now().timestamp();
        let now_instant = Instant::now();
        let (last_pub, elapsed) = match &self.published {
            Some((published, at)) => (Some(published), now_instant.saturating_duration_since(*at)),
            None => (None, Duration::MAX),
        };
        if !should_publish(last_pub, &self.snapshot, now_epoch, elapsed) {
            return;
        }
        let nonce = self.next_nonce();
        let pid = std::process::id();
        let payload = match &self.snapshot {
            PresenceSnapshot::Idle => build_clear_payload(pid, &nonce),
            PresenceSnapshot::Watching(media) => {
                build_activity_payload(media, now_epoch, pid, &nonce)
            }
        };
        let Some(mut conn) = self.connection.take() else {
            return;
        };
        match conn.send_activity(&payload, &nonce, IPC_IO_TIMEOUT) {
            Ok(()) => {
                self.connection = Some(conn);
                match &self.snapshot {
                    PresenceSnapshot::Idle => {
                        self.published = None;
                    }
                    PresenceSnapshot::Watching(media) => {
                        let start_epoch_secs =
                            (!media.paused).then(|| expected_start_epoch(media, now_epoch));
                        self.published = Some((
                            PublishedPresence {
                                media: media.as_ref().clone(),
                                start_epoch_secs,
                            },
                            now_instant,
                        ));
                    }
                }
                self.emit_status(Status::Connected, false);
            }
            Err(SendError::InvalidClientId) => {
                self.published = None;
                self.next_retry_at = None;
                self.emit_status(Status::InvalidClientId, false);
            }
            Err(SendError::Disconnected) => {
                self.published = None;
                self.next_retry_at = Some(Instant::now() + self.retry_interval);
                self.emit_status(Status::WaitingForDiscord, false);
            }
            Err(SendError::Rejected(msg)) => {
                self.connection = Some(conn);
                self.emit_status(Status::Error(msg), false);
            }
        }
    }

    fn handle_idle_tick(&mut self) {
        if let Some(mut conn) = self.connection.take() {
            match conn.poll_incoming() {
                PollOutcome::Connected => {
                    self.connection = Some(conn);
                }
                PollOutcome::InvalidClientId => {
                    self.published = None;
                    self.next_retry_at = None;
                    self.emit_status(Status::InvalidClientId, false);
                }
                PollOutcome::Disconnected => {
                    self.published = None;
                    self.next_retry_at = Some(Instant::now() + self.retry_interval);
                    self.emit_status(Status::WaitingForDiscord, false);
                }
            }
        } else if self.can_retry_connect() && self.next_retry_at.is_none_or(|t| Instant::now() >= t)
        {
            self.try_connect_and_sync(false);
        }
    }

    fn next_wait_timeout(&self) -> Option<Duration> {
        if self.connection.is_some() {
            Some(self.poll_interval)
        } else if self.can_retry_connect() {
            let now = Instant::now();
            Some(
                self.next_retry_at
                    .map_or(self.retry_interval, |t| t.saturating_duration_since(now)),
            )
        } else {
            None
        }
    }

    fn run(mut self, rx: mpsc::Receiver<WorkerCommand>) {
        loop {
            let command = match self.next_wait_timeout() {
                Some(timeout) => match rx.recv_timeout(timeout) {
                    Ok(cmd) => Some(cmd),
                    Err(RecvTimeoutError::Timeout) => {
                        self.handle_idle_tick();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => None,
                },
                None => rx.recv().ok(),
            };
            match command {
                Some(WorkerCommand::Configure { enabled, source }) => {
                    self.handle_configure(enabled, source);
                }
                Some(WorkerCommand::Update(snapshot)) => {
                    self.handle_update(snapshot);
                }
                Some(WorkerCommand::Shutdown) | None => {
                    self.clear_active_and_disconnect(SHUTDOWN_IO_TIMEOUT);
                    break;
                }
            }
        }
    }
}

pub struct DiscordPresence {
    tx: Option<Sender<WorkerCommand>>,
    worker: Option<JoinHandle<()>>,
}

impl DiscordPresence {
    pub fn new(on_status: impl Fn(Status) + Send + 'static) -> Self {
        Self::spawn(
            SocketSource::Auto,
            RECONNECT_INTERVAL,
            CONNECTED_POLL_INTERVAL,
            on_status,
        )
    }

    #[cfg(test)]
    pub fn with_socket_paths(
        socket_paths: Vec<PathBuf>,
        on_status: impl Fn(Status) + Send + 'static,
    ) -> Self {
        Self::spawn(
            SocketSource::Fixed(socket_paths),
            Duration::from_millis(80),
            Duration::from_millis(50),
            on_status,
        )
    }

    fn spawn(
        socket_source: SocketSource,
        retry_interval: Duration,
        poll_interval: Duration,
        on_status: impl Fn(Status) + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let state = WorkerState {
            socket_source,
            retry_interval,
            poll_interval,
            on_status: Box::new(on_status),
            enabled: false,
            client_id: None,
            snapshot: PresenceSnapshot::Idle,
            connection: None,
            published: None,
            status: Status::Disabled,
            next_retry_at: None,
            retry_failures: 0,
            nonce_counter: 0,
        };
        let worker = thread::Builder::new()
            .name("lumenfin-discord-rpc".into())
            .spawn(move || state.run(rx))
            .ok();
        Self {
            tx: Some(tx),
            worker,
        }
    }

    pub fn configure(&self, enabled: bool, configured_client_id: String) {
        let source = current_client_id_source(&configured_client_id);
        self.configure_with_source(enabled, source);
    }

    pub fn configure_with_source(&self, enabled: bool, source: ClientIdSource) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerCommand::Configure { enabled, source });
        }
    }

    pub fn update(&self, snapshot: PresenceSnapshot) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerCommand::Update(snapshot));
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(WorkerCommand::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DiscordPresence {
    fn drop(&mut self) {
        self.shutdown();
    }
}
