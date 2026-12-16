use crate::{
    Message, Modal, Page, Session,
    addon::Meta,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

pub const SPOTLIGHT_MAX_ITEMS: usize = 6;
pub const SPOTLIGHT_HERO_HEIGHT: f32 = 520.0;
pub const SPOTLIGHT_INTERVAL: Duration = Duration::from_secs(8);
pub const SPOTLIGHT_FADE_DURATION: Duration = Duration::from_millis(520);
pub const SPOTLIGHT_CONTENT_FADE_DURATION: Duration = Duration::from_millis(360);
pub const SPOTLIGHT_ZOOM_START: f32 = 1.08;
pub const SPOTLIGHT_ZOOM_END: f32 = 1.0;
const BACKDROP_CACHE_LIMIT: usize = 12;
const ASPECT_BUCKET_SCALE: f32 = 20.0;
const MIN_TIMER_DELAY: Duration = Duration::from_millis(50);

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
}

enum BackdropEntry {
    Pending,
    Ready(Arc<RenderImage>),
    Failed,
}

pub(crate) struct SpotlightState {
    index: usize,
    seq: u64,
    playback: AutoplayPlayback,
    run_initial_elapsed: Duration,
    transition: Option<SlideTransition>,
    timer: Option<Task<()>>,
    backdrops: HashMap<(String, u32), BackdropEntry>,
    backdrop_order: VecDeque<(String, u32)>,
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
            playback,
            run_initial_elapsed: Duration::ZERO,
            transition: None,
            timer: None,
            backdrops: HashMap::new(),
            backdrop_order: VecDeque::new(),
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

