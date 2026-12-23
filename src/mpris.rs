use std::{
    collections::HashMap,
    sync::{Arc, RwLock, mpsc as std_mpsc},
    thread::{self, JoinHandle},
    time::Instant,
};
use tokio::sync::mpsc as tokio_mpsc;
use zbus::{
    Connection,
    fdo::{RequestNameFlags, RequestNameReply},
    interface,
    object_server::SignalEmitter,
    wire::{ObjectPath, OwnedObjectPath, OwnedVariant, Str, Variant},
};

pub const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
pub const DEFAULT_BUS_NAME_PREFIX: &str = "org.mpris.MediaPlayer2.lumenfin";

const MAX_ART_URL_BYTES: usize = 2048;
const SEEK_JUMP_THRESHOLD_US: i64 = 1_500_000;
const VOLUME_EPSILON: f64 = 1e-4;
const RATE_EPSILON: f64 = 1e-4;
const MICROS_PER_SEC: f64 = 1_000_000.0;

#[derive(Clone, Debug, PartialEq)]
pub enum MprisSnapshot {
    Inactive,
    Stopped,
    Active(MprisMedia),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MprisMedia {
    pub track_id: String,
    pub title: String,
    pub artist: Vec<String>,
    pub album: Option<String>,
    pub art_url: Option<String>,
    pub length_us: Option<i64>,
    pub position_us: i64,
    pub paused: bool,
    pub rate: f64,
    pub volume: f64,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_seek: bool,
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
struct EpisodeInfo {
    season: u32,
    episode: u32,
    title: String,
}

fn encode_dbus_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        if byte.is_ascii_alphanumeric() {
            out.push(*byte as char);
        } else {
            out.push('_');
            const HEX: &[u8; 16] = b"0123456789abcdef";
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

pub fn track_id_for_entry(entry: &crate::store::Entry) -> String {
    let kind = encode_dbus_segment(entry.meta.kind.trim());
    let video_id = encode_dbus_segment(&entry.video_id);
    format!("/org/lumenfin/track/t{kind}__{video_id}")
}

fn parse_episode_from_video_id(video_id: &str) -> Option<EpisodeInfo> {
    let (rest, ep_str) = video_id.rsplit_once(':')?;
    let (prefix, season_str) = rest.rsplit_once(':')?;
    if prefix.is_empty() {
        return None;
    }
    let season = season_str.parse::<u32>().ok()?;
    let episode = ep_str.parse::<u32>().ok()?;
    if season == 0 && episode == 0 {
        return None;
    }
    Some(EpisodeInfo {
        season,
        episode,
        title: String::new(),
    })
}

fn sanitize_art_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ART_URL_BYTES {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn secs_to_micros(seconds: f64) -> i64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    let micros = (seconds * MICROS_PER_SEC).round();
    if !micros.is_finite() || micros <= 0.0 {
        0
    } else if micros >= i64::MAX as f64 {
        i64::MAX
    } else {
        micros as i64
    }
}

fn clamp_position_us(position_us: i64, length_us: Option<i64>) -> i64 {
    let non_negative = position_us.max(0);
    match length_us {
        Some(len) if len >= 0 => non_negative.min(len),
        _ => non_negative,
    }
}

fn sanitize_rate(speed: f64) -> f64 {
    if speed.is_finite() {
        speed.clamp(
            crate::store::PLAYBACK_SPEED_MIN,
            crate::store::PLAYBACK_SPEED_MAX,
        )
    } else {
        crate::store::PLAYBACK_SPEED_DEFAULT
    }
}

fn is_redundant_episode_title(ep_title: &str, code: &str, show_name: &str) -> bool {
    ep_title.is_empty()
        || ep_title.eq_ignore_ascii_case(code)
        || (!show_name.is_empty() && ep_title.eq_ignore_ascii_case(show_name))
}

impl MprisSnapshot {
    pub fn from_session(
        playing: Option<&crate::store::Entry>,
        pending_episode: bool,
        playback_state: &crate::player::PlaybackState,
    ) -> Self {
        let Some(entry) = playing else {
            return if pending_episode {
                Self::Stopped
            } else {
                Self::Inactive
            };
        };

        let matched_video = entry.meta.videos.iter().find(|v| v.id == entry.video_id);
        let episode = matched_video
            .and_then(|v| {
                (v.season > 0 || v.episode > 0).then(|| EpisodeInfo {
                    season: v.season,
                    episode: v.episode,
                    title: v.title.trim().to_owned(),
                })
            })
            .or_else(|| parse_episode_from_video_id(&entry.video_id));

        let show_name = entry.meta.name.trim();
        let (title, artist, album) = match episode {
            Some(ep) => {
                let code = format!("S{:02}E{:02}", ep.season, ep.episode);
                let ep_title = ep.title.trim();
                let title = if is_redundant_episode_title(ep_title, &code, show_name) {
                    code
                } else {
                    format!("{code} · {ep_title}")
                };
                let artist = if show_name.is_empty() {
                    Vec::new()
                } else {
                    vec![show_name.to_owned()]
                };
                let album = (ep.season > 0 && !show_name.is_empty())
                    .then(|| format!("{show_name} — Season {}", ep.season));
                (title, artist, album)
            }
            None => {
                let title = if show_name.is_empty() {
                    "Lumenfin".to_owned()
                } else {
                    show_name.to_owned()
                };
                let artist = entry
                    .meta
                    .directors
                    .iter()
                    .map(|d| d.trim())
                    .filter(|d| !d.is_empty())
                    .map(str::to_owned)
                    .collect();
                let album = entry
                    .meta
                    .year
                    .as_deref()
                    .map(str::trim)
                    .filter(|y| !y.is_empty())
                    .map(str::to_owned);
                (title, artist, album)
            }
        };

        let art_url = matched_video
            .and_then(|v| v.thumbnail.as_deref())
            .and_then(sanitize_art_url)
            .or_else(|| entry.meta.poster.as_deref().and_then(sanitize_art_url))
            .or_else(|| entry.meta.background.as_deref().and_then(sanitize_art_url));

        let length_us = (entry.duration.is_finite() && entry.duration > 0.0)
            .then(|| secs_to_micros(entry.duration));
        let position_us = clamp_position_us(secs_to_micros(entry.position), length_us);
        let rate = sanitize_rate(playback_state.speed);
        let volume = if playback_state.muted {
            0.0
        } else {
            crate::store::sanitize_volume(playback_state.volume) / 100.0
        };
        let can_go_next = entry
            .meta
            .videos
            .windows(2)
            .any(|v| v[0].id == entry.video_id);
        let can_go_previous = entry
            .meta
            .videos
            .windows(2)
            .any(|v| v[1].id == entry.video_id);
        let can_seek = length_us.is_some();

        Self::Active(MprisMedia {
            track_id: track_id_for_entry(entry),
            title,
            artist,
            album,
            art_url,
            length_us,
            position_us,
            paused: playback_state.paused,
            rate,
            volume,
            can_go_next,
            can_go_previous,
            can_seek,
        })
    }

    pub fn playback_status(&self) -> &'static str {
        match self {
            Self::Inactive | Self::Stopped => "Stopped",
            Self::Active(media) if media.paused => "Paused",
            Self::Active(_) => "Playing",
        }
    }

    pub fn volume(&self) -> f64 {
        match self {
            Self::Active(media) => media.volume,
            Self::Inactive | Self::Stopped => 1.0,
        }
    }

    pub fn rate(&self) -> f64 {
        match self {
            Self::Active(media) => media.rate,
            Self::Inactive | Self::Stopped => crate::store::PLAYBACK_SPEED_DEFAULT,
        }
    }

    pub fn can_go_next(&self) -> bool {
        matches!(self, Self::Active(media) if media.can_go_next)
    }

    pub fn can_go_previous(&self) -> bool {
        matches!(self, Self::Active(media) if media.can_go_previous)
    }

    pub fn can_play(&self) -> bool {
        matches!(self, Self::Active(_))
    }

    pub fn can_pause(&self) -> bool {
        matches!(self, Self::Active(_))
    }

    pub fn can_seek(&self) -> bool {
        matches!(self, Self::Active(media) if media.can_seek)
    }

    fn metadata_key(&self) -> Option<MetadataKey<'_>> {
        match self {
            Self::Active(media) => Some(MetadataKey {
                track_id: &media.track_id,
                title: &media.title,
                artist: &media.artist,
                album: media.album.as_deref(),
                art_url: media.art_url.as_deref(),
                length_us: media.length_us,
            }),
            Self::Inactive | Self::Stopped => None,
        }
    }

    pub fn metadata_map(&self) -> HashMap<String, OwnedVariant> {
        let Self::Active(media) = self else {
            return HashMap::new();
        };
        let mut map = HashMap::with_capacity(6);
        if let Ok(path) = OwnedObjectPath::try_from(media.track_id.as_str()) {
            map.insert(
                "mpris:trackid".to_owned(),
                OwnedVariant::from(ObjectPath::from(path)),
            );
        }
        if let Some(length_us) = media.length_us {
            map.insert("mpris:length".to_owned(), OwnedVariant::from(length_us));
        }
        if let Some(art_url) = &media.art_url {
            map.insert(
                "mpris:artUrl".to_owned(),
                OwnedVariant::from(Str::from(art_url.clone())),
            );
        }
        map.insert(
            "xesam:title".to_owned(),
            OwnedVariant::from(Str::from(media.title.clone())),
        );
        if !media.artist.is_empty()
            && let Ok(artist_val) = OwnedVariant::try_from(Variant::from(media.artist.clone()))
        {
            map.insert("xesam:artist".to_owned(), artist_val);
        }
        if let Some(album) = &media.album {
            map.insert(
                "xesam:album".to_owned(),
                OwnedVariant::from(Str::from(album.clone())),
            );
        }
        map
    }
}

#[derive(PartialEq, Eq)]
struct MetadataKey<'a> {
    track_id: &'a str,
    title: &'a str,
    artist: &'a [String],
    album: Option<&'a str>,
    art_url: Option<&'a str>,
    length_us: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MprisDiff {
    pub playback_status: bool,
    pub metadata: bool,
    pub volume: bool,
    pub rate: bool,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_seek: bool,
}

impl MprisDiff {
    pub fn between(prev: &MprisSnapshot, next: &MprisSnapshot) -> Self {
        Self {
            playback_status: prev.playback_status() != next.playback_status(),
            metadata: prev.metadata_key() != next.metadata_key(),
            volume: (prev.volume() - next.volume()).abs() > VOLUME_EPSILON,
            rate: (prev.rate() - next.rate()).abs() > RATE_EPSILON,
            can_go_next: prev.can_go_next() != next.can_go_next(),
            can_go_previous: prev.can_go_previous() != next.can_go_previous(),
            can_play: prev.can_play() != next.can_play(),
            can_pause: prev.can_pause() != next.can_pause(),
            can_seek: prev.can_seek() != next.can_seek(),
        }
    }

