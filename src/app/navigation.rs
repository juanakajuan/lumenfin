use super::{
    ActiveInput, ArtBucket, CINEMA, CardContextMenu, CardContextMenuTarget,
    ContinueWatchingDismissScope, ContinueWatchingTarget, Dropdown, Message, Modal,
    NavButtonAction, Page, Screen, SearchAction, Session, Shelf, classify_search_input,
    resolve_nav_button_action,
};
use crate::{
    addon::{self, Addon, Catalog, Meta, MetaRequest, Stream},
    details_enrichment, http,
    store::{self, Data, Entry},
    sync,
};
use gpui::{NavigationDirection, Pixels, Point};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    thread,
};

const MAX_META_HYDRATION_WORKERS: usize = 4;
const MAX_SERIES_POSTER_ART_PREFETCH: usize = 160;
const MAX_SERIES_TVMAZE_PREFETCH: usize = 24;
const MAX_SERIES_TVMAZE_PREFETCH_WORKERS: usize = 4;
const MAX_CERTIFICATION_PREFETCH: usize = 48;
const MAX_CERTIFICATION_PREFETCH_WORKERS: usize = 4;

pub(crate) fn should_hydrate_playing_meta(meta: &Meta, video_id: &str) -> bool {
    meta.local.is_none()
        && meta.videos.is_empty()
        && (meta.kind == "series" || meta.kind == "anime" || video_id != meta.id)
}

pub(crate) fn enrich_stored_meta(data: &mut Data, fresh: &Meta) -> bool {
    enrich_stored_metas_batch(data, std::slice::from_ref(fresh))
}

pub(crate) fn enrich_stored_metas_batch(data: &mut Data, fresh_metas: &[Meta]) -> bool {
    if fresh_metas.is_empty() {
        return false;
    }
    let mut by_key: HashMap<(&str, &str), &Meta> = HashMap::with_capacity(fresh_metas.len());
    for fresh in fresh_metas {
        by_key.insert((fresh.kind.as_str(), fresh.id.as_str()), fresh);
    }
    let mut history_matches: HashSet<(&str, &str)> = HashSet::new();
    for entry in &data.history {
        if let Some(&fresh) = by_key.get(&(entry.meta.kind.as_str(), entry.meta.id.as_str())) {
            history_matches.insert((fresh.kind.as_str(), fresh.id.as_str()));
        }
    }
    let mut changed = false;
    for (&(kind, id), &fresh) in &by_key {
        if let Some(saved) = data.saved_meta_mut(kind, id) {
            if store::merge_meta_preserve_richer(saved, fresh.clone()) {
                changed = true;
            }
        } else if history_matches.contains(&(kind, id)) && store::stores_meta(fresh) {
            data.upsert_saved_meta(fresh.clone());
            changed = true;
        }
    }
    for saved in &mut data.local_files {
        if let Some(&fresh) = by_key.get(&(saved.kind.as_str(), saved.id.as_str()))
            && store::merge_meta_preserve_richer(saved, fresh.clone())
        {
            changed = true;
        }
    }
    if !history_matches.is_empty() {
        let slim_by_key: HashMap<(&str, &str), Meta> = history_matches
            .into_iter()
            .filter_map(|key| by_key.get(&key).map(|fresh| (key, fresh.slim_for_history())))
            .collect();
        for entry in &mut data.history {
            let slim = slim_by_key
                .get(&(entry.meta.kind.as_str(), entry.meta.id.as_str()))
                .cloned();
            if let Some(slim) = slim {
                if entry.meta.strip_heavy_history_fields() {
                    changed = true;
                }
                if store::merge_meta_preserve_richer(&mut entry.meta, slim) {
                    changed = true;
                }
            }
        }
    }
    changed
}

pub(crate) fn entry_needs_watched_meta_hydration(entry: &Entry, has_series_videos: bool) -> bool {
    if !entry.watched || entry.meta.local.is_some() {
        return false;
    }
    if entry.meta.name.trim().is_empty() || entry.meta.poster.is_none() {
        return true;
    }
    entry.meta.kind == "series" && !has_series_videos
}

pub(crate) fn entry_needs_continue_watching_meta_hydration(
    entry: &Entry,
    saved_meta: Option<&Meta>,
) -> bool {
    if entry.watched || entry.meta.local.is_some() {
        return false;
    }
    let has_background =
        entry.meta.background.is_some() || saved_meta.is_some_and(|m| m.background.is_some());
    if !has_background {
        return true;
    }
    let is_episodic = entry.meta.kind == "series"
        || entry.meta.kind == "anime"
        || entry.video_id != entry.meta.id
        || saved_meta.is_some_and(|m| !m.videos.is_empty());
    if !is_episodic {
        return false;
    }
    let has_ep_thumb = saved_meta.is_some_and(|m| {
        m.videos
            .iter()
            .find(|v| v.id == entry.video_id)
            .is_some_and(|v| v.thumbnail.is_some())
    }) || entry
        .meta
        .videos
        .iter()
        .find(|v| v.id == entry.video_id)
        .is_some_and(|v| v.thumbnail.is_some());
    !has_ep_thumb
}

