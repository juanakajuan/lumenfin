use super::{Message, Session, art_disk_cache::ArtDiskCache};
use async_channel::{Receiver, Sender};
use gpui::{Context, Image, ImageFormat, RenderImage, SvgRenderer};
use image::{
    ExtendedColorType, ImageEncoder, RgbaImage,
    codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder},
};
use std::{
    cell::Cell,
    collections::HashMap,
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) const ART_CACHE_MAX_ENTRIES: usize = 450;
pub(super) const ART_CACHE_MAX_BYTES: usize = 128 * 1024 * 1024;
pub(super) const ART_QUEUE_CAPACITY: usize = 128;
pub(super) const ART_DECODE_WORKERS: usize = 2;
pub(super) const ART_FETCH_WORKERS: usize = 8;
pub(super) const ART_MAX_REQUESTS_PER_FRAME: usize = 64;
pub(super) const ART_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
pub(super) const ART_NOT_FOUND_RETRY_COOLDOWN: Duration = Duration::from_secs(10 * 60);
pub(super) const METAHUB_STALE_404_MIN_AGE_SECS: u64 = 1800;
pub(super) const METAHUB_CACHE_BUST_BUCKET_SECS: u64 = 6 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArtTier {
    Poster,
    Thumb,
    Avatar,
    Logo,
    Backdrop,
}

impl ArtTier {
    pub const fn max_dimensions(self) -> (u32, u32) {
        match self {
            Self::Poster => (360, 540),
            Self::Thumb => (640, 360),
            Self::Avatar => (256, 256),
            Self::Logo => (800, 320),
            Self::Backdrop => (1408, 792),
        }
    }