    pub fn any(self) -> bool {
        self.playback_status
            || self.metadata
            || self.volume
            || self.rate
            || self.can_go_next
            || self.can_go_previous
            || self.can_play
            || self.can_pause
            || self.can_seek
    }
}

#[derive(Clone, Copy, Debug)]
struct PositionAnchor {
    base_us: i64,
    anchored_at: Instant,
    rate: f64,
    playing: bool,
    length_us: Option<i64>,
}

impl PositionAnchor {
    fn from_media(media: &MprisMedia, now: Instant) -> Self {
        Self {
            base_us: media.position_us,
            anchored_at: now,
            rate: media.rate,
            playing: !media.paused,
            length_us: media.length_us,
        }
    }

    fn current_us(self, now: Instant) -> i64 {
        if !self.playing {
            return clamp_position_us(self.base_us, self.length_us);
        }
        let elapsed_secs = now
            .saturating_duration_since(self.anchored_at)
            .as_secs_f64();
        let delta_us = (elapsed_secs * self.rate * MICROS_PER_SEC).round();
        let delta = if !delta_us.is_finite() {
            0
        } else if delta_us >= i64::MAX as f64 {
            i64::MAX
        } else if delta_us <= i64::MIN as f64 {
            i64::MIN
        } else {
            delta_us as i64
        };
        clamp_position_us(self.base_us.saturating_add(delta), self.length_us)
    }
}

#[derive(Clone, Debug)]
struct MprisState {
    snapshot: MprisSnapshot,
    anchor: Option<PositionAnchor>,
}

impl Default for MprisState {
    fn default() -> Self {
        Self {
            snapshot: MprisSnapshot::Inactive,
            anchor: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TransitionEffect {
    diff: MprisDiff,
    seeked_us: Option<i64>,
}

impl MprisState {
    fn apply(&mut self, next: MprisSnapshot, now: Instant) -> TransitionEffect {
        let diff = MprisDiff::between(&self.snapshot, &next);
        let seeked_us = match (&self.snapshot, &next) {
            (MprisSnapshot::Active(prev_media), MprisSnapshot::Active(next_media))
                if prev_media.track_id == next_media.track_id =>
            {
                let expected_us = self
                    .anchor
                    .map_or(prev_media.position_us, |a| a.current_us(now));
                ((next_media.position_us - expected_us).abs() > SEEK_JUMP_THRESHOLD_US)
                    .then_some(next_media.position_us)
            }
            _ => None,
        };
        self.anchor = match &next {
            MprisSnapshot::Active(media) => Some(PositionAnchor::from_media(media, now)),
            MprisSnapshot::Inactive | MprisSnapshot::Stopped => None,
        };
        self.snapshot = next;
        TransitionEffect { diff, seeked_us }
    }

    fn current_position_us(&self, now: Instant) -> i64 {
        match (&self.snapshot, self.anchor) {
            (MprisSnapshot::Active(_), Some(anchor)) => anchor.current_us(now),
            (MprisSnapshot::Active(media), None) => media.position_us,
            (MprisSnapshot::Inactive | MprisSnapshot::Stopped, _) => 0,
        }
    }
}

type CommandCallback = Arc<dyn Fn(MprisCommand) + Send + Sync>;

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

struct PlayerInterface {
    state: Arc<RwLock<MprisState>>,
    on_command: CommandCallback,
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

    fn set_position(&self, track_id: OwnedObjectPath, position: i64) {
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

async fn setup_connection(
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

async fn acquire_bus_name(conn: &Connection, prefix: &str) -> Option<String> {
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

async fn emit_player_diff(conn: &Connection, effect: TransitionEffect) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        addon::{Meta, Video},
        player::PlaybackState,
        store::Entry,
    };
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };

    fn sample_meta(kind: &str, name: &str) -> Meta {
        Meta {
            id: "tt1234567".into(),
            kind: kind.into(),
            name: name.into(),
            poster: Some("https://example.com/poster.jpg".into()),
            background: Some("https://example.com/bg.jpg".into()),
            year: Some("2024".into()),
            directors: vec!["Jane Doe".into()],
            ..Default::default()
        }
    }

    fn sample_video(id: &str, season: u32, episode: u32, title: &str) -> Video {
        Video {
            id: id.into(),
            title: title.into(),
            season,
            episode,
            released: None,
            description: None,
            thumbnail: Some(format!("https://example.com/ep-{season}-{episode}.jpg")),
            rating: None,
            runtime: None,
            season_poster: None,
        }
    }

    fn sample_entry(meta: Meta, video_id: &str, position: f64, duration: f64) -> Entry {
        Entry {
            meta,
            video_id: video_id.into(),
            position,
            duration,
            watched: false,
            times_watched: 0,
            last_stream: None,
            updated_at: 0,
        }
    }

    #[test]
    fn track_id_encoding_always_produces_valid_dbus_object_path() {
        let cases = [
            ("series", "tt0944947:1:2"),
            ("movie", "tt1375666"),
            ("", ""),
            ("custom/kind with spaces", "a/b:c d?e=f&g=h#i_j"),
            ("series", "unicode-日本語-émoji-🎬"),
        ];
        let mut seen = std::collections::HashSet::new();
        for (kind, video_id) in cases {
            let entry = sample_entry(sample_meta(kind, "Title"), video_id, 0.0, 0.0);
            let track_id = track_id_for_entry(&entry);
            assert!(
                track_id.starts_with("/org/lumenfin/track/"),
                "unexpected prefix: {track_id}"
            );
            let parsed = OwnedObjectPath::try_from(track_id.as_str());
            assert!(parsed.is_ok(), "invalid D-Bus path {track_id}: {parsed:?}");
            assert!(seen.insert(track_id), "track_id collision");
        }
    }

    #[test]
    fn snapshot_inactive_and_stopped_states() {
        let state = PlaybackState::default();
        assert_eq!(
            MprisSnapshot::from_session(None, false, &state),
            MprisSnapshot::Inactive
        );
        assert_eq!(
            MprisSnapshot::from_session(None, true, &state),
            MprisSnapshot::Stopped
        );
        assert_eq!(MprisSnapshot::Inactive.playback_status(), "Stopped");
        assert_eq!(MprisSnapshot::Stopped.playback_status(), "Stopped");
        assert!(MprisSnapshot::Inactive.metadata_map().is_empty());
        assert!(MprisSnapshot::Stopped.metadata_map().is_empty());
    }

    #[test]
    fn snapshot_for_series_episode_populates_metadata_and_nav_flags() {
        let mut meta = sample_meta("series", "Severance");
        meta.videos = vec![
            sample_video("tt11280740:1:1", 1, 1, "Good News About Hell"),
            sample_video("tt11280740:1:2", 1, 2, "Half Loop"),
            sample_video("tt11280740:1:3", 1, 3, "In Perpetuity"),
        ];
        let entry = sample_entry(meta, "tt11280740:1:2", 125.5, 3000.0);
        let playback_state = PlaybackState {
            paused: false,
            volume: 75.0,
            muted: false,
            speed: 1.25,
            ..Default::default()
        };

        let snap = MprisSnapshot::from_session(Some(&entry), false, &playback_state);
        let MprisSnapshot::Active(media) = &snap else {
            panic!("expected Active snapshot");
        };
        assert_eq!(media.title, "S01E02 · Half Loop");
        assert_eq!(media.artist, vec!["Severance"]);
        assert_eq!(media.album.as_deref(), Some("Severance — Season 1"));
        assert_eq!(
            media.art_url.as_deref(),
            Some("https://example.com/ep-1-2.jpg")
        );
        assert_eq!(media.length_us, Some(3_000_000_000));
        assert_eq!(media.position_us, 125_500_000);
        assert!(!media.paused);
        assert!((media.rate - 1.25).abs() < 1e-6);
        assert!((media.volume - 0.75).abs() < 1e-6);
        assert!(media.can_go_next);
        assert!(media.can_go_previous);
        assert!(media.can_seek);

        let metadata = snap.metadata_map();
        assert!(metadata.contains_key("mpris:trackid"));
        assert!(metadata.contains_key("mpris:length"));
        assert!(metadata.contains_key("mpris:artUrl"));
        assert!(metadata.contains_key("xesam:title"));
        assert!(metadata.contains_key("xesam:artist"));
        assert!(metadata.contains_key("xesam:album"));
    }

    #[test]
    fn snapshot_for_series_episode_handles_empty_or_redundant_title_and_video_id_fallback() {
        let mut meta = sample_meta("series", "Andor");
        meta.videos = vec![sample_video("tt9253284:1:4", 1, 4, "S01E04")];
        let entry = sample_entry(meta.clone(), "tt9253284:1:4", 10.0, 0.0);
        let snap = MprisSnapshot::from_session(Some(&entry), false, &PlaybackState::default());
        let MprisSnapshot::Active(media) = snap else {
            panic!("expected Active snapshot");
        };
        assert_eq!(media.title, "S01E04");
        assert!(!media.can_go_next);
        assert!(!media.can_go_previous);
        assert!(!media.can_seek);
        assert_eq!(media.length_us, None);

        let fallback_entry =
            sample_entry(sample_meta("series", "Andor"), "tt9253284:2:5", 5.0, 100.0);
        let fallback_snap =
            MprisSnapshot::from_session(Some(&fallback_entry), false, &PlaybackState::default());
        let MprisSnapshot::Active(fallback_media) = fallback_snap else {
            panic!("expected Active snapshot");
        };
        assert_eq!(fallback_media.title, "S02E05");
        assert_eq!(fallback_media.album.as_deref(), Some("Andor — Season 2"));
    }

    #[test]
    fn snapshot_for_movie_uses_directors_year_and_art_fallbacks_and_mute_volume() {
        let mut meta = sample_meta("movie", "Dune");
        meta.poster = Some("javascript:alert(1)".into());
        meta.background = Some("https://example.com/dune-bg.jpg".into());
        let entry = sample_entry(meta, "tt1160419", 9999.0, 9000.0);
        let playback_state = PlaybackState {
            paused: true,
            volume: 80.0,
            muted: true,
            speed: 5.0,
            ..Default::default()
        };

        let snap = MprisSnapshot::from_session(Some(&entry), false, &playback_state);
        let MprisSnapshot::Active(media) = snap else {
            panic!("expected Active snapshot");
        };
        assert_eq!(media.title, "Dune");
        assert_eq!(media.artist, vec!["Jane Doe"]);
        assert_eq!(media.album.as_deref(), Some("2024"));
        assert_eq!(
            media.art_url.as_deref(),
            Some("https://example.com/dune-bg.jpg")
        );
        assert_eq!(media.position_us, 9_000_000_000);
        assert_eq!(media.volume, 0.0);
        assert_eq!(media.rate, crate::store::PLAYBACK_SPEED_MAX);
        assert!(media.paused);
    }

    #[test]
    fn position_anchor_interpolates_when_playing_and_freezes_when_paused() {
        let t0 = Instant::now();
        let entry = sample_entry(sample_meta("movie", "Test"), "tt1", 10.0, 20.0);
        let playing_snap = MprisSnapshot::from_session(
            Some(&entry),
            false,
            &PlaybackState {
                paused: false,
                speed: 1.5,
                ..Default::default()
            },
        );
        let mut state = MprisState::default();
        state.apply(playing_snap, t0);

        assert_eq!(state.current_position_us(t0), 10_000_000);
        assert_eq!(
            state.current_position_us(t0 + Duration::from_secs(2)),
            13_000_000
        );
        assert_eq!(
            state.current_position_us(t0 + Duration::from_secs(30)),
            20_000_000
        );

        let paused_snap = MprisSnapshot::from_session(
            Some(&entry),
            false,
            &PlaybackState {
                paused: true,
                speed: 1.5,
                ..Default::default()
            },
        );
        state.apply(paused_snap, t0 + Duration::from_secs(2));
        assert_eq!(
            state.current_position_us(t0 + Duration::from_secs(10)),
            10_000_000
        );

        state.apply(MprisSnapshot::Stopped, t0 + Duration::from_secs(11));
        assert_eq!(state.current_position_us(t0 + Duration::from_secs(12)), 0);
    }

    #[test]
    fn seek_jump_detection_emits_only_on_large_same_track_jumps() {
        let t0 = Instant::now();
        let meta = sample_meta("movie", "SeekTest");
        let e1 = sample_entry(meta.clone(), "tt1", 10.0, 100.0);
        let e2_normal = sample_entry(meta.clone(), "tt1", 12.1, 100.0);
        let e3_seek = sample_entry(meta.clone(), "tt1", 40.0, 100.0);
        let e4_new_track = sample_entry(meta, "tt2", 0.0, 100.0);

        let ps = PlaybackState::default();
        let mut state = MprisState::default();

        let first = state.apply(MprisSnapshot::from_session(Some(&e1), false, &ps), t0);
        assert_eq!(first.seeked_us, None);

        let normal = state.apply(
            MprisSnapshot::from_session(Some(&e2_normal), false, &ps),
            t0 + Duration::from_secs(2),
        );
        assert_eq!(normal.seeked_us, None);

        let seeked = state.apply(
            MprisSnapshot::from_session(Some(&e3_seek), false, &ps),
            t0 + Duration::from_secs(3),
        );
        assert_eq!(seeked.seeked_us, Some(40_000_000));

        let track_change = state.apply(
            MprisSnapshot::from_session(Some(&e4_new_track), false, &ps),
            t0 + Duration::from_secs(4),
        );
        assert_eq!(track_change.seeked_us, None);
    }

    #[test]
    fn set_position_ignores_negative_positions() {
        let (tx, rx) = std_mpsc::channel();
        let iface = PlayerInterface {
            state: Arc::new(RwLock::new(MprisState::default())),
            on_command: Arc::new(move |cmd| {
                let _ = tx.send(cmd);
            }),
        };
        let track_id = OwnedObjectPath::try_from("/org/lumenfin/track/1").unwrap();

        iface.set_position(track_id.clone(), -1);
        iface.set_position(track_id.clone(), i64::MIN);
        assert!(rx.try_recv().is_err());

        iface.set_position(track_id.clone(), 0);
        assert_eq!(
            rx.try_recv().unwrap(),
            MprisCommand::SetPosition {
                track_id: "/org/lumenfin/track/1".into(),
                position_secs: 0.0,
            }
        );

        iface.set_position(track_id, 90_500_000);
        assert_eq!(
            rx.try_recv().unwrap(),
            MprisCommand::SetPosition {
                track_id: "/org/lumenfin/track/1".into(),
                position_secs: 90.5,
            }
        );
    }

    #[test]
    fn property_diff_ignores_position_ticks_and_flags_real_changes() {
        let meta = sample_meta("movie", "DiffTest");
        let e1 = sample_entry(meta.clone(), "tt1", 10.0, 100.0);
        let e2 = sample_entry(meta, "tt1", 10.5, 100.0);
        let ps = PlaybackState::default();

        let s1 = MprisSnapshot::from_session(Some(&e1), false, &ps);
        let s2 = MprisSnapshot::from_session(Some(&e2), false, &ps);
        assert!(!MprisDiff::between(&s1, &s2).any());

        let paused_ps = PlaybackState {
            paused: true,
            volume: 50.0,
            ..Default::default()
        };
        let s3 = MprisSnapshot::from_session(Some(&e2), false, &paused_ps);
        let diff = MprisDiff::between(&s2, &s3);
        assert!(diff.playback_status);
        assert!(diff.volume);
        assert!(!diff.metadata);
        assert!(!diff.rate);
        assert!(!diff.can_seek);
    }

    #[test]
    fn live_session_dbus_mpris_roundtrip() {
        static TEST_SEQ: AtomicU64 = AtomicU64::new(1);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build test tokio runtime");

        let client_conn = match runtime.block_on(Connection::session()) {
            Ok(conn) => conn,
            Err(_) => return,
        };

        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let bus_prefix = format!(
            "org.mpris.MediaPlayer2.lumenfin_test_{}_{}",
            std::process::id(),
            seq
        );
        let (cmd_tx, cmd_rx) = std_mpsc::channel();
        let mut service = MprisService::with_bus_name_prefix(bus_prefix.clone(), move |cmd| {
            let _ = cmd_tx.send(cmd);
        });

        assert_eq!(service.sync_ready(), None);
        let has_owner_before: bool = runtime.block_on(async {
            client_conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "NameHasOwner",
                    &(bus_prefix.as_str(),),
                )
                .await
                .expect("NameHasOwner before")
                .body()
                .deserialize()
                .expect("deserialize bool")
        });
        assert!(!has_owner_before);

        let mut meta = sample_meta("series", "The Bear");
        meta.videos = vec![
            sample_video("tt14452776:1:1", 1, 1, "System"),
            sample_video("tt14452776:1:2", 1, 2, "Hands"),
        ];
        let entry = sample_entry(meta, "tt14452776:1:1", 42.0, 1800.0);
        let track_id = track_id_for_entry(&entry);
        let active_snap = MprisSnapshot::from_session(
            Some(&entry),
            false,
            &PlaybackState {
                paused: false,
                volume: 85.0,
                muted: false,
                speed: 1.0,
                ..Default::default()
            },
        );
        service.update(active_snap);
        let owned = service.sync_ready().expect("expected acquired bus name");
        assert_eq!(owned, bus_prefix);

        runtime.block_on(async {
            let root_props: HashMap<String, OwnedVariant> = client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "GetAll",
                    &("org.mpris.MediaPlayer2",),
                )
                .await
                .expect("GetAll root")
                .body()
                .deserialize()
                .expect("deserialize root props");
            assert_eq!(
                String::try_from(root_props.get("Identity").unwrap().try_clone().unwrap()).unwrap(),
                "Lumenfin"
            );
            assert_eq!(
                String::try_from(root_props.get("DesktopEntry").unwrap().try_clone().unwrap())
                    .unwrap(),
                "lumenfin"
            );
            assert!(bool::try_from(root_props.get("CanRaise").unwrap()).unwrap());
            assert!(bool::try_from(root_props.get("CanQuit").unwrap()).unwrap());

            let player_props: HashMap<String, OwnedVariant> = client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "GetAll",
                    &("org.mpris.MediaPlayer2.Player",),
                )
                .await
                .expect("GetAll player")
                .body()
                .deserialize()
                .expect("deserialize player props");
            assert_eq!(
                String::try_from(
                    player_props
                        .get("PlaybackStatus")
                        .unwrap()
                        .try_clone()
                        .unwrap()
                )
                .unwrap(),
                "Playing"
            );
            assert!(bool::try_from(player_props.get("CanGoNext").unwrap()).unwrap());
            assert!(!bool::try_from(player_props.get("CanGoPrevious").unwrap()).unwrap());
            assert!(bool::try_from(player_props.get("CanSeek").unwrap()).unwrap());
            assert!(bool::try_from(player_props.get("CanControl").unwrap()).unwrap());

            let metadata: HashMap<String, OwnedVariant> =
                HashMap::try_from(player_props.get("Metadata").unwrap().try_clone().unwrap())
                    .expect("deserialize metadata");
            assert_eq!(
                String::try_from(metadata.get("xesam:title").unwrap().try_clone().unwrap())
                    .unwrap(),
                "S01E01 · System"
            );
            let meta_track_id = OwnedObjectPath::try_from(
                metadata.get("mpris:trackid").unwrap().try_clone().unwrap(),
            )
            .unwrap();
            assert_eq!(meta_track_id.as_str(), track_id.as_str());
            assert_eq!(
                i64::try_from(metadata.get("mpris:length").unwrap()).unwrap(),
                1_800_000_000
            );
            assert_eq!(
                String::try_from(metadata.get("mpris:artUrl").unwrap().try_clone().unwrap())
                    .unwrap(),
                "https://example.com/ep-1-1.jpg"
            );
            assert_eq!(
                Vec::<String>::try_from(metadata.get("xesam:artist").unwrap().try_clone().unwrap())
                    .unwrap(),
                vec!["The Bear".to_owned()]
            );
            assert_eq!(
                String::try_from(metadata.get("xesam:album").unwrap().try_clone().unwrap())
                    .unwrap(),
                "The Bear — Season 1"
            );
            let position = i64::try_from(player_props.get("Position").unwrap()).unwrap();
            assert!(
                (42_000_000..=1_800_000_000).contains(&position),
                "unexpected position: {position}"
            );

            let introspect_xml: String = client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Introspectable"),
                    "Introspect",
                    &(),
                )
                .await
                .expect("Introspect")
                .body()
                .deserialize()
                .expect("deserialize xml");
            assert!(introspect_xml.contains("org.mpris.MediaPlayer2.Player"));
            assert!(introspect_xml.contains("EmitsChangedSignal\" value=\"false\""));

            for method in ["Pause", "Play", "PlayPause", "Stop", "Next", "Previous"] {
                client_conn
                    .call_method(
                        Some(owned.as_str()),
                        OBJECT_PATH,
                        Some("org.mpris.MediaPlayer2.Player"),
                        method,
                        &(),
                    )
                    .await
                    .unwrap_or_else(|e| panic!("call {method} failed: {e}"));
            }

            client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.mpris.MediaPlayer2.Player"),
                    "Seek",
                    &(10_000_000i64,),
                )
                .await
                .expect("Seek");

            let path_arg = OwnedObjectPath::try_from(track_id.as_str()).unwrap();
            client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.mpris.MediaPlayer2.Player"),
                    "SetPosition",
                    &(path_arg, 120_000_000i64),
                )
                .await
                .expect("SetPosition");

            client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Set",
                    &(
                        "org.mpris.MediaPlayer2.Player",
                        "Volume",
                        Variant::from(0.65f64),
                    ),
                )
                .await
                .expect("Set Volume");

