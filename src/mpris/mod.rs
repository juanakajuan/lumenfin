mod dbus;
mod state;
#[cfg(test)]
mod tests;

#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::mpris::MprisDiff public export."
    )
)]
pub use state::MprisDiff;
#[expect(
    unused_imports,
    reason = "Preserves crate::mpris::MprisMedia public export."
)]
pub use state::MprisMedia;
pub use state::{MprisSnapshot, track_id_for_entry};

use dbus::{acquire_bus_name, emit_player_diff, setup_connection};
use state::MprisState;
use std::{
    sync::{Arc, RwLock, mpsc as std_mpsc},
    thread::{self, JoinHandle},
    time::Instant,
};
use tokio::sync::mpsc as tokio_mpsc;
use zbus::Connection;

pub const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
pub const DEFAULT_BUS_NAME_PREFIX: &str = "org.mpris.MediaPlayer2.lumenfin";

#[derive(Clone, Debug, PartialEq)]
pub enum MprisCommand {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    Seek {
        offset_secs: f64,
    },
    SetPosition {
        track_id: String,
        position_secs: f64,
    },
    SetVolume(f64),
    SetRate(f64),
    Raise,
    Quit,
}

type CommandCallback = Arc<dyn Fn(MprisCommand) + Send + Sync>;

enum WorkerMsg {
    Update(MprisSnapshot),
    #[cfg(test)]
    SyncReady(std_mpsc::Sender<Option<String>>),
    Shutdown(std_mpsc::Sender<()>),
}

pub struct MprisService {
    tx: Option<tokio_mpsc::UnboundedSender<WorkerMsg>>,
    thread: Option<JoinHandle<()>>,
}

impl MprisService {
    pub fn new(on_command: impl Fn(MprisCommand) + Send + Sync + 'static) -> Self {
        Self::with_bus_name_prefix(DEFAULT_BUS_NAME_PREFIX.to_owned(), on_command)
    }

    fn with_bus_name_prefix(
        bus_name_prefix: String,
        on_command: impl Fn(MprisCommand) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = tokio_mpsc::unbounded_channel();
        let on_command: CommandCallback = Arc::new(on_command);
        let thread = thread::Builder::new()
            .name("lumenfin-mpris".into())
            .spawn(move || run_worker(bus_name_prefix, rx, on_command))
            .ok();
        Self {
            tx: thread.as_ref().map(|_| tx),
            thread,
        }
    }

    pub fn update(&self, snapshot: MprisSnapshot) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerMsg::Update(snapshot));
        }
    }

    #[cfg(test)]
    fn sync_ready(&self) -> Option<String> {
        let tx = self.tx.as_ref()?;
        let (reply_tx, reply_rx) = std_mpsc::channel();
        tx.send(WorkerMsg::SyncReady(reply_tx)).ok()?;
        reply_rx.recv().ok().flatten()
    }

    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let (done_tx, done_rx) = std_mpsc::channel();
            if tx.send(WorkerMsg::Shutdown(done_tx)).is_ok() {
                let _ = done_rx.recv_timeout(std::time::Duration::from_secs(2));
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for MprisService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_worker(
    bus_name_prefix: String,
    rx: tokio_mpsc::UnboundedReceiver<WorkerMsg>,
    on_command: CommandCallback,
) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    runtime.block_on(worker_loop(bus_name_prefix, rx, on_command));
}

async fn apply_snapshot(
    conn: Option<&Connection>,
    bus_name_prefix: &str,
    owned_name: &mut Option<String>,
    state: &Arc<RwLock<MprisState>>,
    next: MprisSnapshot,
) {
    let becoming_inactive = matches!(next, MprisSnapshot::Inactive);
    let effect = {
        let mut guard = state.write().unwrap_or_else(|e| e.into_inner());
        guard.apply(next, Instant::now())
    };
    let Some(conn) = conn else {
        return;
    };
    if becoming_inactive {
        if let Some(name) = owned_name.take() {
            emit_player_diff(conn, effect).await;
            let _ = conn.release_name(name.as_str()).await;
        }
        return;
    }
    if owned_name.is_none() {
        *owned_name = acquire_bus_name(conn, bus_name_prefix).await;
    } else {
        emit_player_diff(conn, effect).await;
    }
}

async fn worker_loop(
    bus_name_prefix: String,
    mut rx: tokio_mpsc::UnboundedReceiver<WorkerMsg>,
    on_command: CommandCallback,
) {
    let state = Arc::new(RwLock::new(MprisState::default()));
    let conn = setup_connection(Arc::clone(&state), on_command).await;
    let mut owned_name: Option<String> = None;

    while let Some(msg) = rx.recv().await {
        match msg {
            WorkerMsg::Update(snapshot) => {
                apply_snapshot(
                    conn.as_ref(),
                    &bus_name_prefix,
                    &mut owned_name,
                    &state,
                    snapshot,
                )
                .await;
            }
            #[cfg(test)]
            WorkerMsg::SyncReady(reply) => {
                let _ = reply.send(owned_name.clone());
            }
            WorkerMsg::Shutdown(done) => {
                apply_snapshot(
                    conn.as_ref(),
                    &bus_name_prefix,
                    &mut owned_name,
                    &state,
                    MprisSnapshot::Inactive,
                )
                .await;
                let _ = done.send(());
                break;
            }
        }
    }
}