    pub const fn cache_tag(self) -> &'static str {
        match self {
            Self::Poster => "poster-360x540",
            Self::Thumb => "thumb-640x360",
            Self::Avatar => "avatar-256x256",
            Self::Logo => "logo-800x320",
            Self::Backdrop => "backdrop-1408x792",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ArtKey {
    pub url: String,
    pub tier: ArtTier,
}

impl ArtKey {
    pub fn new(url: impl Into<String>, tier: ArtTier) -> Self {
        Self {
            url: url.into(),
            tier,
        }
    }
}

pub enum ArtEntry {
    Pending,
    Loaded {
        image: Arc<RenderImage>,
        bytes: usize,
    },
    Failed {
        at: Instant,
        retry_after: Duration,
    },
}

struct ArtSlot {
    entry: ArtEntry,
    last_used_seq: Cell<u64>,
    last_frame: Cell<u64>,
}

pub struct ArtCache {
    entries: HashMap<ArtKey, ArtSlot>,
    loaded_bytes: usize,
    max_bytes: usize,
    max_entries: usize,
    max_requests_per_frame: usize,
    frame_seq: u64,
    frame_requests: usize,
    access_clock: Cell<u64>,
}

impl Default for ArtCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ArtCache {
    pub fn new() -> Self {
        Self::with_limits(
            ART_CACHE_MAX_BYTES,
            ART_CACHE_MAX_ENTRIES,
            ART_MAX_REQUESTS_PER_FRAME,
        )
    }

    pub fn with_limits(
        max_bytes: usize,
        max_entries: usize,
        max_requests_per_frame: usize,
    ) -> Self {
        Self {
            entries: HashMap::new(),
            loaded_bytes: 0,
            max_bytes,
            max_entries,
            max_requests_per_frame,
            frame_seq: 1,
            frame_requests: 0,
            access_clock: Cell::new(0),
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame_seq = self.frame_seq.saturating_add(1);
        self.frame_requests = 0;
    }

    fn next_seq(&self) -> u64 {
        let next = self.access_clock.get().saturating_add(1);
        self.access_clock.set(next);
        next
    }

    fn touch_slot(&self, slot: &ArtSlot) {
        slot.last_used_seq.set(self.next_seq());
        slot.last_frame.set(self.frame_seq);
    }

    pub fn loaded(&self, url: &str, tier: ArtTier) -> Option<&Arc<RenderImage>> {
        if url.is_empty() {
            return None;
        }
        let key = ArtKey::new(url, tier);
        let slot = self.entries.get(&key)?;
        match &slot.entry {
            ArtEntry::Loaded { image, .. } => {
                self.touch_slot(slot);
                Some(image)
            }
            _ => None,
        }
    }

    pub fn next_url_in_chain<'a>(
        &self,
        candidates: &[Option<&'a String>],
        tier: ArtTier,
    ) -> Option<&'a str> {
        let mut seen: Vec<&'a str> = Vec::with_capacity(candidates.len());
        for candidate in candidates.iter().flatten() {
            let url = candidate.as_str();
            if url.is_empty() || seen.contains(&url) {
                continue;
            }
            seen.push(url);
            let key = ArtKey::new(url, tier);
            match self.entries.get(&key).map(|slot| &slot.entry) {
                Some(ArtEntry::Loaded { .. } | ArtEntry::Pending) => return None,
                Some(ArtEntry::Failed { at, retry_after }) if at.elapsed() < *retry_after => {
                    continue;
                }
                Some(ArtEntry::Failed { .. }) | None => return Some(url),
            }
        }
        None
    }

    pub fn loaded_url_in_chain<'a>(
        &self,
        candidates: &[Option<&'a String>],
        tier: ArtTier,
    ) -> Option<&'a str> {
        for candidate in candidates.iter().flatten() {
            let url = candidate.as_str();
            if url.is_empty() {
                continue;
            }
            let key = ArtKey::new(url, tier);
            if let Some(slot) = self.entries.get(&key)
                && matches!(slot.entry, ArtEntry::Loaded { .. })
            {
                return Some(url);
            }
        }
        None
    }

    pub fn prepare_request(&mut self, url: &str, tier: ArtTier) -> Option<ArtKey> {
        if url.is_empty() {
            return None;
        }
        let key = ArtKey::new(url, tier);
        if let Some(slot) = self.entries.get(&key) {
            match &slot.entry {
                ArtEntry::Loaded { .. } | ArtEntry::Pending => {
                    self.touch_slot(slot);
                    return None;
                }
                ArtEntry::Failed { at, retry_after } if at.elapsed() < *retry_after => {
                    return None;
                }
                ArtEntry::Failed { .. } => {}
            }
        }
        if self.frame_requests >= self.max_requests_per_frame {
            return None;
        }
        Some(key)
    }

    pub fn mark_pending(&mut self, key: ArtKey, stale_frames: &mut Vec<Arc<RenderImage>>) {
        self.frame_requests = self.frame_requests.saturating_add(1);
        let seq = self.next_seq();
        let frame = self.frame_seq;
        let replaced = self.entries.insert(
            key,
            ArtSlot {
                entry: ArtEntry::Pending,
                last_used_seq: Cell::new(seq),
                last_frame: Cell::new(frame),
            },
        );
        if let Some(ArtSlot {
            entry: ArtEntry::Loaded { image, bytes },
            ..
        }) = replaced
        {
            self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
            stale_frames.push(image);
        }
        self.evict_if_needed(stale_frames);
    }

    pub fn receive(
        &mut self,
        key: ArtKey,
        result: ArtFetchResult,
        stale_frames: &mut Vec<Arc<RenderImage>>,
    ) {
        let entry = match result {
            ArtFetchResult::Loaded { image, bytes } => {
                self.loaded_bytes = self.loaded_bytes.saturating_add(bytes);
                ArtEntry::Loaded { image, bytes }
            }
            ArtFetchResult::NotFound => ArtEntry::Failed {
                at: Instant::now(),
                retry_after: ART_NOT_FOUND_RETRY_COOLDOWN,
            },
            ArtFetchResult::Failed => ArtEntry::Failed {
                at: Instant::now(),
                retry_after: ART_RETRY_COOLDOWN,
            },
        };
        let seq = self.next_seq();
        let frame = self.frame_seq;
        let replaced = self.entries.insert(
            key,
            ArtSlot {
                entry,
                last_used_seq: Cell::new(seq),
                last_frame: Cell::new(frame),
            },
        );
        if let Some(ArtSlot {
            entry: ArtEntry::Loaded { image, bytes },
            ..
        }) = replaced
        {
            self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
            stale_frames.push(image);
        }
        self.evict_if_needed(stale_frames);
    }

    pub fn evict_if_needed(&mut self, stale_frames: &mut Vec<Arc<RenderImage>>) {
        let hard_byte_ceiling = self.max_bytes.saturating_mul(2);
        while self.loaded_bytes > self.max_bytes || self.entries.len() > self.max_entries {
            let over_bytes = self.loaded_bytes > self.max_bytes;
            let victim = self.select_eviction_victim(over_bytes, false).or_else(|| {
                if self.loaded_bytes > hard_byte_ceiling {
                    self.select_eviction_victim(true, true)
                } else {
                    None
                }
            });
            let Some(victim_key) = victim else {
                break;
            };
            if let Some(ArtSlot {
                entry: ArtEntry::Loaded { image, bytes },
                ..
            }) = self.entries.remove(&victim_key)
            {
                self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
                stale_frames.push(image);
            }
        }
    }

    fn select_eviction_victim(
        &self,
        prefer_loaded: bool,
        allow_current_frame: bool,
    ) -> Option<ArtKey> {
        let pick = |only_loaded: bool| {
            self.entries
                .iter()
                .filter(|(_, slot)| {
                    if matches!(slot.entry, ArtEntry::Pending) {
                        return false;
                    }
                    if !allow_current_frame && slot.last_frame.get() >= self.frame_seq {
                        return false;
                    }
                    if only_loaded && !matches!(slot.entry, ArtEntry::Loaded { .. }) {
                        return false;
                    }
                    true
                })
                .min_by_key(|(_, slot)| slot.last_used_seq.get())
                .map(|(key, _)| key.clone())
        };
        if prefer_loaded {
            pick(true).or_else(|| pick(false))
        } else {
            pick(false)
        }
    }

    #[cfg(test)]
    pub fn insert_for_test(&mut self, key: ArtKey, entry: ArtEntry) {
        if let ArtEntry::Loaded { bytes, .. } = &entry {
            self.loaded_bytes = self.loaded_bytes.saturating_add(*bytes);
        }
        let seq = self.next_seq();
        let frame = self.frame_seq;
        if let Some(ArtSlot {
            entry: ArtEntry::Loaded { bytes, .. },
            ..
        }) = self.entries.insert(
            key,
            ArtSlot {
                entry,
                last_used_seq: Cell::new(seq),
                last_frame: Cell::new(frame),
            },
        ) {
            self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
        }
    }

    #[cfg(test)]
    pub fn loaded_bytes(&self) -> usize {
        self.loaded_bytes
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub enum ArtFetchResult {
    Loaded {
        image: Arc<RenderImage>,
        bytes: usize,
    },
    NotFound,
    Failed,
}

pub(crate) fn scaled_dimensions(
    src_w: u32,
    src_h: u32,
    max_dims: (u32, u32),
) -> Option<(u32, u32)> {
    let (max_w, max_h) = max_dims;
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return None;
    }
    if src_w <= max_w && src_h <= max_h {
        return None;
    }
    let scale = (f64::from(max_w) / f64::from(src_w)).min(f64::from(max_h) / f64::from(src_h));
    let dst_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, max_w);
    let dst_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, max_h);
    Some((dst_w, dst_h))
}

