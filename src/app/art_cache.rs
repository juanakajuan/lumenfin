use super::{Message, Session};
use async_channel::{Receiver, Sender};
use gpui::{Context, Image, ImageFormat, RenderImage, SvgRenderer};
use std::{
    collections::HashMap,
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) const ART_CACHE_LIMIT: usize = 450;
pub(super) const ART_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
pub(super) const ART_NOT_FOUND_RETRY_COOLDOWN: Duration = Duration::from_secs(10 * 60);
pub(super) const METAHUB_STALE_404_MIN_AGE_SECS: u64 = 1800;
pub(super) const METAHUB_CACHE_BUST_BUCKET_SECS: u64 = 6 * 3600;

pub enum ArtEntry {
    Pending,
    Loaded(Arc<RenderImage>),
    Failed { at: Instant, retry_after: Duration },
}

pub enum ArtFetchResult {
    Loaded(Arc<RenderImage>),
    NotFound,
    Failed,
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
    art: &HashMap<String, ArtEntry>,
    candidates: &[Option<&'a String>],
) -> Option<&'a str> {
    let mut seen: Vec<&'a str> = Vec::with_capacity(candidates.len());
    for candidate in candidates.iter().flatten() {
        let url = candidate.as_str();
        if url.is_empty() || seen.contains(&url) {
            continue;
        }
        seen.push(url);
        match art.get(url) {
            Some(ArtEntry::Loaded(_) | ArtEntry::Pending) => return None,
            Some(ArtEntry::Failed { at, retry_after }) if at.elapsed() < *retry_after => continue,
            Some(ArtEntry::Failed { .. }) | None => return Some(url),
        }
    }
    None
}

pub(crate) fn loaded_art_url_in_chain<'a>(
    art: &HashMap<String, ArtEntry>,
    candidates: &[Option<&'a String>],
) -> Option<&'a str> {
    for candidate in candidates.iter().flatten() {
        let url = candidate.as_str();
        if url.is_empty() {
            continue;
        }
        if matches!(art.get(url), Some(ArtEntry::Loaded(_))) {
            return Some(url);
        }
    }
    None
}

fn fetch_art(
    client: &reqwest::blocking::Client,
    svg_renderer: &SvgRenderer,
    src: &str,
) -> ArtFetchResult {
    let Ok(mut response) = client.get(src).send() else {
        return ArtFetchResult::Failed;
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
                return ArtFetchResult::Failed;
            };
            response = retry_response;
        }
    }
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return ArtFetchResult::NotFound;
    }
    if !response.status().is_success() {
        return ArtFetchResult::Failed;
    }
    let Ok(bytes) = crate::http::read_bounded_bytes(response, 8_000_000) else {
        return ArtFetchResult::Failed;
    };
    let format = match bytes.as_slice() {
        [255, 216, ..] => ImageFormat::Jpeg,
        [137, 80, 78, 71, ..] => ImageFormat::Png,
        [82, 73, 70, 70, ..] if bytes.get(8..12) == Some(b"WEBP") => ImageFormat::Webp,
        _ => return ArtFetchResult::Failed,
    };
    match Image::from_bytes(format, bytes).to_image_data(svg_renderer.clone()) {
        Ok(img) => ArtFetchResult::Loaded(img),
        Err(_) => ArtFetchResult::Failed,
    }
}

pub(super) fn spawn_art_workers(
    requests: Receiver<String>,
    tx: Sender<Message>,
    art_svg_renderer: SvgRenderer,
) {
    let shared_art_client: Arc<std::sync::OnceLock<Option<reqwest::blocking::Client>>> =
        Arc::new(std::sync::OnceLock::new());
    for _ in 0..8 {
        let requests = requests.clone();
        let sender = tx.clone();
        let shared_client = Arc::clone(&shared_art_client);
        let svg_renderer = art_svg_renderer.clone();
        thread::spawn(move || {
            while let Ok(url) = requests.recv_blocking() {
                let Some(client) = shared_client
                    .get_or_init(|| crate::http::external(Duration::from_secs(14)).ok())
                else {
                    break;
                };
                let image = fetch_art(client, &svg_renderer, &url);
                if sender.send_blocking(Message::Art(url, image)).is_err() {
                    break;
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

    pub fn loaded_art(&self, url: &str) -> Option<&Arc<RenderImage>> {
        match self.art.get(url) {
            Some(ArtEntry::Loaded(img)) => Some(img),
            _ => None,
        }
    }

    pub fn needs_art(&self, url: &str) -> bool {
        if url.is_empty() {
            return false;
        }
        match self.art.get(url) {
            Some(ArtEntry::Loaded(_) | ArtEntry::Pending) => false,
            Some(ArtEntry::Failed { at, retry_after }) => at.elapsed() >= *retry_after,
            None => true,
        }
    }

    pub fn next_art_to_request<'a>(&self, candidates: &[Option<&'a String>]) -> Option<&'a str> {
        next_art_url_in_chain(&self.art, candidates)
    }

    pub fn request_art_chain(&mut self, candidates: &[Option<&String>]) {
        if let Some(url) = self.next_art_to_request(candidates).map(str::to_owned) {
            self.request_art(&url);
        }
    }

    pub fn loaded_art_chain(&self, candidates: &[Option<&String>]) -> Option<&Arc<RenderImage>> {
        let url = loaded_art_url_in_chain(&self.art, candidates)?;
        self.loaded_art(url)
    }

    pub(super) fn evict_art_if_needed(&mut self) {
        while self.art.len() >= ART_CACHE_LIMIT {
            let Some(oldest) = self.art_order.pop_front() else {
                break;
            };
            if let Some(ArtEntry::Loaded(old)) = self.art.remove(&oldest) {
                self.stale_frames.push(old);
            }
        }
    }

    pub fn request_art(&mut self, url: &str) {
        if url.is_empty() {
            return;
        }
        match self.art.get(url) {
            Some(ArtEntry::Loaded(_) | ArtEntry::Pending) => return,
            Some(ArtEntry::Failed { at, retry_after }) if at.elapsed() < *retry_after => return,
            Some(ArtEntry::Failed { .. }) => {
                if self.art_tx.try_send(url.to_owned()).is_ok()
                    && let Some(entry) = self.art.get_mut(url)
                {
                    *entry = ArtEntry::Pending;
                }
                return;
            }
            None => {}
        }
        if self.art_tx.try_send(url.to_owned()).is_ok() {
            self.evict_art_if_needed();
            let owned = url.to_owned();
            self.art.insert(owned.clone(), ArtEntry::Pending);
            self.art_order.push_back(owned);
        }
    }
}
