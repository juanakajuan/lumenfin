use crate::{
    addon::{Addon, Meta, Stream, is_addon_in_failure_cooldown},
    media_id::contains_ascii_ignore_case,
    store::{Entry, library_key},
};
use std::{
    collections::{BTreeSet, HashSet, VecDeque},
    sync::{Condvar, Mutex},
    thread,
    time::Duration,
};

pub const MAX_RELEASE_CHECKS: usize = 20;
pub const RELEASE_POLL_INTERVAL: Duration = Duration::from_secs(30 * 60);
pub const RELEASE_STARTUP_DELAY: Duration = Duration::from_secs(10);

const RELEASE_CHECK_WORKERS: usize = 24;
const MAX_IN_FLIGHT_PER_ADDON: usize = 4;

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

fn select_release_check_addon_indices(addons: &[Addon], kind: &str, video_id: &str) -> Vec<usize> {
    let capable: Vec<usize> = addons
        .iter()
        .enumerate()
        .filter_map(|(idx, addon)| addon.supports("stream", kind, video_id).then_some(idx))
        .collect();
    let aiostreams: Vec<usize> = capable
        .iter()
        .copied()
        .filter(|&idx| addons[idx].is_aiostreams())
        .collect();
    if !aiostreams.is_empty() {
        aiostreams
    } else {
        capable
    }
}

#[cfg(test)]
pub fn select_release_check_addons<'a>(
    addons: &'a [Addon],
    kind: &str,
    video_id: &str,
) -> Vec<&'a Addon> {
    select_release_check_addon_indices(addons, kind, video_id)
        .into_iter()
        .map(|idx| &addons[idx])
        .collect()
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

#[derive(Clone, Copy)]
struct ReleaseFetchTask {
    target_idx: usize,
    slot_idx: usize,
    addon_idx: usize,
}

struct ReleaseSchedulerState {
    pending: VecDeque<ReleaseFetchTask>,
    in_flight_per_addon: Vec<usize>,
}

struct InFlightGuard<'a> {
    scheduler: &'a (Mutex<ReleaseSchedulerState>, Condvar),
    addon_idx: usize,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        let (lock, cvar) = self.scheduler;
        if let Ok(mut state) = lock.lock() {
            state.in_flight_per_addon[self.addon_idx] =
                state.in_flight_per_addon[self.addon_idx].saturating_sub(1);
            cvar.notify_all();
        }
    }
}

