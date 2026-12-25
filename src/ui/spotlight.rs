use crate::{
    Message, Modal, Page, Session,
    addon::Meta,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};
use std::{
    collections::{HashMap, VecDeque},
    fmt,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

pub const SPOTLIGHT_MAX_ITEMS: usize = 6;
pub const SPOTLIGHT_HERO_HEIGHT: f32 = 576.0;
pub const SPOTLIGHT_INTERVAL: Duration = Duration::from_secs(8);
pub const SPOTLIGHT_FADE_DURATION: Duration = Duration::from_millis(520);
pub const SPOTLIGHT_CONTENT_FADE_DURATION: Duration = Duration::from_millis(360);
pub const SPOTLIGHT_ZOOM_START: f32 = 1.08;
pub const SPOTLIGHT_ZOOM_END: f32 = 1.0;
const BACKDROP_CACHE_LIMIT: usize = 10;
const ASPECT_BUCKET_SCALE: f32 = 20.0;
const MIN_TIMER_DELAY: Duration = Duration::from_millis(50);
const MAX_ZOOM_SRC_WIDTH: u32 = 1408;
const MAX_ZOOM_OUT_WIDTH: u32 = 1280;
const ZOOM_FRAME_INTERVAL: Duration = Duration::from_millis(33);
const ZOOM_SCALE_EPSILON: f32 = 0.0002;
const ZOOM_START_SKIP_EPSILON: f32 = 0.00005;
const ZOOM_PARALLEL_MIN_HEIGHT: u32 = 64;
const ZOOM_MAX_THREADS: usize = 8;
const FP_SHIFT: u32 = 24;
const FP_FRAC_MASK: i64 = (1 << FP_SHIFT) - 1;
const FP_WEIGHT_ROUND: i64 = 1 << (FP_SHIFT - 9);
const FP_WEIGHT_SHIFT: u32 = FP_SHIFT - 8;

pub struct PreparedBackdrop {
    src_w: u32,
    src_h: u32,
    src_bgra: Arc<[u8]>,
    out_w: u32,
    out_h: u32,
    mask: Arc<[(u16, u16)]>,
    start_frame: Arc<RenderImage>,
    rest_frame: Arc<RenderImage>,
}

impl fmt::Debug for PreparedBackdrop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedBackdrop")
            .field("src_w", &self.src_w)
            .field("src_h", &self.src_h)
            .field("out_w", &self.out_w)
            .field("out_h", &self.out_h)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreparedFrameSlot {
    Start,
    Rest,
}

#[derive(Clone, Debug)]
pub(crate) enum OutgoingFrame {
    Owned(Arc<RenderImage>),
    Prepared {
        backdrop: Arc<PreparedBackdrop>,
        slot: PreparedFrameSlot,
    },
}

impl OutgoingFrame {
    fn image(&self) -> Arc<RenderImage> {
        match self {
            Self::Owned(image) => image.clone(),
            Self::Prepared { backdrop, slot } => match slot {
                PreparedFrameSlot::Start => backdrop.start_frame.clone(),
                PreparedFrameSlot::Rest => backdrop.rest_frame.clone(),
            },
        }
    }
}

struct ActiveZoomFrame {
    slide_seq: u64,
    url: String,
    aspect_bucket: u32,
    image: Arc<RenderImage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoplayPlayback {
    Running {
        slide_started_at: Instant,
        armed_seq: Option<u64>,
    },
    Paused {
        elapsed: Duration,
    },
    Suspended {
        elapsed: Duration,
    },
}

#[derive(Clone, Debug)]
pub struct SlideTransition {
    pub seq: u64,
    pub outgoing_backdrop_url: Option<String>,
    pub outgoing_scale: f32,
    pub started_at: Instant,
    pub(crate) outgoing_frame: Option<OutgoingFrame>,
}

enum BackdropEntry {
    Pending,
    Ready(Arc<PreparedBackdrop>),
    Failed,
}

pub(crate) struct SpotlightState {
    index: usize,
    seq: u64,
    slide_seq: u64,
    playback: AutoplayPlayback,
    run_initial_elapsed: Duration,
    transition: Option<SlideTransition>,
    timer: Option<Task<()>>,
    zoom_frame: Option<ActiveZoomFrame>,
    zoom_task: Option<Task<()>>,
    zoom_armed_key: Option<(u64, String, u32)>,
    last_aspect_bucket: Option<u32>,
    backdrops: HashMap<(String, u32), BackdropEntry>,
    backdrop_order: VecDeque<(String, u32)>,
    evicted_backdrops: Vec<Arc<PreparedBackdrop>>,
    stale_images: Vec<Arc<RenderImage>>,
}

impl SpotlightState {
    pub fn new(autoplay_enabled: bool) -> Self {
        let playback = if autoplay_enabled {
            AutoplayPlayback::Suspended {
                elapsed: Duration::ZERO,
            }
        } else {
            AutoplayPlayback::Paused {
                elapsed: Duration::ZERO,
            }
        };
        Self {
            index: 0,
            seq: 0,
            slide_seq: 0,
            playback,
            run_initial_elapsed: Duration::ZERO,
            transition: None,
            timer: None,
            zoom_frame: None,
            zoom_task: None,
            zoom_armed_key: None,
            last_aspect_bucket: None,
            backdrops: HashMap::new(),
            backdrop_order: VecDeque::new(),
            evicted_backdrops: Vec::new(),
            stale_images: Vec::new(),
        }
    }

    pub fn active_index(&self, count: usize) -> usize {
        if count == 0 { 0 } else { self.index % count }
    }

    pub fn is_paused(&self) -> bool {
        matches!(self.playback, AutoplayPlayback::Paused { .. })
    }

    fn current_elapsed(&self, now: Instant) -> Duration {
        match self.playback {
            AutoplayPlayback::Running {
                slide_started_at, ..
            } => now
                .saturating_duration_since(slide_started_at)
                .min(SPOTLIGHT_INTERVAL),
            AutoplayPlayback::Paused { elapsed } | AutoplayPlayback::Suspended { elapsed } => {
                elapsed.min(SPOTLIGHT_INTERVAL)
            }
        }
    }

    fn stop_zoom_task(&mut self) {
        self.zoom_task = None;
        self.zoom_armed_key = None;
    }

    fn clear_zoom_frame(&mut self) {
        if let Some(frame) = self.zoom_frame.take() {
            self.stale_images.push(frame.image);
        }
    }

    fn retire_transition(&mut self, transition: SlideTransition) {
        if let Some(OutgoingFrame::Owned(image)) = transition.outgoing_frame {
            self.stale_images.push(image);
        }
    }

    fn retire_backdrop(&mut self, backdrop: Arc<PreparedBackdrop>) {
        self.evicted_backdrops.push(backdrop);
    }

    fn is_zoom_task_current(&self, seq: u64, url: &str, aspect_bucket: u32) -> bool {
        matches!(self.playback, AutoplayPlayback::Running { .. })
            && self.seq == seq
            && self
                .zoom_armed_key
                .as_ref()
                .is_some_and(|(s, u, b)| *s == seq && u == url && *b == aspect_bucket)
    }

    fn ready_backdrop_for_url(&self, url: &str) -> Option<Arc<PreparedBackdrop>> {
        if let Some(bucket) = self.last_aspect_bucket
            && let Some(BackdropEntry::Ready(prepared)) =
                self.backdrops.get(&(url.to_owned(), bucket))
        {
            return Some(prepared.clone());
        }
        self.backdrop_order.iter().rev().find_map(|key| {
            if key.0 != url {
                return None;
            }
            match self.backdrops.get(key) {
                Some(BackdropEntry::Ready(prepared)) => Some(prepared.clone()),
                _ => None,
            }
        })
    }

    fn capture_outgoing_frame(
        &mut self,
        outgoing_url: Option<&str>,
        outgoing_scale: f32,
    ) -> Option<OutgoingFrame> {
        if let Some(frame) = self.zoom_frame.take() {
            if outgoing_url.is_some_and(|url| frame.url == url) {
                return Some(OutgoingFrame::Owned(frame.image));
            }
            self.stale_images.push(frame.image);
        }
        let url = outgoing_url?;
        let prepared = self.ready_backdrop_for_url(url)?;
        let closer_to_start = (outgoing_scale - SPOTLIGHT_ZOOM_START).abs()
            < (outgoing_scale - SPOTLIGHT_ZOOM_END).abs();
        let slot = if closer_to_start {
            PreparedFrameSlot::Start
        } else {
            PreparedFrameSlot::Rest
        };
        Some(OutgoingFrame::Prepared {
            backdrop: prepared,
            slot,
        })
    }

    fn reap_resources(&mut self, now: Instant) -> Vec<Arc<RenderImage>> {
        let expired = self.transition.as_ref().is_some_and(|t| {
            now.saturating_duration_since(t.started_at) >= SPOTLIGHT_FADE_DURATION
        });
        if expired && let Some(old) = self.transition.take() {
            self.retire_transition(old);
        }
        let mut remaining = Vec::with_capacity(self.evicted_backdrops.len());
        for backdrop in self.evicted_backdrops.drain(..) {
            if Arc::strong_count(&backdrop) == 1 {
                self.stale_images.push(backdrop.start_frame.clone());
                self.stale_images.push(backdrop.rest_frame.clone());
            } else {
                remaining.push(backdrop);
            }
        }
        self.evicted_backdrops = remaining;
        std::mem::take(&mut self.stale_images)
    }

    pub fn reset_board(&mut self, autoplay_enabled: bool) {
        self.index = 0;
        if let Some(old) = self.transition.take() {
            self.retire_transition(old);
        }
        self.timer = None;
        self.stop_zoom_task();
        self.clear_zoom_frame();
        self.run_initial_elapsed = Duration::ZERO;
        self.playback = if autoplay_enabled {
            AutoplayPlayback::Suspended {
                elapsed: Duration::ZERO,
            }
        } else {
            AutoplayPlayback::Paused {
                elapsed: Duration::ZERO,
            }
        };
        self.seq = self.seq.wrapping_add(1);
        self.slide_seq = self.slide_seq.wrapping_add(1);
    }

    fn start_running_from(&mut self, elapsed: Duration, now: Instant) {
        let clamped = elapsed.min(SPOTLIGHT_INTERVAL);
        let slide_started_at = now.checked_sub(clamped).unwrap_or(now);
        let actual_elapsed = now
            .saturating_duration_since(slide_started_at)
            .min(SPOTLIGHT_INTERVAL);
        self.run_initial_elapsed = actual_elapsed;
        self.playback = AutoplayPlayback::Running {
            slide_started_at,
            armed_seq: None,
        };
    }

    pub fn sync(
        &mut self,
        can_run: bool,
        autoplay_enabled: bool,
        now: Instant,
    ) -> Option<(u64, Duration)> {
        if !autoplay_enabled {
            if !matches!(self.playback, AutoplayPlayback::Paused { .. }) {
                let elapsed = self.current_elapsed(now);
                self.playback = AutoplayPlayback::Paused { elapsed };
                self.seq = self.seq.wrapping_add(1);
            }
            self.timer = None;
            self.stop_zoom_task();
            if self.current_elapsed(now).is_zero() {
                self.clear_zoom_frame();
            }
            return None;
        }
        if !can_run {
            if !matches!(self.playback, AutoplayPlayback::Suspended { .. }) {
                let elapsed = self.current_elapsed(now);
                self.playback = AutoplayPlayback::Suspended { elapsed };
                self.seq = self.seq.wrapping_add(1);
            }
            self.timer = None;
            self.stop_zoom_task();
            if self.current_elapsed(now).is_zero() {
                self.clear_zoom_frame();
            }
            return None;
        }
        match self.playback {
            AutoplayPlayback::Paused { elapsed } | AutoplayPlayback::Suspended { elapsed } => {
                self.seq = self.seq.wrapping_add(1);
                self.start_running_from(elapsed, now);
            }
            AutoplayPlayback::Running { .. } => {}
        }
        if let AutoplayPlayback::Running {
            slide_started_at,
            armed_seq,
        } = &mut self.playback
            && *armed_seq != Some(self.seq)
        {
            *armed_seq = Some(self.seq);
            let elapsed = now
                .saturating_duration_since(*slide_started_at)
                .min(SPOTLIGHT_INTERVAL);
            let remaining = SPOTLIGHT_INTERVAL
                .saturating_sub(elapsed)
                .max(MIN_TIMER_DELAY);
            return Some((self.seq, remaining));
        }
        None
    }

    pub fn select(
        &mut self,
        next_index: usize,
        count: usize,
        outgoing_backdrop_url: Option<String>,
        autoplay_enabled: bool,
        can_run: bool,
        now: Instant,
    ) {
        if count == 0 {
            return;
        }
        let current = self.active_index(count);
        let target = next_index % count;
        if target == current {
            return;
        }
        let outgoing_scale = self.current_scale(now);
        let outgoing_frame =
            self.capture_outgoing_frame(outgoing_backdrop_url.as_deref(), outgoing_scale);
        self.index = target;
        self.seq = self.seq.wrapping_add(1);
        self.slide_seq = self.slide_seq.wrapping_add(1);
        if let Some(old) = self.transition.replace(SlideTransition {
            seq: self.seq,
            outgoing_backdrop_url,
            outgoing_scale,
            started_at: now,
            outgoing_frame,
        }) {
            self.retire_transition(old);
        }
        self.timer = None;
        self.stop_zoom_task();
        self.run_initial_elapsed = Duration::ZERO;
        self.playback = if !autoplay_enabled {
            AutoplayPlayback::Paused {
                elapsed: Duration::ZERO,
            }
        } else if can_run {
            AutoplayPlayback::Running {
                slide_started_at: now,
                armed_seq: None,
            }
        } else {
            AutoplayPlayback::Suspended {
                elapsed: Duration::ZERO,
            }
        };
    }

    pub fn advance_on_timer(
        &mut self,
        seq: u64,
        count: usize,
        outgoing_backdrop_url: Option<String>,
        autoplay_enabled: bool,
        can_run: bool,
        now: Instant,
    ) -> bool {
        if self.seq != seq
            || !autoplay_enabled
            || !can_run
            || count < 2
            || !matches!(
                self.playback,
                AutoplayPlayback::Running {
                    armed_seq: Some(s),
                    ..
                } if s == seq
            )
        {
            return false;
        }
        self.select(
            self.active_index(count) + 1,
            count,
            outgoing_backdrop_url,
            autoplay_enabled,
            can_run,
            now,
        );
        true
    }

    pub fn toggle_pause(&mut self, autoplay_enabled_after: bool, can_run: bool, now: Instant) {
        let elapsed = self.current_elapsed(now);
        self.timer = None;
        self.stop_zoom_task();
        self.seq = self.seq.wrapping_add(1);
        if !autoplay_enabled_after {
            self.playback = AutoplayPlayback::Paused { elapsed };
            if elapsed.is_zero() {
                self.clear_zoom_frame();
            }
            return;
        }
        if can_run {
            self.start_running_from(elapsed, now);
        } else {
            self.run_initial_elapsed = elapsed;
            self.playback = AutoplayPlayback::Suspended { elapsed };
        }
    }

    pub fn progress_snapshot(&self, now: Instant) -> (f32, Duration) {
        let elapsed = self.current_elapsed(now);
        let progress = (elapsed.as_secs_f32() / SPOTLIGHT_INTERVAL.as_secs_f32()).clamp(0.0, 1.0);
        let remaining = SPOTLIGHT_INTERVAL.saturating_sub(elapsed);
        (progress, remaining)
    }

    pub fn current_scale(&self, now: Instant) -> f32 {
        match self.playback {
            AutoplayPlayback::Running { .. } => {
                let (progress, _) = self.progress_snapshot(now);
                zoom_scale_for_progress(progress)
            }
            AutoplayPlayback::Paused { elapsed } | AutoplayPlayback::Suspended { elapsed } => {
                if elapsed.is_zero() {
                    SPOTLIGHT_ZOOM_END
                } else {
                    let progress =
                        (elapsed.as_secs_f32() / SPOTLIGHT_INTERVAL.as_secs_f32()).clamp(0.0, 1.0);
                    zoom_scale_for_progress(progress)
                }
            }
        }
    }

    fn progress_animation_span(&self) -> (f32, Duration) {
        let initial_elapsed = self.run_initial_elapsed.min(SPOTLIGHT_INTERVAL);
        let initial_progress =
            (initial_elapsed.as_secs_f32() / SPOTLIGHT_INTERVAL.as_secs_f32()).clamp(0.0, 1.0);
        let duration = SPOTLIGHT_INTERVAL
            .saturating_sub(initial_elapsed)
            .max(MIN_TIMER_DELAY);
        (initial_progress, duration)
    }

    pub fn active_transition(&self, now: Instant) -> Option<&SlideTransition> {
        self.transition
            .as_ref()
            .filter(|t| now.saturating_duration_since(t.started_at) < SPOTLIGHT_FADE_DURATION)
    }
}

pub fn quantize_aspect(width: f32, height: f32) -> u32 {
    let safe_w = if width.is_finite() {
        width.max(1.0)
    } else {
        1.0
    };
    let safe_h = if height.is_finite() {
        height.max(1.0)
    } else {
        1.0
    };
    ((safe_w / safe_h).clamp(0.5, 6.0) * ASPECT_BUCKET_SCALE).round() as u32
}

pub fn aspect_for_bucket(bucket: u32) -> f32 {
    (bucket as f32 / ASPECT_BUCKET_SCALE).clamp(0.5, 6.0)
}

pub fn cover_crop_rect(src_w: u32, src_h: u32, target_aspect: f32) -> (u32, u32, u32, u32) {
    if src_w == 0 || src_h == 0 {
        return (0, 0, 0, 0);
    }
    let src_aspect = src_w as f32 / src_h as f32;
    let safe_aspect = if target_aspect.is_finite() && target_aspect > 0.0 {
        target_aspect
    } else {
        src_aspect
    };
    if src_aspect > safe_aspect {
        let w = ((src_h as f32 * safe_aspect).round() as u32).clamp(1, src_w);
        let x = (src_w - w) / 2;
        (x, 0, w, src_h)
    } else {
        let h = ((src_w as f32 / safe_aspect).round() as u32).clamp(1, src_h);
        let y = (src_h - h) / 2;
        (0, y, src_w, h)
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn zoom_scale_for_progress(progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    SPOTLIGHT_ZOOM_START - (SPOTLIGHT_ZOOM_START - SPOTLIGHT_ZOOM_END) * p
}

pub fn spotlight_mask(u: f32, v: f32) -> (f32, f32) {
    let bottom_alpha = if v <= 0.34 {
        1.0
    } else if v >= 0.94 {
        0.0
    } else {
        let fade = 1.0 - smoothstep(0.34, 0.94, v);
        fade * fade.sqrt()
    };
    let top_alpha = 0.78 + 0.22 * smoothstep(0.0, 0.12, v);
    let top_luma = 0.62 + 0.38 * smoothstep(0.0, 0.22, v);
    let left_luma = 0.28 + 0.72 * smoothstep(0.0, 0.56, u);
    let left_alpha = 0.36 + 0.64 * smoothstep(0.0, 0.44, u);
    let right_luma = 1.0 - 0.38 * smoothstep(0.76, 1.0, u);
    let right_alpha = 1.0 - 0.30 * smoothstep(0.82, 1.0, u);
    let luma_mul = (top_luma * left_luma * right_luma).clamp(0.0, 1.0);
    let alpha_mul = (bottom_alpha * top_alpha * left_alpha * right_alpha).clamp(0.0, 1.0);
    (luma_mul, alpha_mul)
}

#[derive(Clone, Copy)]
struct CropRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

#[derive(Clone, Copy)]
struct ZoomSampleParams {
    src_w: usize,
    src_h: usize,
    out_w: usize,
    out_h: usize,
    start_x_fp: i64,
    step_x_fp: i64,
    step_y: f64,
}

#[inline]
fn bilinear_sample_pixel(
    p00: [u8; 4],
    p10: [u8; 4],
    p01: [u8; 4],
    p11: [u8; 4],
    weights: [u32; 4],
) -> [u32; 4] {
    let [w00, w10, w01, w11] = weights;
    [
        (u32::from(p00[0]) * w00
            + u32::from(p10[0]) * w10
            + u32::from(p01[0]) * w01
            + u32::from(p11[0]) * w11
            + 32_768)
            >> 16,
        (u32::from(p00[1]) * w00
            + u32::from(p10[1]) * w10
            + u32::from(p01[1]) * w01
            + u32::from(p11[1]) * w11
            + 32_768)
            >> 16,
        (u32::from(p00[2]) * w00
            + u32::from(p10[2]) * w10
            + u32::from(p01[2]) * w01
            + u32::from(p11[2]) * w11
            + 32_768)
            >> 16,
        (u32::from(p00[3]) * w00
            + u32::from(p10[3]) * w10
            + u32::from(p01[3]) * w01
            + u32::from(p11[3]) * w11
            + 32_768)
            >> 16,
    ]
}

fn build_spotlight_mask(out_w: u32, out_h: u32) -> Vec<(u16, u16)> {
    let len = (out_w as usize).saturating_mul(out_h as usize);
    let mut mask = Vec::with_capacity(len);
    for y in 0..out_h {
        let v = (y as f32 + 0.5) / out_h as f32;
        for x in 0..out_w {
            let u = (x as f32 + 0.5) / out_w as f32;
            let (luma_mul, alpha_mul) = spotlight_mask(u, v);
            let luma_m = (luma_mul * 256.0).round().clamp(0.0, 256.0) as u16;
            let alpha_m = if alpha_mul <= 0.0 {
                0
            } else {
                (alpha_mul * 256.0).round().clamp(0.0, 256.0) as u16
            };
            mask.push((luma_m, alpha_m));
        }
    }
    mask
}

fn copy_crop_bgra(src_bgra: &[u8], src_w: u32, crop: CropRect) -> Option<Vec<u8>> {
    let out_len = (crop.w as usize)
        .checked_mul(crop.h as usize)?
        .checked_mul(4)?;
    let src_stride = (src_w as usize).checked_mul(4)?;
    let crop_stride = (crop.w as usize).checked_mul(4)?;
    let crop_x_bytes = (crop.x as usize).checked_mul(4)?;
    let mut out = vec![0u8; out_len];
    for y in 0..crop.h as usize {
        let src_off = (crop.y as usize + y) * src_stride + crop_x_bytes;
        let dst_off = y * crop_stride;
        out[dst_off..dst_off + crop_stride]
            .copy_from_slice(&src_bgra[src_off..src_off + crop_stride]);
    }
    Some(out)
}

fn downscale_crop_bgra_bilinear(
    src_bgra: &[u8],
    src_w: u32,
    crop: CropRect,
    dst_w: u32,
    dst_h: u32,
) -> Option<Vec<u8>> {
    if crop.w == 0 || crop.h == 0 || dst_w == 0 || dst_h == 0 {
        return None;
    }
    let out_pixels = (dst_w as usize).checked_mul(dst_h as usize)?;
    let out_len = out_pixels.checked_mul(4)?;
    let src_w_usize = src_w as usize;
    let max_row = (crop.y as usize).checked_add(crop.h as usize)?;
    let required_src_bytes = max_row.checked_mul(src_w_usize)?.checked_mul(4)?;
    if src_bgra.len() < required_src_bytes {
        return None;
    }
    let src_pixels = src_bgra[..required_src_bytes].as_chunks::<4>().0;
    let mut out = vec![0u8; out_len];
    let dst_pixels = out.as_chunks_mut::<4>().0;

    let step_x = f64::from(crop.w) / f64::from(dst_w);
    let step_y = f64::from(crop.h) / f64::from(dst_h);
    let max_local_x = f64::from(crop.w - 1);
    let max_local_y = f64::from(crop.h - 1);
    let crop_x_end = crop.x as usize + crop.w as usize - 1;
    let crop_y_end = crop.y as usize + crop.h as usize - 1;

    for y in 0..dst_h as usize {
        let sy = ((y as f64 + 0.5) * step_y - 0.5).clamp(0.0, max_local_y);
        let sy_floor = sy.floor();
        let y0 = crop.y as usize + sy_floor as usize;
        let y1 = (y0 + 1).min(crop_y_end);
        let fy = ((sy - sy_floor) * 256.0).round() as u32;
        let iy = 256 - fy;
        let row0 = &src_pixels[y0 * src_w_usize..(y0 + 1) * src_w_usize];
        let row1 = &src_pixels[y1 * src_w_usize..(y1 + 1) * src_w_usize];
        let dst_row = &mut dst_pixels[y * dst_w as usize..(y + 1) * dst_w as usize];

        for (x, dst) in dst_row.iter_mut().enumerate() {
            let sx = ((x as f64 + 0.5) * step_x - 0.5).clamp(0.0, max_local_x);
            let sx_floor = sx.floor();
            let x0 = crop.x as usize + sx_floor as usize;
            let x1 = (x0 + 1).min(crop_x_end);
            let fx = ((sx - sx_floor) * 256.0).round() as u32;
            let ix = 256 - fx;
            let weights = [ix * iy, fx * iy, ix * fy, fx * fy];
            let [b, g, r, a] =
                bilinear_sample_pixel(row0[x0], row0[x1], row1[x0], row1[x1], weights);
            *dst = [b as u8, g as u8, r as u8, a as u8];
        }
    }
    Some(out)
}

fn render_zoom_rows(
    src_pixels: &[[u8; 4]],
    mask: &[(u16, u16)],
    params: ZoomSampleParams,
    start_y: usize,
    out_chunk: &mut [u8],
) {
    let out_stride = params.out_w * 4;
    let rows_in_chunk = out_chunk.len() / out_stride;
    let src_w_minus_1 = params.src_w - 1;
    let src_h_minus_1 = params.src_h - 1;
    let max_x_fp = (src_w_minus_1 as i64) << FP_SHIFT;
    let max_sy = src_h_minus_1 as f64;
    let half_out_h = params.out_h as f64 * 0.5;
    let half_src_h = params.src_h as f64 * 0.5 - 0.5;

    for row_idx in 0..rows_in_chunk {
        let y = start_y + row_idx;
        let sy = ((y as f64 + 0.5 - half_out_h) * params.step_y + half_src_h).clamp(0.0, max_sy);
        let sy_floor = sy.floor();
        let y0 = sy_floor as usize;
        let y1 = (y0 + 1).min(src_h_minus_1);
        let fy = ((sy - sy_floor) * 256.0).round() as u32;
        let iy = 256 - fy;

        let row0 = &src_pixels[y0 * params.src_w..(y0 + 1) * params.src_w];
        let row1 = &src_pixels[y1 * params.src_w..(y1 + 1) * params.src_w];
        let mask_row = &mask[y * params.out_w..(y + 1) * params.out_w];
        let out_row = &mut out_chunk[row_idx * out_stride..(row_idx + 1) * out_stride];
        let dst_pixels = out_row.as_chunks_mut::<4>().0;

        let mut sx_fp = params.start_x_fp;
        for (dst, &(luma_m, alpha_m)) in dst_pixels.iter_mut().zip(mask_row.iter()) {
            let cur_sx_fp = sx_fp;
            sx_fp += params.step_x_fp;
            if alpha_m == 0 {
                *dst = [0, 0, 0, 0];
                continue;
            }
            let clamped_x_fp = cur_sx_fp.clamp(0, max_x_fp);
            let x0 = (clamped_x_fp >> FP_SHIFT) as usize;
            let x1 = (x0 + 1).min(src_w_minus_1);
            let fx = (((clamped_x_fp & FP_FRAC_MASK) + FP_WEIGHT_ROUND) >> FP_WEIGHT_SHIFT) as u32;
            let ix = 256 - fx;
            let weights = [ix * iy, fx * iy, ix * fy, fx * fy];
            let [b, g, r, a] =
                bilinear_sample_pixel(row0[x0], row0[x1], row1[x0], row1[x1], weights);
            let luma_u32 = u32::from(luma_m);
            let alpha_u32 = u32::from(alpha_m);
            *dst = [
                ((b * luma_u32 + 128) >> 8) as u8,
                ((g * luma_u32 + 128) >> 8) as u8,
                ((r * luma_u32 + 128) >> 8) as u8,
                ((a * alpha_u32 + 128) >> 8) as u8,
            ];
        }
    }
}

pub fn render_zoomed_backdrop_bytes(
    src_bgra: &[u8],
    src_w: u32,
    src_h: u32,
    out_w: u32,
    out_h: u32,
    mask: &[(u16, u16)],
    scale: f32,
) -> Option<Vec<u8>> {
    if src_w == 0 || src_h == 0 || out_w == 0 || out_h == 0 {
        return None;
    }
    let src_len = (src_w as usize)
        .checked_mul(src_h as usize)?
        .checked_mul(4)?;
    if src_bgra.len() < src_len {
        return None;
    }
    let out_pixels = (out_w as usize).checked_mul(out_h as usize)?;
    if mask.len() < out_pixels {
        return None;
    }
    let out_len = out_pixels.checked_mul(4)?;

    let safe_scale = if scale.is_finite() {
        scale.clamp(SPOTLIGHT_ZOOM_END, 2.0)
    } else {
        SPOTLIGHT_ZOOM_END
    };
    let inv_scale = 1.0 / f64::from(safe_scale);
    let step_x = (f64::from(src_w) / f64::from(out_w)) * inv_scale;
    let step_y = (f64::from(src_h) / f64::from(out_h)) * inv_scale;
    let start_x = (0.5 - f64::from(out_w) * 0.5) * step_x + f64::from(src_w) * 0.5 - 0.5;
    let fp_scale = f64::from(1u32 << FP_SHIFT);

    let params = ZoomSampleParams {
        src_w: src_w as usize,
        src_h: src_h as usize,
        out_w: out_w as usize,
        out_h: out_h as usize,
        start_x_fp: (start_x * fp_scale).round() as i64,
        step_x_fp: (step_x * fp_scale).round() as i64,
        step_y,
    };

    let src_pixels = src_bgra[..src_len].as_chunks::<4>().0;
    let mask_slice = &mask[..out_pixels];
    let mut out = vec![0u8; out_len];
    let out_stride = out_w as usize * 4;

    let threads = if out_h >= ZOOM_PARALLEL_MIN_HEIGHT {
        std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(ZOOM_MAX_THREADS)
            .min(out_h as usize)
    } else {
        1
    };

    if threads <= 1 {
        render_zoom_rows(src_pixels, mask_slice, params, 0, &mut out);
    } else {
        let chunk_rows = (out_h as usize).div_ceil(threads);
        let chunk_bytes = chunk_rows * out_stride;
        std::thread::scope(|scope| {
            for (chunk_idx, out_chunk) in out.chunks_mut(chunk_bytes).enumerate() {
                let start_y = chunk_idx * chunk_rows;
                scope.spawn(move || {
                    render_zoom_rows(src_pixels, mask_slice, params, start_y, out_chunk);
                });
            }
        });
    }

    Some(out)
}

#[cfg(test)]
pub fn build_faded_backdrop(
    src_bgra: &[u8],
    src_w: u32,
    src_h: u32,
    target_aspect: f32,
) -> Option<(u32, u32, Vec<u8>)> {
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let expected_len = (src_w as usize)
        .checked_mul(src_h as usize)?
        .checked_mul(4)?;
    if src_bgra.len() < expected_len {
        return None;
    }
    let (crop_x, crop_y, out_w, out_h) = cover_crop_rect(src_w, src_h, target_aspect);
    if out_w == 0 || out_h == 0 {
        return None;
    }
    let cropped = copy_crop_bgra(
        src_bgra,
        src_w,
        CropRect {
            x: crop_x,
            y: crop_y,
            w: out_w,
            h: out_h,
        },
    )?;
    let mask = build_spotlight_mask(out_w, out_h);
    let out = render_zoomed_backdrop_bytes(
        &cropped,
        out_w,
        out_h,
        out_w,
        out_h,
        &mask,
        SPOTLIGHT_ZOOM_END,
    )?;
    Some((out_w, out_h, out))
}

fn render_image_from_bgra(width: u32, height: u32, bytes: Vec<u8>) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(width, height, bytes)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

fn render_zoomed_backdrop(prepared: &PreparedBackdrop, scale: f32) -> Option<Arc<RenderImage>> {
    let bytes = render_zoomed_backdrop_bytes(
        &prepared.src_bgra,
        prepared.src_w,
        prepared.src_h,
        prepared.out_w,
        prepared.out_h,
        &prepared.mask,
        scale,
    )?;
    render_image_from_bgra(prepared.out_w, prepared.out_h, bytes)
}

type SpotlightMask = Arc<[(u16, u16)]>;
type SpotlightMaskCache = Mutex<HashMap<(u32, u32), SpotlightMask>>;

fn cached_spotlight_mask(out_w: u32, out_h: u32) -> SpotlightMask {
    static MASKS: OnceLock<SpotlightMaskCache> = OnceLock::new();
    let cache = MASKS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(mask) = guard.get(&(out_w, out_h))
    {
        return Arc::clone(mask);
    }
    let mask: Arc<[(u16, u16)]> = Arc::from(build_spotlight_mask(out_w, out_h));
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 8 {
            guard.clear();
        }
        guard.insert((out_w, out_h), Arc::clone(&mask));
    }
    mask
}

fn prepare_backdrop_from_bgra(
    raw_bgra: &[u8],
    raw_w: u32,
    raw_h: u32,
    aspect_bucket: u32,
) -> Option<Arc<PreparedBackdrop>> {
    if raw_w == 0 || raw_h == 0 {
        return None;
    }
    let expected_raw_len = (raw_w as usize)
        .checked_mul(raw_h as usize)?
        .checked_mul(4)?;
    if raw_bgra.len() < expected_raw_len {
        return None;
    }
    let target_aspect = aspect_for_bucket(aspect_bucket);
    let (crop_x, crop_y, crop_w, crop_h) = cover_crop_rect(raw_w, raw_h, target_aspect);
    if crop_w == 0 || crop_h == 0 {
        return None;
    }
    let crop = CropRect {
        x: crop_x,
        y: crop_y,
        w: crop_w,
        h: crop_h,
    };
    let (src_w, src_h, src_bytes) = if crop_w > MAX_ZOOM_SRC_WIDTH {
        let scaled_w = MAX_ZOOM_SRC_WIDTH;
        let scaled_h = ((f64::from(crop_h) * f64::from(scaled_w) / f64::from(crop_w)).round()
            as u32)
            .clamp(1, crop_h);
        let bytes = downscale_crop_bgra_bilinear(raw_bgra, raw_w, crop, scaled_w, scaled_h)?;
        (scaled_w, scaled_h, bytes)
    } else {
        let bytes = copy_crop_bgra(raw_bgra, raw_w, crop)?;
        (crop_w, crop_h, bytes)
    };
    let out_w = src_w.min(MAX_ZOOM_OUT_WIDTH);
    let out_h = ((out_w as f32 / target_aspect).round() as u32).clamp(1, src_h.max(1));
    let mask = cached_spotlight_mask(out_w, out_h);
    let src_bgra: Arc<[u8]> = Arc::from(src_bytes);
    let start_bytes = render_zoomed_backdrop_bytes(
        &src_bgra,
        src_w,
        src_h,
        out_w,
        out_h,
        &mask,
        SPOTLIGHT_ZOOM_START,
    )?;
    let rest_bytes = render_zoomed_backdrop_bytes(
        &src_bgra,
        src_w,
        src_h,
        out_w,
        out_h,
        &mask,
        SPOTLIGHT_ZOOM_END,
    )?;
    let start_frame = render_image_from_bgra(out_w, out_h, start_bytes)?;
    let rest_frame = render_image_from_bgra(out_w, out_h, rest_bytes)?;
    Some(Arc::new(PreparedBackdrop {
        src_w,
        src_h,
        src_bgra,
        out_w,
        out_h,
        mask,
        start_frame,
        rest_frame,
    }))
}

fn prepare_backdrop(decoded: &RenderImage, aspect_bucket: u32) -> Option<Arc<PreparedBackdrop>> {
    let size = decoded.size(0);
    let raw_w = u32::try_from(size.width.0).ok()?;
    let raw_h = u32::try_from(size.height.0).ok()?;
    let raw_bgra = decoded.as_bytes(0)?;
    prepare_backdrop_from_bgra(raw_bgra, raw_w, raw_h, aspect_bucket)
}

fn spotlight_backdrop_url(item: &Meta) -> Option<&String> {
    item.background.as_ref().or(item.poster.as_ref())
}

pub(crate) fn select_spotlight_shelf(shelves: &[crate::Shelf]) -> Option<&crate::Shelf> {
    shelves.iter().find(|s| !s.items.is_empty())
}

impl Session {
    pub(crate) fn spotlight_items_slice(&self) -> &[Meta] {
        if self.screen.page != Page::Board || !self.data.show_spotlight {
            return &[];
        }
        select_spotlight_shelf(&self.screen.shelves)
            .map(|s| {
                let len = s.items.len().min(SPOTLIGHT_MAX_ITEMS);
                &s.items[..len]
            })
            .unwrap_or(&[])
    }

    fn spotlight_can_run(&self) -> bool {
        self.window_visibility == crate::WindowVisibility::Visible
            && self.screen.page == Page::Board
            && self.data.show_spotlight
            && self.playing.is_none()
            && self.modal == Modal::None
            && self.spotlight_items_slice().len() >= 2
    }

    fn current_spotlight_backdrop_url(&self) -> Option<String> {
        let items = self.spotlight_items_slice();
        if items.is_empty() {
            return None;
        }
        let idx = self.spotlight.active_index(items.len());
        spotlight_backdrop_url(&items[idx]).cloned()
    }

    fn reap_spotlight_resources(&mut self, now: Instant) {
        for stale in self.spotlight.reap_resources(now) {
            self.queue_stale_image(stale);
        }
    }

    fn ready_spotlight_backdrop(
        &self,
        url: &str,
        aspect_bucket: u32,
    ) -> Option<Arc<PreparedBackdrop>> {
        match self
            .spotlight
            .backdrops
            .get(&(url.to_owned(), aspect_bucket))
        {
            Some(BackdropEntry::Ready(prepared)) => Some(prepared.clone()),
            _ => None,
        }
    }

    fn sync_spotlight_zoom(&mut self, aspect_bucket: Option<u32>, cx: &Context<Self>) {
        let now = Instant::now();
        let paused = self.spotlight.is_paused();
        let running = matches!(self.spotlight.playback, AutoplayPlayback::Running { .. });
        if cx.reduce_motion() {
            self.spotlight.stop_zoom_task();
            self.spotlight.clear_zoom_frame();
            self.reap_spotlight_resources(now);
            return;
        }
        if paused || !running {
            self.spotlight.stop_zoom_task();
            if self.spotlight.current_elapsed(now).is_zero() {
                self.spotlight.clear_zoom_frame();
            }
            self.reap_spotlight_resources(now);
            return;
        }
        let Some(bucket) = aspect_bucket else {
            return;
        };
        let Some(active_url) = self.current_spotlight_backdrop_url() else {
            self.spotlight.stop_zoom_task();
            return;
        };
        let Some(prepared) = self.ready_spotlight_backdrop(&active_url, bucket) else {
            return;
        };
        let seq = self.spotlight.seq;
        let slide_seq = self.spotlight.slide_seq;
        if self
            .spotlight
            .zoom_armed_key
            .as_ref()
            .is_some_and(|(s, u, b)| *s == seq && *u == active_url && *b == bucket)
        {
            return;
        }
        self.spotlight.zoom_armed_key = Some((seq, active_url.clone(), bucket));
        self.spotlight.zoom_task = Some(cx.spawn(async move |this, cx| {
            let url = active_url;
            loop {
                let state = this.update(cx, |s, cx| {
                    if cx.reduce_motion() || !s.spotlight.is_zoom_task_current(seq, &url, bucket) {
                        return None;
                    }
                    let scale = s.spotlight.current_scale(Instant::now());
                    let has_matching_frame = s.spotlight.zoom_frame.as_ref().is_some_and(|zf| {
                        zf.slide_seq == slide_seq && zf.url == url && zf.aspect_bucket == bucket
                    });
                    Some((scale, has_matching_frame))
                });
                let Ok(Some((scale, has_matching_frame))) = state else {
                    break;
                };
                if !has_matching_frame && scale >= SPOTLIGHT_ZOOM_START - ZOOM_START_SKIP_EPSILON {
                    cx.background_executor().timer(ZOOM_FRAME_INTERVAL).await;
                    continue;
                }
                let at_end = scale <= SPOTLIGHT_ZOOM_END + ZOOM_SCALE_EPSILON;
                let target_scale = if at_end { SPOTLIGHT_ZOOM_END } else { scale };
                let frame_start = Instant::now();
                let prepared_for_frame = prepared.clone();
                let frame = cx
                    .background_executor()
                    .spawn(async move { render_zoomed_backdrop(&prepared_for_frame, target_scale) })
                    .await;
                let Some(frame) = frame else {
                    break;
                };
                let applied = this.update(cx, |s, cx| {
                    if cx.reduce_motion() || !s.spotlight.is_zoom_task_current(seq, &url, bucket) {
                        cx.drop_image(frame, None);
                        return false;
                    }
                    if let Some(old) = s.spotlight.zoom_frame.replace(ActiveZoomFrame {
                        slide_seq,
                        url: url.clone(),
                        aspect_bucket: bucket,
                        image: frame,
                    }) {
                        cx.drop_image(old.image, None);
                    }
                    cx.notify();
                    true
                });
                if !matches!(applied, Ok(true)) || at_end {
                    break;
                }
                let sleep = ZOOM_FRAME_INTERVAL.saturating_sub(frame_start.elapsed());
                if !sleep.is_zero() {
                    cx.background_executor().timer(sleep).await;
                }
            }
        }));
    }

    pub(crate) fn sync_spotlight_autoplay(&mut self, cx: &Context<Self>) {
        let now = Instant::now();
        let can_run = self.spotlight_can_run();
        let autoplay_enabled = self.data.spotlight_autoplay;
        if let Some((seq, delay)) = self.spotlight.sync(can_run, autoplay_enabled, now) {
            self.spotlight.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                let _ = this.update(cx, |s, cx| {
                    let count = s.spotlight_items_slice().len();
                    let outgoing = s.current_spotlight_backdrop_url();
                    let can_run = s.spotlight_can_run();
                    let autoplay_enabled = s.data.spotlight_autoplay;
                    if s.spotlight.advance_on_timer(
                        seq,
                        count,
                        outgoing,
                        autoplay_enabled,
                        can_run,
                        Instant::now(),
                    ) {
                        cx.notify();
                    }
                });
            }));
        }
        self.reap_spotlight_resources(now);
        let bucket = self.spotlight.last_aspect_bucket;
        self.sync_spotlight_zoom(bucket, cx);
    }

    pub(crate) fn spotlight_select(&mut self, target_index: usize, cx: &Context<Self>) {
        let count = self.spotlight_items_slice().len();
        if count == 0 {
            return;
        }
        let outgoing = self.current_spotlight_backdrop_url();
        let can_run = self.spotlight_can_run();
        self.spotlight.select(
            target_index,
            count,
            outgoing,
            self.data.spotlight_autoplay,
            can_run,
            Instant::now(),
        );
        self.sync_spotlight_autoplay(cx);
    }

    pub(crate) fn spotlight_next(&mut self, cx: &Context<Self>) {
        let count = self.spotlight_items_slice().len();
        if count < 2 {
            return;
        }
        let next = (self.spotlight.active_index(count) + 1) % count;
        self.spotlight_select(next, cx);
    }

    pub(crate) fn spotlight_prev(&mut self, cx: &Context<Self>) {
        let count = self.spotlight_items_slice().len();
        if count < 2 {
            return;
        }
        let prev = (self.spotlight.active_index(count) + count - 1) % count;
        self.spotlight_select(prev, cx);
    }

    pub(crate) fn toggle_spotlight_autoplay(&mut self, cx: &Context<Self>) {
        self.data.spotlight_autoplay = !self.data.spotlight_autoplay;
        let enabled = self.data.spotlight_autoplay;
        let can_run = self.spotlight_can_run();
        self.spotlight
            .toggle_pause(enabled, can_run, Instant::now());
        self.save();
        self.sync_spotlight_autoplay(cx);
    }

    fn evict_spotlight_backdrops_if_needed(&mut self) {
        while self.spotlight.backdrops.len() >= BACKDROP_CACHE_LIMIT {
            let Some(oldest) = self.spotlight.backdrop_order.pop_front() else {
                break;
            };
            if let Some(BackdropEntry::Ready(old)) = self.spotlight.backdrops.remove(&oldest) {
                self.spotlight.retire_backdrop(old);
            }
        }
    }

    fn fallback_ready_backdrop(&self, url: &str) -> Option<Arc<PreparedBackdrop>> {
        self.spotlight.backdrop_order.iter().rev().find_map(|key| {
            if key.0 != url {
                return None;
            }
            match self.spotlight.backdrops.get(key) {
                Some(BackdropEntry::Ready(prepared)) => Some(prepared.clone()),
                _ => None,
            }
        })
    }

    pub(crate) fn ensure_spotlight_backdrop(
        &mut self,
        url: &str,
        aspect_bucket: u32,
    ) -> Option<Arc<PreparedBackdrop>> {
        self.request_art(url);
        let key = (url.to_owned(), aspect_bucket);
        match self.spotlight.backdrops.get(&key) {
            Some(BackdropEntry::Ready(prepared)) => return Some(prepared.clone()),
            Some(BackdropEntry::Pending) => return self.fallback_ready_backdrop(url),
            Some(BackdropEntry::Failed) => return None,
            None => {}
        }
        if let Some(raw) = self.loaded_art(url).cloned() {
            self.evict_spotlight_backdrops_if_needed();
            self.spotlight
                .backdrops
                .insert(key.clone(), BackdropEntry::Pending);
            self.spotlight.backdrop_order.push_back(key);
            let url_owned = url.to_owned();
            self.task(move || {
                let result = prepare_backdrop(&raw, aspect_bucket);
                Message::SpotlightBackdrop(url_owned, aspect_bucket, result)
            });
        }
        self.fallback_ready_backdrop(url)
    }

    pub(crate) fn receive_spotlight_backdrop(
        &mut self,
        url: String,
        aspect_bucket: u32,
        backdrop: Option<Arc<PreparedBackdrop>>,
    ) {
        let key = (url, aspect_bucket);
        let entry = match backdrop {
            Some(prepared) => BackdropEntry::Ready(prepared),
            None => BackdropEntry::Failed,
        };
        if !self.spotlight.backdrops.contains_key(&key) {
            self.evict_spotlight_backdrops_if_needed();
            self.spotlight.backdrop_order.push_back(key.clone());
        }
        if let Some(BackdropEntry::Ready(old)) = self.spotlight.backdrops.insert(key, entry) {
            self.spotlight.retire_backdrop(old);
        }
    }

    pub(crate) fn render_spotlight_hero(
        &mut self,
        items: &[Meta],
        hero_width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let count = items.len();
        let active_idx = self.spotlight.active_index(count);
        let item = items[active_idx].clone();
        let aspect_bucket = quantize_aspect(hero_width, SPOTLIGHT_HERO_HEIGHT);
        self.spotlight.last_aspect_bucket = Some(aspect_bucket);

        for meta in items.iter().take(SPOTLIGHT_MAX_ITEMS) {
            if let Some(url) = spotlight_backdrop_url(meta) {
                let _ = self.ensure_spotlight_backdrop(url, aspect_bucket);
            }
            if let Some(logo) = &meta.logo {
                self.request_art(logo);
            }
        }

        let now = Instant::now();
        self.reap_spotlight_resources(now);
        self.sync_spotlight_zoom(Some(aspect_bucket), cx);

        let active_url = spotlight_backdrop_url(&item);
        let exact_prepared =
            active_url.and_then(|url| self.ready_spotlight_backdrop(url, aspect_bucket));
        let fallback_prepared = if exact_prepared.is_none() {
            active_url.and_then(|url| self.fallback_ready_backdrop(url))
        } else {
            None
        };

        let reduce_motion = cx.reduce_motion();
        let paused = self.spotlight.is_paused();
        let running = matches!(self.spotlight.playback, AutoplayPlayback::Running { .. });
        let at_zero_while_stopped = !running && self.spotlight.current_elapsed(now).is_zero();

        let active_img: Option<Arc<RenderImage>> = if !reduce_motion
            && !at_zero_while_stopped
            && let Some(url) = active_url
            && let Some(zf) = self.spotlight.zoom_frame.as_ref()
            && zf.slide_seq == self.spotlight.slide_seq
            && zf.url == *url
            && zf.aspect_bucket == aspect_bucket
        {
            Some(zf.image.clone())
        } else if let Some(prepared) = exact_prepared.as_ref().or(fallback_prepared.as_ref()) {
            if !paused && running && !reduce_motion {
                Some(prepared.start_frame.clone())
            } else {
                Some(prepared.rest_frame.clone())
            }
        } else {
            None
        };

        let active_transition = self.spotlight.active_transition(now).cloned();
        let outgoing_img = active_transition.as_ref().and_then(|t| {
            if let Some(frame) = &t.outgoing_frame {
                return Some(frame.image());
            }
            let url = t.outgoing_backdrop_url.as_deref()?;
            let prepared = self.ensure_spotlight_backdrop(url, aspect_bucket)?;
            let closer_to_start = (t.outgoing_scale - SPOTLIGHT_ZOOM_START).abs()
                < (t.outgoing_scale - SPOTLIGHT_ZOOM_END).abs();
            if closer_to_start && !reduce_motion {
                Some(prepared.start_frame.clone())
            } else {
                Some(prepared.rest_frame.clone())
            }
        });

        let (frozen_progress, _) = self.spotlight.progress_snapshot(now);
        let (anim_initial, anim_duration) = self.spotlight.progress_animation_span();
        let anim_key = self.spotlight.seq;

        let mut backdrop_layers: Vec<AnyElement> = Vec::with_capacity(2);
        if let Some(ref transition) = active_transition
            && let Some(out_img) = outgoing_img
        {
            backdrop_layers.push(
                div()
                    .absolute()
                    .inset_0()
                    .child(img(out_img).size_full().object_fit(ObjectFit::Fill))
                    .with_animation(
                        ("spotlight-bg-out", transition.seq),
                        Animation::new(SPOTLIGHT_FADE_DURATION).with_easing(ease_in_out),
                        |el, delta| el.opacity(1.0 - delta),
                    )
                    .into_any_element(),
            );
        }
        if let Some(in_img) = active_img {
            let active_layer: AnyElement = if let Some(ref transition) = active_transition {
                div()
                    .absolute()
                    .inset_0()
                    .child(img(in_img).size_full().object_fit(ObjectFit::Fill))
                    .with_animation(
                        ("spotlight-bg-in", transition.seq),
                        Animation::new(SPOTLIGHT_FADE_DURATION).with_easing(ease_in_out),
                        |el, delta| el.opacity(delta),
                    )
                    .into_any_element()
            } else {
                div()
                    .absolute()
                    .inset_0()
                    .child(img(in_img).size_full().object_fit(ObjectFit::Fill))
                    .into_any_element()
            };
            backdrop_layers.push(active_layer);
        }

        let logo_img = item.logo.as_ref().and_then(|url| {
            self.request_art(url);
            self.loaded_art(url).cloned()
        });

        let title_item = item.clone();
        let title_tip = format!("View details for {}", item.name);
        let title_block = if let Some(image) = logo_img {
            div()
                .id("spotlight-title")
                .h(sp(88.))
                .max_w(sp(360.))
                .flex()
                .items_center()
                .cursor_pointer()
                .child(contained_logo(image, Some(sp(360.)), sp(88.)))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.details(title_item.clone());
                    cx.notify();
                }))
                .tip(title_tip)
        } else {
            div()
                .id("spotlight-title")
                .text_3xl()
                .font_weight(FontWeight::BOLD)
                .text_color(ca(FG_PRIMARY))
                .cursor_pointer()
                .child(item.name.clone())
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.details(title_item.clone());
                    cx.notify();
                }))
                .tip(title_tip)
        };

        let mut facts = row().gap(sp(18.)).flex_wrap();
        if let Some(year) = &item.year {
            facts = facts.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .child(year.clone()),
            );
        }
        if let Some(runtime) = &item.runtime {
            facts = facts.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .child(runtime.clone()),
            );
        }
        if let Some(rating) = &item.rating {
            facts = facts.child(imdb_badge(rating));
        }
        if !item.genres.is_empty() {
            let genres = item
                .genres
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            facts = facts.child(div().text_sm().text_color(ca(FG_SECONDARY)).child(genres));
        }

        let watch_item = item.clone();
        let wl_item = item.clone();
        let in_watch_later = self.is_in_watch_later(&item);

        let wl_btn = div()
            .relative()
            .child(circle_icon_btn(
                "spotlight-watch-later",
                CircleIconButton {
                    diameter: 44.,
                    icon: if in_watch_later {
                        icons::BOOKMARK
                    } else {
                        icons::BOOKMARK_OUTLINE
                    },
                    icon_size: 18.,
                    active: in_watch_later,
                    tooltip: if in_watch_later {
                        "Remove from Watch Later"
                    } else {
                        "Add to Watch Later"
                    }
                    .into(),
                },
                cx,
                move |s, _| s.toggle_watch_later(wl_item.clone()),
            ))
            .when(in_watch_later, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(sp(-2.))
                        .right(sp(-2.))
                        .size(sp(18.))
                        .rounded_full()
                        .bg(c(ACCENT))
                        .border_1()
                        .border_color(c(BG_PRIMARY))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icons::CHECK, 10., cha(FG_PRIMARY))),
                )
            });

        let watch_tip = format!("Open {} details and streams", item.name);
        let mut actions = row()
            .mt(sp(6.))
            .gap(sp(12.))
            .child(
                accent_pill_btn(
                    "spotlight-watch",
                    Some(icons::PLAY),
                    "Watch",
                    cx,
                    move |s, _| s.details(watch_item.clone()),
                )
                .tip(watch_tip),
            )
            .child(wl_btn);

        if let Some(trailer) = &item.trailer {
            let url = trailer.to_string();
            actions = actions.child(circle_icon_btn(
                "spotlight-trailer",
                CircleIconButton {
                    diameter: 44.,
                    icon: icons::TRAILER,
                    icon_size: 18.,
                    active: false,
                    tooltip: "Watch Trailer in Browser".into(),
                },
                cx,
                move |_, cx| cx.open_url(&url),
            ));
        }

        let mut content = div()
            .flex_1()
            .min_w_0()
            .max_w(sp(560.))
            .flex()
            .flex_col()
            .gap(sp(14.))
            .child(title_block)
            .child(facts);

        if let Some(desc) = &item.description {
            content = content.child(
                div()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .line_clamp(3)
                    .child(desc.clone()),
            );
        }
        content = content.child(actions);

        let content_el: AnyElement = if let Some(ref transition) = active_transition {
            content
                .with_animation(
                    ("spotlight-content-in", transition.seq),
                    Animation::new(SPOTLIGHT_CONTENT_FADE_DURATION).with_easing(ease_out_quint()),
                    |el, delta| el.opacity(delta),
                )
                .into_any_element()
        } else {
            content.into_any_element()
        };

        let pager = (count >= 2).then(|| {
            let mut bars = row().gap(sp(6.)).px(sp(4.));
            for (idx, slide_item) in items.iter().enumerate().take(count) {
                let active = idx == active_idx;
                let group_name = SharedString::from(format!("spotlight-dot-grp-{idx}"));
                let mut track = div()
                    .h(sp(4.))
                    .w(sp(if active { 44. } else { 20. }))
                    .rounded_full()
                    .bg(ca(PROGRESS_TRACK))
                    .overflow_hidden();

                if active {
                    if !paused && running {
                        let fill = div()
                            .h_full()
                            .rounded_full()
                            .bg(ca(FG_PRIMARY))
                            .with_animation(
                                ("spotlight-progress", anim_key),
                                Animation::new(anim_duration).with_steps(44),
                                move |bar, delta| {
                                    let fill = (anim_initial + (1.0 - anim_initial) * delta)
                                        .clamp(0.0, 1.0);
                                    bar.w(relative(fill))
                                },
                            );
                        track = track.child(fill);
                    } else if paused {
                        let width = if frozen_progress > 0.0 {
                            relative(frozen_progress.max(0.08))
                        } else {
                            relative(1.0)
                        };
                        track = track.child(div().h_full().w(width).rounded_full().bg(c(ACCENT)));
                    } else {
                        track = track.child(
                            div()
                                .h_full()
                                .w(relative(frozen_progress.max(0.08)))
                                .rounded_full()
                                .bg(ca(FG_PRIMARY)),
                        );
                    }
                } else {
                    track = track.group_hover(group_name.clone(), |s| s.bg(ca(FG_SECONDARY)));
                }

                bars = bars.child(
                    div()
                        .id(("spotlight-dot", idx))
                        .group(group_name)
                        .h(sp(20.))
                        .px(sp(1.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.spotlight_select(idx, cx);
                            cx.notify();
                        }))
                        .tip(format!("Show spotlight: {}", slide_item.name))
                        .child(track),
                );
            }

            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(sp(8.))
                .child(circle_icon_btn(
                    "spotlight-prev",
                    CircleIconButton {
                        diameter: 38.,
                        icon: icons::CHEVRON_BACK,
                        icon_size: 16.,
                        active: false,
                        tooltip: "Previous Spotlight".into(),
                    },
                    cx,
                    |s, cx| s.spotlight_prev(cx),
                ))
                .child(bars)
                .child(circle_icon_btn(
                    "spotlight-next",
                    CircleIconButton {
                        diameter: 38.,
                        icon: icons::CHEVRON_FORWARD,
                        icon_size: 16.,
                        active: false,
                        tooltip: "Next Spotlight".into(),
                    },
                    cx,
                    |s, cx| s.spotlight_next(cx),
                ))
                .child(circle_icon_btn(
                    ("spotlight-pause", usize::from(paused)),
                    CircleIconButton {
                        diameter: 38.,
                        icon: if paused { icons::PLAY } else { icons::PAUSE },
                        icon_size: 14.,
                        active: paused,
                        tooltip: if paused {
                            "Resume Spotlight Autoplay"
                        } else {
                            "Pause Spotlight Autoplay"
                        }
                        .into(),
                    },
                    cx,
                    |s, cx| s.toggle_spotlight_autoplay(cx),
                ))
        });

        let bottom_bar = div()
            .absolute()
            .left(sp(44.))
            .right(sp(36.))
            .bottom(sp(82.))
            .flex()
            .items_end()
            .justify_between()
            .gap(sp(24.))
            .child(content_el)
            .children(pager);

        div()
            .w_full()
            .h(sp(SPOTLIGHT_HERO_HEIGHT))
            .relative()
            .overflow_hidden()
            .flex_shrink_0()
            .children(backdrop_layers)
            .child(bottom_bar)
    }

    pub(crate) fn render_spotlight_skeleton(&self) -> Div {
        div()
            .w_full()
            .h(sp(SPOTLIGHT_HERO_HEIGHT))
            .relative()
            .overflow_hidden()
            .flex_shrink_0()
            .child(
                div()
                    .absolute()
                    .left(sp(44.))
                    .bottom(sp(82.))
                    .w(sp(520.))
                    .flex()
                    .flex_col()
                    .gap(sp(14.))
                    .child(
                        div()
                            .w(sp(280.))
                            .h(sp(44.))
                            .rounded(sp(10.))
                            .bg(ca(SURFACE)),
                    )
                    .child(div().w(sp(220.)).h(sp(16.)).rounded(sp(6.)).bg(ca(SURFACE)))
                    .child(div().w(sp(460.)).h(sp(44.)).rounded(sp(8.)).bg(ca(SURFACE)))
                    .child(
                        row()
                            .mt(sp(6.))
                            .gap(sp(12.))
                            .child(div().w(sp(124.)).h(sp(44.)).rounded_full().bg(ca(SURFACE)))
                            .child(div().size(sp(44.)).rounded_full().bg(ca(SURFACE))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ActiveZoomFrame, BackdropEntry, OutgoingFrame, SPOTLIGHT_FADE_DURATION, SPOTLIGHT_INTERVAL,
        SPOTLIGHT_ZOOM_END, SPOTLIGHT_ZOOM_START, SpotlightState, aspect_for_bucket,
        build_faded_backdrop, build_spotlight_mask, cover_crop_rect, prepare_backdrop_from_bgra,
        quantize_aspect, render_zoomed_backdrop, render_zoomed_backdrop_bytes, spotlight_mask,
        zoom_scale_for_progress,
    };
    use std::time::{Duration, Instant};

    #[test]
    fn autoplay_arms_once_per_sequence_ignores_stale_and_wraps() {
        let t0 = Instant::now();
        let mut state = SpotlightState::new(true);
        assert!(!state.is_paused());
        assert_eq!(state.active_index(3), 0);

        let (seq1, delay1) = state.sync(true, true, t0).expect("arms initial timer");
        assert_eq!(delay1, SPOTLIGHT_INTERVAL);
        assert!(
            state
                .sync(true, true, t0 + Duration::from_secs(1))
                .is_none()
        );

        assert!(!state.advance_on_timer(
            seq1.wrapping_add(99),
            3,
            Some("https://img/0".into()),
            true,
            true,
            t0 + SPOTLIGHT_INTERVAL,
        ));
        assert_eq!(state.active_index(3), 0);

        let t1 = t0 + SPOTLIGHT_INTERVAL;
        assert!(state.advance_on_timer(seq1, 3, Some("https://img/0".into()), true, true, t1));
        assert_eq!(state.active_index(3), 1);

        let (seq2, delay2) = state.sync(true, true, t1).expect("arms next slide timer");
        assert_ne!(seq2, seq1);
        assert_eq!(delay2, SPOTLIGHT_INTERVAL);

        let t2 = t1 + SPOTLIGHT_INTERVAL;
        assert!(state.advance_on_timer(seq2, 3, Some("https://img/1".into()), true, true, t2));
        assert_eq!(state.active_index(3), 2);

        let (seq3, _) = state.sync(true, true, t2).expect("arms third slide timer");
        let t3 = t2 + SPOTLIGHT_INTERVAL;
        assert!(state.advance_on_timer(seq3, 3, Some("https://img/2".into()), true, true, t3));
        assert_eq!(state.active_index(3), 0);
    }

    #[test]
    fn pause_freezes_progress_resumes_from_frozen_and_allows_manual_switch() {
        let t0 = Instant::now();
        let mut state = SpotlightState::new(true);
        let (seq1, _) = state.sync(true, true, t0).expect("arms timer");

        let t_pause = t0 + Duration::from_secs(3);
        state.toggle_pause(false, true, t_pause);
        assert!(state.is_paused());
        assert!(
            state
                .sync(true, false, t_pause + Duration::from_secs(5))
                .is_none()
        );

        let (progress_paused, remaining_paused) =
            state.progress_snapshot(t_pause + Duration::from_secs(10));
        assert!((progress_paused - 0.375).abs() < 0.001);
        assert_eq!(remaining_paused, Duration::from_secs(5));

        assert!(!state.advance_on_timer(
            seq1,
            4,
            Some("https://img/0".into()),
            false,
            true,
            t_pause + Duration::from_secs(10),
        ));

        let t_resume = t_pause + Duration::from_secs(12);
        state.toggle_pause(true, true, t_resume);
        assert!(!state.is_paused());
        let (seq_resumed, delay_resumed) = state
            .sync(true, true, t_resume)
            .expect("arms remaining timer on resume");
        assert_ne!(seq_resumed, seq1);
        assert_eq!(delay_resumed, Duration::from_secs(5));

        let (anim_start, anim_dur) = state.progress_animation_span();
        assert!((anim_start - 0.375).abs() < 0.001);
        assert_eq!(anim_dur, Duration::from_secs(5));

        let t_pause2 = t_resume + Duration::from_secs(2);
        state.toggle_pause(false, true, t_pause2);
        state.select(
            2,
            4,
            Some("https://img/0".into()),
            false,
            true,
            t_pause2 + Duration::from_millis(100),
        );
        assert!(state.is_paused());
        assert_eq!(state.active_index(4), 2);
        let (progress_after_select, _) = state.progress_snapshot(t_pause2 + Duration::from_secs(4));
        assert_eq!(progress_after_select, 0.0);
        assert!(
            state
                .active_transition(t_pause2 + Duration::from_millis(200))
                .is_some()
        );
    }

    #[test]
    fn suspend_preserves_progress_and_resumes_when_board_returns() {
        let t0 = Instant::now();
        let mut state = SpotlightState::new(true);
        let (seq1, _) = state.sync(true, true, t0).expect("arms timer");

        let t_leave = t0 + Duration::from_secs(5);
        assert!(state.sync(false, true, t_leave).is_none());
        assert!(!state.is_paused());
        assert!(!state.advance_on_timer(
            seq1,
            4,
            Some("https://img/0".into()),
            true,
            false,
            t_leave + Duration::from_secs(10),
        ));

        let (progress_away, remaining_away) =
            state.progress_snapshot(t_leave + Duration::from_secs(30));
        assert!((progress_away - 0.625).abs() < 0.001);
        assert_eq!(remaining_away, Duration::from_secs(3));

        let t_return = t_leave + Duration::from_secs(45);
        let (seq2, delay2) = state
            .sync(true, true, t_return)
            .expect("rearms timer after returning to board");
        assert_ne!(seq2, seq1);
        assert_eq!(delay2, Duration::from_secs(3));

        let (anim_start, anim_dur) = state.progress_animation_span();
        assert!((anim_start - 0.625).abs() < 0.001);
        assert_eq!(anim_dur, Duration::from_secs(3));
    }

    #[test]
    fn slide_transition_records_outgoing_backdrop_and_expires() {
        let t0 = Instant::now();
        let mut state = SpotlightState::new(true);
        assert!(state.active_transition(t0).is_none());

        state.select(1, 3, Some("https://img/first".into()), true, true, t0);
        let transition = state
            .active_transition(t0 + Duration::from_millis(250))
            .expect("transition active mid-fade");
        assert_eq!(
            transition.outgoing_backdrop_url.as_deref(),
            Some("https://img/first")
        );
        assert!(
            state
                .active_transition(t0 + SPOTLIGHT_FADE_DURATION)
                .is_none()
        );
    }

    #[test]
    fn reset_board_clears_index_and_transition_while_keeping_pause_preference() {
        let t0 = Instant::now();
        let mut state = SpotlightState::new(true);
        state.select(3, 5, Some("https://img/0".into()), true, true, t0);
        assert_eq!(state.active_index(5), 3);

        state.reset_board(false);
        assert_eq!(state.active_index(5), 0);
        assert!(state.is_paused());
        assert!(state.active_transition(t0).is_none());

        state.reset_board(true);
        assert!(!state.is_paused());
        assert_eq!(state.progress_snapshot(t0).0, 0.0);
    }

    #[test]
    fn cover_crop_rect_handles_wide_and_narrow_aspects() {
        assert_eq!(cover_crop_rect(1920, 1080, 2.5), (0, 156, 1920, 768));
        assert_eq!(cover_crop_rect(1920, 1080, 1.0), (420, 0, 1080, 1080));
        assert_eq!(cover_crop_rect(1600, 900, 16.0 / 9.0), (0, 0, 1600, 900));
        let bucket = quantize_aspect(1280.0, 520.0);
        assert!((aspect_for_bucket(bucket) - 2.45).abs() < 0.01);
        assert_eq!(spotlight_mask(0.58, 0.28), (1.0, 1.0));
        for u in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            assert_eq!(spotlight_mask(u, 0.94).1, 0.0);
            assert_eq!(spotlight_mask(u, 1.0).1, 0.0);
        }
    }

    #[test]
    fn zoom_scale_eases_out_across_duration_freezes_on_pause_and_preserves_outgoing_scale() {
        assert!((zoom_scale_for_progress(-0.2) - SPOTLIGHT_ZOOM_START).abs() < 0.0001);
        assert!((zoom_scale_for_progress(0.0) - SPOTLIGHT_ZOOM_START).abs() < 0.0001);
        let mid = (SPOTLIGHT_ZOOM_START + SPOTLIGHT_ZOOM_END) * 0.5;
        assert!((zoom_scale_for_progress(0.5) - mid).abs() < 0.0001);
        assert!((zoom_scale_for_progress(1.0) - SPOTLIGHT_ZOOM_END).abs() < 0.0001);
        assert!((zoom_scale_for_progress(1.5) - SPOTLIGHT_ZOOM_END).abs() < 0.0001);

        let t0 = Instant::now();
        let mut state = SpotlightState::new(true);
        assert_eq!(state.current_scale(t0), SPOTLIGHT_ZOOM_END);

        let (seq1, _) = state.sync(true, true, t0).expect("arms timer");
        assert!((state.current_scale(t0) - SPOTLIGHT_ZOOM_START).abs() < 0.0001);

        let t_mid = t0 + Duration::from_secs(4);
        assert!((state.current_scale(t_mid) - mid).abs() < 0.0001);

        state.toggle_pause(false, true, t_mid);
        assert!((state.current_scale(t_mid + Duration::from_secs(10)) - mid).abs() < 0.0001);

        state.select(
            1,
            3,
            Some("https://img/0".into()),
            false,
            true,
            t_mid + Duration::from_secs(10),
        );
        let manual_transition = state
            .active_transition(t_mid + Duration::from_secs(10) + Duration::from_millis(100))
            .expect("manual transition active");
        assert!((manual_transition.outgoing_scale - mid).abs() < 0.0001);
        assert_eq!(
            state.current_scale(t_mid + Duration::from_secs(11)),
            SPOTLIGHT_ZOOM_END
        );

        let t_resume = t_mid + Duration::from_secs(12);
        state.toggle_pause(true, true, t_resume);
        let (seq2, _) = state
            .sync(true, true, t_resume)
            .expect("arms resumed timer");
        assert_ne!(seq2, seq1);
        let t_done = t_resume + SPOTLIGHT_INTERVAL;
        assert!(state.advance_on_timer(seq2, 3, Some("https://img/1".into()), true, true, t_done));
        let auto_transition = state
            .active_transition(t_done + Duration::from_millis(100))
            .expect("auto transition active");
        assert!((auto_transition.outgoing_scale - SPOTLIGHT_ZOOM_END).abs() < 0.0001);
        assert!((state.current_scale(t_done) - SPOTLIGHT_ZOOM_START).abs() < 0.0001);
    }

    #[test]
    fn faded_backdrop_dissolves_bottom_preserves_center_darkens_left_and_fades_smoothly() {
        let src_w = 320u32;
        let src_h = 180u32;
        let mut src = vec![0u8; (src_w * src_h * 4) as usize];
        for px in src.as_chunks_mut::<4>().0 {
            px[0] = 200;
            px[1] = 200;
            px[2] = 200;
            px[3] = 255;
        }

        for target_aspect in [2.5f32, 1.0f32] {
            let (out_w, out_h, out) =
                build_faded_backdrop(&src, src_w, src_h, target_aspect).expect("builds backdrop");

            let pixel = |x: u32, y: u32| -> [u8; 4] {
                let off = (y as usize * out_w as usize + x as usize) * 4;
                [out[off], out[off + 1], out[off + 2], out[off + 3]]
            };

            let bottom_start = ((out_h as f32) * 0.95).ceil() as u32;
            for y in bottom_start..out_h {
                for x in 0..out_w {
                    assert_eq!(
                        pixel(x, y)[3],
                        0,
                        "expected zero alpha at ({x}, {y}) for aspect {target_aspect}"
                    );
                }
            }

            let cx = ((out_w as f32) * 0.58) as u32;
            let cy = ((out_h as f32) * 0.28) as u32;
            assert_eq!(pixel(cx, cy)[3], 255);
            assert_eq!(pixel(cx, cy)[0], 200);

            let left_px = pixel(0, cy);
            assert!(left_px[0] < 80);
            assert!(left_px[3] < 120);

            let fade_start = ((out_h as f32) * 0.34).floor() as u32;
            let mut prev_alpha = pixel(cx, fade_start)[3];
            for y in (fade_start + 1)..out_h {
                let next_alpha = pixel(cx, y)[3];
                assert!(
                    next_alpha <= prev_alpha,
                    "bottom alpha must decay monotonically at y={y}: {prev_alpha} -> {next_alpha}"
                );
                assert!(
                    prev_alpha - next_alpha <= 12,
                    "bottom alpha step jump too large at y={y}: {prev_alpha} -> {next_alpha}"
                );
                prev_alpha = next_alpha;
            }
            assert_eq!(prev_alpha, 0);
        }
    }

    #[test]
    fn subpixel_zoom_keeps_center_stable_moves_off_center_monotonically_and_preserves_bottom_zero_alpha()
     {
        let width = 320u32;
        let height = 130u32;
        let mut src = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let off = (y as usize * width as usize + x as usize) * 4;
                let on_bar = matches!(x, 159 | 160 | 239 | 240);
                let luma = if on_bar { 255u8 } else { 0u8 };
                src[off] = luma;
                src[off + 1] = luma;
                src[off + 2] = luma;
                src[off + 3] = 255;
            }
        }
        let mask = build_spotlight_mask(width, height);
        let sample_row = (height as f32 * 0.25) as u32;
        let bottom_start = (height as f32 * 0.95).ceil() as u32;
        let scales = [1.08f32, 1.078, 1.076, 1.074, 1.04, 1.00];

        let mut prev_off_center: Option<f64> = None;
        for scale in scales {
            let out =
                render_zoomed_backdrop_bytes(&src, width, height, width, height, &mask, scale)
                    .expect("renders zoomed frame");
            let centroid = |x_start: u32, x_end: u32| -> f64 {
                let mut weighted = 0.0f64;
                let mut total = 0.0f64;
                for x in x_start..=x_end {
                    let off = (sample_row as usize * width as usize + x as usize) * 4;
                    let w = f64::from(out[off]);
                    weighted += (x as f64 + 0.5) * w;
                    total += w;
                }
                assert!(
                    total > 0.0,
                    "expected non-empty bar energy at scale {scale}"
                );
                weighted / total
            };

            let center_x = centroid(140, 180);
            assert!(
                (center_x - 160.0).abs() < 0.05,
                "center bar drifted at scale {scale}: centroid={center_x}"
            );

            let off_center_x = centroid(220, 270);
            let expected_off_center = 160.0 + 80.0 * f64::from(scale);
            assert!(
                (off_center_x - expected_off_center).abs() < 0.15,
                "off-center bar off target at scale {scale}: got={off_center_x}, expected={expected_off_center}"
            );
            if let Some(prev) = prev_off_center {
                let step = prev - off_center_x;
                assert!(
                    step > 0.05,
                    "off-center bar did not move strictly inward smoothly at scale {scale}: prev={prev}, next={off_center_x}, step={step}"
                );
            }
            prev_off_center = Some(off_center_x);

            for y in bottom_start..height {
                for x in 0..width {
                    let alpha = out[(y as usize * width as usize + x as usize) * 4 + 3];
                    assert_eq!(
                        alpha, 0,
                        "expected zero bottom alpha at ({x}, {y}) for scale {scale}"
                    );
                }
            }
        }
    }

    #[test]
    fn outgoing_frame_and_evicted_backdrop_reap_only_when_unreferenced() {
        let bucket = quantize_aspect(1280.0, 520.0);
        let raw = vec![180u8; 64 * 32 * 4];
        let prepared = prepare_backdrop_from_bgra(&raw, 64, 32, bucket).expect("prepares backdrop");
        let url = "https://img/0".to_owned();
        let t0 = Instant::now();
        let mut state = SpotlightState::new(true);
        state.last_aspect_bucket = Some(bucket);
        state.backdrops.insert(
            (url.clone(), bucket),
            BackdropEntry::Ready(prepared.clone()),
        );
        state.backdrop_order.push_back((url.clone(), bucket));

        state.select(1, 3, Some(url.clone()), true, true, t0);
        let transition = state
            .active_transition(t0 + Duration::from_millis(100))
            .expect("transition active");
        assert!(matches!(
            transition.outgoing_frame,
            Some(OutgoingFrame::Prepared { .. })
        ));

        let removed = state.backdrops.remove(&(url, bucket));
        if let Some(BackdropEntry::Ready(old)) = removed {
            state.retire_backdrop(old);
        }
        drop(prepared);

        assert!(
            state
                .reap_resources(t0 + Duration::from_millis(200))
                .is_empty()
        );
        let reaped = state.reap_resources(t0 + SPOTLIGHT_FADE_DURATION);
        assert_eq!(reaped.len(), 2);
        assert!(state.evicted_backdrops.is_empty());

        let prepared2 =
            prepare_backdrop_from_bgra(&raw, 64, 32, bucket).expect("prepares second backdrop");
        let zoom_img = render_zoomed_backdrop(&prepared2, 1.04).expect("renders zoom frame");
        state.zoom_frame = Some(ActiveZoomFrame {
            slide_seq: state.slide_seq,
            url: "https://img/1".into(),
            aspect_bucket: bucket,
            image: zoom_img,
        });
        let t1 = t0 + Duration::from_secs(2);
        state.select(2, 3, Some("https://img/1".into()), true, true, t1);
        assert!(state.zoom_frame.is_none());
        assert!(matches!(
            state
                .active_transition(t1 + Duration::from_millis(50))
                .and_then(|t| t.outgoing_frame.as_ref()),
            Some(OutgoingFrame::Owned(_))
        ));
        assert!(
            state
                .reap_resources(t1 + Duration::from_millis(200))
                .is_empty()
        );
        let owned_reaped = state.reap_resources(t1 + SPOTLIGHT_FADE_DURATION);
        assert_eq!(owned_reaped.len(), 1);
    }

    #[test]
    fn select_spotlight_shelf_falls_back_when_first_shelf_loading_or_errored() {
        use super::select_spotlight_shelf;
        use crate::{
            Shelf,
            addon::{Catalog, Meta},
        };

        let make_shelf = |id: &str, loading: bool, error: Option<&str>, items: Vec<Meta>| Shelf {
            addon: 0,
            catalog: Catalog {
                id: id.into(),
                kind: "movie".into(),
                name: id.into(),
                genres: vec![],
                search: false,
                required: vec![],
                paginate: false,
            },
            items,
            error: error.map(str::to_owned),
            loading,
            more: false,
        };

        let m0 = Meta {
            id: "tt0".into(),
            kind: "movie".into(),
            name: "Primary".into(),
            ..Default::default()
        };
        let m1 = Meta {
            id: "tt1".into(),
            kind: "movie".into(),
            name: "Fallback".into(),
            ..Default::default()
        };

        let loading_first = vec![
            make_shelf("c0", true, None, vec![]),
            make_shelf("c1", false, None, vec![m1.clone()]),
        ];
        assert_eq!(
            select_spotlight_shelf(&loading_first).map(|s| s.catalog.id.as_str()),
            Some("c1")
        );

        let errored_first = vec![
            make_shelf("c0", false, Some("Add-on timed out"), vec![]),
            make_shelf("c1", false, None, vec![m1.clone()]),
        ];
        assert_eq!(
            select_spotlight_shelf(&errored_first).map(|s| s.catalog.id.as_str()),
            Some("c1")
        );

        let both_loaded = vec![
            make_shelf("c0", false, None, vec![m0]),
            make_shelf("c1", false, None, vec![m1]),
        ];
        assert_eq!(
            select_spotlight_shelf(&both_loaded).map(|s| s.catalog.id.as_str()),
            Some("c0")
        );

        let all_empty = vec![
            make_shelf("c0", true, None, vec![]),
            make_shelf("c1", false, Some("err"), vec![]),
        ];
        assert!(select_spotlight_shelf(&all_empty).is_none());
    }
}
