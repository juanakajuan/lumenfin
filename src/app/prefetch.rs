use super::{ArtBucket, Message, Session, auto_prefetch_details_video};
use crate::{
    addon::{self, CastMember, Meta, MetaRequest},
    details_enrichment,
    ui::details::{resolved_trailers, trailer_preview},
};
use gpui::{App, Context, Task, Window};
use std::{collections::HashSet, sync::Arc, thread, time::Duration};

const MAX_HOVER_WORKERS: usize = 6;
const MAX_LIBRARY_MOVIES: usize = 24;

pub(super) fn fill_movie_photos(meta: &mut Meta, cast: &[CastMember]) -> bool {
    if meta.kind != "movie" || meta.local.is_some() || meta.cast.is_empty() {
        return false;
    }
    let photo_for = |name: &str| {
        cast.iter()
            .find(|m| m.name.eq_ignore_ascii_case(name))
            .and_then(|m| m.photo.clone())
    };
    if meta.cast_members.is_empty() {
        let members: Vec<_> = meta
            .cast
            .iter()
            .take(16)
            .map(|name| CastMember {
                name: name.clone(),
                photo: photo_for(name),
                role: None,
            })
            .collect();
        if members.iter().any(|m| m.photo.is_some()) {
            meta.cast_members = members;
            return true;
        }
        return false;
    }
    let mut changed = false;
    for member in &mut meta.cast_members {
        if member.photo.is_none()
            && let Some(photo) = photo_for(&member.name)
        {
            member.photo = Some(photo);
            changed = true;
        }
    }
    changed
}

#[derive(Default)]
pub(super) struct Prefetch {
    hover: Option<(String, String, Task<()>)>,
    meta: Option<(u64, Box<Meta>)>,
    cast_requested: HashSet<String>,
    library_jobs: Arc<()>,
    workers: Arc<()>,
}