#[cfg(test)]
pub(super) fn is_richer_meta_for_entry(candidate: &Meta, entry: &Entry) -> bool {
    if candidate.kind != entry.meta.kind || candidate.id != entry.meta.id {
        return false;
    }
    if candidate.videos.len() < entry.meta.videos.len() {
        return false;
    }
    if entry.meta.background.is_some() && candidate.background.is_none() {
        return false;
    }
    let adds_background = entry.meta.background.is_none() && candidate.background.is_some();
    let adds_videos = candidate.videos.len() > entry.meta.videos.len();
    let current_has_thumb = entry
        .meta
        .videos
        .iter()
        .find(|v| v.id == entry.video_id)
        .is_some_and(|v| v.thumbnail.is_some());
    let candidate_has_thumb = candidate
        .videos
        .iter()
        .find(|v| v.id == entry.video_id)
        .is_some_and(|v| v.thumbnail.is_some());
    adds_background || adds_videos || (!current_has_thumb && candidate_has_thumb)
}

fn meta_request_for_entry(entry: &Entry, saved: Option<&Meta>) -> MetaRequest {
    let mut request = MetaRequest::from_meta(&entry.meta);
    if let Some(saved) = saved {
        if request.name.trim().is_empty() {
            request.name = saved.name.clone();
        }
        if request.year.is_none() {
            request.year = saved.year.clone();
        }
        if request.imdb_id.is_none() {
            request.imdb_id = saved.imdb_id.clone();
        }
    }
    request
}

pub(super) fn auto_prefetch_details_video(meta: &Meta) -> Option<String> {
    (meta.local.is_none()
        && meta.kind.eq_ignore_ascii_case("movie")
        && meta.videos.is_empty()
        && !meta.video_id().is_empty())
    .then(|| meta.video_id().to_owned())
}

pub(super) fn dismiss_continue_watching_history(
    history: &mut Vec<Entry>,
    target: &ContinueWatchingTarget,
    scope: ContinueWatchingDismissScope,
    now_ms: i64,
) -> Vec<sync::ProgressRecord> {
    let mut tombstones = Vec::new();
    let mut kept = Vec::with_capacity(history.len());
    for entry in history.drain(..) {
        let remove = match scope {
            ContinueWatchingDismissScope::Title => {
                !entry.watched && entry.meta.kind == target.kind && entry.meta.id == target.id
            }
            ContinueWatchingDismissScope::Episode => {
                entry.meta.kind == target.kind
                    && entry.meta.id == target.id
                    && entry.video_id == target.video_id
            }
        };
        if remove {
            if entry.meta.local.is_none()
                && !entry.meta.kind.is_empty()
                && entry.meta.kind != "local"
                && !entry.video_id.is_empty()
            {
                let mut record = sync::entry_to_record(&entry);
                record.removed = true;
                record.watch_periods = None;
                record.updated_at_ms = now_ms.max(entry.updated_at.saturating_add(1));
                tombstones.push(record);
            }
        } else {
            kept.push(entry);
        }
    }
    *history = kept;
    tombstones
}

