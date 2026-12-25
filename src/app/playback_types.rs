use super::{ContinueWatchingTarget, PlayerMenu};
use crate::{
    addon::{self, Addon, Meta, Stream, Subtitle},
    player, skip_segments,
    store::{Data, Entry},
};
use gpui::{Decorations, Task, Window, WindowVisibility};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default)]
pub struct PlayerOverlayIdle {
    hidden: bool,
    seq: u64,
    armed_seq: u64,
    last_mouse_pos: Option<(f32, f32)>,
}

impl PlayerOverlayIdle {
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn wake(&mut self) {
        self.hidden = false;
        self.seq = self.seq.wrapping_add(1);
    }

    pub fn seed_mouse_pos(&mut self, pos: (f32, f32)) {
        if self.last_mouse_pos.is_none() {
            self.last_mouse_pos = Some(pos);
        }
    }

    pub fn on_mouse_move(&mut self, pos: (f32, f32)) -> bool {
        if let Some((lx, ly)) = self.last_mouse_pos
            && (pos.0 - lx).hypot(pos.1 - ly) < 1.0
        {
            return false;
        }
        self.last_mouse_pos = Some(pos);
        self.wake();
        true
    }

    pub fn defer_hide(&mut self) {
        if !self.hidden {
            self.armed_seq = self.seq.wrapping_sub(1);
        }
    }

    pub fn take_timer_to_arm(&mut self, keep_visible: bool) -> Option<u64> {
        if self.hidden || keep_visible || self.armed_seq == self.seq {
            return None;
        }
        self.armed_seq = self.seq;
        Some(self.seq)
    }

    pub fn try_hide(
        &mut self,
        seq: u64,
        playing: bool,
        external_player: bool,
        keep_visible: bool,
    ) -> bool {
        if self.hidden || self.seq != seq || !playing || external_player {
            return false;
        }
        if keep_visible {
            self.armed_seq = self.seq.wrapping_sub(1);
            return false;
        }
        self.hidden = true;
        true
    }

    pub fn hide_immediately(
        &mut self,
        playing: bool,
        external_player: bool,
        keep_visible: bool,
    ) -> bool {
        if self.hidden || !playing || external_player {
            return false;
        }
        if keep_visible {
            self.armed_seq = self.seq.wrapping_sub(1);
            return false;
        }
        self.hidden = true;
        self.seq = self.seq.wrapping_add(1);
        self.armed_seq = self.seq;
        true
    }

