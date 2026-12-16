use crate::{
    addon::{Addon, Meta, Video},
    store::Entry,
};
use chrono::{Datelike, NaiveDate, TimeDelta};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

const MAX_SERIES_FETCH: usize = 40;
const FETCH_WORKERS: usize = 4;
const EXPORT_UPCOMING_DAYS: i64 = 90;

#[derive(Clone, Default)]
pub struct CalendarFetchReport {
    pub updated: Vec<(String, String, Vec<Video>)>,
    pub attempted: usize,
    pub failed: usize,
}

#[derive(Clone)]
pub struct CalendarEpisode {
    pub meta: Meta,
    pub video_id: String,
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub released: NaiveDate,
    pub watched: bool,
}

impl CalendarEpisode {
    pub fn thumbnail(&self) -> Option<&String> {
        self.meta
            .videos
            .iter()
            .find(|v| v.id == self.video_id)
            .and_then(|v| v.thumbnail.as_ref())
            .or(self.meta.background.as_ref())
            .or(self.meta.poster.as_ref())
    }
}

pub fn parse_ymd(raw: &str) -> Option<NaiveDate> {
    let trimmed = raw.trim();
    let prefix = trimmed.get(..10)?;
    if let Some(rest) = trimmed.get(10..)
        && let Some(next) = rest.chars().next()
        && !matches!(next, 'T' | 't' | ' ' | 'Z' | 'z')
    {
        return None;
    }
    NaiveDate::parse_from_str(prefix, "%Y-%m-%d").ok()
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
        .then_with(|| a.meta.name.to_lowercase().cmp(&b.meta.name.to_lowercase()))
        .then_with(|| a.season.cmp(&b.season))
        .then_with(|| a.episode.cmp(&b.episode))
        .then_with(|| a.video_id.cmp(&b.video_id))
}