            client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Set",
                    &(
                        "org.mpris.MediaPlayer2.Player",
                        "Rate",
                        Variant::from(1.5f64),
                    ),
                )
                .await
                .expect("Set Rate");

            client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.mpris.MediaPlayer2"),
                    "Raise",
                    &(),
                )
                .await
                .expect("Raise");

            client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.mpris.MediaPlayer2"),
                    "Quit",
                    &(),
                )
                .await
                .expect("Quit");
        });

        let received: Vec<MprisCommand> = (0..12)
            .map(|_| {
                cmd_rx
                    .recv_timeout(Duration::from_secs(2))
                    .expect("expected MPRIS command")
            })
            .collect();
        assert_eq!(
            received,
            vec![
                MprisCommand::Pause,
                MprisCommand::Play,
                MprisCommand::PlayPause,
                MprisCommand::Stop,
                MprisCommand::Next,
                MprisCommand::Previous,
                MprisCommand::Seek { offset_secs: 10.0 },
                MprisCommand::SetPosition {
                    track_id: track_id.clone(),
                    position_secs: 120.0,
                },
                MprisCommand::SetVolume(0.65),
                MprisCommand::SetRate(1.5),
                MprisCommand::Raise,
                MprisCommand::Quit,
            ]
        );

        let (mut props_stream, mut seeked_stream) = runtime.block_on(async {
            let props_rule = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender(owned.as_str())
                .path(OBJECT_PATH)
                .interface("org.freedesktop.DBus.Properties")
                .member("PropertiesChanged")
                .build()
                .expect("props match rule");
            let seeked_rule = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender(owned.as_str())
                .path(OBJECT_PATH)
                .interface("org.mpris.MediaPlayer2.Player")
                .member("Seeked")
                .build()
                .expect("seeked match rule");
            let props = zbus::MessageStream::for_match_rule(props_rule, &client_conn, None)
                .await
                .expect("subscribe PropertiesChanged");
            let seeked = zbus::MessageStream::for_match_rule(seeked_rule, &client_conn, None)
                .await
                .expect("subscribe Seeked");
            (props, seeked)
        });

        let mut seeked_entry = entry.clone();
        seeked_entry.position = 300.0;
        let paused_snap = MprisSnapshot::from_session(
            Some(&seeked_entry),
            false,
            &PlaybackState {
                paused: true,
                volume: 65.0,
                speed: 1.5,
                ..Default::default()
            },
        );
        service.update(paused_snap.clone());
        assert_eq!(service.sync_ready().as_deref(), Some(owned.as_str()));

        let status_after: String = runtime.block_on(async {
            use std::pin::Pin;
            use std::task::{Context, Poll};
            use zbus::export::futures_core::Stream;

            async fn next_msg(stream: &mut zbus::MessageStream) -> zbus::Result<zbus::Message> {
                std::future::poll_fn(|cx: &mut Context<'_>| {
                    match Pin::new(&mut *stream).poll_next(cx) {
                        Poll::Ready(Some(item)) => Poll::Ready(item),
                        Poll::Ready(None) => {
                            Poll::Ready(Err(zbus::Error::Failure("stream ended".into())))
                        }
                        Poll::Pending => Poll::Pending,
                    }
                })
                .await
            }

            let mut saw_paused_signal = false;
            for _ in 0..8 {
                let msg = tokio::time::timeout(Duration::from_secs(2), next_msg(&mut props_stream))
                    .await
                    .expect("PropertiesChanged timeout")
                    .expect("PropertiesChanged message");
                let (iface, changed, _invalidated): (
                    String,
                    HashMap<String, OwnedVariant>,
                    Vec<String>,
                ) = msg
                    .body()
                    .deserialize()
                    .expect("deserialize PropertiesChanged");
                if iface == "org.mpris.MediaPlayer2.Player"
                    && let Some(val) = changed.get("PlaybackStatus")
                    && String::try_from(val.try_clone().unwrap()).as_deref() == Ok("Paused")
                {
                    saw_paused_signal = true;
                    break;
                }
            }
            assert!(
                saw_paused_signal,
                "expected PropertiesChanged with PlaybackStatus=Paused"
            );

            let seeked_msg =
                tokio::time::timeout(Duration::from_secs(2), next_msg(&mut seeked_stream))
                    .await
                    .expect("Seeked timeout")
                    .expect("Seeked message");
            let seeked_pos: i64 = seeked_msg.body().deserialize().expect("deserialize Seeked");
            assert_eq!(seeked_pos, 300_000_000);

            if let Ok(output) = std::process::Command::new("busctl")
                .args(["--user", "introspect", owned.as_str(), OBJECT_PATH])
                .output()
            {
                assert!(
                    output.status.success(),
                    "busctl introspect failed: {output:?}"
                );
                let stdout = String::from_utf8_lossy(&output.stdout);
                assert!(stdout.contains("org.mpris.MediaPlayer2.Player"));
                assert!(stdout.contains(".PlaybackStatus"));
                assert!(stdout.contains("\"Paused\""));
            }

            let val: OwnedVariant = client_conn
                .call_method(
                    Some(owned.as_str()),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &("org.mpris.MediaPlayer2.Player", "PlaybackStatus"),
                )
                .await
                .expect("Get PlaybackStatus")
                .body()
                .deserialize()
                .expect("deserialize status variant");
            String::try_from(val).expect("string status")
        });
        assert_eq!(status_after, "Paused");

        service.update(MprisSnapshot::Inactive);
        assert_eq!(service.sync_ready(), None);

        let has_owner_after_inactive: bool = runtime.block_on(async {
            client_conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "NameHasOwner",
                    &(owned.as_str(),),
                )
                .await
                .expect("NameHasOwner after inactive")
                .body()
                .deserialize()
                .expect("deserialize bool")
        });
        assert!(!has_owner_after_inactive);

        service.update(paused_snap.clone());
        assert_eq!(service.sync_ready().as_deref(), Some(bus_prefix.as_str()));

        let mut second = MprisService::with_bus_name_prefix(bus_prefix.clone(), |_| {});
        second.update(paused_snap);
        let fallback_name = second.sync_ready().expect("expected fallback bus name");
        assert_eq!(
            fallback_name,
            format!("{bus_prefix}.instance{}", std::process::id())
        );

        second.shutdown();
        service.shutdown();

        for name in [bus_prefix.as_str(), fallback_name.as_str()] {
            let owned_after_shutdown: bool = runtime.block_on(async {
                client_conn
                    .call_method(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        Some("org.freedesktop.DBus"),
                        "NameHasOwner",
                        &(name,),
                    )
                    .await
                    .expect("NameHasOwner after shutdown")
                    .body()
                    .deserialize()
                    .expect("deserialize bool")
            });
            assert!(
                !owned_after_shutdown,
                "expected {name} to be released after shutdown"
            );
        }
    }
}
