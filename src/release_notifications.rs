use crate::{
    addon::{self, Addon, Meta, Stream},
    media_id::contains_ascii_ignore_case,
    store::{Entry, library_key},
};
use std::{
    collections::{BTreeSet, HashSet, VecDeque},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::Duration,
};

pub const MAX_RELEASE_CHECKS: usize = 20;
pub const RELEASE_POLL_INTERVAL: Duration = Duration::from_secs(30 * 60);
pub const RELEASE_STARTUP_DELAY: Duration = Duration::from_secs(10);

const RELEASE_CHECK_WORKERS: usize = 48;
const MAX_CONCURRENT_PER_ADDON: usize = 6;

#[derive(Clone, Debug)]
pub struct ReleaseTarget {
    pub key: String,
    pub meta: Meta,
    pub video_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAvailability {
    pub key: String,
    pub meta_name: String,
    pub meta_kind: String,
    pub meta_id: String,
    pub playable_count: usize,
    pub torbox_count: usize,
    pub addon_names: Vec<String>,
    pub best_quality: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ReleaseCheckReport {
    pub available: Vec<ReleaseAvailability>,
    pub checked: usize,
    pub failed: usize,
}

pub fn is_movie_release_candidate(meta: &Meta) -> bool {
    meta.is_movie_candidate()
}

#[cfg(test)]
pub fn select_release_check_addons<'a>(
    addons: &'a [Addon],
    kind: &str,
    video_id: &str,
) -> Vec<&'a Addon> {
    let capable: Vec<&'a Addon> = addons
        .iter()
        .filter(|addon| addon.supports("stream", kind, video_id))
        .collect();
    let aiostreams: Vec<&'a Addon> = capable
        .iter()
        .copied()
        .filter(|addon| addon.is_aiostreams())
        .collect();
    if !aiostreams.is_empty() {
        aiostreams
    } else {
        capable
    }
}

pub fn collect_pending_release_targets(
    library: &[Meta],
    history: &[Entry],
    subscribed: &BTreeSet<String>,
    already_notified: &BTreeSet<String>,
    only_key: Option<&str>,
) -> Vec<ReleaseTarget> {
    if subscribed.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut targets = Vec::new();

    for meta in library {
        if !is_movie_release_candidate(meta) {
            continue;
        }
        let key = library_key(&meta.kind, &meta.id);
        if !subscribed.contains(&key) || already_notified.contains(&key) {
            continue;
        }
        if let Some(filter_key) = only_key
            && key != filter_key
        {
            continue;
        }
        let video_id = meta.video_id();
        let watched = history.iter().any(|entry| {
            entry.watched
                && entry.meta.kind == meta.kind
                && (entry.meta.id == meta.id || entry.video_id == video_id)
        });
        if watched || !seen.insert(key.clone()) {
            continue;
        }
        targets.push(ReleaseTarget {
            key,
            meta: meta.clone(),
            video_id: video_id.to_owned(),
        });
    }

    targets.sort_by(|a, b| {
        a.meta
            .name
            .to_lowercase()
            .cmp(&b.meta.name.to_lowercase())
            .then_with(|| a.key.cmp(&b.key))
    });
    targets.truncate(MAX_RELEASE_CHECKS);
    targets
}

pub fn detect_best_quality(streams: &[&Stream]) -> Option<String> {
    let mut has_1080p = false;
    let mut has_720p = false;
    for stream in streams {
        let label = &stream.label;
        if contains_ascii_ignore_case(label, "2160p")
            || contains_ascii_ignore_case(label, "4k")
            || contains_ascii_ignore_case(label, "uhd")
        {
            return Some("4K".into());
        }
        if contains_ascii_ignore_case(label, "1080p") {
            has_1080p = true;
        } else if contains_ascii_ignore_case(label, "720p") {
            has_720p = true;
        }
    }
    if has_1080p {
        Some("1080p".into())
    } else if has_720p {
        Some("720p".into())
    } else {
        None
    }
}