fn sniff_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    match bytes {
        [255, 216, ..] => Some(ImageFormat::Jpeg),
        [137, 80, 78, 71, ..] => Some(ImageFormat::Png),
        [82, 73, 70, 70, ..] if bytes.get(8..12) == Some(b"WEBP") => Some(ImageFormat::Webp),
        _ => None,
    }
}

struct AxisSpan {
    start: usize,
    end: usize,
    first_w: u32,
    last_w: u32,
    total_w: u32,
}

fn build_axis_spans(src_len: usize, dst_len: usize) -> Vec<AxisSpan> {
    let scale = src_len as f64 / dst_len as f64;
    let mut spans = Vec::with_capacity(dst_len);
    for dst_i in 0..dst_len {
        let src_start_f = dst_i as f64 * scale;
        let src_end_f = ((dst_i + 1) as f64 * scale).min(src_len as f64);
        let start = (src_start_f.floor() as usize).min(src_len - 1);
        let end_exclusive = (src_end_f.ceil() as usize).clamp(start + 1, src_len);
        let end = end_exclusive - 1;
        if start == end {
            spans.push(AxisSpan {
                start,
                end,
                first_w: 256,
                last_w: 256,
                total_w: 256,
            });
        } else {
            let first_frac = ((start + 1) as f64 - src_start_f).clamp(0.0, 1.0);
            let last_frac = (src_end_f - end as f64).clamp(0.0, 1.0);
            let first_w = (first_frac * 256.0).round() as u32;
            let last_w = (last_frac * 256.0).round() as u32;
            let mid_count = (end - start).saturating_sub(1) as u32;
            let total_w = first_w + mid_count * 256 + last_w;
            spans.push(AxisSpan {
                start,
                end,
                first_w,
                last_w,
                total_w: total_w.max(1),
            });
        }
    }
    spans
}

