use super::{Message, Session};
use async_channel::Sender;
use gpui::{Context, Image, ImageFormat, RenderImage, SvgRenderer};
use image::{
    ExtendedColorType, ImageBuffer, ImageEncoder, Rgba,
    codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder},
    imageops::{self, FilterType},
};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) const ART_CACHE_MAX_BYTES: usize = 96 * 1024 * 1024;
pub(super) const ART_CACHE_MAX_ENTRIES: usize = 600;
pub(super) const ART_DISK_CACHE_MAX_BYTES: u64 = 192 * 1024 * 1024;
pub(super) const ART_DISK_CACHE_TRIM_TARGET_BYTES: u64 = 152 * 1024 * 1024;
const ART_DISK_PRUNE_INTERVAL: usize = 32;
const ART_DISK_TMP_MAX_AGE: Duration = Duration::from_secs(5 * 60);
const ART_WORKER_COUNT: usize = 10;
const ART_DECODE_WORKER_COUNT: usize = 2;
const ART_QUEUE_CAPACITY: usize = 256;
const ART_HOST_INITIAL_CAP: usize = 4;
const ART_HOST_PROVEN_CAP: usize = 9;
const ART_HOST_DEGRADED_CAP: usize = 2;
const ART_HOST_CONTENDED_CAP: usize = 5;
const ART_HTTP_TIMEOUT: Duration = Duration::from_secs(6);
const ART_MAX_RESPONSE_BYTES: u64 = 12_000_000;
pub(super) const ART_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
pub(super) const ART_NOT_FOUND_RETRY_COOLDOWN: Duration = Duration::from_secs(10 * 60);
pub(super) const METAHUB_STALE_404_MIN_AGE_SECS: u64 = 1800;
pub(super) const METAHUB_CACHE_BUST_BUCKET_SECS: u64 = 6 * 3600;

static DISK_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArtBucket {
    Poster,
    LandscapeThumb,
    Hero,
}

impl ArtBucket {
    pub const fn max_dimensions(self) -> (u32, u32) {
        match self {
            Self::Poster => (360, 540),
            Self::LandscapeThumb => (520, 340),
            Self::Hero => (1920, 1080),
        }
    }

    pub const fn cache_tag(self) -> &'static str {
        match self {
            Self::Poster => "poster",
            Self::LandscapeThumb => "thumb",
            Self::Hero => "hero",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ArtKey {
    pub url: String,
    pub bucket: ArtBucket,
}

impl ArtKey {
    pub fn new(url: impl Into<String>, bucket: ArtBucket) -> Self {
        Self {
            url: url.into(),
            bucket,
        }
    }
}

pub enum ArtEntry {
    Pending {
        generation: u64,
        last_used: Cell<u64>,
    },
    Loaded {
        image: Arc<RenderImage>,
        bytes: usize,
        last_used: Cell<u64>,
    },
    Failed {
        at: Instant,
        retry_after: Duration,
        last_used: Cell<u64>,
    },
}

impl ArtEntry {
    fn last_used(&self) -> u64 {
        match self {
            Self::Pending { last_used, .. }
            | Self::Loaded { last_used, .. }
            | Self::Failed { last_used, .. } => last_used.get(),
        }
    }

    fn touch(&self, tick: u64) {
        match self {
            Self::Pending { last_used, .. }
            | Self::Loaded { last_used, .. }
            | Self::Failed { last_used, .. } => last_used.set(tick),
        }
    }
}

pub enum ArtFetchResult {
    Loaded(Arc<RenderImage>),
    NotFound,
    Failed,
}

pub fn fit_dimensions(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (src_w, src_h);
    }
    if src_w <= max_w && src_h <= max_h {
        return (src_w, src_h);
    }
    let scale = (f64::from(max_w) / f64::from(src_w)).min(f64::from(max_h) / f64::from(src_h));
    let dst_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, max_w);
    let dst_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, max_h);
    (dst_w, dst_h)
}

pub fn render_image_bytes(image: &RenderImage) -> usize {
    let frames = image.frame_count().max(1);
    let size = image.size(0);
    let w = i32::from(size.width).max(0) as usize;
    let h = i32::from(size.height).max(0) as usize;
    w.saturating_mul(h)
        .saturating_mul(4)
        .saturating_mul(frames)
}