fn target_has_other_healthy_addon(
    selected_for_target: &[usize],
    addon_idx: usize,
    addons: &[Addon],
) -> bool {
    selected_for_target.iter().any(|&other| {
        other != addon_idx && !is_addon_in_failure_cooldown(&addons[other].url, "stream")
    })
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

    let selected_by_target: Vec<Vec<usize>> = targets
        .iter()
        .map(|target| {
            select_release_check_addon_indices(addons, &target.meta.kind, &target.video_id)
        })
        .collect();

    let mut pending = VecDeque::new();
    let mut slot_results: Vec<Vec<Mutex<Option<Vec<Stream>>>>> =
        Vec::with_capacity(targets.len());
    for (target_idx, selected) in selected_by_target.iter().enumerate() {
        let mut target_slots = Vec::with_capacity(selected.len());
        for (slot_idx, &addon_idx) in selected.iter().enumerate() {
            target_slots.push(Mutex::new(None));
            pending.push_back(ReleaseFetchTask {
                target_idx,
                slot_idx,
                addon_idx,
            });
        }
        slot_results.push(target_slots);
    }

    let total_tasks = pending.len();
    if total_tasks > 0 {
        let worker_count = total_tasks.min(RELEASE_CHECK_WORKERS);
        let scheduler = (
            Mutex::new(ReleaseSchedulerState {
                pending,
                in_flight_per_addon: vec![0; addons.len()],
            }),
            Condvar::new(),
        );

        thread::scope(|scope| {
            for _ in 0..worker_count {
                let scheduler = &scheduler;
                let targets = &targets;
                let selected_by_target = &selected_by_target;
                let slot_results = &slot_results;
                scope.spawn(move || {
                    loop {
                        let next_task = {
                            let (lock, cvar) = scheduler;
                            let Ok(mut state) = lock.lock() else {
                                break;
                            };
                            loop {
                                let mut picked = None;
                                let mut idx = 0usize;
                                while idx < state.pending.len() {
                                    let task = state.pending[idx];
                                    if is_addon_in_failure_cooldown(
                                        &addons[task.addon_idx].url,
                                        "stream",
                                    ) && target_has_other_healthy_addon(
                                            &selected_by_target[task.target_idx],
                                            task.addon_idx,
                                            addons,
                                        )
                                    {
                                        state.pending.remove(idx);
                                        continue;
                                    }
                                    if state.in_flight_per_addon[task.addon_idx]
                                        < MAX_IN_FLIGHT_PER_ADDON
                                    {
                                        state.pending.remove(idx);
                                        state.in_flight_per_addon[task.addon_idx] += 1;
                                        picked = Some(task);
                                        break;
                                    }
                                    idx += 1;
                                }
                                if picked.is_some() || state.pending.is_empty() {
                                    break picked;
                                }
                                let Ok(guard) = cvar.wait(state) else {
                                    break None;
                                };
                                state = guard;
                            }
                        };

                        let Some(task) = next_task else {
                            break;
                        };
                        let _guard = InFlightGuard {
                            scheduler,
                            addon_idx: task.addon_idx,
                        };
                        let target = &targets[task.target_idx];
                        let addon = &addons[task.addon_idx];
                        if let Ok(streams) =
                            addon.streams_for_release_check(&target.meta.kind, &target.video_id)
                            && let Ok(mut slot) = slot_results[task.target_idx][task.slot_idx].lock()
                        {
                            *slot = Some(streams);
                        }
                    }
                });
            }
        });
    }

    let mut available = Vec::new();
    let mut failed = 0usize;
    for (target_idx, target) in targets.iter().enumerate() {
        let selected = &selected_by_target[target_idx];
        if selected.is_empty() {
            failed += 1;
            continue;
        }
        let mut batches = Vec::new();
        let mut succeeded = 0usize;
        for (slot_idx, &addon_idx) in selected.iter().enumerate() {
            let streams = slot_results[target_idx][slot_idx]
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());
            if let Some(streams) = streams {
                succeeded += 1;
                batches.push((addons[addon_idx].name.clone(), streams));
            }
        }
        if succeeded == 0 {
            failed += 1;
            continue;
        }
        if let Some(item) = evaluate_release_streams(target, &batches) {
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
    fn flattens_release_checks_and_skips_failed_addon_after_cooldown() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let bad_hits = Arc::new(AtomicUsize::new(0));
        let good_hits = Arc::new(AtomicUsize::new(0));
        let bad_srv = Arc::clone(&bad_hits);
        let good_srv = Arc::clone(&good_hits);

        thread::spawn(move || {
            while let Ok((mut conn, _)) = server.accept() {
                let bad_srv = Arc::clone(&bad_srv);
                let good_srv = Arc::clone(&good_srv);
                thread::spawn(move || {
                    let mut reader = BufReader::new(conn.try_clone().unwrap());
                    let mut req_line = String::new();
                    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
                        return;
                    }
                    for line in reader.lines() {
                        if line.unwrap_or_default().is_empty() {
                            break;
                        }
                    }
                    let (status, body) = if req_line.contains("/bad/stream/") {
                        bad_srv.fetch_add(1, Ordering::AcqRel);
                        thread::sleep(Duration::from_millis(120));
                        ("504 Gateway Timeout", r#"{"error":"timeout"}"#.to_owned())
                    } else {
                        good_srv.fetch_add(1, Ordering::AcqRel);
                        thread::sleep(Duration::from_millis(15));
                        (
                            "200 OK",
                            json!({
                                "streams": [{
                                    "name": "1080p WEB-DL",
                                    "url": "https://cdn.example/movie.mkv"
                                }]
                            })
                            .to_string(),
                        )
                    };
                    let _ = write!(
                        conn,
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });

        let addons = vec![
            sample_stream_addon("Bad Addon", &format!("http://{addr}/bad/manifest.json")),
            sample_stream_addon("Good One", &format!("http://{addr}/good1/manifest.json")),
            sample_stream_addon("Good Two", &format!("http://{addr}/good2/manifest.json")),
        ];
        let targets: Vec<ReleaseTarget> = (0..10)
            .map(|i| {
                let movie = sample_movie(&format!("tt8800{i:02}"), &format!("Movie {i:02}"));
                ReleaseTarget {
                    key: library_key(&movie.kind, &movie.id),
                    video_id: movie.video_id().to_owned(),
                    meta: movie,
                }
            })
            .collect();

        let report = check_release_availability(targets, &addons);
        assert_eq!(report.checked, 10);
        assert_eq!(report.failed, 0);
        assert_eq!(report.available.len(), 10);
        assert_eq!(report.available[0].addon_names, vec!["Good One", "Good Two"]);
        assert_eq!(good_hits.load(Ordering::Acquire), 20);
        assert!(bad_hits.load(Ordering::Acquire) <= MAX_IN_FLIGHT_PER_ADDON);
    }
}
