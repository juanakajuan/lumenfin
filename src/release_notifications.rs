use crate::{
    addon::{Addon, Meta, Stream},
    store::{Entry, library_key},
};
use std::{
    collections::{BTreeSet, HashSet},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

pub const MAX_RELEASE_CHECKS: usize = 20;
pub const RELEASE_POLL_INTERVAL: Duration = Duration::from_secs(30 * 60);
pub const RELEASE_STARTUP_DELAY: Duration = Duration::from_secs(10);

const RELEASE_CHECK_WORKERS: usize = 4;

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
    let is_series = meta.kind == "series" || !meta.videos.is_empty();
    !is_series && meta.local.is_none()
}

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

fn label_contains_ascii_ignore_case(label: &str, needle: &str) -> bool {
    let hay = label.as_bytes();
    let pat = needle.as_bytes();
    if pat.is_empty() || hay.len() < pat.len() {
        return false;
    }
    hay.windows(pat.len())
        .any(|w| w.eq_ignore_ascii_case(pat))
}

pub fn detect_best_quality(streams: &[&Stream]) -> Option<String> {
    let mut has_1080p = false;
    let mut has_720p = false;
    for stream in streams {
        let label = &stream.label;
        if label_contains_ascii_ignore_case(label, "2160p")
            || label_contains_ascii_ignore_case(label, "4k")
            || label_contains_ascii_ignore_case(label, "uhd")
        {
            return Some("4K".into());
        }
        if label_contains_ascii_ignore_case(label, "1080p") {
            has_1080p = true;
        } else if label_contains_ascii_ignore_case(label, "720p") {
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
            .any(|name| label_contains_ascii_ignore_case(name, "aiostreams"));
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

    let worker_count = checked.min(RELEASE_CHECK_WORKERS);
    let next_index = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, ReleaseAvailability)>> = Mutex::new(Vec::new());

    thread::scope(|scope| {
        for _ in 0..worker_count {
            let targets = &targets;
            let next_index = &next_index;
            let failed = &failed;
            let results = &results;
            scope.spawn(move || {
                loop {
                    let idx = next_index.fetch_add(1, Ordering::Relaxed);
                    let Some(target) = targets.get(idx) else {
                        break;
                    };
                    let selected =
                        select_release_check_addons(addons, &target.meta.kind, &target.video_id);
                    if selected.is_empty() {
                        failed.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    let mut batches = Vec::new();
                    let mut succeeded = 0usize;
                    for addon in selected {
                        if let Ok(streams) = addon.streams(&target.meta.kind, &target.video_id) {
                            succeeded += 1;
                            batches.push((addon.name.clone(), streams));
                        }
                    }
                    if succeeded == 0 {
                        failed.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    if let Some(availability) = evaluate_release_streams(target, &batches)
                        && let Ok(mut guard) = results.lock()
                    {
                        guard.push((idx, availability));
                    }
                }
            });
        }
    });

    let mut ordered = results.into_inner().unwrap_or_default();
    ordered.sort_by_key(|(idx, _)| *idx);
    ReleaseCheckReport {
        available: ordered.into_iter().map(|(_, item)| item).collect(),
        checked,
        failed: failed.load(Ordering::Relaxed),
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
        sync::Arc,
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
        Stream {
            binge_group: None,
            name: label.into(),
            description: String::new(),
            label: label.into(),
            url: Url::parse(url).unwrap(),
            external,
            informational,
            headers: BTreeMap::new(),
            subtitles: vec![],
        }
    }

    #[test]
    fn aiostreams_detection_and_addon_preference() {
        let scraper = sample_stream_addon(
            "Torrentio",
            "https://torrentio.example/manifest.json",
        );
        let aio_by_name = sample_stream_addon(
            "AIOStreams Nightly",
            "https://custom.example/stremio/user/manifest.json",
        );
        let aio_by_host = sample_stream_addon(
            "My Proxy",
            "https://aiostreams.elfhosted.com/manifest.json",
        );
        let aio_by_path = sample_stream_addon(
            "Custom",
            "https://proxy.example/aiostreams/config/manifest.json",
        );

        assert!(!scraper.is_aiostreams());
        assert!(aio_by_name.is_aiostreams());
        assert!(aio_by_host.is_aiostreams());
        assert!(aio_by_path.is_aiostreams());

        let addons_with_aio = vec![scraper.clone(), aio_by_name.clone()];
        let selected = select_release_check_addons(&addons_with_aio, "movie", "tt1234567");
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "AIOStreams Nightly");

        let addons_without_aio = vec![scraper.clone()];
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
        let error_card = sample_stream(
            "Error",
            "https://aiostreams.example/err",
            false,
            true,
        );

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

        let first_report = check_release_availability(vec![target.clone()], std::slice::from_ref(&addon));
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
}