pub fn detect_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    match bytes {
        [255, 216, ..] => Some(ImageFormat::Jpeg),
        [137, 80, 78, 71, ..] => Some(ImageFormat::Png),
        [82, 73, 70, 70, ..] if bytes.get(8..12) == Some(b"WEBP") => Some(ImageFormat::Webp),
        _ => None,
    }
}

fn downscale_render_image(
    raw: Arc<RenderImage>,
    bucket: ArtBucket,
) -> Option<(Arc<RenderImage>, bool)> {
    let size = raw.size(0);
    let src_w = u32::try_from(i32::from(size.width)).ok()?;
    let src_h = u32::try_from(i32::from(size.height)).ok()?;
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let (max_w, max_h) = bucket.max_dimensions();
    let (dst_w, dst_h) = fit_dimensions(src_w, src_h, max_w, max_h);
    if dst_w == src_w && dst_h == src_h {
        return Some((raw, false));
    }

    let frame_count = raw.frame_count().max(1);
    let mut frames = Vec::with_capacity(frame_count);
    for frame_idx in 0..frame_count {
        let frame_size = raw.size(frame_idx);
        let fw = u32::try_from(i32::from(frame_size.width)).ok()?;
        let fh = u32::try_from(i32::from(frame_size.height)).ok()?;
        let (target_w, target_h) = fit_dimensions(fw, fh, max_w, max_h);
        let bytes = raw.as_bytes(frame_idx)?;
        let expected_len = (fw as usize).checked_mul(fh as usize)?.checked_mul(4)?;
        if bytes.len() < expected_len {
            return None;
        }
        let view = ImageBuffer::<Rgba<u8>, &[u8]>::from_raw(fw, fh, &bytes[..expected_len])?;
        let resized = imageops::resize(&view, target_w, target_h, FilterType::Triangle);
        let frame = if frame_count == 1 {
            image::Frame::new(resized)
        } else {
            image::Frame::from_parts(resized, 0, 0, raw.delay(frame_idx))
        };
        frames.push(frame);
    }
    Some((Arc::new(RenderImage::new(frames)), true))
}

fn encode_render_image_png(image: &RenderImage) -> Option<Vec<u8>> {
    if image.frame_count() != 1 {
        return None;
    }
    let size = image.size(0);
    let width = u32::try_from(i32::from(size.width)).ok()?;
    let height = u32::try_from(i32::from(size.height)).ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let bgra = image.as_bytes(0)?;
    let expected_len = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if bgra.len() < expected_len {
        return None;
    }
    let mut rgba = bgra[..expected_len].to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mut encoded = Vec::with_capacity(expected_len / 4);
    let encoder =
        PngEncoder::new_with_quality(&mut encoded, CompressionType::Fast, PngFilterType::Sub);
    encoder
        .write_image(&rgba, width, height, ExtendedColorType::Rgba8)
        .ok()?;
    Some(encoded)
}

pub(crate) fn decode_and_downscale_bytes(
    bytes: Vec<u8>,
    bucket: ArtBucket,
    svg_renderer: &SvgRenderer,
) -> Option<(Arc<RenderImage>, Option<Vec<u8>>)> {
    let format = detect_image_format(&bytes)?;
    let raw = Image::from_bytes(format, bytes.clone())
        .to_image_data(svg_renderer.clone())
        .ok()?;
    let (img, resized) = downscale_render_image(raw, bucket)?;
    let disk_bytes = if resized {
        encode_render_image_png(&img).or(Some(bytes))
    } else {
        Some(bytes)
    };
    Some((img, disk_bytes))
}

pub(crate) fn default_art_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("lumenfin")
        .join("art")
}

pub struct ArtDiskCache {
    dir: PathBuf,
    max_bytes: u64,
    trim_target_bytes: u64,
    writes_since_prune: AtomicUsize,
    prune_lock: Mutex<()>,
}