pub fn evaluate_release_streams(
    target: &ReleaseTarget,
    addon_batches: &[(String, Vec<Stream>)],
) -> Option<ReleaseAvailability> {
    let mut playable: Vec<&Stream> = Vec::new();
    let mut torbox_count = 0usize;
    let mut addon_names: Vec<String> = Vec::new();

    for (addon_name, streams) in addon_batches {
        let mut contributed = false;
        for stream in streams {
            if !stream.is_playable_release_stream() {
                continue;
            }
            contributed = true;
            if stream.is_torbox() {
                torbox_count += 1;
            }
            playable.push(stream);
        }
        let trimmed = addon_name.trim();
        if contributed
            && !trimmed.is_empty()
            && !addon_names.iter().any(|existing| existing == trimmed)
        {
            addon_names.push(trimmed.to_owned());
        }
    }

    if playable.is_empty() {
        return None;
    }

    let best_quality = detect_best_quality(&playable);
    Some(ReleaseAvailability {
        key: target.key.clone(),
        meta_name: target.meta.name.clone(),
        meta_kind: target.meta.kind.clone(),
        meta_id: target.meta.id.clone(),
        playable_count: playable.len(),
        torbox_count,
        addon_names,
        best_quality,
    })
}

pub fn notification_text(available: &[ReleaseAvailability]) -> Option<(String, String)> {
    let first = available.first()?;
    if available.len() == 1 {
        let has_aiostreams = first
            .addon_names
            .iter()
            .any(|name| contains_ascii_ignore_case(name, "aiostreams"));
        let source = if first.torbox_count > 0 && has_aiostreams {
            "TorBox (AIOStreams)".to_owned()
        } else if first.torbox_count > 0 {
            "TorBox".to_owned()
        } else if !first.addon_names.is_empty() {
            first.addon_names.join(", ")
        } else {
            "installed add-ons".to_owned()
        };
        let quality_prefix = match first.best_quality.as_deref() {
            Some(q) => format!("{q} ready via {source}"),
            None => format!("Ready via {source}"),
        };
        let stream_word = if first.playable_count == 1 {
            "stream"
        } else {
            "streams"
        };
        let summary = format!("Digital release available: {}", first.meta_name);
        let body = format!("{quality_prefix} · {} {stream_word}", first.playable_count);
        Some((summary, body))
    } else {
        let summary = format!("{} digital releases available", available.len());
        let body = format!(
            "{} and {} more are ready to watch",
            first.meta_name,
            available.len() - 1
        );
        Some((summary, body))
    }
}

struct TargetProgress {
    remaining: usize,
    succeeded: usize,
    found_playable: bool,
    resolved: bool,
    batches: Vec<(String, Vec<Stream>)>,
}

struct ReleaseSchedulerState {
    jobs: VecDeque<(usize, usize)>,
    addon_in_flight: Vec<usize>,
    targets: Vec<TargetProgress>,
    resolved_targets: usize,
    active_targets: usize,
}

struct ReleaseScheduler {
    state: Mutex<ReleaseSchedulerState>,
    work_cv: Condvar,
    done_cv: Condvar,
}

struct JobGuard<'a> {
    scheduler: &'a ReleaseScheduler,
    target_idx: usize,
    addon_idx: usize,
    completed: bool,
}

impl Drop for JobGuard<'_> {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        let mut guard = self
            .scheduler
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.addon_in_flight[self.addon_idx] =
            guard.addon_in_flight[self.addon_idx].saturating_sub(1);
        let target = &mut guard.targets[self.target_idx];
        target.remaining = target.remaining.saturating_sub(1);
        if target.remaining == 0 && !target.resolved {
            target.resolved = true;
            guard.resolved_targets += 1;
        }
        let all_done = guard.resolved_targets >= guard.active_targets;
        drop(guard);
        self.scheduler.work_cv.notify_all();
        if all_done {
            self.scheduler.done_cv.notify_all();
        }
    }
}