impl Session {
    pub(crate) fn hydrate_watched_meta_if_needed(&mut self) {
        let to_fetch: Vec<MetaRequest> = {
            let mut series_with_videos: HashSet<(&str, &str)> = HashSet::new();
            for m in self.data.saved_metas.values() {
                if !m.videos.is_empty() {
                    series_with_videos.insert((m.kind.as_str(), m.id.as_str()));
                }
            }
            for entry in &self.data.history {
                if !entry.meta.videos.is_empty() {
                    series_with_videos.insert((entry.meta.kind.as_str(), entry.meta.id.as_str()));
                }
            }
            let mut seen: HashSet<(&str, &str)> = HashSet::new();
            self.data
                .history
                .iter()
                .filter(|entry| {
                    let has_series_videos = series_with_videos
                        .contains(&(entry.meta.kind.as_str(), entry.meta.id.as_str()));
                    let saved = self.data.saved_meta(&entry.meta.kind, &entry.meta.id);
                    let needs_watched =
                        if entry_needs_watched_meta_hydration(entry, has_series_videos) {
                            let has_name = !entry.meta.name.trim().is_empty()
                                || saved.is_some_and(|m| !m.name.trim().is_empty());
                            let has_poster = entry.meta.poster.is_some()
                                || saved.is_some_and(|m| m.poster.is_some());
                            !has_name
                                || !has_poster
                                || (entry.meta.kind == "series" && !has_series_videos)
                        } else {
                            false
                        };
                    needs_watched
                        || (self.screen.page == Page::WatchStats
                            && entry.meta.local.is_none()
                            && (entry.completions() > 0 || entry.position > 0.)
                            && entry.meta.genres.is_empty()
                            && saved.is_none_or(|m| m.genres.is_empty()))
                })
                .filter(|entry| seen.insert((entry.meta.kind.as_str(), entry.meta.id.as_str())))
                .map(|entry| {
                    let saved = self.data.saved_meta(&entry.meta.kind, &entry.meta.id);
                    meta_request_for_entry(entry, saved)
                })
                .collect()
        };

        let pending: Vec<_> = to_fetch
            .into_iter()
            .filter(|request| {
                addon::can_lookup_meta(&self.data.addons, request)
                    && self
                        .hydrated_watched_meta
                        .insert((request.kind.clone(), request.id.clone()))
            })
            .collect();
        self.spawn_meta_hydration_workers(pending);
    }

    fn spawn_meta_hydration_workers(&self, pending: Vec<MetaRequest>) {
        if pending.is_empty() {
            return;
        }
        let chunk_size = pending.len().div_ceil(MAX_META_HYDRATION_WORKERS).max(1);
        for batch in pending.chunks(chunk_size) {
            let batch = batch.to_vec();
            let addons = self.data.addons.clone();
            let tx = self.tx.clone();
            thread::spawn(move || {
                for request in batch {
                    if let Ok(meta) = addon::fetch_meta_from_addons(&addons, &request)
                        && tx
                            .send_blocking(Message::HistoryMeta(Box::new(meta)))
                            .is_err()
                    {
                        break;
                    }
                }
            });
        }
    }

    pub(crate) fn hydrate_continue_watching_entries_if_needed(&mut self, entry_indices: &[usize]) {
        if entry_indices.is_empty() {
            return;
        }
        let mut seen_fetch: HashSet<(&str, &str)> = HashSet::new();
        let to_fetch: Vec<MetaRequest> = entry_indices
            .iter()
            .filter_map(|&idx| self.data.history.get(idx))
            .filter(|entry| {
                let saved = self.data.saved_meta(&entry.meta.kind, &entry.meta.id);
                entry_needs_continue_watching_meta_hydration(entry, saved)
            })
            .filter(|entry| seen_fetch.insert((entry.meta.kind.as_str(), entry.meta.id.as_str())))
            .map(|entry| {
                let saved = self.data.saved_meta(&entry.meta.kind, &entry.meta.id);
                meta_request_for_entry(entry, saved)
            })
            .collect();

        let pending: Vec<MetaRequest> = to_fetch
            .into_iter()
            .filter(|request| {
                addon::can_lookup_meta(&self.data.addons, request)
                    && self
                        .hydrated_cw_meta
                        .insert((request.kind.clone(), request.id.clone()))
            })
            .collect();

        self.spawn_meta_hydration_workers(pending);
    }

    pub fn list_addons(&mut self, community: bool) {
        self.screen.listings.clear();
        self.screen.pending = 1;
        self.bump_generation();
        let g = self.generation;
        self.task(move || Message::Directory(g, addon::directory(community)))
    }

    pub fn install(&mut self, url: String, initial: bool) {
        if self.installing {
            return;
        }
        self.installing = true;
        self.clear_toast();
        self.status = "Checking the add-on manifest…".into();
        self.task(move || Message::Installed(Addon::install(url.trim()), initial));
    }

    pub fn uninstall_addon(&mut self, url: &str) {
        if url == CINEMA {
            self.show_toast("Cinemeta is a core add-on and cannot be removed.");
            return;
        }
        let before = self.data.addons.len();
        self.data.addons.retain(|a| a.url.as_str() != url);
        if self.data.addons.len() == before {
            return;
        }
        addon::reset_addon_state(url);
        self.bump_generation();
        self.streams_generation = self.streams_generation.wrapping_add(1);
        self.calendar_fetched = false;
        self.nav_history.clear();
        self.save();
        self.show_toast("Add-on uninstalled.");
    }