impl ArtDiskCache {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        let trim_target_bytes = if max_bytes == ART_DISK_CACHE_MAX_BYTES {
            ART_DISK_CACHE_TRIM_TARGET_BYTES
        } else {
            max_bytes.saturating_mul(4) / 5
        };
        Self {
            dir,
            max_bytes,
            trim_target_bytes,
            writes_since_prune: AtomicUsize::new(0),
            prune_lock: Mutex::new(()),
        }
    }

    pub fn default_cache() -> Self {
        Self::new(default_art_cache_dir(), ART_DISK_CACHE_MAX_BYTES)
    }

    pub fn key_path(&self, key: &ArtKey) -> PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(b"v1:");
        hasher.update(key.bucket.cache_tag().as_bytes());
        hasher.update(b":");
        hasher.update(key.url.as_bytes());
        let digest = hex::encode(hasher.finalize());
        self.dir.join(format!("{digest}.img"))
    }

    pub fn load_decoded(
        &self,
        key: &ArtKey,
        svg_renderer: &SvgRenderer,
    ) -> Option<Arc<RenderImage>> {
        let path = self.key_path(key);
        let bytes = fs::read(&path).ok()?;
        let Some(format) = detect_image_format(&bytes) else {
            let _ = fs::remove_file(&path);
            return None;
        };
        let Ok(raw) = Image::from_bytes(format, bytes).to_image_data(svg_renderer.clone()) else {
            let _ = fs::remove_file(&path);
            return None;
        };
        let Some((img, _)) = downscale_render_image(raw, key.bucket) else {
            let _ = fs::remove_file(&path);
            return None;
        };
        touch_file_mtime(&path);
        Some(img)
    }

    pub fn store_bytes(&self, key: &ArtKey, bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes.len() as u64 > self.max_bytes {
            return false;
        }
        if fs::create_dir_all(&self.dir).is_err() {
            return false;
        }
        let final_path = self.key_path(key);
        let seq = DISK_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(".tmp-{}-{seq}", std::process::id());
        let tmp_path = self.dir.join(tmp_name);
        let wrote = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(bytes)?;
            file.flush()?;
            fs::rename(&tmp_path, &final_path)?;
            Ok(())
        })();
        if wrote.is_err() {
            let _ = fs::remove_file(&tmp_path);
            return false;
        }
        let writes = self.writes_since_prune.fetch_add(1, Ordering::Relaxed) + 1;
        if writes.is_multiple_of(ART_DISK_PRUNE_INTERVAL) {
            self.prune_if_needed();
        }
        true
    }

    pub fn prune_if_needed(&self) {
        let Ok(_guard) = self.prune_lock.try_lock() else {
            return;
        };
        let Ok(read_dir) = fs::read_dir(&self.dir) else {
            return;
        };
        let now = SystemTime::now();
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in read_dir.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if name_str.starts_with(".tmp-") {
                if now
                    .duration_since(modified)
                    .is_ok_and(|age| age > ART_DISK_TMP_MAX_AGE)
                {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            if !name_str.ends_with(".img") {
                continue;
            }
            let len = meta.len();
            total_bytes = total_bytes.saturating_add(len);
            files.push((path, len, modified));
        }

        if total_bytes <= self.max_bytes {
            return;
        }
        files.sort_by_key(|(_, _, modified)| *modified);
        for (path, len, _) in files {
            if total_bytes <= self.trim_target_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
            }
        }
    }
}