pub(crate) fn downscale_bgra_area(
    src_bgra: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Option<Vec<u8>> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return None;
    }
    let src_w_usize = src_w as usize;
    let src_h_usize = src_h as usize;
    let dst_w_usize = dst_w as usize;
    let dst_h_usize = dst_h as usize;
    let expected_src = src_w_usize.checked_mul(src_h_usize)?.checked_mul(4)?;
    if src_bgra.len() < expected_src {
        return None;
    }
    let out_len = dst_w_usize.checked_mul(dst_h_usize)?.checked_mul(4)?;
    let src_pixels = src_bgra[..expected_src].as_chunks::<4>().0;
    let x_spans = build_axis_spans(src_w_usize, dst_w_usize);
    let y_spans = build_axis_spans(src_h_usize, dst_h_usize);

    let mut out = vec![0u8; out_len];
    let dst_pixels = out.as_chunks_mut::<4>().0;
    let mut row_accum: Vec<[u64; 4]> = vec![[0; 4]; dst_w_usize];

    for (dy, y_span) in y_spans.iter().enumerate() {
        row_accum.fill([0; 4]);
        for sy in y_span.start..=y_span.end {
            let wy = if y_span.start == y_span.end {
                256u64
            } else if sy == y_span.start {
                u64::from(y_span.first_w)
            } else if sy == y_span.end {
                u64::from(y_span.last_w)
            } else {
                256u64
            };
            if wy == 0 {
                continue;
            }
            let src_row = &src_pixels[sy * src_w_usize..(sy + 1) * src_w_usize];
            for (dx, x_span) in x_spans.iter().enumerate() {
                let mut sum_b = 0u64;
                let mut sum_g = 0u64;
                let mut sum_r = 0u64;
                let mut sum_a = 0u64;
                if x_span.start == x_span.end {
                    let p = src_row[x_span.start];
                    sum_b = u64::from(p[0]) * 256;
                    sum_g = u64::from(p[1]) * 256;
                    sum_r = u64::from(p[2]) * 256;
                    sum_a = u64::from(p[3]) * 256;
                } else {
                    if x_span.first_w > 0 {
                        let p = src_row[x_span.start];
                        let w = u64::from(x_span.first_w);
                        sum_b += u64::from(p[0]) * w;
                        sum_g += u64::from(p[1]) * w;
                        sum_r += u64::from(p[2]) * w;
                        sum_a += u64::from(p[3]) * w;
                    }
                    for p in &src_row[x_span.start + 1..x_span.end] {
                        sum_b += u64::from(p[0]) << 8;
                        sum_g += u64::from(p[1]) << 8;
                        sum_r += u64::from(p[2]) << 8;
                        sum_a += u64::from(p[3]) << 8;
                    }
                    if x_span.last_w > 0 {
                        let p = src_row[x_span.end];
                        let w = u64::from(x_span.last_w);
                        sum_b += u64::from(p[0]) * w;
                        sum_g += u64::from(p[1]) * w;
                        sum_r += u64::from(p[2]) * w;
                        sum_a += u64::from(p[3]) * w;
                    }
                }
                let acc = &mut row_accum[dx];
                acc[0] += sum_b * wy;
                acc[1] += sum_g * wy;
                acc[2] += sum_r * wy;
                acc[3] += sum_a * wy;
            }
        }
        let dst_row = &mut dst_pixels[dy * dst_w_usize..(dy + 1) * dst_w_usize];
        let y_total = u64::from(y_span.total_w);
        for (dx, dst) in dst_row.iter_mut().enumerate() {
            let denom = u64::from(x_spans[dx].total_w) * y_total;
            let half = denom / 2;
            let acc = row_accum[dx];
            *dst = [
                ((acc[0] + half) / denom).min(255) as u8,
                ((acc[1] + half) / denom).min(255) as u8,
                ((acc[2] + half) / denom).min(255) as u8,
                ((acc[3] + half) / denom).min(255) as u8,
            ];
        }
    }
    Some(out)
}