    pub fn reset(&mut self, page: Page) {
        if self.screen.page == Page::Board && page != Page::Board {
            self.trim_spotlight_backdrops_off_board();
        }
        self.generation = self.generation.wrapping_add(1);
        self.streams_generation = self.streams_generation.wrapping_add(1);
        self.sync_art_generation();
        self.screen = Screen::new(page);
        let cleared_pending = self.pending_episode.take().is_some();
        if cleared_pending {
            self.sync_mpris();
        }
        self.status.clear();
        self.clear_toast();
        self.input.clear();
        self.search_state.reset(0);
        self.dropdown = Dropdown::None;
        self.card_context_menu = None;
        self.close_modal();
        self.active_input = ActiveInput::None;
    }

    pub fn push(&mut self, page: Page) {
        self.nav_history.record(self.screen.clone());
        self.reset(page);
    }

    fn restore_screen(&mut self, screen: Screen) {
        let needs_details_meta = screen.page == Page::Details
            && (screen.pending > 0
                || screen.title.as_ref().is_some_and(|meta| {
                    meta.local.is_none() && meta.videos.is_empty() && meta.kind == "series"
                }));
        let needs_streams =
            screen.page == Page::Details && screen.streams_pending > 0 && !screen.video.is_empty();
        self.reset(screen.page);
        self.screen = screen;
        self.screen.pending = 0;
        self.screen.streams_pending = 0;
        self.screen.waiting_subs = 0;
        self.screen.selected = None;
        self.input = self.screen.query.clone();
        self.search_state.reset(self.input.len());
        for i in 0..self.screen.shelves.len() {
            if self.screen.shelves[i].loading {
                self.load(i)
            }
        }
        if needs_details_meta
            && let Some(meta) = self.screen.title.clone()
            && meta.local.is_none()
        {
            self.fetch_details_meta((*meta).clone());
        }
        if needs_streams && let Some(meta) = self.screen.title.clone() {
            let video_id = self.screen.video.clone();
            self.fetch_streams(meta, video_id);
        }
        if self.screen.page == Page::Calendar && !self.calendar_fetched {
            self.fetch_calendar(false);
        }
    }

    pub fn previous(&mut self) -> bool {
        if let Some(screen) = self.nav_history.go_back(self.screen.clone()) {
            self.restore_screen(screen);
            true
        } else if self.screen.page != Page::Board {
            self.navigate_root(Page::Board);
            true
        } else {
            false
        }
    }

    pub fn forward(&mut self) -> bool {
        if let Some(screen) = self.nav_history.go_forward(self.screen.clone()) {
            self.restore_screen(screen);
            true
        } else {
            false
        }
    }

    pub fn handle_nav_direction(&mut self, direction: NavigationDirection) -> bool {
        let action = resolve_nav_button_action(
            direction,
            self.profile_lock.is_locked(),
            self.data.external_player,
            self.pending_episode.is_some(),
            self.playing.is_some(),
            self.modal != Modal::None,
        );
        if action == NavButtonAction::Ignore {
            return false;
        }
        self.record_profile_activity();
        match action {
            NavButtonAction::Ignore => false,
            NavButtonAction::CancelPendingEpisode => {
                self.cancel_pending_episode();
                true
            }
            NavButtonAction::StopPlayback => {
                self.stop_playback();
                true
            }
            NavButtonAction::CloseModal => {
                self.close_modal();
                true
            }
            NavButtonAction::GoBack => self.previous(),
            NavButtonAction::GoForward => self.forward(),
        }
    }

    pub fn catalogs(&self) -> impl Iterator<Item = (usize, &Catalog)> {
        self.data
            .addons
            .iter()
            .enumerate()
            .flat_map(|(i, a)| a.catalogs.iter().map(move |c| (i, c)))
    }

    pub fn open_search(&mut self) {
        if self.screen.page != Page::Search {
            self.push(Page::Search);
        }
        self.active_input = ActiveInput::Search;
        self.show_search_history();
    }

    pub fn submit_search(&mut self) {
        self.dropdown = Dropdown::None;
        match classify_search_input(&self.input) {
            SearchAction::Empty => {}
            SearchAction::InstallAddon(url) => self.install(url, false),
            SearchAction::PlayDirectUrl(url) => self.play_direct_url(&url),
            SearchAction::SearchQuery => self.search(),
        }
    }