fn touch_file_mtime(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

pub struct ArtCache {
    entries: HashMap<ArtKey, ArtEntry>,
    loaded_bytes: usize,
    max_bytes: usize,
    max_entries: usize,
    tick: Cell<u64>,
}

impl ArtCache {
    pub fn new(max_bytes: usize, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            loaded_bytes: 0,
            max_bytes,
            max_entries,
            tick: Cell::new(0),
        }
    }

    pub fn with_default_budget() -> Self {
        Self::new(ART_CACHE_MAX_BYTES, ART_CACHE_MAX_ENTRIES)
    }

    fn next_tick(&self) -> u64 {
        let next = self.tick.get().wrapping_add(1);
        self.tick.set(next);
        next
    }

    pub fn loaded_bytes(&self) -> usize {
        self.loaded_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get_loaded(&self, url: &str, bucket: ArtBucket) -> Option<&Arc<RenderImage>> {
        let key = ArtKey::new(url, bucket);
        match self.entries.get(&key) {
            Some(entry @ ArtEntry::Loaded { image, .. }) => {
                entry.touch(self.next_tick());
                Some(image)
            }
            _ => None,
        }
    }

    pub fn needs_fetch(&self, url: &str, bucket: ArtBucket, current_generation: u64) -> bool {
        if url.is_empty() {
            return false;
        }
        let key = ArtKey::new(url, bucket);
        match self.entries.get(&key) {
            Some(entry @ ArtEntry::Loaded { .. }) => {
                entry.touch(self.next_tick());
                false
            }
            Some(entry @ ArtEntry::Pending { generation, .. })
                if *generation == current_generation =>
            {
                entry.touch(self.next_tick());
                false
            }
            Some(ArtEntry::Pending { .. }) => true,
            Some(ArtEntry::Failed { at, retry_after, .. }) => at.elapsed() >= *retry_after,
            None => true,
        }
    }

    pub fn mark_pending(
        &mut self,
        key: ArtKey,
        generation: u64,
        stale: &mut Vec<Arc<RenderImage>>,
    ) {
        let tick = self.next_tick();
        if let Some(old) = self.entries.insert(
            key,
            ArtEntry::Pending {
                generation,
                last_used: Cell::new(tick),
            },
        ) && let ArtEntry::Loaded { image, bytes, .. } = old
        {
            self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
            stale.push(image);
        }
        self.evict_excess_entries(None, stale);
    }

    pub fn insert_result(
        &mut self,
        key: ArtKey,
        result: ArtFetchResult,
        stale: &mut Vec<Arc<RenderImage>>,
    ) {
        let tick = self.next_tick();
        let entry = match result {
            ArtFetchResult::Loaded(image) => {
                let bytes = render_image_bytes(&image);
                self.loaded_bytes = self.loaded_bytes.saturating_add(bytes);
                ArtEntry::Loaded {
                    image,
                    bytes,
                    last_used: Cell::new(tick),
                }
            }
            ArtFetchResult::NotFound => ArtEntry::Failed {
                at: Instant::now(),
                retry_after: ART_NOT_FOUND_RETRY_COOLDOWN,
                last_used: Cell::new(tick),
            },
            ArtFetchResult::Failed => ArtEntry::Failed {
                at: Instant::now(),
                retry_after: ART_RETRY_COOLDOWN,
                last_used: Cell::new(tick),
            },
        };
        if let Some(ArtEntry::Loaded { image, bytes, .. }) = self.entries.insert(key.clone(), entry)
        {
            self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
            stale.push(image);
        }
        self.evict_to_budget(Some(&key), stale);
    }

    pub fn remove_stale_pending(&mut self, current_generation: u64) {
        self.entries.retain(|_, entry| {
            !matches!(entry, ArtEntry::Pending { generation, .. } if *generation != current_generation)
        });
    }

    pub fn clear(&mut self, stale: &mut Vec<Arc<RenderImage>>) {
        for (_, entry) in self.entries.drain() {
            if let ArtEntry::Loaded { image, .. } = entry {
                stale.push(image);
            }
        }
        self.loaded_bytes = 0;
    }

    fn evict_to_budget(&mut self, protected: Option<&ArtKey>, stale: &mut Vec<Arc<RenderImage>>) {
        while self.loaded_bytes > self.max_bytes {
            let victim = self
                .entries
                .iter()
                .filter(|(k, entry)| {
                    matches!(entry, ArtEntry::Loaded { .. }) && Some(*k) != protected
                })
                .min_by_key(|(_, entry)| entry.last_used())
                .map(|(k, _)| k.clone());
            let Some(victim_key) = victim else {
                break;
            };
            if let Some(ArtEntry::Loaded { image, bytes, .. }) = self.entries.remove(&victim_key) {
                self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
                stale.push(image);
            }
        }
        self.evict_excess_entries(protected, stale);
    }

    fn evict_excess_entries(
        &mut self,
        protected: Option<&ArtKey>,
        stale: &mut Vec<Arc<RenderImage>>,
    ) {
        while self.entries.len() > self.max_entries {
            let victim = self
                .entries
                .iter()
                .filter(|(k, _)| Some(*k) != protected)
                .min_by_key(|(_, entry)| entry.last_used())
                .map(|(k, _)| k.clone());
            let Some(victim_key) = victim else {
                break;
            };
            if let Some(ArtEntry::Loaded { image, bytes, .. }) = self.entries.remove(&victim_key) {
                self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
                stale.push(image);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn insert_entry_for_test(&mut self, key: ArtKey, entry: ArtEntry) {
        if let ArtEntry::Loaded { bytes, .. } = &entry {
            self.loaded_bytes = self.loaded_bytes.saturating_add(*bytes);
        }
        if let Some(ArtEntry::Loaded { bytes, .. }) = self.entries.insert(key, entry) {
            self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
        }
    }

    #[cfg(test)]
    pub(crate) fn remove_for_test(&mut self, key: &ArtKey) {
        if let Some(ArtEntry::Loaded { bytes, .. }) = self.entries.remove(key) {
            self.loaded_bytes = self.loaded_bytes.saturating_sub(bytes);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ArtRequest {
    pub key: ArtKey,
    pub host: String,
    pub generation: u64,
    pub persistent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostHealth {
    Unknown,
    Proven,
    Degraded,
}

struct ArtQueueState {
    pending: VecDeque<ArtRequest>,
    queued_keys: HashSet<ArtKey>,
    in_flight_by_host: HashMap<String, usize>,
    host_health: HashMap<String, HostHealth>,
    current_generation: u64,
    closed: bool,
}

pub struct ArtQueue {
    state: Mutex<ArtQueueState>,
    condvar: Condvar,
    capacity: usize,
}

pub(crate) fn art_host_key(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(parsed) => {
            let host = parsed.host_str().unwrap_or("unknown");
            match parsed.port_or_known_default() {
                Some(port) => format!("{host}:{port}"),
                None => host.to_owned(),
            }
        }
        Err(_) => "unknown".to_owned(),
    }
}

impl ArtQueue {
    pub fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(ArtQueueState {
                pending: VecDeque::new(),
                queued_keys: HashSet::new(),
                in_flight_by_host: HashMap::new(),
                host_health: HashMap::new(),
                current_generation: 0,
                closed: false,
            }),
            condvar: Condvar::new(),
            capacity,
        })
    }

    pub fn enqueue(&self, key: ArtKey, generation: u64) -> bool {
        self.enqueue_request(key, generation, false)
    }

    pub fn enqueue_prefetch(&self, key: ArtKey, generation: u64) -> bool {
        self.enqueue_request(key, generation, true)
    }

    fn enqueue_request(&self, key: ArtKey, generation: u64, persistent: bool) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        if state.closed || generation != state.current_generation {
            return false;
        }
        if state.queued_keys.contains(&key) {
            if !persistent
                && let Some(pos) = state.pending.iter().position(|r| r.key == key)
                && let Some(mut request) = state.pending.remove(pos)
            {
                request.generation = generation;
                request.persistent = false;
                state.pending.push_front(request);
            }
            return true;
        }
        let limit = if persistent {
            self.capacity - self.capacity / 4
        } else {
            self.capacity
        };
        if state.pending.len() >= limit {
            return false;
        }
        let host = art_host_key(&key.url);
        state.queued_keys.insert(key.clone());
        let request = ArtRequest {
            key,
            host,
            generation,
            persistent,
        };
        if persistent {
            state.pending.push_back(request);
        } else {
            let pos = state
                .pending
                .iter()
                .position(|r| r.persistent)
                .unwrap_or(state.pending.len());
            state.pending.insert(pos, request);
        }
        self.condvar.notify_one();
        true
    }

    pub fn set_generation(&self, generation: u64) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if generation == state.current_generation {
            return;
        }
        state.current_generation = generation;
        state
            .pending
            .retain(|req| req.persistent || req.generation == generation);
        state.queued_keys = state.pending.iter().map(|req| req.key.clone()).collect();
        self.condvar.notify_all();
    }

    pub fn current_generation(&self) -> u64 {
        self.state
            .lock()
            .map(|state| state.current_generation)
            .unwrap_or(0)
    }

    pub fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            state.pending.clear();
            state.queued_keys.clear();
            self.condvar.notify_all();
        }
    }

    fn effective_host_cap(state: &ArtQueueState, host: &str) -> usize {
        let base = match state
            .host_health
            .get(host)
            .copied()
            .unwrap_or(HostHealth::Unknown)
        {
            HostHealth::Unknown => ART_HOST_INITIAL_CAP,
            HostHealth::Proven => ART_HOST_PROVEN_CAP,
            HostHealth::Degraded => ART_HOST_DEGRADED_CAP,
        };
        let other_host_waiting = state.pending.iter().any(|req| req.host != host);
        if other_host_waiting {
            base.min(ART_HOST_CONTENDED_CAP)
        } else {
            base
        }
    }

    fn try_pop_locked(state: &mut ArtQueueState) -> Option<ArtRequest> {
        let pos = state.pending.iter().position(|req| {
            let active = state
                .in_flight_by_host
                .get(&req.host)
                .copied()
                .unwrap_or(0);
            let cap = Self::effective_host_cap(state, &req.host);
            active < cap
        })?;
        let req = state.pending.remove(pos)?;
        state.queued_keys.remove(&req.key);
        *state.in_flight_by_host.entry(req.host.clone()).or_insert(0) += 1;
        Some(req)
    }

    pub(crate) fn pop_blocking(&self) -> Option<ArtRequest> {
        let mut state = self.state.lock().ok()?;
        loop {
            if state.closed {
                return None;
            }
            if let Some(req) = Self::try_pop_locked(&mut state) {
                return Some(req);
            }
            state = self.condvar.wait(state).ok()?;
        }
    }

    #[cfg(test)]
    pub(crate) fn try_pop_now(&self) -> Option<ArtRequest> {
        let mut state = self.state.lock().ok()?;
        Self::try_pop_locked(&mut state)
    }

    pub(crate) fn cancel_in_flight(&self, host: &str) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if let Some(count) = state.in_flight_by_host.get_mut(host) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                state.in_flight_by_host.remove(host);
            }
        }
        self.condvar.notify_all();
    }

    pub(crate) fn finish_request(&self, host: &str, healthy: bool) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if let Some(count) = state.in_flight_by_host.get_mut(host) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                state.in_flight_by_host.remove(host);
            }
        }
        state.host_health.insert(
            host.to_owned(),
            if healthy {
                HostHealth::Proven
            } else {
                HostHealth::Degraded
            },
        );
        self.condvar.notify_all();
    }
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

