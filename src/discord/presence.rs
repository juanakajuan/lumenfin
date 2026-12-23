use crate::media_id::{
    EpisodeInfo, ImdbId, format_episode_code, is_redundant_episode_title,
    parse_episode_from_video_id, sanitize_http_url,
};
use serde_json::{Map, Value, json};
use std::time::Duration;

const MAX_POSTER_URL_BYTES: usize = 256;
const MIN_DISCORD_TEXT_CHARS: usize = 2;
pub(super) const MAX_DISCORD_TEXT_CHARS: usize = 128;
const ACTIVITY_TYPE_WATCHING: u8 = 3;
const STATUS_DISPLAY_APP_NAME: u8 = 0;
const MAX_GENRES: usize = 2;
const MIN_PUBLISH_GAP: Duration = Duration::from_secs(1);
const PLAYING_START_DRIFT_SECS: i64 = 3;
const PAUSED_POSITION_DELTA_SECS: f64 = 2.0;
const DURATION_CHANGE_DELTA_SECS: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Movie,
    Series,
    Other,
}

impl MediaKind {
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("movie") {
            Self::Movie
        } else if trimmed.eq_ignore_ascii_case("series") {
            Self::Series
        } else {
            Self::Other
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WatchingMedia {
    pub title: String,
    pub kind: MediaKind,
    pub video_id: String,
    pub imdb_id: Option<String>,
    pub year: Option<String>,
    pub rating: Option<String>,
    pub genres: Vec<String>,
    pub poster: Option<String>,
    pub episode: Option<EpisodeInfo>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub paused: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PresenceSnapshot {
    Idle,
    Watching(Box<WatchingMedia>),
}

fn sanitize_secs(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

fn sanitize_poster_url(raw: &str) -> Option<String> {
    sanitize_http_url(raw, MAX_POSTER_URL_BYTES)
}

fn sanitize_rating(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let numeric = trimmed.strip_suffix("/10").map_or(trimmed, str::trim);
    let val = numeric.parse::<f32>().ok()?;
    if val.is_finite() && val > 0.0 && val <= 10.0 {
        Some(format!("{val:.1}"))
    } else {
        None
    }
}

fn sanitize_genres(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(MAX_GENRES);
    for genre in raw {
        let trimmed = genre.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if out.iter().any(|existing| existing.to_lowercase() == lower) {
            continue;
        }
        out.push(trimmed.to_owned());
        if out.len() == MAX_GENRES {
            break;
        }
    }
    out
}

impl PresenceSnapshot {
    pub fn from_session(playing: Option<&crate::store::Entry>, paused: bool) -> Self {
        let Some(entry) = playing else {
            return Self::Idle;
        };
        let duration_secs = sanitize_secs(entry.duration);
        let raw_position = sanitize_secs(entry.position);
        let position_secs = if duration_secs > 0.0 {
            raw_position.min(duration_secs)
        } else {
            raw_position
        };
        let matched_video = entry.meta.videos.iter().find(|v| v.id == entry.video_id);
        let episode = matched_video
            .and_then(|v| {
                (v.season > 0 || v.episode > 0).then(|| EpisodeInfo {
                    season: v.season,
                    episode: v.episode,
                    title: v.title.trim().to_owned(),
                })
            })
            .or_else(|| parse_episode_from_video_id(&entry.video_id));
        let imdb_id = entry.meta.imdb_id().map(ImdbId::into_inner);
        let year = entry
            .meta
            .year
            .as_deref()
            .map(str::trim)
            .filter(|y| !y.is_empty())
            .map(str::to_owned);
        let rating = entry.meta.rating.as_deref().and_then(sanitize_rating);
        let genres = sanitize_genres(&entry.meta.genres);
        let poster = matched_video
            .and_then(|v| v.season_poster.as_deref())
            .and_then(sanitize_poster_url)
            .or_else(|| {
                episode
                    .as_ref()
                    .and_then(|ep| entry.meta.season_posters.get(&ep.season))
                    .map(String::as_str)
                    .and_then(sanitize_poster_url)
            })
            .or_else(|| entry.meta.poster.as_deref().and_then(sanitize_poster_url))
            .or_else(|| {
                matched_video
                    .and_then(|v| v.thumbnail.as_deref())
                    .and_then(sanitize_poster_url)
            });

        Self::Watching(Box::new(WatchingMedia {
            title: entry.meta.name.trim().to_owned(),
            kind: MediaKind::parse(&entry.meta.kind),
            video_id: entry.video_id.clone(),
            imdb_id,
            year,
            rating,
            genres,
            poster,
            episode,
            position_secs,
            duration_secs,
            paused,
        }))
    }
}

fn format_clock(seconds: f64) -> String {
    let secs = if seconds.is_finite() && seconds > 0.0 {
        seconds.round() as u64
    } else {
        0
    };
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

fn truncate_discord_text(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= MAX_DISCORD_TEXT_CHARS {
        return trimmed.to_owned();
    }
    let prefix: String = trimmed.chars().take(MAX_DISCORD_TEXT_CHARS - 1).collect();
    let cleaned = prefix.trim_end();
    if cleaned.is_empty() {
        format!("{prefix}…")
    } else {
        format!("{cleaned}…")
    }
}

fn clean_year(year: Option<&str>) -> Option<&str> {
    year.map(str::trim).filter(|y| !y.is_empty())
}

fn title_with_year(title: &str, year: &str) -> String {
    let suffix = format!("({year})");
    if title.ends_with(&suffix) {
        title.to_owned()
    } else {
        format!("{title} ({year})")
    }
}

fn format_details(media: &WatchingMedia) -> String {
    let raw = media.title.trim();
    let year = clean_year(media.year.as_deref());
    let enriched = if raw.is_empty() {
        "Lumenfin".to_owned()
    } else if media.kind == MediaKind::Movie && media.episode.is_none() {
        match year {
            Some(y) => title_with_year(raw, y),
            None if raw.chars().count() < MIN_DISCORD_TEXT_CHARS => format!("{raw} · Lumenfin"),
            None => raw.to_owned(),
        }
    } else if raw.chars().count() < MIN_DISCORD_TEXT_CHARS {
        match year {
            Some(y) => title_with_year(raw, y),
            None => format!("{raw} · Lumenfin"),
        }
    } else {
        raw.to_owned()
    };
    truncate_discord_text(&enriched)
}

fn format_state(media: &WatchingMedia) -> String {
    let raw = match &media.episode {
        Some(ep) => {
            let code = format_episode_code(ep.season, ep.episode);
            if media.paused {
                if media.duration_secs > 0.0 {
                    format!(
                        "Paused · {code} · {} / {}",
                        format_clock(media.position_secs),
                        format_clock(media.duration_secs)
                    )
                } else {
                    format!("Paused · {code}")
                }
            } else {
                let ep_title = ep.title.trim();
                if is_redundant_episode_title(ep_title, ep, None) {
                    code
                } else {
                    format!("{code} · {ep_title}")
                }
            }
        }
        None => {
            if media.paused {
                if media.duration_secs > 0.0 {
                    format!(
                        "Paused · {} / {}",
                        format_clock(media.position_secs),
                        format_clock(media.duration_secs)
                    )
                } else {
                    "Paused".to_owned()
                }
            } else {
                let genres: Vec<&str> = media
                    .genres
                    .iter()
                    .map(String::as_str)
                    .map(str::trim)
                    .filter(|g| !g.is_empty())
                    .take(MAX_GENRES)
                    .collect();
                let rating = media
                    .rating
                    .as_deref()
                    .map(str::trim)
                    .filter(|r| !r.is_empty());
                let year = clean_year(media.year.as_deref());
                match media.kind {
                    MediaKind::Movie => {
                        if !genres.is_empty() {
                            format!("Movie · {}", genres.join(", "))
                        } else if let Some(r) = rating {
                            format!("Movie · IMDb {r}")
                        } else {
                            "Movie".to_owned()
                        }
                    }
                    MediaKind::Series => {
                        if !genres.is_empty() {
                            format!("Series · {}", genres.join(", "))
                        } else if let Some(y) = year {
                            format!("Series ({y})")
                        } else {
                            "Series".to_owned()
                        }
                    }
                    MediaKind::Other => {
                        if let Some(y) = year {
                            format!("Watching on Lumenfin ({y})")
                        } else {
                            "Watching on Lumenfin".to_owned()
                        }
                    }
                }
            }
        }
    };
    truncate_discord_text(&raw)
}

fn format_large_text(media: &WatchingMedia) -> String {
    let base = media.title.trim();
    let mut text = if base.is_empty() {
        "Lumenfin".to_owned()
    } else if let Some(year) = clean_year(media.year.as_deref()) {
        title_with_year(base, year)
    } else {
        base.to_owned()
    };
    if let Some(ep) = &media.episode
        && ep.season > 0
    {
        text.push_str(&format!(" · Season {}", ep.season));
    } else if let Some(rating) = media
        .rating
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        text.push_str(&format!(" · IMDb {rating}"));
    }
    if text.chars().count() < MIN_DISCORD_TEXT_CHARS {
        text.push_str(" · Lumenfin");
    }
    truncate_discord_text(&text)
}

pub(super) fn expected_start_epoch(media: &WatchingMedia, now_epoch_secs: i64) -> i64 {
    let pos_rounded = if media.position_secs.is_finite() && media.position_secs > 0.0 {
        media.position_secs.round() as i64
    } else {
        0
    };
    now_epoch_secs.saturating_sub(pos_rounded)
}

pub fn build_activity_payload(
    media: &WatchingMedia,
    now_epoch_secs: i64,
    pid: u32,
    nonce: &str,
) -> Value {
    let details = format_details(media);
    let state = format_state(media);
    let mut activity = Map::new();
    activity.insert("type".into(), json!(ACTIVITY_TYPE_WATCHING));
    activity.insert("status_display_type".into(), json!(STATUS_DISPLAY_APP_NAME));
    activity.insert("details".into(), json!(details));
    activity.insert("state".into(), json!(state));
    activity.insert("instance".into(), json!(false));

    if !media.paused {
        let start = expected_start_epoch(media, now_epoch_secs);
        if media.duration_secs > 0.0 {
            let dur_rounded = media.duration_secs.round() as i64;
            let end = start.saturating_add(dur_rounded.max(1));
            activity.insert("timestamps".into(), json!({ "start": start, "end": end }));
        } else {
            activity.insert("timestamps".into(), json!({ "start": start }));
        }
    }

    if let Some(poster_url) = media.poster.as_deref().and_then(sanitize_poster_url) {
        activity.insert(
            "assets".into(),
            json!({
                "large_image": poster_url,
                "large_text": format_large_text(media),
            }),
        );
    }

    if let Some(imdb_id) = media.imdb_id.as_deref().and_then(ImdbId::parse) {
        activity.insert(
            "buttons".into(),
            json!([{
                "label": "View on IMDb",
                "url": format!("https://www.imdb.com/title/{imdb_id}/"),
            }]),
        );
    }

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": Value::Object(activity),
        },
        "nonce": nonce,
    })
}

pub fn build_clear_payload(pid: u32, nonce: &str) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": Value::Null,
        },
        "nonce": nonce,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishedPresence {
    pub media: WatchingMedia,
    pub start_epoch_secs: Option<i64>,
}

