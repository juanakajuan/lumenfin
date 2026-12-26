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
pub const SPOTLIGHT_ENTRANCE_ZOOM: f32 = 1.04;
pub const SPOTLIGHT_ZOOM_END: f32 = 1.0;
const SPOTLIGHT_TRANSITION_FPS: f32 = 30.0;
const BACKDROP_CACHE_LIMIT: usize = SPOTLIGHT_MAX_ITEMS;
const ASPECT_BUCKET_SCALE: f32 = 20.0;
const MIN_TIMER_DELAY: Duration = Duration::from_millis(50);
const MAX_BACKDROP_WIDTH: u32 = 1280;

pub struct PreparedBackdrop {
    out_w: u32,
    out_h: u32,
    image: Arc<RenderImage>,
}

impl fmt::Debug for PreparedBackdrop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedBackdrop")
            .field("out_w", &self.out_w)
            .field("out_h", &self.out_h)
            .finish_non_exhaustive()
    }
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
    pub started_at: Instant,
    pub(crate) outgoing_image: Option<Arc<RenderImage>>,
}

enum BackdropEntry {
    Pending,
    Ready(Arc<PreparedBackdrop>),
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpotlightRenderKey {
    slide_seq: u64,
    seq: u64,
    active_idx: usize,
    item_count: usize,
    item_id: String,
    active_backdrop_ready: bool,
    active_logo_ready: bool,
    in_watch_later: bool,
    paused: bool,
    running: bool,
    has_transition: bool,
    aspect_bucket: u32,
    theme_id: ThemeId,
    ui_scale: u16,
    reduce_motion: bool,
}

pub(crate) struct SpotlightView {
    session: WeakEntity<Session>,
    hero_width: f32,
    last_key: Option<SpotlightRenderKey>,
}

impl SpotlightView {
    pub(crate) fn new(session: WeakEntity<Session>) -> Self {
        Self {
            session,
            hero_width: 1280.0,
            last_key: None,
        }
    }

    pub(crate) fn sync_render_key(
        &mut self,
        hero_width: f32,
        next_key: SpotlightRenderKey,
    ) -> bool {
        let width_changed = (self.hero_width - hero_width).abs() > 0.5;
        let key_changed = self.last_key.as_ref() != Some(&next_key);
        if width_changed || key_changed {
            self.hero_width = hero_width;
            self.last_key = Some(next_key);
            true
        } else {
            false
        }
    }
}

impl Render for SpotlightView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.session.upgrade() else {
            return div().w_full().h(sp(SPOTLIGHT_HERO_HEIGHT));
        };
        let hero_width = self.hero_width;
        session.update(cx, |s, s_cx| s.render_spotlight_contents(hero_width, s_cx))
    }
}

pub(crate) struct SpotlightState {
    index: usize,
    seq: u64,
    slide_seq: u64,
    playback: AutoplayPlayback,
    run_initial_elapsed: Duration,
    transition: Option<SlideTransition>,
    timer: Option<Task<()>>,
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

    fn retire_transition(&mut self, transition: SlideTransition) {
        if let Some(image) = transition.outgoing_image
            && Arc::strong_count(&image) == 1
        {
            self.stale_images.push(image);
        }
    }