pub(crate) fn next_art_url_in_chain<'a>(
    art: &ArtCache,
    candidates: &[Option<&'a String>],
    bucket: ArtBucket,
    current_generation: u64,
) -> Option<&'a str> {
    let mut seen: Vec<&'a str> = Vec::with_capacity(candidates.len());
    for candidate in candidates.iter().flatten() {
        let url = candidate.as_str();
        if url.is_empty() || seen.contains(&url) {
            continue;
        }
        seen.push(url);
        let key = ArtKey::new(url, bucket);
        match art.entries.get(&key) {
            Some(entry @ ArtEntry::Loaded { .. }) => {
                entry.touch(art.next_tick());
                return None;
            }
            Some(entry @ ArtEntry::Pending { generation, .. })
                if *generation == current_generation =>
            {
                entry.touch(art.next_tick());
                return None;
            }
            Some(ArtEntry::Failed { at, retry_after, .. }) if at.elapsed() < *retry_after => {
                continue;
            }
            Some(ArtEntry::Pending { .. } | ArtEntry::Failed { .. }) | None => return Some(url),
        }
    }
    None
}

pub(crate) fn loaded_art_url_in_chain<'a>(
    art: &ArtCache,
    candidates: &[Option<&'a String>],
    bucket: ArtBucket,
) -> Option<&'a str> {
    for candidate in candidates.iter().flatten() {
        let url = candidate.as_str();
        if url.is_empty() {
            continue;
        }
        let key = ArtKey::new(url, bucket);
        if let Some(entry @ ArtEntry::Loaded { .. }) = art.entries.get(&key) {
            entry.touch(art.next_tick());
            return Some(url);
        }
    }
    None
}