    pub fn reset_board(&mut self, autoplay_enabled: bool) {
        self.index = 0;
        self.transition = None;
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
        let outgoing_scale = self.current_scale(now);
        self.index = target;
        self.seq = self.seq.wrapping_add(1);
        self.transition = Some(SlideTransition {
            seq: self.seq,
            outgoing_backdrop_url,
            outgoing_scale,
            started_at: now,
        });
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
        let outgoing_scale = self.current_scale(now);
        self.index = (self.active_index(count) + 1) % count;
        self.seq = self.seq.wrapping_add(1);
        self.transition = Some(SlideTransition {
            seq: self.seq,
            outgoing_backdrop_url,
            outgoing_scale,
            started_at: now,
        });
        self.timer = None;
        self.run_initial_elapsed = Duration::ZERO;
        self.playback = AutoplayPlayback::Running {
            slide_started_at: now,
            armed_seq: None,
        };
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

fn apply_backdrop_scale(el: Div, scale: f32) -> Div {
    let inset = ((scale - 1.0) * 0.5).max(0.0);
    el.top(relative(-inset))
        .bottom(relative(-inset))
        .left(relative(-inset))
        .right(relative(-inset))
}

pub fn spotlight_mask(u: f32, v: f32) -> (f32, f32) {
    let bottom_alpha = if v <= 0.30 {
        1.0
    } else if v >= 0.90 {
        0.0
    } else {
        let fade = 1.0 - smoothstep(0.30, 0.90, v);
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
    let out_len = (out_w as usize)
        .checked_mul(out_h as usize)?
        .checked_mul(4)?;
    let mut out = vec![0u8; out_len];

    let src_stride = src_w as usize * 4;
    let out_stride = out_w as usize * 4;
    let crop_x_bytes = crop_x as usize * 4;

    for y in 0..out_h {
        let v = (y as f32 + 0.5) / out_h as f32;
        let src_row_offset = (crop_y + y) as usize * src_stride + crop_x_bytes;
        let out_row_offset = y as usize * out_stride;
        let src_row = &src_bgra[src_row_offset..src_row_offset + out_stride];
        let out_row = &mut out[out_row_offset..out_row_offset + out_stride];

        for x in 0..out_w {
            let u = (x as f32 + 0.5) / out_w as f32;
            let (luma_mul, alpha_mul) = spotlight_mask(u, v);
            let px_off = x as usize * 4;
            out_row[px_off] = (f32::from(src_row[px_off]) * luma_mul)
                .round()
                .clamp(0.0, 255.0) as u8;
            out_row[px_off + 1] = (f32::from(src_row[px_off + 1]) * luma_mul)
                .round()
                .clamp(0.0, 255.0) as u8;
            out_row[px_off + 2] = (f32::from(src_row[px_off + 2]) * luma_mul)
                .round()
                .clamp(0.0, 255.0) as u8;
            out_row[px_off + 3] = (f32::from(src_row[px_off + 3]) * alpha_mul)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }

    Some((out_w, out_h, out))
}

fn prepare_faded_backdrop(
    raw: &Image,
    svg_renderer: SvgRenderer,
    aspect_bucket: u32,
) -> Option<Arc<RenderImage>> {
    let decoded = raw.to_image_data(svg_renderer).ok()?;
    let size = decoded.size(0);
    let src_w = u32::try_from(size.width.0).ok()?;
    let src_h = u32::try_from(size.height.0).ok()?;
    let src_bgra = decoded.as_bytes(0)?;
    let target_aspect = aspect_for_bucket(aspect_bucket);
    let (out_w, out_h, out_bytes) = build_faded_backdrop(src_bgra, src_w, src_h, target_aspect)?;
    let buffer = image::RgbaImage::from_raw(out_w, out_h, out_bytes)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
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
        self.screen.page == Page::Board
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

    pub(crate) fn sync_spotlight_autoplay(&mut self, cx: &Context<Self>) {
        let can_run = self.spotlight_can_run();
        let autoplay_enabled = self.data.spotlight_autoplay;
        if let Some((seq, delay)) = self
            .spotlight
            .sync(can_run, autoplay_enabled, Instant::now())
        {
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
                self.queue_stale_image(old);
            }
        }
    }

    fn fallback_ready_backdrop(&self, url: &str) -> Option<Arc<RenderImage>> {
        self.spotlight.backdrop_order.iter().rev().find_map(|key| {
            if key.0 != url {
                return None;
            }
            match self.spotlight.backdrops.get(key) {
                Some(BackdropEntry::Ready(img)) => Some(img.clone()),
                _ => None,
            }
        })
    }

    pub(crate) fn ensure_spotlight_backdrop(
        &mut self,
        url: &str,
        aspect_bucket: u32,
        cx: &Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        self.request_art(url);
        let key = (url.to_owned(), aspect_bucket);
        match self.spotlight.backdrops.get(&key) {
            Some(BackdropEntry::Ready(img)) => return Some(img.clone()),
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
            let svg_renderer = cx.svg_renderer();
            let url_owned = url.to_owned();
            self.task(move || {
                let result = prepare_faded_backdrop(&raw, svg_renderer, aspect_bucket);
                Message::SpotlightBackdrop(url_owned, aspect_bucket, result)
            });
        }
        self.fallback_ready_backdrop(url)
    }

    pub(crate) fn receive_spotlight_backdrop(
        &mut self,
        url: String,
        aspect_bucket: u32,
        image: Option<Arc<RenderImage>>,
    ) {
        let key = (url, aspect_bucket);
        let entry = match image {
            Some(img) => BackdropEntry::Ready(img),
            None => BackdropEntry::Failed,
        };
        if !self.spotlight.backdrops.contains_key(&key) {
            self.evict_spotlight_backdrops_if_needed();
            self.spotlight.backdrop_order.push_back(key.clone());
        }
        if let Some(BackdropEntry::Ready(old)) = self.spotlight.backdrops.insert(key, entry) {
            self.queue_stale_image(old);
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

        for meta in items.iter().take(SPOTLIGHT_MAX_ITEMS) {
            if let Some(url) = spotlight_backdrop_url(meta) {
                let _ = self.ensure_spotlight_backdrop(url, aspect_bucket, cx);
            }
            if let Some(logo) = &meta.logo {
                self.request_art(logo);
            }
        }

        let active_backdrop = spotlight_backdrop_url(&item)
            .and_then(|url| self.ensure_spotlight_backdrop(url, aspect_bucket, cx));

        let now = Instant::now();
        let active_transition = self.spotlight.active_transition(now).cloned();
        let outgoing_backdrop = active_transition
            .as_ref()
            .and_then(|t| t.outgoing_backdrop_url.as_deref())
            .and_then(|url| self.ensure_spotlight_backdrop(url, aspect_bucket, cx));

        let paused = self.spotlight.is_paused();
        let running = matches!(self.spotlight.playback, AutoplayPlayback::Running { .. });
        let (frozen_progress, _) = self.spotlight.progress_snapshot(now);
        let (anim_initial, anim_duration) = self.spotlight.progress_animation_span();
        let anim_key = self.spotlight.seq;
        let static_scale = self.spotlight.current_scale(now);

        let mut backdrop_layers: Vec<AnyElement> = Vec::with_capacity(2);
        if let Some(ref transition) = active_transition
            && let Some(out_img) = outgoing_backdrop
        {
            backdrop_layers.push(
                apply_backdrop_scale(div().absolute(), transition.outgoing_scale)
                    .child(img(out_img).size_full().object_fit(ObjectFit::Cover))
                    .with_animation(
                        ("spotlight-bg-out", transition.seq),
                        Animation::new(SPOTLIGHT_FADE_DURATION).with_easing(ease_in_out),
                        |el, delta| el.opacity(1.0 - delta),
                    )
                    .into_any_element(),
            );
        }
        if let Some(in_img) = active_backdrop {
            let img_el: AnyElement = if let Some(ref transition) = active_transition {
                div()
                    .size_full()
                    .child(img(in_img).size_full().object_fit(ObjectFit::Cover))
                    .with_animation(
                        ("spotlight-bg-in", transition.seq),
                        Animation::new(SPOTLIGHT_FADE_DURATION).with_easing(ease_in_out),
                        |el, delta| el.opacity(delta),
                    )
                    .into_any_element()
            } else {
                img(in_img)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            };
            let active_layer: AnyElement = if !paused && running {
                div()
                    .absolute()
                    .child(img_el)
                    .with_animation(
                        ("spotlight-zoom", anim_key),
                        Animation::new(anim_duration),
                        move |el, delta| {
                            let progress =
                                (anim_initial + (1.0 - anim_initial) * delta).clamp(0.0, 1.0);
                            apply_backdrop_scale(el, zoom_scale_for_progress(progress))
                        },
                    )
                    .into_any_element()
            } else {
                apply_backdrop_scale(div().absolute(), static_scale)
                    .child(img_el)
                    .into_any_element()
            };
            backdrop_layers.push(active_layer);
        }

        let logo_el = item
            .logo
            .as_ref()
            .map(|_| self.art_contain(item.logo.as_ref()));
        let logo_loaded = item
            .logo
            .as_ref()
            .and_then(|u| self.loaded_art(u))
            .is_some();

        let title_item = item.clone();
        let title_tip = format!("View details for {}", item.name);
        let title_block = if logo_loaded && let Some(logo) = logo_el {
            div()
                .id("spotlight-title")
                .h(sp(88.))
                .max_w(sp(360.))
                .cursor_pointer()
                .child(logo)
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
        let lib_item = item.clone();
        let in_library = self.is_in_library(&item);

        let lib_btn = div()
            .relative()
            .child(circle_icon_btn(
                "spotlight-library",
                CircleIconButton {
                    diameter: 44.,
                    icon: if in_library {
                        icons::LIBRARY
                    } else {
                        icons::LIBRARY_OUTLINE
                    },
                    icon_size: 18.,
                    active: in_library,
                    tooltip: if in_library {
                        "Remove from Library"
                    } else {
                        "Add to Library"
                    }
                    .into(),
                },
                cx,
                move |s, _| s.toggle_library(lib_item.clone()),
            ))
            .when(in_library, |d| {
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
            .child(lib_btn);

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
                                Animation::new(anim_duration),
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
        SPOTLIGHT_FADE_DURATION, SPOTLIGHT_INTERVAL, SPOTLIGHT_ZOOM_END, SPOTLIGHT_ZOOM_START,
        SpotlightState, aspect_for_bucket, build_faded_backdrop, cover_crop_rect, quantize_aspect,
        spotlight_mask, zoom_scale_for_progress,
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
            assert_eq!(spotlight_mask(u, 0.90).1, 0.0);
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

            let bottom_start = ((out_h as f32) * 0.91).ceil() as u32;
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

            let fade_start = ((out_h as f32) * 0.30).floor() as u32;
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
}
