use super::{
    CommandCallback, MprisCommand, OBJECT_PATH,
    state::{MICROS_PER_SEC, MprisState, TransitionEffect},
};
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    time::Instant,
};
use zbus::{
    Connection,
    fdo::{RequestNameFlags, RequestNameReply},
    interface,
    object_server::SignalEmitter,
    wire::{OwnedObjectPath, OwnedVariant},
};

struct MediaPlayer2Interface {
    on_command: CommandCallback,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl MediaPlayer2Interface {
    fn raise(&self) {
        (self.on_command)(MprisCommand::Raise);
    }

    fn quit(&self) {
        (self.on_command)(MprisCommand::Quit);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_set_fullscreen(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> &'static str {
        "Lumenfin"
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> &'static str {
        "lumenfin"
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

pub(super) struct PlayerInterface {
    pub(super) state: Arc<RwLock<MprisState>>,
    pub(super) on_command: CommandCallback,
}

impl PlayerInterface {
    fn read_state(&self) -> std::sync::RwLockReadGuard<'_, MprisState> {
        self.state.read().unwrap_or_else(|e| e.into_inner())
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerInterface {
    fn next(&self) {
        (self.on_command)(MprisCommand::Next);
    }

    fn previous(&self) {
        (self.on_command)(MprisCommand::Previous);
    }

    fn pause(&self) {
        (self.on_command)(MprisCommand::Pause);
    }

    fn play_pause(&self) {
        (self.on_command)(MprisCommand::PlayPause);
    }

    fn stop(&self) {
        (self.on_command)(MprisCommand::Stop);
    }

    fn play(&self) {
        (self.on_command)(MprisCommand::Play);
    }

    fn seek(&self, offset: i64) {
        (self.on_command)(MprisCommand::Seek {
            offset_secs: offset as f64 / MICROS_PER_SEC,
        });
    }

    pub(super) fn set_position(&self, track_id: OwnedObjectPath, position: i64) {
        if position < 0 {
            return;
        }
        (self.on_command)(MprisCommand::SetPosition {
            track_id: track_id.as_str().to_owned(),
            position_secs: position as f64 / MICROS_PER_SEC,
        });
    }

    fn open_uri(&self, _uri: String) {}

    #[zbus(property)]
    fn playback_status(&self) -> &'static str {
        self.read_state().snapshot.playback_status()
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.read_state().snapshot.rate()
    }

    #[zbus(property)]
    fn set_rate(&self, rate: f64) {
        (self.on_command)(MprisCommand::SetRate(rate));
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        self.read_state().snapshot.metadata_map()
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.read_state().snapshot.volume()
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        (self.on_command)(MprisCommand::SetVolume(volume));
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.read_state().current_position_us(Instant::now())
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        crate::store::PLAYBACK_SPEED_MIN
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        crate::store::PLAYBACK_SPEED_MAX
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.read_state().snapshot.can_go_next()
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.read_state().snapshot.can_go_previous()
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.read_state().snapshot.can_play()
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.read_state().snapshot.can_pause()
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.read_state().snapshot.can_seek()
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;
}

pub(super) async fn setup_connection(
    state: Arc<RwLock<MprisState>>,
    on_command: CommandCallback,
) -> Option<Connection> {
    let conn = Connection::session().await.ok()?;
    let root = MediaPlayer2Interface {
        on_command: Arc::clone(&on_command),
    };
    let player = PlayerInterface { state, on_command };
    conn.object_server().at(OBJECT_PATH, root).await.ok()?;
    conn.object_server().at(OBJECT_PATH, player).await.ok()?;
    Some(conn)
}

pub(super) async fn acquire_bus_name(conn: &Connection, prefix: &str) -> Option<String> {
    if matches!(
        conn.request_name_with_flags(prefix, RequestNameFlags::DO_NOT_QUEUE)
            .await,
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)
    ) {
        return Some(prefix.to_owned());
    }
    let fallback = format!("{prefix}.instance{}", std::process::id());
    if matches!(
        conn.request_name_with_flags(fallback.as_str(), RequestNameFlags::DO_NOT_QUEUE)
            .await,
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)
    ) {
        return Some(fallback);
    }
    None
}

pub(super) async fn emit_player_diff(conn: &Connection, effect: TransitionEffect) {
    if !effect.diff.any() && effect.seeked_us.is_none() {
        return;
    }
    let Ok(iface_ref) = conn
        .object_server()
        .interface::<_, PlayerInterface>(OBJECT_PATH)
        .await
    else {
        return;
    };
    let emitter = iface_ref.signal_emitter();
    let iface = iface_ref.get().await;
    let diff = effect.diff;
    if diff.playback_status {
        let _ = iface.playback_status_changed(emitter).await;
    }
    if diff.metadata {
        let _ = iface.metadata_changed(emitter).await;
    }
    if diff.volume {
        let _ = iface.volume_changed(emitter).await;
    }
    if diff.rate {
        let _ = iface.rate_changed(emitter).await;
    }
    if diff.can_go_next {
        let _ = iface.can_go_next_changed(emitter).await;
    }
    if diff.can_go_previous {
        let _ = iface.can_go_previous_changed(emitter).await;
    }
    if diff.can_play {
        let _ = iface.can_play_changed(emitter).await;
    }
    if diff.can_pause {
        let _ = iface.can_pause_changed(emitter).await;
    }
    if diff.can_seek {
        let _ = iface.can_seek_changed(emitter).await;
    }
    if let Some(position_us) = effect.seeked_us {
        let _ = PlayerInterface::seeked(emitter, position_us).await;
    }
}