pub fn should_publish(
    last: Option<&PublishedPresence>,
    next: &PresenceSnapshot,
    now_epoch_secs: i64,
    elapsed_since_last: Duration,
) -> bool {
    match (last, next) {
        (None, PresenceSnapshot::Idle) => false,
        (Some(_), PresenceSnapshot::Idle) => true,
        (None, PresenceSnapshot::Watching(_)) => true,
        (Some(prev), PresenceSnapshot::Watching(media)) => {
            if prev.media.title != media.title
                || prev.media.video_id != media.video_id
                || prev.media.paused != media.paused
                || prev.media.episode != media.episode
                || prev.media.poster != media.poster
                || prev.media.kind != media.kind
                || prev.media.year != media.year
                || prev.media.imdb_id != media.imdb_id
                || prev.media.rating != media.rating
                || prev.media.genres != media.genres
                || (prev.media.duration_secs - media.duration_secs).abs()
                    >= DURATION_CHANGE_DELTA_SECS
            {
                return true;
            }
            if elapsed_since_last < MIN_PUBLISH_GAP {
                return false;
            }
            if media.paused {
                (media.position_secs - prev.media.position_secs).abs() >= PAUSED_POSITION_DELTA_SECS
            } else {
                let expected = expected_start_epoch(media, now_epoch_secs);
                match prev.start_epoch_secs {
                    Some(last_start) => (expected - last_start).abs() >= PLAYING_START_DRIFT_SECS,
                    None => true,
                }
            }
        }
    }
}