    pub fn reset(&mut self) {
        self.hidden = false;
        self.seq = self.seq.wrapping_add(1);
        self.armed_seq = self.seq;
        self.last_mouse_pos = None;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DropCounts {
    pub(crate) ui_pipe: u64,
    pub(crate) vo: u64,
    pub(crate) decoder: u64,
}

impl DropCounts {
    pub(crate) fn total(self) -> u64 {
        self.ui_pipe
            .saturating_add(self.vo)
            .saturating_add(self.decoder)
    }

    pub(crate) fn saturating_sub(self, previous: Self) -> Self {
        Self {
            ui_pipe: self.ui_pipe.saturating_sub(previous.ui_pipe),
            vo: self.vo.saturating_sub(previous.vo),
            decoder: self.decoder.saturating_sub(previous.decoder),
        }
    }
}

#[derive(Default)]
pub struct FrameMetrics {
    pub presented_frames: u64,
    pub presented_fps: f64,
    pub frame_ms_avg: f64,
    pub frame_ms_max: f64,
    pub late_frames: u64,
    pub recent_late_frames: u64,
    pub(crate) window_times: VecDeque<(Instant, DropCounts)>,
    pub(crate) pending: bool,
    pub(crate) superseded: u64,
    pub(crate) recent_drops: DropCounts,
    pub(crate) native_measured: bool,
}

impl FrameMetrics {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn clear_gap(&mut self) {
        self.window_times.clear();
        self.presented_fps = 0.;
        self.recent_drops = DropCounts::default();
        self.frame_ms_avg = 0.;
        self.frame_ms_max = 0.;
        self.recent_late_frames = 0;
        self.native_measured = false;
    }

    pub(crate) fn queue_frame(&mut self) {
        if self.pending {
            self.superseded += 1;
        }
        self.pending = true;
    }

    #[cfg(test)]
    pub(crate) fn draw_pending(&mut self, stats: &player::PlayerStats, paused: bool) {
        self.draw_pending_with_speed(stats, paused, 1.0);
    }

    pub(crate) fn draw_pending_with_speed(
        &mut self,
        stats: &player::PlayerStats,
        paused: bool,
        speed: f64,
    ) {
        if std::mem::take(&mut self.pending) {
            if paused {
                self.presented_frames += 1;
                self.clear_gap();
            } else {
                let target_fps = if stats.container_fps > 1.0 && speed.is_finite() && speed > 0.0 {
                    stats.container_fps * speed
                } else {
                    0.0
                };
                self.record_frame_at_with_target(
                    Instant::now(),
                    self.drop_counts(stats),
                    target_fps,
                );
            }
        }
    }

    pub(crate) fn drop_counts(&self, stats: &player::PlayerStats) -> DropCounts {
        DropCounts {
            ui_pipe: self.superseded.saturating_add(stats.pipe_drops),
            vo: stats.mpv_vo_drops,
            decoder: stats.mpv_decoder_drops,
        }
    }

    pub(crate) fn total_drops(&self, stats: &player::PlayerStats) -> u64 {
        self.drop_counts(stats).total()
    }

    pub(crate) fn measuring(&self) -> bool {
        if self.native_measured {
            return false;
        }
        match (self.window_times.front(), self.window_times.back()) {
            (Some((first, _)), Some((last, _))) => {
                last.duration_since(*first) < Duration::from_millis(500)
            }
            _ => true,
        }
    }

    pub fn sync_from_native(
        &mut self,
        native: wayland_video::NativeFrameTelemetry,
        stats: &player::PlayerStats,
        paused: bool,
    ) {
        if paused {
            self.presented_frames = native.presented_frames;
            self.clear_gap();
            return;
        }
        let now = Instant::now();
        let drops = self.drop_counts(stats);
        if self
            .window_times
            .back()
            .is_some_and(|(prev, _)| now.duration_since(*prev) > Duration::from_secs(2))
        {
            self.window_times.clear();
        }
        self.window_times.push_back((now, drops));
        while self
            .window_times
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.window_times.pop_front();
        }
        if let Some(&(_, previous)) = self.window_times.front() {
            self.recent_drops = drops.saturating_sub(previous);
        }
        self.presented_frames = native.presented_frames;
        self.presented_fps = native.presented_fps;
        self.frame_ms_avg = native.frame_ms_avg;
        self.frame_ms_max = native.frame_ms_max;
        self.recent_late_frames = native.late_frames_recent;
        self.late_frames = native.late_frames_total;
        self.native_measured = native.presented_frames >= 2 && native.presented_fps > 0.0;
    }

    #[cfg(test)]
    pub(crate) fn record_frame_at(&mut self, now: Instant, drops: DropCounts) {
        self.record_frame_at_with_target(now, drops, 0.0);
    }

    pub(crate) fn record_frame_at_with_target(
        &mut self,
        now: Instant,
        drops: DropCounts,
        target_fps: f64,
    ) {
        let prev_dt = self
            .window_times
            .back()
            .map(|(prev, _)| now.duration_since(*prev));
        if prev_dt.is_some_and(|dt| dt > Duration::from_millis(500)) {
            self.clear_gap();
        } else if let Some(dt) = prev_dt
            && target_fps > 1.0
            && dt.as_secs_f64() * 1000.0 > (1000.0 / target_fps) * 1.45
        {
            self.late_frames += 1;
        }
        self.native_measured = false;
        self.presented_frames += 1;
        self.window_times.push_back((now, drops));
        while self
            .window_times
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.window_times.pop_front();
        }
        if let Some(&(start, previous)) = self.window_times.front() {
            self.recent_drops = drops.saturating_sub(previous);
            let seconds = now.duration_since(start).as_secs_f64();
            if seconds > 0. {
                self.presented_fps = (self.window_times.len() - 1) as f64 / seconds;
                self.frame_ms_avg = 1000. / self.presented_fps;
                self.frame_ms_max = self
                    .window_times
                    .iter()
                    .zip(self.window_times.iter().skip(1))
                    .map(|((a, _), (b, _))| b.duration_since(*a).as_secs_f64() * 1000.)
                    .fold(0., f64::max);
                self.recent_late_frames = if target_fps > 1.0 {
                    let threshold_ms = (1000.0 / target_fps) * 1.45;
                    self.window_times
                        .iter()
                        .zip(self.window_times.iter().skip(1))
                        .filter(|((a, _), (b, _))| {
                            b.duration_since(*a).as_secs_f64() * 1000. > threshold_ms
                        })
                        .count() as u64
                } else {
                    0
                };
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PipCorner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl PipCorner {
    pub fn next(self) -> Self {
        match self {
            Self::BottomRight => Self::BottomLeft,
            Self::BottomLeft => Self::TopLeft,
            Self::TopLeft => Self::TopRight,
            Self::TopRight => Self::BottomRight,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BottomRight => "Bottom Right",
            Self::BottomLeft => "Bottom Left",
            Self::TopRight => "Top Right",
            Self::TopLeft => "Top Left",
        }
    }
}

pub const PIP_VIDEO_WIDTH_PX: f32 = 384.0;
pub const PIP_VIDEO_HEIGHT_PX: f32 = 216.0;
pub const PIP_CONTROL_BAR_HEIGHT_PX: f32 = 44.0;
pub const PIP_MARGIN_PX: f32 = 20.0;
pub const PIP_TOP_MARGIN_PX: f32 = 76.0;

pub fn compute_pip_video_geometry_from_dims(
    viewport_w: f32,
    viewport_h: f32,
    window_scale: f32,
    client_inset: f32,
    ui_scale: f32,
    corner: PipCorner,
) -> wayland_video::SurfaceGeometry {
    let inset = client_inset.max(0.0);
    let inner_w = (viewport_w - 2.0 * inset).max(1.0);
    let inner_h = (viewport_h - 2.0 * inset).max(1.0);
    let margin = (PIP_MARGIN_PX * ui_scale).round();
    let top_margin = (PIP_TOP_MARGIN_PX * ui_scale).round();
    let bar_h = (PIP_CONTROL_BAR_HEIGHT_PX * ui_scale).round();
    let max_w = (inner_w - 2.0 * margin).max(120.0);
    let max_h = (inner_h - margin - top_margin - bar_h).max(68.0);
    let logical_w = (PIP_VIDEO_WIDTH_PX * ui_scale).min(max_w).round().max(1.0);
    let logical_h = (PIP_VIDEO_HEIGHT_PX * ui_scale).min(max_h).round().max(1.0);
    let card_h = logical_h + bar_h;
    let x = match corner {
        PipCorner::BottomRight | PipCorner::TopRight => inset + inner_w - margin - logical_w,
        PipCorner::BottomLeft | PipCorner::TopLeft => inset + margin,
    };
    let y = match corner {
        PipCorner::BottomRight | PipCorner::BottomLeft => inset + inner_h - margin - card_h,
        PipCorner::TopRight | PipCorner::TopLeft => inset + top_margin,
    };
    let physical_w = (logical_w * window_scale).round().max(1.0);
    let physical_h = (logical_h * window_scale).round().max(1.0);
    wayland_video::SurfaceGeometry {
        x: x.round() as i32,
        y: y.round() as i32,
        logical_width: logical_w as u32,
        logical_height: logical_h as u32,
        physical_width: physical_w as u32,
        physical_height: physical_h as u32,
        buffer_scale: window_scale.ceil().max(1.0) as i32,
        above: true,
    }
    .sanitized()
}

pub fn compute_video_geometry(window: &Window) -> wayland_video::SurfaceGeometry {
    let vp = window.viewport_size();
    let scale = window.scale_factor();
    let inset = if matches!(window.window_decorations(), Decorations::Client { .. })
        && !window.is_fullscreen()
    {
        window.client_inset().map_or(0.0, f32::from).max(0.0)
    } else {
        0.0
    };
    let logical_w = (f32::from(vp.width) - 2.0 * inset).round().max(1.0);
    let logical_h = (f32::from(vp.height) - 2.0 * inset).round().max(1.0);
    let physical_w = (logical_w * scale).round().max(1.0);
    let physical_h = (logical_h * scale).round().max(1.0);
    wayland_video::SurfaceGeometry {
        x: inset.round() as i32,
        y: inset.round() as i32,
        logical_width: logical_w as u32,
        logical_height: logical_h as u32,
        physical_width: physical_w as u32,
        physical_height: physical_h as u32,
        buffer_scale: scale.ceil().max(1.0) as i32,
        above: false,
    }
    .sanitized()
}

#[derive(Clone)]
pub struct PendingEpisodeTransition {
    pub meta: Arc<Meta>,
    pub video_id: String,
}

pub(crate) fn is_in_player_view(
    external_player: bool,
    has_playing: bool,
    has_pending_episode: bool,
) -> bool {
    !external_player && (has_playing || has_pending_episode)
}

pub(super) fn pick_fallback_stream(
    sources: &[(usize, Stream)],
    preferred_provider: Option<usize>,
) -> Option<(usize, Stream)> {
    if let Some(target) = preferred_provider
        && let Some(found) = sources
            .iter()
            .find(|(p, s)| *p == target && !s.is_external())
            .cloned()
    {
        return Some(found);
    }
    sources.iter().find(|(_, s)| !s.is_external()).cloned()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AutoWatchState {
    #[default]
    Armed,
    Marked,
    Suppressed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlaybackStopReason {
    UserStop,
    AdvanceNextEpisode,
}

pub(super) fn apply_playback_watch_completion(
    entry: &mut Entry,
    auto_watch: &mut AutoWatchState,
    advancing_next: bool,
    ended: bool,
) -> bool {
    if *auto_watch == AutoWatchState::Armed
        && !entry.watched
        && entry.should_auto_mark_watched(advancing_next, ended)
    {
        entry.watched = true;
        entry.times_watched = entry.times_watched.saturating_add(1);
        *auto_watch = AutoWatchState::Marked;
        return true;
    }
    false
}

pub(super) fn is_advancing_to_next_episode(
    playing: &Entry,
    target_meta: &Meta,
    target_video_id: &str,
) -> bool {
    playing.meta.kind == target_meta.kind
        && playing.meta.id == target_meta.id
        && (target_meta
            .next_video(&playing.video_id)
            .is_some_and(|v| v.id == target_video_id)
            || playing
                .meta
                .next_video(&playing.video_id)
                .is_some_and(|v| v.id == target_video_id))
}

pub(crate) const PLAYBACK_CHECKPOINT_INTERVAL_SECS: f64 = 60.0;
const PLAYBACK_SEEK_BACKWARD_THRESHOLD_SECS: f64 = 1.5;
const PLAYBACK_SEEK_FORWARD_SLACK_SECS: f64 = 2.5;
const PLAYBACK_SEEK_MIN_SAVED_DELTA_SECS: f64 = 1.0;

pub(crate) struct PlaybackProgressSaveCheck<'a> {
    pub(crate) existing: Option<&'a Entry>,
    pub(crate) prev_pos: f64,
    pub(crate) new_pos: f64,
    pub(crate) new_dur: f64,
    pub(crate) watched: bool,
    pub(crate) became_watched: bool,
    pub(crate) last_stream: &'a Option<crate::store::SavedStream>,
    pub(crate) elapsed_wall_secs: Option<f64>,
    pub(crate) speed: f64,
    pub(crate) paused: bool,
}

pub(crate) fn should_save_playback_progress(check: PlaybackProgressSaveCheck<'_>) -> bool {
    if check.became_watched {
        return true;
    }
    let Some(saved) = check.existing else {
        return true;
    };
    if saved.watched != check.watched
        || saved.last_stream != *check.last_stream
        || (saved.duration == 0.0 && check.new_dur > 0.0)
    {
        return true;
    }
    let delta_from_saved = (saved.position - check.new_pos).abs();
    if delta_from_saved >= PLAYBACK_CHECKPOINT_INTERVAL_SECS {
        return true;
    }
    if let Some(elapsed) = check.elapsed_wall_secs
        && delta_from_saved >= PLAYBACK_SEEK_MIN_SAVED_DELTA_SECS
    {
        let step = check.new_pos - check.prev_pos;
        let expected = if check.paused {
            0.0
        } else {
            let speed = if check.speed.is_finite() {
                check.speed.clamp(0.25, 4.0)
            } else {
                1.0
            };
            elapsed.max(0.0) * speed
        };
        if step < -PLAYBACK_SEEK_BACKWARD_THRESHOLD_SECS
            || step > expected + PLAYBACK_SEEK_FORWARD_SLACK_SECS
        {
            return true;
        }
    }
    false
}

pub(super) struct ActivePlaybackTeardown<'a> {
    pub(super) controls: &'a mut Option<std::sync::mpsc::Sender<player::Control>>,
    pub(super) playing_stream_url: &'a mut Option<String>,
    pub(super) playing_stream_label: &'a mut Option<String>,
    pub(super) playing_stream_headers: &'a mut BTreeMap<String, String>,
    pub(super) playing_subtitles: &'a mut Vec<Subtitle>,
    pub(super) pending_episode: &'a mut Option<PendingEpisodeTransition>,
    pub(super) last_playback_progress_at: &'a mut Option<Instant>,
    pub(super) player_pip: &'a mut bool,
    pub(super) native_video_ready: &'a mut bool,
    pub(super) player_menu: &'a mut PlayerMenu,
    pub(super) player_hud_hovered: &'a mut bool,
    pub(super) player_volume_scroll_accum: &'a mut f32,
    pub(super) player_overlay: &'a mut PlayerOverlayIdle,
    pub(super) player_overlay_timer: &'a mut Option<Task<()>>,
    pub(super) next_episode_dismissed_for: &'a mut Option<String>,
    pub(super) skip_segments: &'a mut skip_segments::SkipSessionState,
}

impl ActivePlaybackTeardown<'_> {
    pub(super) fn reset(self) -> Option<String> {
        *self.controls = None;
        *self.playing_stream_url = None;
        *self.playing_stream_label = None;
        self.playing_stream_headers.clear();
        self.playing_subtitles.clear();
        *self.pending_episode = None;
        *self.last_playback_progress_at = None;
        *self.player_pip = false;
        *self.native_video_ready = false;
        *self.player_menu = PlayerMenu::None;
        *self.player_hud_hovered = false;
        *self.player_volume_scroll_accum = 0.0;
        self.player_overlay.reset();
        *self.player_overlay_timer = None;
        self.skip_segments.reset();
        self.next_episode_dismissed_for.take()
    }
}

pub(super) fn apply_playback_state(
    data: &mut Data,
    playback_state: &mut player::PlaybackState,
    state: player::PlaybackState,
) -> bool {
    let volume_changed = data.player_prefs.update_volume(state.volume);
    *playback_state = state;
    volume_changed
}

pub(super) fn should_pause_for_window_visibility(
    visibility: WindowVisibility,
    data: &Data,
    is_playing: bool,
    playback: &player::PlaybackState,
) -> bool {
    visibility == WindowVisibility::Hidden
        && data.player_prefs.pause_on_minimize
        && is_playing
        && !data.external_player
        && !playback.paused
}

pub(crate) enum ContinueWatchingResumePlan {
    StartSavedStream {
        meta: Meta,
        video_id: String,
        stream: Stream,
        provider_url: Option<url::Url>,
        autoplay_group: Option<(usize, String)>,
    },
    StartLocalFile {
        meta: Meta,
        video_id: String,
        stream: Stream,
    },
    MissingLocalFile,
    FallbackToDetails {
        meta: Meta,
        video_id: String,
    },
    MissingEntry,
}

impl std::fmt::Debug for ContinueWatchingResumePlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StartSavedStream {
                meta,
                video_id,
                stream,
                provider_url,
                autoplay_group,
            } => f
                .debug_struct("StartSavedStream")
                .field("meta_id", &meta.id)
                .field("video_id", video_id)
                .field("stream_source", &stream.source)
                .field("provider_url", provider_url)
                .field("autoplay_group", autoplay_group)
                .finish(),
            Self::StartLocalFile {
                meta,
                video_id,
                stream,
            } => f
                .debug_struct("StartLocalFile")
                .field("meta_id", &meta.id)
                .field("video_id", video_id)
                .field("stream_source", &stream.source)
                .finish(),
            Self::MissingLocalFile => f.write_str("MissingLocalFile"),
            Self::FallbackToDetails { meta, video_id } => f
                .debug_struct("FallbackToDetails")
                .field("meta_id", &meta.id)
                .field("video_id", video_id)
                .finish(),
            Self::MissingEntry => f.write_str("MissingEntry"),
        }
    }
}