fn compare_episode_desc(a: &CalendarEpisode, b: &CalendarEpisode) -> std::cmp::Ordering {
    b.released
        .cmp(&a.released)
        .then_with(|| a.meta.name.to_lowercase().cmp(&b.meta.name.to_lowercase()))
        .then_with(|| b.season.cmp(&a.season))
        .then_with(|| b.episode.cmp(&a.episode))
        .then_with(|| a.video_id.cmp(&b.video_id))
}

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
        for video in &meta.videos {
            let Some(date) = video.released.as_deref().and_then(parse_ymd) else {
                continue;
            };
            if date.year() == year
                && date.month() == month
                && seen.insert((meta.id.as_str(), video.id.as_str()))
            {
                by_day.entry(date.day()).or_default().push(CalendarEpisode {
                    meta: meta.clone(),
                    video_id: video.id.clone(),
                    season: video.season,
                    episode: video.episode,
                    title: video.title.clone(),
                    released: date,
                    watched: watched.contains(&(meta.kind.as_str(), video.id.as_str())),
                });
            }
        }
    }

    for episodes in by_day.values_mut() {
        episodes.sort_by(compare_episode_asc);
    }

    by_day
}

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
        for video in &meta.videos {
            let Some(date) = video.released.as_deref().and_then(parse_ymd) else {
                continue;
            };
            let in_upcoming = date >= today && date <= upcoming_end;
            let in_recent = date < today && date >= recent_start;
            if (!in_upcoming && !in_recent) || !seen.insert((meta.id.as_str(), video.id.as_str())) {
                continue;
            }
            let ep = CalendarEpisode {
                meta: meta.clone(),
                video_id: video.id.clone(),
                season: video.season,
                episode: video.episode,
                title: video.title.clone(),
                released: date,
                watched: watched.contains(&(meta.kind.as_str(), video.id.as_str())),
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

pub fn collect_export_episodes(
    library: &[Meta],
    history: &[Entry],
    year: i32,
    month: u32,
    today: NaiveDate,
) -> Vec<CalendarEpisode> {
    let mut seen = HashSet::new();
    let mut combined = Vec::new();

    let month_map = collect_month_episodes(library, history, year, month);
    for episodes in month_map.into_values() {
        for ep in episodes {
            if seen.insert((ep.meta.id.clone(), ep.video_id.clone())) {
                combined.push(ep);
            }
        }
    }

    let (upcoming, _) = collect_upcoming_and_recent(library, history, today, EXPORT_UPCOMING_DAYS);
    for ep in upcoming {
        if seen.insert((ep.meta.id.clone(), ep.video_id.clone())) {
            combined.push(ep);
        }
    }

    combined.sort_by(compare_episode_asc);
    combined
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
        .filter(|meta| {
            meta.local.is_none()
                && (meta.kind == "series"
                    || meta.kind == "anime"
                    || (meta.kind != "movie" && !meta.videos.is_empty()))
        })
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

    let worker_count = attempted.min(FETCH_WORKERS);
    let next_index = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let results: Mutex<Vec<(String, String, Vec<Video>)>> = Mutex::new(Vec::new());

    thread::scope(|scope| {
        for _ in 0..worker_count {
            let targets = &targets;
            let next_index = &next_index;
            let failed = &failed;
            let results = &results;
            scope.spawn(move || {
                loop {
                    let idx = next_index.fetch_add(1, Ordering::Relaxed);
                    let Some((kind, id)) = targets.get(idx) else {
                        break;
                    };
                    if let Some(meta) = fetch_series_meta(addons, kind, id) {
                        if let Ok(mut guard) = results.lock() {
                            guard.push((meta.kind, meta.id, meta.videos));
                        }
                    } else {
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });

    CalendarFetchReport {
        updated: results.into_inner().unwrap_or_default(),
        attempted,
        failed: failed.load(Ordering::Relaxed),
    }
}

fn escape_ics_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
    out
}

fn sanitize_ics_uid(raw: &str) -> String {
    raw.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':') {
                ch
            } else {
                '-'
            }
        })
        .collect()
}

fn push_folded_ics_line(out: &mut String, line: &str) {
    const MAX_OCTETS: usize = 75;
    if line.len() <= MAX_OCTETS {
        out.push_str(line);
        out.push_str("\r\n");
        return;
    }

    let mut remaining = line;
    let mut first = true;
    while !remaining.is_empty() {
        let limit = if first { MAX_OCTETS } else { MAX_OCTETS - 1 };
        let split = if remaining.len() <= limit {
            remaining.len()
        } else {
            let mut idx = limit;
            while idx > 0 && !remaining.is_char_boundary(idx) {
                idx -= 1;
            }
            idx
        };
        if !first {
            out.push(' ');
        }
        out.push_str(&remaining[..split]);
        out.push_str("\r\n");
        remaining = &remaining[split..];
        first = false;
    }
}

pub fn build_ics(episodes: &[CalendarEpisode]) -> String {
    let dtstamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let mut out = String::new();
    for header in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//Lumenfin//Calendar//EN",
        "CALSCALE:GREGORIAN",
        "METHOD:PUBLISH",
        "X-WR-CALNAME:Lumenfin Series Calendar",
    ] {
        out.push_str(header);
        out.push_str("\r\n");
    }

    for ep in episodes {
        let start = ep.released.format("%Y%m%d");
        let end = ep
            .released
            .succ_opt()
            .unwrap_or(ep.released)
            .format("%Y%m%d");
        let uid_key = if ep.video_id.is_empty() {
            format!("{}-s{:02}e{:02}", ep.meta.id, ep.season, ep.episode)
        } else {
            ep.video_id.clone()
        };
        let uid = format!("{}@lumenfin", sanitize_ics_uid(&uid_key));
        let summary_raw = if ep.title.trim().is_empty() {
            format!("{} - S{:02}E{:02}", ep.meta.name, ep.season, ep.episode)
        } else {
            format!(
                "{} - S{:02}E{:02}: {}",
                ep.meta.name, ep.season, ep.episode, ep.title
            )
        };
        let description_raw = format!(
            "Season {}, Episode {} of {}",
            ep.season, ep.episode, ep.meta.name
        );

        out.push_str("BEGIN:VEVENT\r\n");
        push_folded_ics_line(&mut out, &format!("UID:{uid}"));
        push_folded_ics_line(&mut out, &format!("DTSTAMP:{dtstamp}"));
        push_folded_ics_line(&mut out, &format!("DTSTART;VALUE=DATE:{start}"));
        push_folded_ics_line(&mut out, &format!("DTEND;VALUE=DATE:{end}"));
        push_folded_ics_line(
            &mut out,
            &format!("SUMMARY:{}", escape_ics_text(&summary_raw)),
        );
        push_folded_ics_line(
            &mut out,
            &format!("DESCRIPTION:{}", escape_ics_text(&description_raw)),
        );
        out.push_str("STATUS:CONFIRMED\r\n");
        out.push_str("END:VEVENT\r\n");
    }

    out.push_str("END:VCALENDAR\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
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
        // Sorted alphabetically by show name on the same day.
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
    fn builds_valid_rfc5545_ics_with_crlf_and_escaping() {
        let meta = sample_series("tt0903747", "Breaking, Bad; Show", vec![]);
        let episodes = vec![CalendarEpisode {
            meta,
            video_id: "tt0903747:1:2".into(),
            season: 1,
            episode: 2,
            title: "Cat's in the Bag, Part 1; \\ Finale\nExtra".into(),
            released: NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
            watched: false,
        }];

        let ics = build_ics(&episodes);
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        // Every newline must be CRLF.
        assert!(!ics.replace("\r\n", "").contains('\n'));
        assert!(!ics.replace("\r\n", "").contains('\r'));

        let unfolded = ics.replace("\r\n ", "");
        assert!(unfolded.contains("UID:tt0903747:1:2@lumenfin\r\n"));
        assert!(unfolded.contains("DTSTART;VALUE=DATE:20260315\r\n"));
        assert!(unfolded.contains("DTEND;VALUE=DATE:20260316\r\n"));
        assert!(unfolded.contains(
            "SUMMARY:Breaking\\, Bad\\; Show - S01E02: Cat's in the Bag\\, Part 1\\; \\\\ Finale\\nExtra\r\n"
        ));
        assert!(unfolded.contains("END:VEVENT\r\n"));
    }

    #[test]
    fn collects_export_episodes_deduplicated_and_sorted() {
        let today = NaiveDate::from_ymd_opt(2026, 3, 15).unwrap();
        let show = sample_series(
            "tt3000",
            "Andor",
            vec![
                sample_video("tt3000:2:1", 2, 1, "March Early", Some("2026-03-02")),
                sample_video("tt3000:2:2", 2, 2, "Overlap Day", Some("2026-03-20")),
                sample_video("tt3000:2:3", 2, 3, "April Upcoming", Some("2026-04-12")),
                sample_video("tt3000:2:4", 2, 4, "Far Future", Some("2026-09-01")),
            ],
        );

        let exported = collect_export_episodes(&[show], &[], 2026, 3, today);
        let ids: Vec<&str> = exported.iter().map(|e| e.video_id.as_str()).collect();
        assert_eq!(ids, vec!["tt3000:2:1", "tt3000:2:2", "tt3000:2:3"]);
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
    fn ics_uses_single_utc_export_dtstamp_instead_of_air_date() {
        let meta = sample_series("tt0903747", "Show", vec![]);
        let episodes = vec![
            CalendarEpisode {
                meta: meta.clone(),
                video_id: "tt0903747:1:1".into(),
                season: 1,
                episode: 1,
                title: "One".into(),
                released: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
                watched: false,
            },
            CalendarEpisode {
                meta,
                video_id: "tt0903747:1:2".into(),
                season: 1,
                episode: 2,
                title: "Two".into(),
                released: NaiveDate::from_ymd_opt(2030, 6, 15).unwrap(),
                watched: false,
            },
        ];

        let ics = build_ics(&episodes);
        let stamps: Vec<&str> = ics
            .split("\r\n")
            .filter_map(|line| line.strip_prefix("DTSTAMP:"))
            .collect();
        assert_eq!(stamps.len(), 2);
        assert_eq!(stamps[0], stamps[1]);
        assert_eq!(stamps[0].len(), 16);
        assert!(stamps[0].ends_with('Z'));
        assert_ne!(stamps[0], "20200101T000000Z");
        assert_ne!(stamps[0], "20300615T000000Z");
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
}