type DecodedArtOutput = Option<(Arc<RenderImage>, Option<Vec<u8>>)>;

enum DecodeJob {
    FromDisk {
        key: ArtKey,
        reply: std::sync::mpsc::SyncSender<Option<Arc<RenderImage>>>,
    },
    FromNetwork {
        bytes: Vec<u8>,
        bucket: ArtBucket,
        reply: std::sync::mpsc::SyncSender<DecodedArtOutput>,
    },
}

struct ArtDecodePool {
    tx: Sender<DecodeJob>,
}

impl ArtDecodePool {
    fn spawn(svg_renderer: SvgRenderer, disk_cache: Arc<ArtDiskCache>) -> Arc<Self> {
        let (tx, rx) = async_channel::bounded::<DecodeJob>(ART_WORKER_COUNT * 2);
        for _ in 0..ART_DECODE_WORKER_COUNT {
            let rx = rx.clone();
            let svg = svg_renderer.clone();
            let disk = Arc::clone(&disk_cache);
            thread::spawn(move || {
                while let Ok(job) = rx.recv_blocking() {
                    match job {
                        DecodeJob::FromDisk { key, reply } => {
                            let _ = reply.send(disk.load_decoded(&key, &svg));
                        }
                        DecodeJob::FromNetwork {
                            bytes,
                            bucket,
                            reply,
                        } => {
                            let _ = reply.send(decode_and_downscale_bytes(bytes, bucket, &svg));
                        }
                    }
                }
            });
        }
        Arc::new(Self { tx })
    }