    fn load_page(&mut self, page: Page) {
        self.reset(page);
        match page {
            Page::Board => {
                self.spotlight.reset_board(self.data.spotlight_autoplay);
                let choices: Vec<_> = self
                    .catalogs()
                    .filter(|(_, c)| c.required.is_empty())
                    .take(8)
                    .map(|(i, c)| (i, c.clone()))
                    .collect();
                for (i, c) in choices {
                    self.add_row(i, c)
                }
            }
            Page::Discover => {
                let choice = self
                    .catalogs()
                    .find(|(_, c)| c.required.iter().all(|r| r == "genre"))
                    .map(|(i, c)| (i, c.clone()));
                if let Some((i, c)) = choice {
                    self.screen.discover_type = c.kind.clone();
                    self.discover(i, c, String::new());
                }
            }
            Page::Calendar => {
                self.fetch_calendar(false);
            }
            _ => {}
        }
        self.prefetch_saved_metadata();
    }

    pub(super) fn prefetch_saved_metadata(&mut self) {
        self.prefetch_library_media();
        let mut poster_urls = Vec::new();
        let mut pending = Vec::new();
        let mut other_pending = Vec::new();
        let mut listed_certs = Vec::new();
        let mut other_certs = Vec::new();
        let remaining_tvmaze =
            MAX_SERIES_TVMAZE_PREFETCH.saturating_sub(self.series_posters_requested.len());
        let remaining_certs =
            MAX_CERTIFICATION_PREFETCH.saturating_sub(self.certifications_requested.len());
        for meta in self.data.saved_metas.values() {
            let in_library = !self.data.lists_containing(&meta.kind, &meta.id).is_empty();
            if meta.local.is_none()
                && !meta
                    .certification
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|cert| !cert.is_empty())
            {
                let key = (meta.kind.clone(), meta.id.clone());
                if !self.certifications_requested.contains(&key)
                    && !self.certifications_in_flight.contains(&key)
                    && self.has_remote_meta_addon(meta)
                    && let Some(query) = details_enrichment::CertificationQuery::from_meta(meta)
                {
                    if in_library {
                        listed_certs.push((meta.kind.clone(), meta.id.clone(), query));
                    } else {
                        other_certs.push((meta.kind.clone(), meta.id.clone(), query));
                    }
                }
            }
            if !meta.is_episodic() {
                continue;
            }
            if !meta.season_posters.is_empty() {
                for url in meta.season_posters.values() {
                    if !url.trim().is_empty()
                        && self
                            .art
                            .needs_fetch(url, ArtBucket::Poster, self.generation)
                        && poster_urls.len() < MAX_SERIES_POSTER_ART_PREFETCH
                    {
                        poster_urls.push(url.clone());
                    }
                }
            }
            let key = (meta.kind.clone(), meta.id.clone());
            if self.series_posters_requested.contains(&key)
                || self.series_posters_in_flight.contains(&key)
                || !self.has_remote_meta_addon(meta)
            {
                continue;
            }
            let Some(imdb_id) = details_enrichment::resolve_imdb_id(meta) else {
                continue;
            };
            if in_library {
                pending.push((meta.kind.clone(), meta.id.clone(), imdb_id));
            } else {
                other_pending.push((meta.kind.clone(), meta.id.clone(), imdb_id));
            }
        }
        pending.extend(other_pending);
        pending.truncate(remaining_tvmaze);
        for url in poster_urls {
            self.request_art_prefetch_in(&url, ArtBucket::Poster);
        }
        if !pending.is_empty() {
            for (kind, id, _) in &pending {
                let key = (kind.clone(), id.clone());
                self.series_posters_requested.insert(key.clone());
                self.series_posters_in_flight.insert(key);
            }
            let tx = self.tx.clone();
            let chunk_size = pending
                .len()
                .div_ceil(MAX_SERIES_TVMAZE_PREFETCH_WORKERS)
                .max(1);
            for batch in pending.chunks(chunk_size) {
                let batch = batch.to_vec();
                let tx = tx.clone();
                thread::spawn(move || {
                    for (kind, id, imdb_id) in batch {
                        let enrichment = details_enrichment::fetch_tvmaze_enrichment(&imdb_id);
                        if tx
                            .send_blocking(Message::SeriesPostersPrefetched(kind, id, enrichment))
                            .is_err()
                        {
                            break;
                        }
                    }
                });
            }
        }
        listed_certs.extend(other_certs);
        listed_certs.truncate(remaining_certs);
        if listed_certs.is_empty() {
            return;
        }
        for (kind, id, _) in &listed_certs {
            let key = (kind.clone(), id.clone());
            self.certifications_requested.insert(key.clone());
            self.certifications_in_flight.insert(key);
        }
        let tx = self.tx.clone();
        let chunk_size = listed_certs
            .len()
            .div_ceil(MAX_CERTIFICATION_PREFETCH_WORKERS)
            .max(1);
        for batch in listed_certs.chunks(chunk_size) {
            let batch = batch.to_vec();
            let tx = tx.clone();
            thread::spawn(move || {
                for (kind, id, query) in batch {
                    let cert = details_enrichment::fetch_certification(&query);
                    if tx
                        .send_blocking(Message::CertificationPrefetched(kind, id, cert))
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
    }

    pub fn navigate_root(&mut self, page: Page) {
        self.nav_history.clear();
        if page == Page::Search {
            self.open_search();
            return;
        }
        self.load_page(page);
    }

    pub fn navigate(&mut self, page: Page) {
        if page == Page::Search {
            self.open_search();
            return;
        }
        if self.screen.page != page {
            self.nav_history.record(self.screen.clone());
        }
        self.load_page(page);
        if matches!(page, Page::Library | Page::WatchStats) && self.data.sync_account.is_some() {
            self.sync_pull_background();
        }
    }

    pub fn search(&mut self) {
        let query = self.input.trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.remember_search(&query);

        if self.screen.page == Page::Search
            && self.screen.query == query
            && !self.screen.shelves.is_empty()
            && !self.screen.shelves.iter().any(|s| s.error.is_some())
        {
            self.dropdown = Dropdown::None;
            self.active_input = ActiveInput::Search;
            self.input = query.clone();
            self.search_state.reset(query.len());
            return;
        }

        if self.screen.page == Page::Search
            && (self.screen.query.is_empty() || self.screen.query == query)
        {
            self.reset(Page::Search);
        } else {
            self.push(Page::Search);
        }
        self.active_input = ActiveInput::Search;
        self.input = query.clone();
        self.search_state.reset(query.len());
        self.screen.query = query;
        let choices: Vec<_> = self
            .search_catalogs()
            .map(|(i, c)| (i, c.clone()))
            .collect();
        for (i, c) in choices {
            self.add_row(i, c)
        }
    }

    pub fn discover(&mut self, i: usize, c: Catalog, genre: String) {
        let kind = c.kind.clone();
        self.reset(Page::Discover);
        self.screen.discover_type = kind;
        self.screen.discover_selected = 0;
        self.screen.genre = if genre.is_empty() && c.required.iter().any(|v| v == "genre") {
            c.genres.first().cloned().unwrap_or_default()
        } else {
            genre
        };
        self.add_row(i, c);
    }

    pub fn add_row(&mut self, i: usize, catalog: Catalog) {
        let index = self.screen.shelves.len();
        let more = catalog.paginate;
        self.screen.shelves.push(Shelf {
            addon: i,
            catalog,
            items: vec![],
            error: None,
            loading: true,
            more,
        });
        self.load(index)
    }

    pub fn load(&mut self, index: usize) {
        let Some(row) = self.screen.shelves.get_mut(index) else {
            return;
        };
        let Some(addon) = self.data.addons.get(row.addon).cloned() else {
            row.loading = false;
            row.more = false;
            return;
        };
        row.loading = true;
        row.error = None;
        let catalog = row.catalog.clone();
        let skip = row.items.len();
        let g = self.generation;
        let query = self.screen.query.clone();
        let genre = self.screen.genre.clone();
        self.task(move || Message::Shelf(g, index, addon.catalog(&catalog, &query, &genre, skip)));
    }

    pub(super) fn has_remote_meta_addon(&self, meta: &Meta) -> bool {
        let supports = |kind: &str, id: &str| {
            self.data
                .addons
                .iter()
                .any(|addon| addon.supports("meta", kind, id) && !http::is_loopback_url(&addon.url))
        };
        supports(&meta.kind, &meta.id)
            || meta
                .imdb_id()
                .is_some_and(|id| supports(&meta.kind, id.as_str()))
    }

    pub(super) fn maybe_fetch_cast_photos(&mut self, meta: &Meta) {
        if meta.local.is_some() || !self.has_remote_meta_addon(meta) {
            return;
        }
        let names = details_enrichment::missing_cast_photo_names(
            meta,
            self.screen.details_enrichment.as_ref(),
            &self.screen.details_cast_photos_requested,
        );
        if names.is_empty() {
            return;
        }
        for name in &names {
            self.screen
                .details_cast_photos_requested
                .insert(name.to_ascii_lowercase());
        }
        let known = details_enrichment::resolve_cast(&names, details_enrichment::known_cast_photos);
        if !known.is_empty() {
            let complete = known.iter().all(|member| member.photo.is_some());
            self.screen
                .details_enrichment
                .get_or_insert_default()
                .merge(details_enrichment::DetailsEnrichment {
                    cast: known,
                    ..Default::default()
                });
            if complete {
                return;
            }
        }
        let g = self.generation;
        let meta_id = meta.id.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let members = details_enrichment::fetch_cast_photos(&names);
            if !members.is_empty() {
                let _ = tx.send_blocking(Message::CastPhotosEnriched(g, meta_id, members));
            }
        });
    }

    pub(super) fn maybe_fetch_details_enrichment(&mut self, meta: &Meta) {
        if meta.local.is_some() || !self.has_remote_meta_addon(meta) {
            return;
        }
        let is_series = meta.kind == "series" || !meta.videos.is_empty();
        if is_series && !self.screen.details_enrichment_requested {
            if self
                .series_posters_in_flight
                .contains(&(meta.kind.clone(), meta.id.clone()))
            {
                self.screen.details_enrichment_requested = true;
                self.screen.details_enrichment_in_flight = true;
                return;
            }
            if let Some(imdb_id) = details_enrichment::resolve_imdb_id(meta) {
                if let Some(cached) = details_enrichment::cached_tvmaze_enrichment(&imdb_id) {
                    self.screen.details_enrichment_requested = true;
                    self.screen.details_enrichment_in_flight = false;
                    let posters = cached.season_posters.clone();
                    if self
                        .data
                        .merge_saved_season_posters(&meta.kind, &meta.id, &posters)
                    {
                        self.save();
                    }
                    for url in posters.values() {
                        self.request_art_prefetch_in(url, ArtBucket::Poster);
                    }
                    if let Some(current_meta) = self
                        .screen
                        .title
                        .clone()
                        .filter(|m| m.kind == meta.kind && m.id == meta.id)
                    {
                        let mut updated = (*current_meta).clone();
                        if store::merge_season_posters_into_meta(&mut updated, &posters) {
                            self.screen.title = Some(Arc::new(updated));
                        }
                        let current = self.screen.title.clone().unwrap_or(current_meta);
                        self.screen
                            .details_enrichment
                            .get_or_insert_default()
                            .merge(cached);
                        self.maybe_fetch_cast_photos(&current);
                    }
                    return;
                }
                self.screen.details_enrichment_requested = true;
                self.screen.details_enrichment_in_flight = true;
                let g = self.generation;
                let meta_id = meta.id.clone();
                let tx = self.tx.clone();
                thread::spawn(move || {
                    let enrichment = details_enrichment::fetch_tvmaze_enrichment(&imdb_id);
                    let _ = tx.send_blocking(Message::DetailsEnriched(g, meta_id, enrichment));
                });
                return;
            }
        }
        if !self.screen.details_enrichment_in_flight {
            self.maybe_fetch_cast_photos(meta);
        }
    }

    pub(super) fn maybe_fetch_certification(&mut self, meta: &Meta) {
        if meta.local.is_some()
            || !self.has_remote_meta_addon(meta)
            || self.screen.details_certification_requested
        {
            return;
        }
        if meta
            .certification
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
        {
            return;
        }
        if self
            .certifications_in_flight
            .contains(&(meta.kind.clone(), meta.id.clone()))
        {
            self.screen.details_certification_requested = true;
            return;
        }
        let Some(query) = details_enrichment::CertificationQuery::from_meta(meta) else {
            return;
        };
        self.screen.details_certification_requested = true;
        let g = self.generation;
        let meta_id = meta.id.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let cert = details_enrichment::fetch_certification(&query);
            let _ = tx.send_blocking(Message::CertificationEnriched(g, meta_id, cert));
        });
    }

    pub(crate) fn fetch_details_meta(&mut self, m: Meta) {
        self.maybe_fetch_details_enrichment(&m);
        let g = self.generation;
        let addons = self.data.addons.clone();
        let request = MetaRequest::from_meta(&m);
        self.screen.pending = 1;
        self.task(move || {
            Message::Details(
                g,
                addon::fetch_meta_from_addons(&addons, &request).map(Box::new),
            )
        });
    }

    pub(super) fn open_details(&mut self, m: Meta, prefetch_video: Option<String>) {
        let m = self
            .data
            .saved_meta(&m.kind, &m.id)
            .cloned()
            .or_else(|| self.take_prefetched_meta(&m))
            .unwrap_or(m);
        self.push(Page::Details);
        let arc = Arc::new(m.clone());
        self.screen.title = Some(arc.clone());
        if !m.videos.is_empty() {
            let last = self
                .data
                .history
                .iter()
                .find(|e| e.meta.kind == m.kind && e.meta.id == m.id);
            self.screen.season = prefetch_video
                .as_deref()
                .and_then(|vid| m.videos.iter().find(|v| v.id == vid))
                .or_else(|| {
                    m.videos
                        .iter()
                        .find(|v| last.is_some_and(|e| e.video_id == v.id))
                })
                .or_else(|| m.videos.iter().find(|v| v.season > 0))
                .or(m.videos.first())
                .map_or(1, |v| v.season);
        }
        if m.local.is_some() {
            if let Some(video_id) = prefetch_video {
                self.screen.video = video_id;
            }
            return;
        }
        self.fetch_details_meta(m.clone());
        if let Some(video_id) = prefetch_video.or_else(|| auto_prefetch_details_video(&m)) {
            self.open_streams(arc, video_id);
        }
    }

    pub fn details(&mut self, m: Meta) {
        self.open_details(m, None);
    }

    pub fn details_with_episode(&mut self, m: Meta, video_id: String) {
        self.open_details(m, Some(video_id));
    }

    pub fn fetch_streams(&mut self, m: Arc<Meta>, video: String) {
        self.request_streams(m, video, false);
    }

    pub(crate) fn open_streams(&mut self, m: Arc<Meta>, video: String) {
        self.request_streams(m, video, true);
    }

    fn request_streams(&mut self, m: Arc<Meta>, video: String, show_cached: bool) {
        self.streams_generation += 1;
        self.screen.title = Some(m.clone());
        self.screen.video = video.clone();
        self.screen.sources.clear();
        self.screen.subtitles.clear();
        self.screen.errors.clear();
        self.screen.details_addon_filter = None;
        self.screen.torbox_only = false;
        self.screen.streams_pending = 0;
        self.screen.waiting_subs = 0;
        self.screen.selected = None;
        self.screen.autoplay_group = None;

        if let Some(path) = &m.local {
            if !path.is_file() {
                self.show_toast("The local file is no longer available.");
                return;
            }
            if let Ok(url) = url::Url::from_file_path(path) {
                self.play(Stream {
                    binge_group: None,
                    name: "Local file".into(),
                    description: path.display().to_string(),
                    label: m.name.clone(),
                    source: addon::StreamSource::Direct(url),
                    informational: false,
                    headers: Default::default(),
                    subtitles: vec![],
                });
            }
            return;
        }
        let g = self.streams_generation;
        let mut ready = Vec::new();
        for (provider, a) in self.data.addons.iter().enumerate() {
            if a.supports("stream", &m.kind, &video) {
                self.screen.streams_pending += 1;
                if show_cached && let Some(streams) = a.cached_streams(&m.kind, &video) {
                    ready.push(Message::Sources(g, provider, Ok(streams)));
                } else {
                    let (a, kind, id) = (a.clone(), m.kind.clone(), video.clone());
                    self.task(move || Message::Sources(g, provider, a.streams(&kind, &id)));
                }
            }
            if a.supports("subtitles", &m.kind, &video) {
                self.screen.waiting_subs += 1;
                let (a, kind, id) = (a.clone(), m.kind.clone(), video.clone());
                self.task(move || Message::Subs(g, id.clone(), a.subtitles(&kind, &id)));
            }
        }
        for message in ready {
            self.receive(message);
        }
    }

    pub fn open_continue_watching_details(&mut self, target: &ContinueWatchingTarget) {
        self.card_context_menu = None;
        let meta = self
            .data
            .history
            .iter()
            .find(|h| {
                h.meta.kind == target.kind
                    && h.meta.id == target.id
                    && h.video_id == target.video_id
                    && !h.watched
            })
            .or_else(|| {
                self.data.history.iter().find(|h| {
                    h.meta.kind == target.kind
                        && h.meta.id == target.id
                        && h.video_id == target.video_id
                })
            })
            .map(|h| self.data.resolve_entry_meta(h).clone());
        if let Some(meta) = meta {
            self.details(meta);
        }
    }

    pub fn dismiss_continue_watching(
        &mut self,
        target: &ContinueWatchingTarget,
        scope: ContinueWatchingDismissScope,
    ) {
        self.card_context_menu = None;
        let now_ms = chrono::Utc::now().timestamp_millis();
        let tombstones =
            dismiss_continue_watching_history(&mut self.data.history, target, scope, now_ms);
        for record in &tombstones {
            self.data.mark_sync_progress_override_dirty(record.clone());
        }
        self.data
            .prune_saved_meta_if_orphaned(&target.kind, &target.id);
        self.push_records_to_sync(tombstones);
        self.save();
        self.show_toast("Removed from Continue Watching.");
    }

    pub fn open_card_context_menu(
        &mut self,
        target: CardContextMenuTarget,
        position: Point<Pixels>,
    ) {
        self.dropdown = Dropdown::None;
        self.card_context_menu = Some(CardContextMenu { target, position });
    }
}