impl Session {
    pub(crate) fn details_hover(
        meta: &Meta,
        episode: Option<&str>,
        cx: &Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let request = MetaRequest::from_meta(meta);
        let local = meta.local.is_some();
        let video = episode
            .map(str::to_owned)
            .or_else(|| auto_prefetch_details_video(meta));
        let details = episode.is_none();
        cx.listener(move |s, hovered: &bool, _, cx| {
            if local {
                return;
            }
            let id = video.as_ref().unwrap_or(&request.id);
            if !hovered {
                if s.prefetch
                    .hover
                    .as_ref()
                    .is_some_and(|(kind, key, _)| kind == &request.kind && key == id)
                {
                    s.prefetch.hover = None;
                }
                return;
            }
            let generation = s.generation;
            let target = request.clone();
            let video = video.clone();
            let timer = cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let _ = this.update(cx, |s, _| {
                    if generation != s.generation {
                        return;
                    }
                    if let Some(video) = video {
                        s.warm_streams(&target.kind, &video);
                    }
                    if details {
                        if let Some(saved) = s.data.saved_meta(&target.kind, &target.id).cloned() {
                            s.warm_details_art(&saved);
                        } else if Arc::strong_count(&s.prefetch.workers) <= MAX_HOVER_WORKERS {
                            let addons = s.data.addons.clone();
                            let worker = s.prefetch.workers.clone();
                            s.task(move || {
                                let _worker = worker;
                                Message::PreviewMeta(
                                    generation,
                                    addon::fetch_meta_from_addons(&addons, &target)
                                        .ok()
                                        .map(Box::new),
                                )
                            });
                        }
                    }
                });
            });
            s.prefetch.hover = Some((request.kind.clone(), id.clone(), timer));
        })
    }

    fn warm_streams(&self, kind: &str, video: &str) {
        for addon in &self.data.addons {
            if Arc::strong_count(&self.prefetch.workers) > MAX_HOVER_WORKERS {
                break;
            }
            if !addon.supports("stream", kind, video) {
                continue;
            }
            let worker = self.prefetch.workers.clone();
            let (addon, kind, video) = (addon.clone(), kind.to_owned(), video.to_owned());
            thread::spawn(move || {
                let _worker = worker;
                let _ = addon.stream_response(&kind, &video);
            });
        }
    }

    pub(super) fn receive_preview(&mut self, meta: Box<Meta>) {
        self.warm_details_art(&meta);
        self.prefetch.meta = Some((self.generation, meta));
    }

    pub(super) fn take_prefetched_meta(&mut self, m: &Meta) -> Option<Meta> {
        self.prefetch
            .meta
            .take()
            .filter(|(g, meta)| *g == self.generation && meta.kind == m.kind && meta.id == m.id)
            .map(|(_, meta)| *meta)
    }

    pub(super) fn remember_movie_photos(&mut self, id: &str, cast: &[CastMember]) {
        if let Some(meta) = self.data.saved_meta_mut("movie", id)
            && fill_movie_photos(meta, cast)
        {
            self.history_meta_save_dirty = true;
            self.history_meta_save_gen = self.history_meta_save_gen.wrapping_add(1);
        }
    }

    pub(super) fn warm_cast_art(&mut self, cast: &[CastMember]) {
        for url in cast
            .iter()
            .take(12)
            .filter_map(|member| member.photo.as_deref())
        {
            self.request_art_prefetch_in(url, ArtBucket::Poster);
        }
    }

    fn warm_details_art(&mut self, meta: &Meta) {
        for url in [meta.logo.as_ref(), meta.background.as_ref()]
            .into_iter()
            .flatten()
        {
            self.request_art_prefetch_in(url, ArtBucket::Hero);
        }
        self.warm_cast_art(&meta.cast_members);
        self.warm_trailers(meta);
        let last = self
            .data
            .history
            .iter()
            .find(|e| e.meta.kind == meta.kind && e.meta.id == meta.id);
        let season = meta
            .videos
            .iter()
            .find(|v| last.is_some_and(|e| e.video_id == v.id))
            .or_else(|| meta.videos.iter().find(|v| v.season > 0))
            .map(|v| v.season);
        for url in meta
            .videos
            .iter()
            .filter(|v| Some(v.season) == season)
            .take(5)
            .filter_map(|v| v.thumbnail.as_deref())
        {
            self.request_art_prefetch_in(url, ArtBucket::LandscapeThumb);
        }
        if meta.kind == "movie"
            && !self.prefetch.cast_requested.contains(&meta.id)
            && self.has_remote_meta_addon(meta)
        {
            let names = details_enrichment::missing_cast_photo_names(meta, None, &HashSet::new());
            if !names.is_empty() && Arc::strong_count(&self.prefetch.workers) <= MAX_HOVER_WORKERS {
                let id = meta.id.clone();
                let scope = Arc::downgrade(&self.prefetch.library_jobs);
                let worker = self.prefetch.workers.clone();
                self.task(move || {
                    let _worker = worker;
                    Message::PreviewCast(scope, id, details_enrichment::fetch_cast_photos(&names))
                });
            }
        }
    }

    fn warm_trailers(&mut self, meta: &Meta) {
        for item in resolved_trailers(meta).into_iter().take(3) {
            if let Some(url) = trailer_preview(&item).or(item.thumbnail) {
                self.request_art_prefetch_in(&url, ArtBucket::LandscapeThumb);
            }
        }
    }

    pub(super) fn prefetch_library_media(&mut self) {
        let mut jobs = Vec::new();
        let mut art = Vec::new();
        for meta in self
            .data
            .saved_metas
            .values()
            .filter(|m| {
                m.local.is_none()
                    && m.kind == "movie"
                    && !self.data.lists_containing(&m.kind, &m.id).is_empty()
            })
            .take(MAX_LIBRARY_MOVIES)
        {
            art.extend(
                meta.cast_members
                    .iter()
                    .take(4)
                    .filter_map(|m| m.photo.clone())
                    .map(|url| (url, ArtBucket::Poster)),
            );
            for item in resolved_trailers(meta).into_iter().take(2) {
                if let Some(url) = trailer_preview(&item).or(item.thumbnail) {
                    art.push((url, ArtBucket::LandscapeThumb));
                }
            }
            if self.prefetch.cast_requested.len() < MAX_LIBRARY_MOVIES
                && self.has_remote_meta_addon(meta)
                && self.prefetch.cast_requested.insert(meta.id.clone())
            {
                let mut names =
                    details_enrichment::missing_cast_photo_names(meta, None, &HashSet::new());
                names.truncate(4);
                if !names.is_empty() {
                    jobs.push((meta.id.clone(), names));
                }
            }
        }
        for (url, bucket) in art.into_iter().take(48) {
            self.request_art_prefetch_in(&url, bucket);
        }
        if !jobs.is_empty() {
            let scope = Arc::downgrade(&self.prefetch.library_jobs);
            let tx = self.tx.clone();
            thread::spawn(move || {
                for (id, names) in jobs {
                    if scope.upgrade().is_none() {
                        break;
                    }
                    let cast = details_enrichment::fetch_cast_photos(&names);
                    if tx
                        .send_blocking(Message::PreviewCast(scope.clone(), id, cast))
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
    }
}