pub(crate) fn resolve_continue_watching_resume(
    history: &[Entry],
    addons: &[Addon],
    target: &ContinueWatchingTarget,
) -> ContinueWatchingResumePlan {
    let entry = history
        .iter()
        .find(|e| {
            e.meta.kind == target.kind
                && e.meta.id == target.id
                && e.video_id == target.video_id
                && !e.watched
        })
        .or_else(|| {
            history.iter().find(|e| {
                e.meta.kind == target.kind
                    && e.meta.id == target.id
                    && e.video_id == target.video_id
            })
        });

    let Some(entry) = entry else {
        return ContinueWatchingResumePlan::MissingEntry;
    };

    if let Some(path) = &entry.meta.local {
        if !path.is_file() {
            return ContinueWatchingResumePlan::MissingLocalFile;
        }
        if let Some(saved) = &entry.last_stream {
            return ContinueWatchingResumePlan::StartSavedStream {
                meta: entry.meta.clone(),
                video_id: entry.video_id.clone(),
                stream: saved.to_stream(),
                provider_url: saved.provider_url.clone(),
                autoplay_group: None,
            };
        }
        if let Ok(url) = url::Url::from_file_path(path) {
            return ContinueWatchingResumePlan::StartLocalFile {
                meta: entry.meta.clone(),
                video_id: entry.video_id.clone(),
                stream: Stream {
                    binge_group: None,
                    name: "Local file".into(),
                    description: path.display().to_string(),
                    label: entry.meta.name.clone(),
                    source: addon::StreamSource::Direct(url),
                    informational: false,
                    headers: Default::default(),
                    subtitles: vec![],
                },
            };
        }
        return ContinueWatchingResumePlan::FallbackToDetails {
            meta: entry.meta.clone(),
            video_id: entry.video_id.clone(),
        };
    }

    if let Some(saved) = &entry.last_stream {
        let autoplay_group = saved.binge_group.clone().and_then(|group| {
            let provider = saved
                .provider_url
                .as_ref()
                .and_then(|pu| addons.iter().position(|a| &a.url == pu))?;
            Some((provider, group))
        });
        return ContinueWatchingResumePlan::StartSavedStream {
            meta: entry.meta.clone(),
            video_id: entry.video_id.clone(),
            stream: saved.to_stream(),
            provider_url: saved.provider_url.clone(),
            autoplay_group,
        };
    }

    ContinueWatchingResumePlan::FallbackToDetails {
        meta: entry.meta.clone(),
        video_id: entry.video_id.clone(),
    }
}