    fn load_from_disk(&self, key: &ArtKey) -> Option<Arc<RenderImage>> {
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        self.tx
            .send_blocking(DecodeJob::FromDisk {
                key: key.clone(),
                reply: reply_tx,
            })
            .ok()?;
        reply_rx.recv().ok().flatten()
    }

    fn decode_network(
        &self,
        bytes: Vec<u8>,
        bucket: ArtBucket,
    ) -> Option<(Arc<RenderImage>, Option<Vec<u8>>)> {
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        self.tx
            .send_blocking(DecodeJob::FromNetwork {
                bytes,
                bucket,
                reply: reply_tx,
            })
            .ok()?;
        reply_rx.recv().ok().flatten()
    }
}

fn fetch_art(
    client: &reqwest::blocking::Client,
    decode_pool: &ArtDecodePool,
    disk_cache: &ArtDiskCache,
    key: &ArtKey,
) -> (ArtFetchResult, bool) {
    if disk_cache.key_path(key).is_file()
        && let Some(img) = decode_pool.load_from_disk(key)
    {
        return (ArtFetchResult::Loaded(img), true);
    }
    let src = key.url.as_str();
    let Ok(mut response) = client.get(src).send() else {
        return (ArtFetchResult::Failed, false);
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
                return (ArtFetchResult::Failed, false);
            };
            response = retry_response;
        }
    }
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return (ArtFetchResult::NotFound, true);
    }
    if !response.status().is_success() {
        return (ArtFetchResult::Failed, false);
    }
    let Ok(bytes) = crate::http::read_bounded_bytes(response, ART_MAX_RESPONSE_BYTES) else {
        return (ArtFetchResult::Failed, false);
    };
    let Some((img, disk_bytes)) = decode_pool.decode_network(bytes, key.bucket) else {
        return (ArtFetchResult::Failed, true);
    };
    if let Some(encoded) = disk_bytes {
        disk_cache.store_bytes(key, &encoded);
    }
    (ArtFetchResult::Loaded(img), true)
}

pub(super) fn spawn_art_workers(
    queue: Arc<ArtQueue>,
    tx: Sender<Message>,
    art_svg_renderer: SvgRenderer,
) {
    let shared_art_client: Arc<std::sync::OnceLock<Option<reqwest::blocking::Client>>> =
        Arc::new(std::sync::OnceLock::new());
    let disk_cache = Arc::new(ArtDiskCache::default_cache());
    let decode_pool = ArtDecodePool::spawn(art_svg_renderer, Arc::clone(&disk_cache));
    let startup_cache = Arc::clone(&disk_cache);
    thread::spawn(move || {
        startup_cache.prune_if_needed();
    });
    for _ in 0..ART_WORKER_COUNT {
        let queue = Arc::clone(&queue);
        let sender = tx.clone();
        let shared_client = Arc::clone(&shared_art_client);
        let decode_pool = Arc::clone(&decode_pool);
        let disk_cache = Arc::clone(&disk_cache);
        thread::spawn(move || {
            while let Some(req) = queue.pop_blocking() {
                if !req.persistent && req.generation != queue.current_generation() {
                    queue.cancel_in_flight(&req.host);
                    continue;
                }
                let Some(client) = shared_client
                    .get_or_init(|| crate::http::external(ART_HTTP_TIMEOUT).ok())
                else {
                    queue.cancel_in_flight(&req.host);
                    break;
                };
                let (result, healthy) = fetch_art(client, &decode_pool, &disk_cache, &req.key);
                queue.finish_request(&req.host, healthy);
                if sender
                    .send_blocking(Message::Art(
                        req.key,
                        req.generation,
                        req.persistent,
                        result,
                    ))
                    .is_err()
                {
                    queue.close();
                    break;
                }
            }
        });
    }
}