fn select_release_check_addon_indices(addons: &[Addon], kind: &str, video_id: &str) -> Vec<usize> {
    let capable: Vec<usize> = addons
        .iter()
        .enumerate()
        .filter(|(_, addon)| addon.supports("stream", kind, video_id))
        .map(|(idx, _)| idx)
        .collect();
    let aiostreams: Vec<usize> = capable
        .iter()
        .copied()
        .filter(|&idx| addons[idx].is_aiostreams())
        .collect();
    let mut selected = if !aiostreams.is_empty() {
        aiostreams
    } else {
        capable
    };
    selected.sort_by_key(|&idx| u8::from(addon::is_addon_circuit_open(addons[idx].url.as_str())));
    selected
}

pub fn check_release_availability(
    targets: Vec<ReleaseTarget>,
    addons: &[Addon],
) -> ReleaseCheckReport {
    let checked = targets.len();
    if checked == 0 {
        return ReleaseCheckReport::default();
    }
    if addons.is_empty() {
        return ReleaseCheckReport {
            available: Vec::new(),
            checked,
            failed: checked,
        };
    }

    let target_addons: Vec<Vec<usize>> = targets
        .iter()
        .map(|target| {
            select_release_check_addon_indices(addons, &target.meta.kind, &target.video_id)
        })
        .collect();

    let mut progress = Vec::with_capacity(targets.len());
    let mut active_targets = 0usize;
    let mut pre_failed = 0usize;
    for addon_indices in &target_addons {
        if addon_indices.is_empty() {
            pre_failed += 1;
            progress.push(TargetProgress {
                remaining: 0,
                succeeded: 0,
                found_playable: false,
                resolved: true,
                batches: Vec::new(),
            });
        } else {
            active_targets += 1;
            progress.push(TargetProgress {
                remaining: addon_indices.len(),
                succeeded: 0,
                found_playable: false,
                resolved: false,
                batches: Vec::new(),
            });
        }
    }

    if active_targets == 0 {
        return ReleaseCheckReport {
            available: Vec::new(),
            checked,
            failed: pre_failed,
        };
    }

    let mut jobs = VecDeque::new();
    let max_rounds = target_addons.iter().map(Vec::len).max().unwrap_or(0);
    for round in 0..max_rounds {
        for (target_idx, addon_indices) in target_addons.iter().enumerate() {
            if let Some(&addon_idx) = addon_indices.get(round) {
                jobs.push_back((target_idx, addon_idx));
            }
        }
    }

    let worker_count = jobs.len().clamp(1, RELEASE_CHECK_WORKERS);
    let scheduler = Arc::new(ReleaseScheduler {
        state: Mutex::new(ReleaseSchedulerState {
            jobs,
            addon_in_flight: vec![0; addons.len()],
            targets: progress,
            resolved_targets: 0,
            active_targets,
        }),
        work_cv: Condvar::new(),
        done_cv: Condvar::new(),
    });
    let shared_targets = Arc::new(targets);
    let shared_addons = Arc::new(addons.to_vec());

    for _ in 0..worker_count {
        let scheduler = Arc::clone(&scheduler);
        let shared_targets = Arc::clone(&shared_targets);
        let shared_addons = Arc::clone(&shared_addons);
        thread::spawn(move || {
            loop {
                let next_job = {
                    let mut guard = scheduler.state.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if guard.resolved_targets >= guard.active_targets {
                            break None;
                        }
                        let mut picked = None;
                        let mut idx = 0usize;
                        while idx < guard.jobs.len() {
                            let (t_idx, a_idx) = guard.jobs[idx];
                            if guard.targets[t_idx].found_playable {
                                guard.jobs.remove(idx);
                                continue;
                            }
                            if guard.addon_in_flight[a_idx] < MAX_CONCURRENT_PER_ADDON {
                                guard.jobs.remove(idx);
                                guard.addon_in_flight[a_idx] += 1;
                                picked = Some((t_idx, a_idx));
                                break;
                            }
                            idx += 1;
                        }
                        if picked.is_some() {
                            break picked;
                        }
                        if guard.jobs.is_empty() {
                            break None;
                        }
                        guard = scheduler
                            .work_cv
                            .wait(guard)
                            .unwrap_or_else(|e| e.into_inner());
                    }
                };

                let Some((target_idx, addon_idx)) = next_job else {
                    break;
                };
                let mut job_guard = JobGuard {
                    scheduler: &scheduler,
                    target_idx,
                    addon_idx,
                    completed: false,
                };
                let target = &shared_targets[target_idx];
                let addon = &shared_addons[addon_idx];
                let fetched = addon.streams_fresh(&target.meta.kind, &target.video_id);
                {
                    let mut guard = scheduler.state.lock().unwrap_or_else(|e| e.into_inner());
                    guard.addon_in_flight[addon_idx] =
                        guard.addon_in_flight[addon_idx].saturating_sub(1);
                    let mut newly_resolved = false;
                    {
                        let entry = &mut guard.targets[target_idx];
                        entry.remaining = entry.remaining.saturating_sub(1);
                        if let Ok(streams) = fetched {
                            entry.succeeded += 1;
                            if !entry.found_playable {
                                let has_playable =
                                    streams.iter().any(Stream::is_playable_release_stream);
                                entry.batches.push((addon.name.clone(), streams));
                                if has_playable {
                                    entry.found_playable = true;
                                    if !entry.resolved {
                                        entry.resolved = true;
                                        newly_resolved = true;
                                    }
                                }
                            }
                        }
                        if entry.remaining == 0 && !entry.resolved {
                            entry.resolved = true;
                            newly_resolved = true;
                        }
                    }
                    if newly_resolved {
                        guard.resolved_targets += 1;
                    }
                    let all_done = guard.resolved_targets >= guard.active_targets;
                    drop(guard);
                    scheduler.work_cv.notify_all();
                    if all_done {
                        scheduler.done_cv.notify_all();
                    }
                }
                job_guard.completed = true;
            }
        });
    }

    let mut guard = scheduler.state.lock().unwrap_or_else(|e| e.into_inner());
    while guard.resolved_targets < guard.active_targets {
        guard = scheduler
            .done_cv
            .wait(guard)
            .unwrap_or_else(|e| e.into_inner());
    }
    scheduler.work_cv.notify_all();

    let mut available = Vec::new();
    let mut failed = pre_failed;
    for (target_idx, entry) in guard.targets.iter().enumerate() {
        if target_addons[target_idx].is_empty() {
            continue;
        }
        if entry.succeeded == 0 {
            failed += 1;
        } else if let Some(item) =
            evaluate_release_streams(&shared_targets[target_idx], &entry.batches)
        {
            available.push(item);
        }
    }

    ReleaseCheckReport {
        available,
        checked,
        failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addon::{Resource, Video};
    use serde_json::json;
    use std::{
        collections::BTreeMap,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        path::PathBuf,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };
    use url::Url;

    fn sample_movie(id: &str, name: &str) -> Meta {
        Meta {
            id: id.into(),
            kind: "movie".into(),
            name: name.into(),
            ..Default::default()
        }
    }

    fn sample_stream_addon(name: &str, url: &str) -> Addon {
        Addon {
            name: name.into(),
            url: Url::parse(url).unwrap(),
            version: None,
            description: None,
            logo: None,
            types: vec!["movie".into(), "series".into()],
            configurable: false,
            catalogs: vec![],
            resources: vec![Resource {
                name: "stream".into(),
                types: vec!["movie".into(), "series".into()],
                prefixes: vec!["tt".into()],
            }],
        }
    }

    fn sample_stream(label: &str, url: &str, external: bool, informational: bool) -> Stream {
        let parsed = Url::parse(url).unwrap();
        let source = if external {
            crate::addon::StreamSource::External(parsed)
        } else {
            crate::addon::StreamSource::Direct(parsed)
        };
        Stream {
            binge_group: None,
            name: label.into(),
            description: String::new(),
            label: label.into(),
            source,
            informational,
            headers: BTreeMap::new(),
            subtitles: vec![],
        }
    }

    #[test]
    fn aiostreams_detection_and_addon_preference() {
        let scraper = sample_stream_addon("Torrentio", "https://torrentio.example/manifest.json");
        let aio_by_name = sample_stream_addon(
            "AIOStreams Nightly",
            "https://custom.example/stremio/user/manifest.json",
        );
        let aio_by_host =
            sample_stream_addon("My Proxy", "https://aiostreams.elfhosted.com/manifest.json");
        let aio_by_path = sample_stream_addon(
            "Custom",
            "https://proxy.example/aiostreams/config/manifest.json",
        );

        assert!(!scraper.is_aiostreams());
        assert!(aio_by_name.is_aiostreams());
        assert!(aio_by_host.is_aiostreams());
        assert!(aio_by_path.is_aiostreams());

        let addons_with_aio = vec![scraper.clone(), aio_by_name];
        let selected = select_release_check_addons(&addons_with_aio, "movie", "tt1234567");
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "AIOStreams Nightly");

        let addons_without_aio = vec![scraper];
        let fallback = select_release_check_addons(&addons_without_aio, "movie", "tt1234567");
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].name, "Torrentio");
    }

    #[test]
    fn filters_external_and_informational_streams() {
        let movie = sample_movie("tt0133093", "The Matrix");
        let target = ReleaseTarget {
            key: library_key(&movie.kind, &movie.id),
            video_id: movie.video_id().to_owned(),
            meta: movie,
        };

        let stat_card = sample_stream(
            "Digital Release Filter: No digital release yet",
            "https://aiostreams.example/info",
            false,
            true,
        );
        let external_card = sample_stream(
            "Filtered",
            "https://aiostreams.example/details",
            true,
            false,
        );
        let error_card = sample_stream("Error", "https://aiostreams.example/err", false, true);

        assert!(!stat_card.is_playable_release_stream());
        assert!(!external_card.is_playable_release_stream());
        assert!(!error_card.is_playable_release_stream());

        let batches = vec![(
            "AIOStreams".to_owned(),
            vec![stat_card, external_card, error_card],
        )];
        assert!(evaluate_release_streams(&target, &batches).is_none());
    }

    #[test]
    fn evaluates_playable_torbox_aiostreams_release_and_formats_notification() {
        let movie = sample_movie("tt15239678", "Dune: Part Two");
        let target = ReleaseTarget {
            key: library_key(&movie.kind, &movie.id),
            video_id: movie.video_id().to_owned(),
            meta: movie,
        };

        let streams = vec![
            sample_stream(
                "AIOStreams Info",
                "https://aiostreams.example/stat",
                false,
                true,
            ),
            sample_stream(
                "[TB+] 2160p REMUX HDR",
                "https://cdn.torbox.app/stream/dune-4k.mkv",
                false,
                false,
            ),
            sample_stream(
                "[TB+] 1080p WEB-DL",
                "https://cdn.torbox.app/stream/dune-1080p.mkv",
                false,
                false,
            ),
        ];

        let avail = evaluate_release_streams(&target, &[("AIOStreams".into(), streams)]).unwrap();
        assert_eq!(avail.key, library_key("movie", "tt15239678"));
        assert_eq!(avail.meta_name, "Dune: Part Two");
        assert_eq!(avail.playable_count, 2);
        assert_eq!(avail.torbox_count, 2);
        assert_eq!(avail.addon_names, vec!["AIOStreams"]);
        assert_eq!(avail.best_quality.as_deref(), Some("4K"));

        let (summary, body) = notification_text(std::slice::from_ref(&avail)).unwrap();
        assert_eq!(summary, "Digital release available: Dune: Part Two");
        assert_eq!(body, "4K ready via TorBox (AIOStreams) · 2 streams");

        let second = ReleaseAvailability {
            key: library_key("movie", "tt0111161"),
            meta_name: "The Shawshank Redemption".into(),
            meta_kind: "movie".into(),
            meta_id: "tt0111161".into(),
            playable_count: 1,
            torbox_count: 0,
            addon_names: vec!["Comet".into()],
            best_quality: Some("1080p".into()),
        };
        let (multi_summary, multi_body) = notification_text(&[avail, second.clone()]).unwrap();
        assert_eq!(multi_summary, "2 digital releases available");
        assert_eq!(multi_body, "Dune: Part Two and 1 more are ready to watch");

        let (single_other_summary, single_other_body) = notification_text(&[second]).unwrap();
        assert_eq!(
            single_other_summary,
            "Digital release available: The Shawshank Redemption"
        );
        assert_eq!(single_other_body, "1080p ready via Comet · 1 stream");
        assert!(notification_text(&[]).is_none());
    }

    #[test]
    fn collect_pending_targets_filters_and_caps() {
        let mut library = Vec::new();
        let mut subscribed = BTreeSet::new();
        let mut notified = BTreeSet::new();

        let watched_movie = sample_movie("tt0000001", "Watched Movie");
        let notified_movie = sample_movie("tt0000002", "Notified Movie");
        let series = Meta {
            id: "tt0000003".into(),
            kind: "series".into(),
            name: "Series Show".into(),
            videos: vec![Video {
                id: "tt0000003:1:1".into(),
                title: "Pilot".into(),
                season: 1,
                episode: 1,
                ..Default::default()
            }],
            ..Default::default()
        };
        let local_movie = Meta {
            id: "local-1".into(),
            kind: "movie".into(),
            name: "Local Movie".into(),
            local: Some(PathBuf::from("/tmp/movie.mkv")),
            ..Default::default()
        };
        let anime_with_videos = Meta {
            id: "kitsu:1".into(),
            kind: "anime".into(),
            name: "Anime Series".into(),
            videos: vec![Video {
                id: "kitsu:1:1".into(),
                title: "Ep 1".into(),
                season: 1,
                episode: 1,
                ..Default::default()
            }],
            ..Default::default()
        };

        for m in [
            watched_movie.clone(),
            notified_movie.clone(),
            series,
            local_movie,
            anime_with_videos,
        ] {
            subscribed.insert(library_key(&m.kind, &m.id));
            library.push(m);
        }
        notified.insert(library_key(&notified_movie.kind, &notified_movie.id));

        for idx in 0..25 {
            let id = format!("tt90000{idx:02}");
            let name = format!("Pending Movie {idx:02}");
            let m = sample_movie(&id, &name);
            subscribed.insert(library_key(&m.kind, &m.id));
            library.push(m.clone());
            if idx == 0 {
                library.push(m);
            }
        }

        let history = vec![Entry {
            meta: watched_movie.clone(),
            video_id: watched_movie.video_id().to_owned(),
            position: 7200.0,
            duration: 7200.0,
            watched: true,
            times_watched: 1,
            watch_periods: None,
            last_stream: None,
            updated_at: 1,
        }];

        let targets =
            collect_pending_release_targets(&library, &history, &subscribed, &notified, None);
        assert_eq!(targets.len(), MAX_RELEASE_CHECKS);
        assert_eq!(targets[0].meta.id, "tt9000000");
        assert_eq!(targets[MAX_RELEASE_CHECKS - 1].meta.id, "tt9000019");

        let only_key = library_key("movie", "tt9000024");
        let only = collect_pending_release_targets(
            &library,
            &history,
            &subscribed,
            &notified,
            Some(only_key.as_str()),
        );
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].meta.id, "tt9000024");
    }

    #[test]
    fn loopback_aiostreams_statistic_card_then_torbox_4k_release() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let stage = Arc::new(AtomicUsize::new(0));
        let stage_server = Arc::clone(&stage);

        let serve = thread::spawn(move || {
            for _ in 0..3 {
                let (mut conn, _) = server.accept().unwrap();
                let mut reader = BufReader::new(&conn);
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                for line in reader.lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                let body = if request_line.contains("manifest.json") {
                    json!({
                        "id": "aiostreams.local",
                        "name": "AIOStreams",
                        "resources": [{"name": "stream", "types": ["movie"], "idPrefixes": ["tt"]}],
                        "types": ["movie"],
                        "catalogs": []
                    })
                } else if stage_server.load(Ordering::Acquire) == 0 {
                    json!({
                        "streams": [{
                            "name": "AIOStreams",
                            "description": "Filtered by digital release filter",
                            "externalUrl": "https://example.org/digital-release-info",
                            "streamData": {
                                "type": "statistic"
                            }
                        }]
                    })
                } else {
                    json!({
                        "streams": [
                            {
                                "name": "AIOStreams Stats",
                                "description": "1 stream found",
                                "url": "https://example.org/info",
                                "streamData": {
                                    "type": "info"
                                }
                            },
                            {
                                "name": "[TB] TorBox 4K",
                                "description": "Movie.2026.2160p.WEB-DL.mkv",
                                "url": "https://cdn.torbox.app/v1/stream/movie-4k.mkv"
                            }
                        ]
                    })
                };
                let payload = body.to_string();
                write!(
                    conn,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                )
                .unwrap();
            }
        });

        let addon = Addon::install(&format!("http://{addr}/manifest.json")).unwrap();
        assert!(addon.is_aiostreams());

        let movie = sample_movie("tt2026001", "Upcoming Blockbuster");
        let target = ReleaseTarget {
            key: library_key(&movie.kind, &movie.id),
            video_id: movie.video_id().to_owned(),
            meta: movie,
        };

        let first_report =
            check_release_availability(vec![target.clone()], std::slice::from_ref(&addon));
        assert_eq!(first_report.checked, 1);
        assert_eq!(first_report.failed, 0);
        assert!(first_report.available.is_empty());

        stage.store(1, Ordering::Release);
        let second_report = check_release_availability(vec![target], &[addon]);
        serve.join().unwrap();

        assert_eq!(second_report.checked, 1);
        assert_eq!(second_report.failed, 0);
        assert_eq!(second_report.available.len(), 1);
        let avail = &second_report.available[0];
        assert_eq!(avail.key, library_key("movie", "tt2026001"));
        assert_eq!(avail.playable_count, 1);
        assert_eq!(avail.torbox_count, 1);
        assert_eq!(avail.best_quality.as_deref(), Some("4K"));
        assert_eq!(avail.addon_names, vec!["AIOStreams"]);
    }

    #[test]
    fn release_check_early_exits_without_waiting_for_slow_addon() {
        use std::time::Instant;

        let spawn_addon = |name: &'static str, delay: Duration, playable: bool| {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = server.local_addr().unwrap();
            let handle = thread::spawn(move || {
                for _ in 0..2 {
                    let Ok((mut conn, _)) = server.accept() else {
                        break;
                    };
                    let mut reader = BufReader::new(&conn);
                    let mut line = String::new();
                    let _ = reader.read_line(&mut line);
                    for l in reader.lines() {
                        if l.unwrap_or_default().is_empty() {
                            break;
                        }
                    }
                    let body = if line.contains("manifest.json") {
                        json!({
                            "id": name,
                            "name": name,
                            "resources": [{"name": "stream", "types": ["movie"], "idPrefixes": ["tt"]}],
                            "types": ["movie"],
                            "catalogs": []
                        })
                    } else {
                        if !delay.is_zero() {
                            thread::sleep(delay);
                        }
                        if playable {
                            json!({
                                "streams": [{
                                    "name": "1080p",
                                    "url": "https://cdn.example/movie-1080p.mkv"
                                }]
                            })
                        } else {
                            json!({"streams": []})
                        }
                    };
                    let payload = body.to_string();
                    let _ = write!(
                        conn,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                        payload.len()
                    );
                }
            });
            let addon = Addon::install(&format!("http://{addr}/manifest.json")).unwrap();
            (addon, handle)
        };

        let (slow_addon, slow_h) = spawn_addon("SlowAddon", Duration::from_millis(800), false);
        let (fast_addon, fast_h) = spawn_addon("FastAddon", Duration::from_millis(10), true);
        let movie = sample_movie("tt3030001", "Fast Release");
        let target = ReleaseTarget {
            key: library_key(&movie.kind, &movie.id),
            video_id: movie.video_id().to_owned(),
            meta: movie,
        };

        let started = Instant::now();
        let report = check_release_availability(vec![target], &[slow_addon, fast_addon]);
        let elapsed = started.elapsed();

        assert_eq!(report.checked, 1);
        assert_eq!(report.failed, 0);
        assert_eq!(report.available.len(), 1);
        assert_eq!(report.available[0].addon_names, vec!["FastAddon"]);
        assert!(
            elapsed < Duration::from_millis(400),
            "release check waited for slow addon: {elapsed:?}"
        );
        fast_h.join().unwrap();
        slow_h.join().unwrap();
    }
}