    fn retire_backdrop(&mut self, backdrop: Arc<PreparedBackdrop>) {
        self.evicted_backdrops.push(backdrop);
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

    fn reap_resources(&mut self, now: Instant) -> Vec<Arc<RenderImage>> {
        let expired = self.transition.as_ref().is_some_and(|t| {
            now.saturating_duration_since(t.started_at) >= SPOTLIGHT_FADE_DURATION
        });
        if expired && let Some(old) = self.transition.take() {
            self.retire_transition(old);
        }
        let mut remaining = Vec::with_capacity(self.evicted_backdrops.len());
        for backdrop in self.evicted_backdrops.drain(..) {
            if Arc::strong_count(&backdrop) == 1 && Arc::strong_count(&backdrop.image) == 1 {
                self.stale_images.push(backdrop.image.clone());
            } else {
                remaining.push(backdrop);
            }
        }
        self.evicted_backdrops = remaining;
        std::mem::take(&mut self.stale_images)
    }

    pub fn clear_backdrops(&mut self) {
        if let Some(old) = self.transition.take() {
            self.retire_transition(old);
        }
        for (_, entry) in self.backdrops.drain() {
            if let BackdropEntry::Ready(prepared) = entry {
                self.evicted_backdrops.push(prepared);
            }
        }
        self.backdrop_order.clear();
    }

    pub fn retain_backdrops(&mut self, keep_urls: &[&str]) {
        if let Some(old) = self.transition.take() {
            self.retire_transition(old);
        }
        if keep_urls.is_empty() {
            self.clear_backdrops();
            return;
        }
        let keep_bucket = self.last_aspect_bucket;
        let mut retained = VecDeque::new();
        while let Some(key) = self.backdrop_order.pop_front() {
            let matches_keep = keep_urls.iter().any(|url| *url == key.0)
                && keep_bucket.is_none_or(|bucket| key.1 == bucket);
            if matches_keep {
                retained.push_back(key);
            } else if let Some(BackdropEntry::Ready(old)) = self.backdrops.remove(&key) {
                self.retire_backdrop(old);
            }
        }
        self.backdrop_order = retained;
    }

    pub fn reset_board(&mut self, autoplay_enabled: bool) {
        self.index = 0;
        if let Some(old) = self.transition.take() {
            self.retire_transition(old);
        }
        self.timer = None;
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
            return None;
        }
        if !can_run {
            if !matches!(self.playback, AutoplayPlayback::Suspended { .. }) {
                let elapsed = self.current_elapsed(now);
                self.playback = AutoplayPlayback::Suspended { elapsed };
                self.seq = self.seq.wrapping_add(1);
            }
            self.timer = None;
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
        let outgoing_image = outgoing_backdrop_url
            .as_deref()
            .and_then(|url| self.ready_backdrop_for_url(url))
            .map(|prepared| prepared.image.clone());
        self.index = target;
        self.seq = self.seq.wrapping_add(1);
        self.slide_seq = self.slide_seq.wrapping_add(1);
        if let Some(old) = self.transition.replace(SlideTransition {
            seq: self.seq,
            outgoing_backdrop_url,
            started_at: now,
            outgoing_image,
        }) {
            self.retire_transition(old);
        }
        self.timer = None;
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
        self.seq = self.seq.wrapping_add(1);
        if !autoplay_enabled_after {
            self.playback = AutoplayPlayback::Paused { elapsed };
            return;
        }
        if can_run {
            self.start_running_from(elapsed, now);
        } else {
            self.run_initial_elapsed = elapsed;
            self.playback = AutoplayPlayback::Suspended { elapsed };
        }
    }

    #[cfg(test)]
    pub fn progress_snapshot(&self, now: Instant) -> (f32, Duration) {
        let elapsed = self.current_elapsed(now);
        let progress = (elapsed.as_secs_f32() / SPOTLIGHT_INTERVAL.as_secs_f32()).clamp(0.0, 1.0);
        let remaining = SPOTLIGHT_INTERVAL.saturating_sub(elapsed);
        (progress, remaining)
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

pub fn entrance_scale_for_delta(delta: f32) -> f32 {
    let d = delta.clamp(0.0, 1.0);
    SPOTLIGHT_ENTRANCE_ZOOM - (SPOTLIGHT_ENTRANCE_ZOOM - SPOTLIGHT_ZOOM_END) * d
}

fn apply_backdrop_scale(el: Div, scale: f32) -> Div {
    let inset = ((scale - 1.0) * 0.5).max(0.0);
    el.top(relative(-inset))
        .bottom(relative(-inset))
        .left(relative(-inset))
        .right(relative(-inset))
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

fn render_masked_backdrop_bytes(
    raw_bgra: &[u8],
    raw_w: u32,
    crop: CropRect,
    out_w: u32,
    out_h: u32,
    mask: &[(u16, u16)],
) -> Option<Vec<u8>> {
    if crop.w == 0 || crop.h == 0 || out_w == 0 || out_h == 0 {
        return None;
    }
    let out_pixels = (out_w as usize).checked_mul(out_h as usize)?;
    if mask.len() < out_pixels {
        return None;
    }
    let out_len = out_pixels.checked_mul(4)?;
    let raw_w_usize = raw_w as usize;
    let max_row = (crop.y as usize).checked_add(crop.h as usize)?;
    let required_src_bytes = max_row.checked_mul(raw_w_usize)?.checked_mul(4)?;
    if raw_bgra.len() < required_src_bytes {
        return None;
    }
    let src_pixels = raw_bgra[..required_src_bytes].as_chunks::<4>().0;
    let mut out = vec![0u8; out_len];
    let dst_pixels = out.as_chunks_mut::<4>().0;

    if crop.w == out_w && crop.h == out_h {
        let crop_x = crop.x as usize;
        let crop_y = crop.y as usize;
        for y in 0..out_h as usize {
            let src_row = &src_pixels[(crop_y + y) * raw_w_usize + crop_x..];
            let mask_row = &mask[y * out_w as usize..(y + 1) * out_w as usize];
            let dst_row = &mut dst_pixels[y * out_w as usize..(y + 1) * out_w as usize];
            for ((dst, src), &(luma_m, alpha_m)) in
                dst_row.iter_mut().zip(src_row.iter()).zip(mask_row.iter())
            {
                if alpha_m == 0 {
                    *dst = [0, 0, 0, 0];
                    continue;
                }
                let luma_u32 = u32::from(luma_m);
                let alpha_u32 = u32::from(alpha_m);
                *dst = [
                    ((u32::from(src[0]) * luma_u32 + 128) >> 8) as u8,
                    ((u32::from(src[1]) * luma_u32 + 128) >> 8) as u8,
                    ((u32::from(src[2]) * luma_u32 + 128) >> 8) as u8,
                    ((u32::from(src[3]) * alpha_u32 + 128) >> 8) as u8,
                ];
            }
        }
        return Some(out);
    }

    let step_x = f64::from(crop.w) / f64::from(out_w);
    let step_y = f64::from(crop.h) / f64::from(out_h);
    let max_local_x = f64::from(crop.w - 1);
    let max_local_y = f64::from(crop.h - 1);
    let crop_x_end = crop.x as usize + crop.w as usize - 1;
    let crop_y_end = crop.y as usize + crop.h as usize - 1;

    for y in 0..out_h as usize {
        let sy = ((y as f64 + 0.5) * step_y - 0.5).clamp(0.0, max_local_y);
        let sy_floor = sy.floor();
        let y0 = crop.y as usize + sy_floor as usize;
        let y1 = (y0 + 1).min(crop_y_end);
        let fy = ((sy - sy_floor) * 256.0).round() as u32;
        let iy = 256 - fy;
        let row0 = &src_pixels[y0 * raw_w_usize..(y0 + 1) * raw_w_usize];
        let row1 = &src_pixels[y1 * raw_w_usize..(y1 + 1) * raw_w_usize];
        let mask_row = &mask[y * out_w as usize..(y + 1) * out_w as usize];
        let dst_row = &mut dst_pixels[y * out_w as usize..(y + 1) * out_w as usize];

        for (x, (dst, &(luma_m, alpha_m))) in dst_row.iter_mut().zip(mask_row.iter()).enumerate() {
            if alpha_m == 0 {
                *dst = [0, 0, 0, 0];
                continue;
            }
            let sx = ((x as f64 + 0.5) * step_x - 0.5).clamp(0.0, max_local_x);
            let sx_floor = sx.floor();
            let x0 = crop.x as usize + sx_floor as usize;
            let x1 = (x0 + 1).min(crop_x_end);
            let fx = ((sx - sx_floor) * 256.0).round() as u32;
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
    let mask = build_spotlight_mask(out_w, out_h);
    let out = render_masked_backdrop_bytes(
        src_bgra,
        src_w,
        CropRect {
            x: crop_x,
            y: crop_y,
            w: out_w,
            h: out_h,
        },
        out_w,
        out_h,
        &mask,
    )?;
    Some((out_w, out_h, out))
}

fn render_image_from_bgra(width: u32, height: u32, bytes: Vec<u8>) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(width, height, bytes)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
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
    let out_w = crop_w.min(MAX_BACKDROP_WIDTH);
    let out_h = ((f64::from(crop_h) * f64::from(out_w) / f64::from(crop_w)).round() as u32)
        .clamp(1, crop_h);
    let mask = cached_spotlight_mask(out_w, out_h);
    let bytes = render_masked_backdrop_bytes(raw_bgra, raw_w, crop, out_w, out_h, &mask)?;
    let image = render_image_from_bgra(out_w, out_h, bytes)?;
    Some(Arc::new(PreparedBackdrop {
        out_w,
        out_h,
        image,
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

impl Session {
    fn spotlight_items_slice(&self) -> &[Meta] {
        if self.screen.page != Page::Board || !self.data.show_spotlight {
            return &[];
        }
        self.screen
            .shelves
            .first()
            .map(|s| {
                let len = s.items.len().min(SPOTLIGHT_MAX_ITEMS);
                &s.items[..len]
            })
            .unwrap_or(&[])
    }

    fn spotlight_can_run(&self) -> bool {
        self.window_visibility == crate::WindowVisibility::Visible
            && self.window_active
            && self.screen.page == Page::Board
            && self.data.show_spotlight
            && self.playing.is_none()
            && self.modal == Modal::None
            && self.spotlight_items_slice().len() >= 2
    }

    pub(crate) fn current_spotlight_backdrop_url(&self) -> Option<String> {
        let items = self.spotlight_items_slice();
        if items.is_empty() {
            return None;
        }
        let idx = self.spotlight.active_index(items.len());
        spotlight_backdrop_url(&items[idx]).cloned()
    }

    pub(crate) fn reap_spotlight_resources(&mut self, now: Instant) {
        for stale in self.spotlight.reap_resources(now) {
            self.queue_stale_image(stale);
        }
    }

    pub(crate) fn clear_spotlight_backdrops(&mut self) {
        self.spotlight.clear_backdrops();
        self.reap_spotlight_resources(Instant::now());
    }

    pub(crate) fn trim_spotlight_backdrops_off_board(&mut self) {
        let items = self.spotlight_items_slice();
        let mut keep_owned: Vec<String> = Vec::with_capacity(2);
        if let Some(first_url) = items.first().and_then(spotlight_backdrop_url) {
            keep_owned.push(first_url.clone());
        }
        if let Some(active_url) = self.current_spotlight_backdrop_url()
            && !keep_owned.contains(&active_url)
        {
            keep_owned.push(active_url);
        }
        let keep_refs: Vec<&str> = keep_owned.iter().map(String::as_str).collect();
        self.spotlight.retain_backdrops(&keep_refs);
        self.reap_spotlight_resources(Instant::now());
    }

    fn notify_spotlight(&self, cx: &mut Context<Self>) {
        cx.update_entity(&self.spotlight_view, |_, cx| cx.notify());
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
                        s.sync_spotlight_autoplay(cx);
                        s.notify_spotlight(cx);
                    }
                });
            }));
        }
        self.reap_spotlight_resources(now);
    }

    pub(crate) fn spotlight_select(&mut self, target_index: usize, cx: &mut Context<Self>) {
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
        self.notify_spotlight(cx);
    }

    pub(crate) fn spotlight_next(&mut self, cx: &mut Context<Self>) {
        let count = self.spotlight_items_slice().len();
        if count < 2 {
            return;
        }
        let next = (self.spotlight.active_index(count) + 1) % count;
        self.spotlight_select(next, cx);
    }

    pub(crate) fn spotlight_prev(&mut self, cx: &mut Context<Self>) {
        let count = self.spotlight_items_slice().len();
        if count < 2 {
            return;
        }
        let prev = (self.spotlight.active_index(count) + count - 1) % count;
        self.spotlight_select(prev, cx);
    }

    pub(crate) fn toggle_spotlight_autoplay(&mut self, cx: &mut Context<Self>) {
        self.data.spotlight_autoplay = !self.data.spotlight_autoplay;
        let enabled = self.data.spotlight_autoplay;
        let can_run = self.spotlight_can_run();
        self.spotlight
            .toggle_pause(enabled, can_run, Instant::now());
        self.save();
        self.sync_spotlight_autoplay(cx);
        self.notify_spotlight(cx);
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

    pub(crate) fn render_spotlight_hero_slot(
        &mut self,
        hero_width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items = self.spotlight_items_slice();
        let count = items.len();
        if count == 0 {
            return div()
                .w_full()
                .h(sp(SPOTLIGHT_HERO_HEIGHT))
                .flex_shrink_0()
                .into_any_element();
        }
        let active_idx = self.spotlight.active_index(count);
        let item = items[active_idx].clone();
        let aspect_bucket = quantize_aspect(hero_width, SPOTLIGHT_HERO_HEIGHT);

        let urls_to_prepare: Vec<(Option<String>, Option<String>)> = items
            .iter()
            .take(SPOTLIGHT_MAX_ITEMS)
            .map(|meta| (spotlight_backdrop_url(meta).cloned(), meta.logo.clone()))
            .collect();
        self.spotlight.last_aspect_bucket = Some(aspect_bucket);
        for (backdrop_url, logo_url) in urls_to_prepare {
            if let Some(url) = backdrop_url {
                let _ = self.ensure_spotlight_backdrop(&url, aspect_bucket);
            }
            if let Some(logo) = logo_url {
                self.request_art(&logo);
            }
        }

        let now = Instant::now();
        self.reap_spotlight_resources(now);

        let active_url = spotlight_backdrop_url(&item);
        let active_backdrop_ready = active_url.is_some_and(|url| {
            self.ready_spotlight_backdrop(url, aspect_bucket).is_some()
                || self.fallback_ready_backdrop(url).is_some()
        });
        let active_logo_ready = item
            .logo
            .as_deref()
            .is_some_and(|url| self.loaded_art(url).is_some());
        let next_key = SpotlightRenderKey {
            slide_seq: self.spotlight.slide_seq,
            seq: self.spotlight.seq,
            active_idx,
            item_count: count,
            item_id: item.id.clone(),
            active_backdrop_ready,
            active_logo_ready,
            in_watch_later: self.is_in_watch_later(&item),
            paused: self.spotlight.is_paused(),
            running: matches!(self.spotlight.playback, AutoplayPlayback::Running { .. }),
            has_transition: self.spotlight.active_transition(now).is_some(),
            aspect_bucket,
            theme_id: active_theme(),
            ui_scale: self.data.ui_scale,
            reduce_motion: cx.reduce_motion(),
        };

        cx.update_entity(&self.spotlight_view, |view, view_cx| {
            if view.sync_render_key(hero_width, next_key) {
                view_cx.notify();
            }
        });

        let mut style = StyleRefinement::default();
        style.size.width = Some(relative(1.0).into());
        style.size.height = Some(sp(SPOTLIGHT_HERO_HEIGHT).into());
        style.flex_shrink = Some(0.0);

        self.spotlight_view
            .clone()
            .cached(style)
            .into_any_element()
    }

    pub(crate) fn render_spotlight_contents(
        &mut self,
        hero_width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let items: Vec<Meta> = self.spotlight_items_slice().to_vec();
        let count = items.len();
        if count == 0 {
            return div().w_full().h(sp(SPOTLIGHT_HERO_HEIGHT)).flex_shrink_0();
        }
        let active_idx = self.spotlight.active_index(count);
        let item = items[active_idx].clone();
        let aspect_bucket = quantize_aspect(hero_width, SPOTLIGHT_HERO_HEIGHT);
        self.spotlight.last_aspect_bucket = Some(aspect_bucket);

        let now = Instant::now();
        self.reap_spotlight_resources(now);

        let active_url = spotlight_backdrop_url(&item);
        let active_img: Option<Arc<RenderImage>> = active_url
            .and_then(|url| {
                self.ready_spotlight_backdrop(url, aspect_bucket)
                    .or_else(|| self.fallback_ready_backdrop(url))
            })
            .map(|prepared| prepared.image.clone());

        let reduce_motion = cx.reduce_motion();
        let paused = self.spotlight.is_paused();
        let active_transition = (!reduce_motion)
            .then(|| self.spotlight.active_transition(now).cloned())
            .flatten();
        let outgoing_img = active_transition.as_ref().and_then(|t| {
            if let Some(image) = &t.outgoing_image {
                return Some(image.clone());
            }
            let url = t.outgoing_backdrop_url.as_deref()?;
            self.ready_spotlight_backdrop(url, aspect_bucket)
                .or_else(|| self.fallback_ready_backdrop(url))
                .map(|prepared| prepared.image.clone())
        });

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
                        Animation::new(SPOTLIGHT_FADE_DURATION)
                            .with_easing(ease_in_out)
                            .with_max_fps(SPOTLIGHT_TRANSITION_FPS),
                        |el, delta| el.opacity(1.0 - delta),
                    )
                    .into_any_element(),
            );
        }
        if let Some(in_img) = active_img {
            let active_layer: AnyElement = if let Some(ref transition) = active_transition {
                div()
                    .absolute()
                    .child(img(in_img).size_full().object_fit(ObjectFit::Fill))
                    .with_animation(
                        ("spotlight-bg-in", transition.seq),
                        Animation::new(SPOTLIGHT_FADE_DURATION)
                            .with_easing(ease_out_quint())
                            .with_max_fps(SPOTLIGHT_TRANSITION_FPS),
                        |el, delta| {
                            apply_backdrop_scale(el, entrance_scale_for_delta(delta)).opacity(delta)
                        },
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

        let logo_img = item
            .logo
            .as_deref()
            .and_then(|url| self.loaded_art(url).cloned());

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
                    Animation::new(SPOTLIGHT_CONTENT_FADE_DURATION)
                        .with_easing(ease_out_quint())
                        .with_max_fps(SPOTLIGHT_TRANSITION_FPS),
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
                    .id(("spotlight-dot-track", idx))
                    .h(sp(4.))
                    .w(sp(if active { 44. } else { 20. }))
                    .rounded_full()
                    .bg(if active {
                        if paused { c(ACCENT) } else { ca(FG_PRIMARY) }
                    } else {
                        ca(PROGRESS_TRACK)
                    })
                    .overflow_hidden();

                if !active {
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
        BackdropEntry, MAX_BACKDROP_WIDTH, SPOTLIGHT_ENTRANCE_ZOOM, SPOTLIGHT_FADE_DURATION,
        SPOTLIGHT_INTERVAL, SPOTLIGHT_ZOOM_END, SpotlightState, aspect_for_bucket,
        build_faded_backdrop, cover_crop_rect, entrance_scale_for_delta, prepare_backdrop_from_bgra,
        quantize_aspect, spotlight_mask,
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
    fn entrance_scale_settles_smoothly_and_keeps_bottom_alpha_zero_at_max_zoom() {
        assert!((entrance_scale_for_delta(-0.2) - SPOTLIGHT_ENTRANCE_ZOOM).abs() < 0.0001);
        assert!((entrance_scale_for_delta(0.0) - SPOTLIGHT_ENTRANCE_ZOOM).abs() < 0.0001);
        let mid = (SPOTLIGHT_ENTRANCE_ZOOM + SPOTLIGHT_ZOOM_END) * 0.5;
        assert!((entrance_scale_for_delta(0.5) - mid).abs() < 0.0001);
        assert!((entrance_scale_for_delta(1.0) - SPOTLIGHT_ZOOM_END).abs() < 0.0001);
        assert!((entrance_scale_for_delta(1.5) - SPOTLIGHT_ZOOM_END).abs() < 0.0001);

        let bottom_v_at_entrance = 0.5 + 0.5 / SPOTLIGHT_ENTRANCE_ZOOM;
        assert_eq!(spotlight_mask(0.5, bottom_v_at_entrance).1, 0.0);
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
    fn prepare_backdrop_downscales_large_sources_in_single_pass_and_reaps_cleanly() {
        let bucket = quantize_aspect(1280.0, 576.0);
        let wide_raw = vec![180u8; 1920 * 1080 * 4];
        let prepared_wide =
            prepare_backdrop_from_bgra(&wide_raw, 1920, 1080, bucket).expect("prepares wide");
        assert_eq!(prepared_wide.out_w, MAX_BACKDROP_WIDTH);
        assert!(prepared_wide.out_h > 0 && prepared_wide.out_h <= 1080);

        let raw = vec![180u8; 64 * 32 * 4];
        let prepared0 = prepare_backdrop_from_bgra(&raw, 64, 32, bucket).expect("prepares 0");
        let prepared1 = prepare_backdrop_from_bgra(&raw, 64, 32, bucket).expect("prepares 1");
        let url0 = "https://img/0".to_owned();
        let url1 = "https://img/1".to_owned();
        let t0 = Instant::now();
        let mut state = SpotlightState::new(true);
        state.last_aspect_bucket = Some(bucket);
        state.backdrops.insert(
            (url0.clone(), bucket),
            BackdropEntry::Ready(prepared0.clone()),
        );
        state.backdrop_order.push_back((url0.clone(), bucket));
        state
            .backdrops
            .insert((url1.clone(), bucket), BackdropEntry::Ready(prepared1));
        state.backdrop_order.push_back((url1.clone(), bucket));

        state.select(1, 3, Some(url0.clone()), true, true, t0);
        let transition = state
            .active_transition(t0 + Duration::from_millis(100))
            .expect("transition active");
        assert!(transition.outgoing_image.is_some());

        let removed = state.backdrops.remove(&(url0, bucket));
        if let Some(BackdropEntry::Ready(old)) = removed {
            state.retire_backdrop(old);
        }
        drop(prepared0);

        assert!(
            state
                .reap_resources(t0 + Duration::from_millis(200))
                .is_empty()
        );
        let reaped = state.reap_resources(t0 + SPOTLIGHT_FADE_DURATION);
        assert_eq!(reaped.len(), 1);
        assert!(state.evicted_backdrops.is_empty());

        state.retain_backdrops(&[url1.as_str()]);
        assert_eq!(state.backdrops.len(), 1);
        state.clear_backdrops();
        assert!(state.backdrops.is_empty());
        let cleared = state.reap_resources(t0 + SPOTLIGHT_FADE_DURATION);
        assert_eq!(cleared.len(), 1);
    }
}
