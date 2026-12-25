use crate::{
    addon::{Addon, Meta, Video},
    http::parallel_map_bounded,
    media_id::cmp_ignore_case,
    store::{Entry, library_key},
};
use chrono::{Datelike, NaiveDate, TimeDelta};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    process::{Command, Stdio},
    sync::Arc,
};

const MAX_SERIES_FETCH: usize = 40;
const FETCH_WORKERS: usize = 4;

#[derive(Clone, Default)]
pub struct CalendarFetchReport {
    pub updated: Vec<(String, String, Vec<Video>)>,
    pub attempted: usize,
    pub failed: usize,
}

#[derive(Clone)]
pub struct CalendarEpisode {
    pub meta: Arc<Meta>,
    pub video_id: String,
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub released: NaiveDate,
    pub watched: bool,
    pub thumbnail: Option<String>,
}

#[derive(Clone, Default)]
pub struct CalendarSnapshot {
    pub has_library_series: bool,
    pub episodes_by_day: BTreeMap<u32, Vec<CalendarEpisode>>,
    pub upcoming: Vec<CalendarEpisode>,
    pub recent: Vec<CalendarEpisode>,
}

pub fn parse_ymd(raw: &str) -> Option<NaiveDate> {
    let trimmed = raw.trim().as_bytes();
    if trimmed.len() < 10 || trimmed[4] != b'-' || trimmed[7] != b'-' {
        return None;
    }
    if let Some(&next) = trimmed.get(10)
        && !matches!(next, b'T' | b't' | b' ' | b'Z' | b'z')
    {
        return None;
    }
    let digit = |b: u8| b.checked_sub(b'0').filter(|&d| d < 10);
    let y = i32::from(digit(trimmed[0])?) * 1000
        + i32::from(digit(trimmed[1])?) * 100
        + i32::from(digit(trimmed[2])?) * 10
        + i32::from(digit(trimmed[3])?);
    let m = u32::from(digit(trimmed[5])?) * 10 + u32::from(digit(trimmed[6])?);
    let d = u32::from(digit(trimmed[8])?) * 10 + u32::from(digit(trimmed[9])?);
    NaiveDate::from_ymd_opt(y, m, d)
}

fn watched_video_ids(history: &[Entry]) -> HashSet<(&str, &str)> {
    history
        .iter()
        .filter(|entry| entry.watched)
        .map(|entry| (entry.meta.kind.as_str(), entry.video_id.as_str()))
        .collect()
}

fn compare_episode_asc(a: &CalendarEpisode, b: &CalendarEpisode) -> std::cmp::Ordering {
    a.released
        .cmp(&b.released)
        .then_with(|| cmp_ignore_case(&a.meta.name, &b.meta.name))
        .then_with(|| a.season.cmp(&b.season))
        .then_with(|| a.episode.cmp(&b.episode))
        .then_with(|| a.video_id.cmp(&b.video_id))
}

fn compare_episode_desc(a: &CalendarEpisode, b: &CalendarEpisode) -> std::cmp::Ordering {
    b.released
        .cmp(&a.released)
        .then_with(|| cmp_ignore_case(&a.meta.name, &b.meta.name))
        .then_with(|| b.season.cmp(&a.season))
        .then_with(|| b.episode.cmp(&a.episode))
        .then_with(|| a.video_id.cmp(&b.video_id))
}

#[cfg(test)]
pub fn collect_month_episodes(
    library: &[Meta],
    history: &[Entry],
    year: i32,
    month: u32,
) -> BTreeMap<u32, Vec<CalendarEpisode>> {
    let watched = watched_video_ids(history);
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    let mut by_day: BTreeMap<u32, Vec<CalendarEpisode>> = BTreeMap::new();

    for meta in library {
        let mut shared_meta: Option<Arc<Meta>> = None;
        for video in &meta.videos {
            let Some(date) = video.released.as_deref().and_then(parse_ymd) else {
                continue;
            };
            if date.year() == year
                && date.month() == month
                && seen.insert((meta.id.as_str(), video.id.as_str()))
            {
                let arc_meta = shared_meta
                    .get_or_insert_with(|| Arc::new(meta.clone()))
                    .clone();
                by_day.entry(date.day()).or_default().push(CalendarEpisode {
                    meta: arc_meta,
                    video_id: video.id.clone(),
                    season: video.season,
                    episode: video.episode,
                    title: video.title.clone(),
                    released: date,
                    watched: watched.contains(&(meta.kind.as_str(), video.id.as_str())),
                    thumbnail: video.thumbnail.clone(),
                });
            }
        }
    }

    for episodes in by_day.values_mut() {
        episodes.sort_by(compare_episode_asc);
    }

    by_day
}