pub(super) fn new_art_queue() -> Arc<ArtQueue> {
    ArtQueue::new(ART_QUEUE_CAPACITY)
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

    pub fn bump_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.sync_art_generation();
    }

    pub(super) fn sync_art_generation(&mut self) {
        self.art_queue.set_generation(self.generation);
        self.art.remove_stale_pending(self.generation);
    }

    pub(super) fn clear_art_cache(&mut self) {
        self.art_queue.set_generation(self.generation);
        self.art.clear(&mut self.stale_frames);
    }

    pub fn loaded_art_in(&self, url: &str, bucket: ArtBucket) -> Option<&Arc<RenderImage>> {
        self.art.get_loaded(url, bucket)
    }

    pub fn loaded_art(&self, url: &str) -> Option<&Arc<RenderImage>> {
        self.loaded_art_in(url, ArtBucket::Hero)
    }

    pub fn needs_art_in(&self, url: &str, bucket: ArtBucket) -> bool {
        self.art.needs_fetch(url, bucket, self.generation)
    }

    pub fn needs_art(&self, url: &str) -> bool {
        self.needs_art_in(url, ArtBucket::Hero)
    }

    pub fn next_art_to_request_in<'a>(
        &self,
        candidates: &[Option<&'a String>],
        bucket: ArtBucket,
    ) -> Option<&'a str> {
        next_art_url_in_chain(&self.art, candidates, bucket, self.generation)
    }

    pub fn next_art_to_request<'a>(&self, candidates: &[Option<&'a String>]) -> Option<&'a str> {
        self.next_art_to_request_in(candidates, ArtBucket::Hero)
    }

    pub fn request_art_chain_in(&mut self, candidates: &[Option<&String>], bucket: ArtBucket) {
        if let Some(url) = self
            .next_art_to_request_in(candidates, bucket)
            .map(str::to_owned)
        {
            self.request_art_in(&url, bucket);
        }
    }

    pub fn request_art_chain(&mut self, candidates: &[Option<&String>]) {
        self.request_art_chain_in(candidates, ArtBucket::Hero);
    }

    pub fn loaded_art_chain_in(
        &self,
        candidates: &[Option<&String>],
        bucket: ArtBucket,
    ) -> Option<&Arc<RenderImage>> {
        let url = loaded_art_url_in_chain(&self.art, candidates, bucket)?;
        self.loaded_art_in(url, bucket)
    }

    pub fn loaded_art_chain(&self, candidates: &[Option<&String>]) -> Option<&Arc<RenderImage>> {
        self.loaded_art_chain_in(candidates, ArtBucket::Hero)
    }

    pub fn request_art_in(&mut self, url: &str, bucket: ArtBucket) {
        if url.is_empty() {
            return;
        }
        if self.art_queue.current_generation() != self.generation {
            self.sync_art_generation();
        }
        if !self.art.needs_fetch(url, bucket, self.generation) {
            return;
        }
        let key = ArtKey::new(url, bucket);
        if self.art_queue.enqueue(key.clone(), self.generation) {
            self.art
                .mark_pending(key, self.generation, &mut self.stale_frames);
        }
    }

    pub fn request_art_prefetch_in(&mut self, url: &str, bucket: ArtBucket) {
        if url.is_empty() {
            return;
        }
        if self.art_queue.current_generation() != self.generation {
            self.sync_art_generation();
        }
        if !self.art.needs_fetch(url, bucket, self.generation) {
            return;
        }
        let key = ArtKey::new(url, bucket);
        if self
            .art_queue
            .enqueue_prefetch(key.clone(), self.generation)
        {
            self.art
                .mark_pending(key, self.generation, &mut self.stale_frames);
        }
    }

    pub fn request_art(&mut self, url: &str) {
        self.request_art_in(url, ArtBucket::Hero);
    }
}