pub(crate) fn downscale_render_image(
    decoded: Arc<RenderImage>,
    tier: ArtTier,
) -> Option<(Arc<RenderImage>, usize, bool)> {
    let size = decoded.size(0);
    let src_w = u32::try_from(size.width.0).ok()?;
    let src_h = u32::try_from(size.height.0).ok()?;
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let Some((dst_w, dst_h)) = scaled_dimensions(src_w, src_h, tier.max_dimensions()) else {
        let bytes = (src_w as usize)
            .checked_mul(src_h as usize)?
            .checked_mul(4)?;
        return Some((decoded, bytes, false));
    };
    let src_bgra = decoded.as_bytes(0)?;
    let resized_bytes = downscale_bgra_area(src_bgra, src_w, src_h, dst_w, dst_h)?;
    let out_bytes = resized_bytes.len();
    let resized = RgbaImage::from_raw(dst_w, dst_h, resized_bytes)?;
    let out = Arc::new(RenderImage::new([image::Frame::new(resized)]));
    Some((out, out_bytes, true))
}

pub(crate) fn encode_render_image_as_png(image: &RenderImage) -> Option<Vec<u8>> {
    let size = image.size(0);
    let w = u32::try_from(size.width.0).ok()?;
    let h = u32::try_from(size.height.0).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let bgra = image.as_bytes(0)?;
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if bgra.len() < expected {
        return None;
    }
    let mut rgba = Vec::with_capacity(expected);
    for px in bgra[..expected].as_chunks::<4>().0 {
        rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    let mut out = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, PngFilterType::Sub);
    encoder
        .write_image(&rgba, w, h, ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

fn decode_image_bytes(
    bytes: Vec<u8>,
    tier: ArtTier,
    svg_renderer: &SvgRenderer,
) -> Option<(Arc<RenderImage>, usize, bool, Image)> {
    let format = sniff_image_format(&bytes)?;
    let raw = Image::from_bytes(format, bytes);
    let decoded = raw.to_image_data(svg_renderer.clone()).ok()?;
    let (image, pixel_bytes, was_resized) = downscale_render_image(decoded, tier)?;
    Some((image, pixel_bytes, was_resized, raw))
}

pub(crate) fn metahub_stale_404_retry_url(
    src: &str,
    status: reqwest::StatusCode,
    cf_cache_status: Option<&str>,
    age_secs: Option<u64>,
    now_unix_secs: u64,
) -> Option<String> {
    if status != reqwest::StatusCode::NOT_FOUND {
        return None;
    }
    if !cf_cache_status.is_some_and(|v| v.trim().eq_ignore_ascii_case("HIT")) {
        return None;
    }
    if !age_secs.is_some_and(|age| age >= METAHUB_STALE_404_MIN_AGE_SECS) {
        return None;
    }
    let parsed = url::Url::parse(src).ok()?;
    if parsed.scheme() != "https" || parsed.query().is_some() {
        return None;
    }
    if !matches!(
        parsed.host_str(),
        Some("episodes.metahub.space" | "images.metahub.space")
    ) {
        return None;
    }
    Some(format!(
        "{src}?r={}",
        now_unix_secs / METAHUB_CACHE_BUST_BUCKET_SECS
    ))
}

enum FetchBytesResult {
    Bytes { bytes: Vec<u8>, from_disk: bool },
    NotFound,
    Failed,
}

struct DecodeJob {
    key: ArtKey,
    bytes: Vec<u8>,
    from_disk: bool,
}

fn fetch_network_bytes(
    shared_client: &std::sync::OnceLock<Option<reqwest::blocking::Client>>,
    src: &str,
) -> FetchBytesResult {
    let Some(client) =
        shared_client.get_or_init(|| crate::http::external(Duration::from_secs(14)).ok())
    else {
        return FetchBytesResult::Failed;
    };

    let Ok(mut response) = client.get(src).send() else {
        return FetchBytesResult::Failed;
    };
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        let cf_cache_status = response
            .headers()
            .get("cf-cache-status")
            .and_then(|v| v.to_str().ok());
        let age_secs = response
            .headers()
            .get(reqwest::header::AGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let now_unix_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Some(retry_url) = metahub_stale_404_retry_url(
            src,
            response.status(),
            cf_cache_status,
            age_secs,
            now_unix_secs,
        ) {
            let Ok(retry_response) = client.get(&retry_url).send() else {
                return FetchBytesResult::Failed;
            };
            response = retry_response;
        }
    }
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return FetchBytesResult::NotFound;
    }
    if !response.status().is_success() {
        return FetchBytesResult::Failed;
    }
    match crate::http::read_bounded_bytes(response, 8_000_000) {
        Ok(bytes) => FetchBytesResult::Bytes {
            bytes,
            from_disk: false,
        },
        Err(_) => FetchBytesResult::Failed,
    }
}

fn finish_decode_job(
    job: DecodeJob,
    shared_client: &std::sync::OnceLock<Option<reqwest::blocking::Client>>,
    svg_renderer: &SvgRenderer,
    disk_cache: &ArtDiskCache,
) -> ArtFetchResult {
    let tier = job.key.tier;
    let tier_tag = tier.cache_tag();
    let src = job.key.url.as_str();

    if let Some((image, pixel_bytes, was_resized, raw)) =
        decode_image_bytes(job.bytes, tier, svg_renderer)
    {
        if !job.from_disk || was_resized {
            if was_resized {
                if let Some(png_bytes) = encode_render_image_as_png(&image) {
                    disk_cache.write(tier_tag, src, &png_bytes);
                }
            } else {
                disk_cache.write(tier_tag, src, raw.bytes());
            }
        }
        return ArtFetchResult::Loaded {
            image,
            bytes: pixel_bytes,
        };
    }

    if !job.from_disk {
        return ArtFetchResult::Failed;
    }

    disk_cache.remove(tier_tag, src);
    match fetch_network_bytes(shared_client, src) {
        FetchBytesResult::Bytes { bytes, .. } => {
            let Some((image, pixel_bytes, was_resized, raw)) =
                decode_image_bytes(bytes, tier, svg_renderer)
            else {
                return ArtFetchResult::Failed;
            };
            if was_resized {
                if let Some(png_bytes) = encode_render_image_as_png(&image) {
                    disk_cache.write(tier_tag, src, &png_bytes);
                }
            } else {
                disk_cache.write(tier_tag, src, raw.bytes());
            }
            ArtFetchResult::Loaded {
                image,
                bytes: pixel_bytes,
            }
        }
        FetchBytesResult::NotFound => ArtFetchResult::NotFound,
        FetchBytesResult::Failed => ArtFetchResult::Failed,
    }
}

pub(super) fn spawn_art_workers(
    requests: Receiver<ArtKey>,
    tx: Sender<Message>,
    art_svg_renderer: SvgRenderer,
) {
    let shared_art_client: Arc<std::sync::OnceLock<Option<reqwest::blocking::Client>>> =
        Arc::new(std::sync::OnceLock::new());
    let disk_cache = Arc::new(ArtDiskCache::default_cache());
    let (decode_tx, decode_rx) = async_channel::bounded::<DecodeJob>(16);

    for _ in 0..ART_DECODE_WORKERS {
        let decode_rx = decode_rx.clone();
        let sender = tx.clone();
        let shared_client = Arc::clone(&shared_art_client);
        let svg_renderer = art_svg_renderer.clone();
        let disk_cache = Arc::clone(&disk_cache);
        thread::spawn(move || {
            while let Ok(job) = decode_rx.recv_blocking() {
                let key = job.key.clone();
                let result = finish_decode_job(job, &shared_client, &svg_renderer, &disk_cache);
                if sender.send_blocking(Message::Art(key, result)).is_err() {
                    break;
                }
            }
        });
    }

    for _ in 0..ART_FETCH_WORKERS {
        let requests = requests.clone();
        let decode_tx = decode_tx.clone();
        let sender = tx.clone();
        let shared_client = Arc::clone(&shared_art_client);
        let disk_cache = Arc::clone(&disk_cache);
        thread::spawn(move || {
            while let Ok(key) = requests.recv_blocking() {
                let tier_tag = key.tier.cache_tag();
                let fetched = match disk_cache.read(tier_tag, &key.url) {
                    Some(bytes) => FetchBytesResult::Bytes {
                        bytes,
                        from_disk: true,
                    },
                    None => fetch_network_bytes(&shared_client, &key.url),
                };
                match fetched {
                    FetchBytesResult::Bytes { bytes, from_disk } => {
                        if decode_tx
                            .send_blocking(DecodeJob {
                                key,
                                bytes,
                                from_disk,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    FetchBytesResult::NotFound => {
                        if sender
                            .send_blocking(Message::Art(key, ArtFetchResult::NotFound))
                            .is_err()
                        {
                            break;
                        }
                    }
                    FetchBytesResult::Failed => {
                        if sender
                            .send_blocking(Message::Art(key, ArtFetchResult::Failed))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
    }
}

impl Session {
    pub(super) fn clear_frame(&mut self) {
        self.video_rx = None;
        self.video_viewport = None;
        if let Some(old) = self.frame.take() {
            self.stale_frames.push(old);
        }
    }

    pub(crate) fn queue_stale_image(&mut self, image: Arc<RenderImage>) {
        self.stale_frames.push(image);
    }

    pub fn flush_stale_frames(&mut self, cx: &mut Context<Self>) {
        for old in self.stale_frames.drain(..) {
            cx.drop_image(old, None);
        }
    }

    pub fn begin_art_frame(&mut self) {
        self.art.begin_frame();
    }

    pub(super) fn receive_art(&mut self, key: ArtKey, result: ArtFetchResult) {
        self.art.receive(key, result, &mut self.stale_frames);
    }

    pub fn loaded_art(&self, url: &str, tier: ArtTier) -> Option<&Arc<RenderImage>> {
        self.art.loaded(url, tier)
    }

    pub fn next_art_to_request<'a>(
        &self,
        candidates: &[Option<&'a String>],
        tier: ArtTier,
    ) -> Option<&'a str> {
        self.art.next_url_in_chain(candidates, tier)
    }

    pub fn request_art_chain(&mut self, candidates: &[Option<&String>], tier: ArtTier) {
        if let Some(url) = self
            .next_art_to_request(candidates, tier)
            .map(str::to_owned)
        {
            self.request_art(&url, tier);
        }
    }

    pub fn loaded_art_chain(
        &self,
        candidates: &[Option<&String>],
        tier: ArtTier,
    ) -> Option<&Arc<RenderImage>> {
        let url = self.art.loaded_url_in_chain(candidates, tier)?;
        self.loaded_art(url, tier)
    }

    pub fn request_art(&mut self, url: &str, tier: ArtTier) {
        let Some(key) = self.art.prepare_request(url, tier) else {
            return;
        };
        if self.art_tx.try_send(key.clone()).is_ok() {
            self.art.mark_pending(key, &mut self.stale_frames);
        }
    }
}