#[cfg(test)]
pub fn collect_upcoming_and_recent(
    library: &[Meta],
    history: &[Entry],
    today: NaiveDate,
    window_days: i64,
) -> (Vec<CalendarEpisode>, Vec<CalendarEpisode>) {
    let window = window_days.max(0);
    let upcoming_end = today
        .checked_add_signed(TimeDelta::days(window))
        .unwrap_or(NaiveDate::MAX);
    let recent_start = today
        .checked_sub_signed(TimeDelta::days(window))
        .unwrap_or(NaiveDate::MIN);

    let watched = watched_video_ids(history);
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    let mut upcoming = Vec::new();
    let mut recent = Vec::new();

    for meta in library {
        let mut shared_meta: Option<Arc<Meta>> = None;
        for video in &meta.videos {
            let Some(date) = video.released.as_deref().and_then(parse_ymd) else {
                continue;
            };
            let in_upcoming = date >= today && date <= upcoming_end;
            let in_recent = date < today && date >= recent_start;
            if (!in_upcoming && !in_recent) || !seen.insert((meta.id.as_str(), video.id.as_str())) {
                continue;
            }
            let arc_meta = shared_meta
                .get_or_insert_with(|| Arc::new(meta.clone()))
                .clone();
            let ep = CalendarEpisode {
                meta: arc_meta,
                video_id: video.id.clone(),
                season: video.season,
                episode: video.episode,
                title: video.title.clone(),
                released: date,
                watched: watched.contains(&(meta.kind.as_str(), video.id.as_str())),
                thumbnail: video.thumbnail.clone(),
            };
            if in_upcoming {
                upcoming.push(ep);
            } else {
                recent.push(ep);
            }
        }
    }

    upcoming.sort_by(compare_episode_asc);
    recent.sort_by(compare_episode_desc);

    (upcoming, recent)
}

pub fn collect_calendar_snapshot(
    library: &[Cow<'_, Meta>],
    history: &[Entry],
    year: i32,
    month: u32,
    today: NaiveDate,
    window_days: i64,
) -> CalendarSnapshot {
    let window = window_days.max(0);
    let upcoming_end = today
        .checked_add_signed(TimeDelta::days(window))
        .unwrap_or(NaiveDate::MAX);
    let recent_start = today
        .checked_sub_signed(TimeDelta::days(window))
        .unwrap_or(NaiveDate::MIN);

    let watched = watched_video_ids(history);
    let mut seen: HashMap<(&str, &str), u8> = HashMap::new();
    let mut episodes_by_day: BTreeMap<u32, Vec<CalendarEpisode>> = BTreeMap::new();
    let mut upcoming = Vec::new();
    let mut recent = Vec::new();

    for meta_cow in library {
        let meta = meta_cow.as_ref();
        let mut shared_meta: Option<Arc<Meta>> = None;
        for video in &meta.videos {
            let Some(date) = video.released.as_deref().and_then(parse_ymd) else {
                continue;
            };
            let in_month = date.year() == year && date.month() == month;
            let in_upcoming = date >= today && date <= upcoming_end;
            let in_recent = date < today && date >= recent_start;
            let in_window = in_upcoming || in_recent;
            if !in_month && !in_window {
                continue;
            }
            let mask = seen
                .entry((meta.id.as_str(), video.id.as_str()))
                .or_insert(0);
            let add_month = in_month && (*mask & 1 == 0);
            let add_window = in_window && (*mask & 2 == 0);
            if !add_month && !add_window {
                continue;
            }
            if add_month {
                *mask |= 1;
            }
            if add_window {
                *mask |= 2;
            }
            let arc_meta = shared_meta
                .get_or_insert_with(|| Arc::new(meta.clone()))
                .clone();
            let is_watched = watched.contains(&(meta.kind.as_str(), video.id.as_str()));
            if add_month {
                episodes_by_day
                    .entry(date.day())
                    .or_default()
                    .push(CalendarEpisode {
                        meta: Arc::clone(&arc_meta),
                        video_id: video.id.clone(),
                        season: video.season,
                        episode: video.episode,
                        title: video.title.clone(),
                        released: date,
                        watched: is_watched,
                        thumbnail: video.thumbnail.clone(),
                    });
            }
            if add_window {
                let ep = CalendarEpisode {
                    meta: arc_meta,
                    video_id: video.id.clone(),
                    season: video.season,
                    episode: video.episode,
                    title: video.title.clone(),
                    released: date,
                    watched: is_watched,
                    thumbnail: video.thumbnail.clone(),
                };
                if in_upcoming {
                    upcoming.push(ep);
                } else {
                    recent.push(ep);
                }
            }
        }
    }

    for episodes in episodes_by_day.values_mut() {
        episodes.sort_by(compare_episode_asc);
    }
    upcoming.sort_by(compare_episode_asc);
    recent.sort_by(compare_episode_desc);

    CalendarSnapshot {
        has_library_series: !library.is_empty(),
        episodes_by_day,
        upcoming,
        recent,
    }
}

pub fn collect_new_episode_alerts(
    library: &[Meta],
    history: &[Entry],
    subscribed: &BTreeSet<String>,
    already_notified: &BTreeSet<String>,
    today: NaiveDate,
    window_days: i64,
) -> Vec<CalendarEpisode> {
    if subscribed.is_empty() {
        return Vec::new();
    }
    let window = window_days.max(0);
    let earliest = today
        .checked_sub_signed(TimeDelta::days(window))
        .unwrap_or(NaiveDate::MIN);
    let watched = watched_video_ids(history);
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    let mut alerts = Vec::new();

    for meta in library {
        if !subscribed.contains(&library_key(&meta.kind, &meta.id)) {
            continue;
        }
        let mut shared_meta: Option<Arc<Meta>> = None;
        for video in &meta.videos {
            let Some(date) = video.released.as_deref().and_then(parse_ymd) else {
                continue;
            };
            if date < earliest || date > today {
                continue;
            }
            if watched.contains(&(meta.kind.as_str(), video.id.as_str()))
                || already_notified.contains(&video.id)
                || !seen.insert((meta.id.as_str(), video.id.as_str()))
            {
                continue;
            }
            let arc_meta = shared_meta
                .get_or_insert_with(|| Arc::new(meta.clone()))
                .clone();
            alerts.push(CalendarEpisode {
                meta: arc_meta,
                video_id: video.id.clone(),
                season: video.season,
                episode: video.episode,
                title: video.title.clone(),
                released: date,
                watched: false,
                thumbnail: video.thumbnail.clone(),
            });
        }
    }

    alerts.sort_by(compare_episode_desc);
    alerts
}

pub fn send_desktop_notification(summary: &str, body: &str) {
    let _ = Command::new("notify-send")
        .arg("--app-name=Lumenfin")
        .arg("--")
        .arg(summary)
        .arg(body)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn fetch_series_meta(addons: &[Addon], kind: &str, id: &str) -> Option<Meta> {
    addons
        .iter()
        .filter(|addon| addon.supports("meta", kind, id))
        .find_map(|addon| addon.meta(kind, id).ok())
        .filter(|meta| meta.kind == kind && meta.id == id)
}

pub fn fetch_library_series_metas_report(
    library: &[Meta],
    addons: &[Addon],
) -> CalendarFetchReport {
    let mut seen = HashSet::new();
    let targets: Vec<(String, String)> = library
        .iter()
        .filter(|meta| meta.is_episodic())
        .filter(|meta| seen.insert((meta.kind.clone(), meta.id.clone())))
        .take(MAX_SERIES_FETCH)
        .map(|meta| (meta.kind.clone(), meta.id.clone()))
        .collect();

    let attempted = targets.len();
    if attempted == 0 {
        return CalendarFetchReport::default();
    }
    if addons.is_empty() {
        return CalendarFetchReport {
            updated: Vec::new(),
            attempted,
            failed: attempted,
        };
    }

    let outcomes = parallel_map_bounded(&targets, FETCH_WORKERS, |(kind, id)| {
        fetch_series_meta(addons, kind, id).map(|meta| (meta.kind, meta.id, meta.videos))
    });
    let mut updated = Vec::new();
    let mut failed = 0usize;
    for outcome in outcomes {
        if let Some(entry) = outcome {
            updated.push(entry);
        } else {
            failed += 1;
        }
    }

    CalendarFetchReport {
        updated,
        attempted,
        failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    fn sample_video(
        id: &str,
        season: u32,
        episode: u32,
        title: &str,
        released: Option<&str>,
    ) -> Video {
        Video {
            id: id.into(),
            title: title.into(),
            season,
            episode,
            released: released.map(str::to_owned),
            description: None,
            thumbnail: None,
            ..Default::default()
        }
    }

    fn sample_series(id: &str, name: &str, videos: Vec<Video>) -> Meta {
        Meta {
            id: id.into(),
            kind: "series".into(),
            name: name.into(),
            videos,
            ..Default::default()
        }
    }

    fn watched_entry(meta: &Meta, video_id: &str, watched: bool) -> Entry {
        Entry {
            meta: meta.clone(),
            video_id: video_id.into(),
            position: if watched { 3000. } else { 400. },
            duration: 3000.,
            watched,
            times_watched: u32::from(watched),
            watch_periods: None,
            last_stream: None,
            updated_at: 0,
        }
    }

    #[test]
    fn parses_iso_dates_and_rejects_invalid_strings() {
        assert_eq!(
            parse_ymd("2026-03-15"),
            NaiveDate::from_ymd_opt(2026, 3, 15)
        );
        assert_eq!(
            parse_ymd("2026-03-15T00:00:00.000Z"),
            NaiveDate::from_ymd_opt(2026, 3, 15)
        );
        assert_eq!(
            parse_ymd("  2026-12-31 23:59:59  "),
            NaiveDate::from_ymd_opt(2026, 12, 31)
        );
        assert_eq!(parse_ymd("2026-02-30"), None);
        assert_eq!(parse_ymd("2026-03-1599"), None);
        assert_eq!(parse_ymd("not-a-date"), None);
        assert_eq!(parse_ymd(""), None);
    }

    #[test]
    fn groups_month_episodes_and_marks_watched_from_history() {
        let show_a = sample_series(
            "tt0001",
            "Severance",
            vec![
                sample_video(
                    "tt0001:2:1",
                    2,
                    1,
                    "Hello, Ms. Cobel",
                    Some("2026-03-10T01:00:00.000Z"),
                ),
                sample_video(
                    "tt0001:2:2",
                    2,
                    2,
                    "Goodbye, Mrs. Selvig",
                    Some("2026-03-17"),
                ),
                sample_video("tt0001:2:3", 2, 3, "Next Month", Some("2026-04-01")),
            ],
        );
        let show_b = sample_series(
            "tt0002",
            "Andor",
            vec![sample_video(
                "tt0002:2:1",
                2,
                1,
                "One Year Later",
                Some("2026-03-10"),
            )],
        );

        let history = vec![
            watched_entry(&show_a, "tt0001:2:1", true),
            watched_entry(&show_a, "tt0001:2:2", false),
        ];

        let grouped = collect_month_episodes(&[show_a, show_b], &history, 2026, 3);
        assert_eq!(grouped.keys().copied().collect::<Vec<_>>(), vec![10, 17]);

        let day_10 = &grouped[&10];
        assert_eq!(day_10.len(), 2);
        assert_eq!(day_10[0].meta.name, "Andor");
        assert!(!day_10[0].watched);
        assert_eq!(day_10[1].meta.name, "Severance");
        assert!(day_10[1].watched);

        let day_17 = &grouped[&17];
        assert_eq!(day_17.len(), 1);
        assert!(!day_17[0].watched);
    }

    #[test]
    fn filters_and_sorts_upcoming_and_recently_aired_within_window() {
        let today = NaiveDate::from_ymd_opt(2026, 3, 15).unwrap();
        let show = sample_series(
            "tt1000",
            "Silo",
            vec![
                sample_video("tt1000:2:1", 2, 1, "Too Old", Some("2026-02-28")),
                sample_video("tt1000:2:2", 2, 2, "Recent Older", Some("2026-03-05")),
                sample_video("tt1000:2:3", 2, 3, "Yesterday", Some("2026-03-14")),
                sample_video("tt1000:2:4", 2, 4, "Today", Some("2026-03-15")),
                sample_video("tt1000:2:5", 2, 5, "Next Week", Some("2026-03-22")),
                sample_video("tt1000:2:6", 2, 6, "Window Edge", Some("2026-03-29")),
                sample_video("tt1000:2:7", 2, 7, "Too Far", Some("2026-03-30")),
            ],
        );

        let history = vec![watched_entry(&show, "tt1000:2:2", true)];
        let (upcoming, recent) = collect_upcoming_and_recent(&[show], &history, today, 14);

        let upcoming_titles: Vec<&str> = upcoming.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(upcoming_titles, vec!["Today", "Next Week", "Window Edge"]);

        let recent_titles: Vec<&str> = recent.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(recent_titles, vec!["Yesterday", "Recent Older"]);
        assert!(!recent[0].watched);
        assert!(recent[1].watched);
    }

    #[test]
    fn fetches_series_metas_in_bounded_parallel_workers() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();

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
                        "id": "mock.meta",
                        "name": "Mock Meta",
                        "resources": [{"name": "meta", "types": ["series"], "idPrefixes": ["tt"]}],
                        "types": ["series"],
                        "catalogs": []
                    })
                } else if request_line.contains("/meta/series/tt111.json") {
                    json!({
                        "meta": {
                            "id": "tt111",
                            "type": "series",
                            "name": "Show One",
                            "videos": [{"id": "tt111:1:1", "season": 1, "episode": 1, "title": "Pilot", "released": "2026-03-15"}]
                        }
                    })
                } else {
                    json!({
                        "meta": {
                            "id": "tt222",
                            "type": "series",
                            "name": "Show Two",
                            "videos": [{"id": "tt222:1:2", "season": 1, "episode": 2, "title": "Second", "released": "2026-03-16"}]
                        }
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
        let library = vec![
            sample_series("tt111", "Show One", vec![]),
            Meta {
                id: "tt999".into(),
                kind: "movie".into(),
                name: "Ignored Movie".into(),
                ..Default::default()
            },
            sample_series("tt222", "Show Two", vec![]),
        ];

        let mut fetched = fetch_library_series_metas_report(&library, &[addon]).updated;
        serve.join().unwrap();
        fetched.sort_by(|a, b| a.1.cmp(&b.1));

        assert_eq!(fetched.len(), 2);
        assert_eq!(fetched[0].1, "tt111");
        assert_eq!(fetched[0].2.len(), 1);
        assert_eq!(fetched[0].2[0].id, "tt111:1:1");
        assert_eq!(fetched[1].1, "tt222");
        assert_eq!(fetched[1].2.len(), 1);
        assert_eq!(fetched[1].2[0].id, "tt222:1:2");
    }

    #[test]
    fn deduplicates_episodes_and_matches_watched_by_kind_and_video_id() {
        let show = sample_series(
            "tt5000",
            "Duplicate Show",
            vec![
                sample_video("tt5000:1:1", 1, 1, "Ep 1", Some("2026-03-10")),
                sample_video("tt5000:1:1", 1, 1, "Ep 1 Dup", Some("2026-03-10")),
                sample_video("tt5000:1:2", 1, 2, "Ep 2", Some("2026-03-16")),
                sample_video("tt5000:1:2", 1, 2, "Ep 2 Dup", Some("2026-03-16")),
            ],
        );
        let movie_collision = Meta {
            id: "tt5000:1:1".into(),
            kind: "movie".into(),
            name: "Movie Collision".into(),
            ..Default::default()
        };
        let history = vec![
            watched_entry(&movie_collision, "tt5000:1:1", true),
            watched_entry(&show, "tt5000:1:2", true),
        ];

        let month = collect_month_episodes(&[show.clone(), show.clone()], &history, 2026, 3);
        assert_eq!(month[&10].len(), 1);
        assert!(!month[&10][0].watched);
        assert_eq!(month[&16].len(), 1);
        assert!(month[&16][0].watched);

        let today = NaiveDate::from_ymd_opt(2026, 3, 15).unwrap();
        let (upcoming, recent) =
            collect_upcoming_and_recent(&[show.clone(), show], &history, today, 14);
        assert_eq!(upcoming.len(), 1);
        assert!(upcoming[0].watched);
        assert_eq!(recent.len(), 1);
        assert!(!recent[0].watched);
    }

    #[test]
    fn calendar_fetch_report_tracks_attempted_updated_and_failed() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();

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
                if request_line.contains("manifest.json") {
                    let payload = json!({
                        "id": "mock.meta",
                        "name": "Mock Meta",
                        "resources": [{"name": "meta", "types": ["series"], "idPrefixes": ["tt"]}],
                        "types": ["series"],
                        "catalogs": []
                    })
                    .to_string();
                    write!(
                        conn,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                        payload.len()
                    )
                    .unwrap();
                } else if request_line.contains("/meta/series/tt111.json") {
                    let payload = json!({
                        "meta": {
                            "id": "tt111",
                            "type": "series",
                            "name": "Show One",
                            "videos": [{"id": "tt111:1:1", "season": 1, "episode": 1, "title": "Pilot", "released": "2026-03-15"}]
                        }
                    })
                    .to_string();
                    write!(
                        conn,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                        payload.len()
                    )
                    .unwrap();
                } else {
                    write!(
                        conn,
                        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                }
            }
        });

        let addon = Addon::install(&format!("http://{addr}/manifest.json")).unwrap();
        let library = vec![
            sample_series("tt111", "Show One", vec![]),
            sample_series("tt222", "Broken Show", vec![]),
        ];

        let report = fetch_library_series_metas_report(&library, &[addon]);
        serve.join().unwrap();
        assert_eq!(report.attempted, 2);
        assert_eq!(report.failed, 1);
        assert_eq!(report.updated.len(), 1);
        assert_eq!(report.updated[0].0, "series");
        assert_eq!(report.updated[0].1, "tt111");

        let no_addons = fetch_library_series_metas_report(&library, &[]);
        assert_eq!(no_addons.attempted, 2);
        assert_eq!(no_addons.failed, 2);
        assert!(no_addons.updated.is_empty());
    }

    #[test]
    fn episode_alerts_filter_subscribed_unwatched_and_unnotified() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let show = sample_series(
            "tt555",
            "Subscribed Show",
            vec![
                sample_video("tt555:1:1", 1, 1, "Old", Some("2026-05-01")),
                sample_video("tt555:1:2", 1, 2, "Watched", Some("2026-06-12")),
                sample_video("tt555:1:3", 1, 3, "Already Notified", Some("2026-06-13")),
                sample_video("tt555:1:4", 1, 4, "Fresh Air", Some("2026-06-14")),
                sample_video("tt555:1:5", 1, 5, "Future", Some("2026-06-20")),
            ],
        );
        let unsubscribed = sample_series(
            "tt666",
            "Other Show",
            vec![sample_video(
                "tt666:1:1",
                1,
                1,
                "Ignored",
                Some("2026-06-14"),
            )],
        );
        let history = vec![Entry {
            meta: show.clone(),
            video_id: "tt555:1:2".into(),
            position: 0.0,
            duration: 1800.0,
            watched: true,
            times_watched: 1,
            watch_periods: None,
            last_stream: None,
            updated_at: 0,
        }];
        let mut subscribed = BTreeSet::new();
        subscribed.insert(library_key("series", "tt555"));
        let mut notified = BTreeSet::new();
        notified.insert("tt555:1:3".to_owned());

        let alerts = collect_new_episode_alerts(
            &[show, unsubscribed],
            &history,
            &subscribed,
            &notified,
            today,
            14,
        );
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].video_id, "tt555:1:4");
    }

    #[test]
    fn calendar_uses_following_and_continue_watching_excluding_watch_later_and_favorites() {
        use crate::store::{Data, LIST_FAVORITES, LIST_FOLLOWING, LIST_WATCH_LATER};

        let today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let following = sample_series(
            "tt_cal_follow",
            "Followed Show",
            vec![sample_video(
                "tt_cal_follow:1:1",
                1,
                1,
                "Followed Ep",
                Some("2026-06-16"),
            )],
        );
        let cw = sample_series(
            "tt_cal_cw",
            "Continue Watching Show",
            vec![sample_video(
                "tt_cal_cw:1:2",
                1,
                2,
                "CW Ep",
                Some("2026-06-17"),
            )],
        );
        let watch_later = sample_series(
            "tt_cal_wl",
            "Watch Later Show",
            vec![sample_video(
                "tt_cal_wl:1:1",
                1,
                1,
                "WL Ep",
                Some("2026-06-16"),
            )],
        );
        let favorites = sample_series(
            "tt_cal_fav",
            "Favorite Show",
            vec![sample_video(
                "tt_cal_fav:1:1",
                1,
                1,
                "Fav Ep",
                Some("2026-06-16"),
            )],
        );

        let mut data = Data::default();
        data.add_to_list(LIST_FOLLOWING, following, 1_000);
        data.add_to_list(LIST_WATCH_LATER, watch_later, 1_100);
        data.add_to_list(LIST_FAVORITES, favorites, 1_200);
        data.record(watched_entry(&cw, "tt_cal_cw:1:1", false));

        let series = data.calendar_series();
        let month = collect_month_episodes(&series, &data.history, 2026, 6);
        assert_eq!(month.keys().copied().collect::<Vec<_>>(), vec![16, 17]);
        assert_eq!(month[&16].len(), 1);
        assert_eq!(month[&16][0].meta.id, "tt_cal_follow");
        assert_eq!(month[&17].len(), 1);
        assert_eq!(month[&17][0].meta.id, "tt_cal_cw");

        let (upcoming, recent) = collect_upcoming_and_recent(&series, &data.history, today, 14);
        assert_eq!(upcoming.len(), 2);
        assert!(recent.is_empty());

        let borrowed = data.calendar_series_borrowed();
        let snap = collect_calendar_snapshot(&borrowed, &data.history, 2026, 6, today, 14);
        assert!(snap.has_library_series);
        assert_eq!(
            snap.episodes_by_day.keys().copied().collect::<Vec<_>>(),
            month.keys().copied().collect::<Vec<_>>()
        );
        for (day, eps) in &month {
            let snap_ids: Vec<&str> = snap.episodes_by_day[day]
                .iter()
                .map(|e| e.video_id.as_str())
                .collect();
            let old_ids: Vec<&str> = eps.iter().map(|e| e.video_id.as_str()).collect();
            assert_eq!(snap_ids, old_ids);
        }
        assert_eq!(snap.upcoming.len(), upcoming.len());
        assert_eq!(snap.recent.len(), recent.len());
    }

    #[test]
    fn parse_ymd_fast_ascii_matches_iso_edge_cases() {
        assert_eq!(
            parse_ymd("2024-02-29"),
            NaiveDate::from_ymd_opt(2024, 2, 29)
        );
        assert_eq!(parse_ymd("2025-02-29"), None);
        assert_eq!(
            parse_ymd("2026-03-15t12:00:00z"),
            NaiveDate::from_ymd_opt(2026, 3, 15)
        );
        assert_eq!(
            parse_ymd("2026-03-15Z"),
            NaiveDate::from_ymd_opt(2026, 3, 15)
        );
        assert_eq!(parse_ymd("2026/03/15"), None);
        assert_eq!(parse_ymd("2026-03-15é"), None);
        assert_eq!(parse_ymd("2026-00-15"), None);
        assert_eq!(parse_ymd("2026-13-01"), None);
    }
}
