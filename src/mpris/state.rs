use crate::media_id::{
    EpisodeInfo, format_episode_code, is_redundant_episode_title, parse_episode_from_video_id,
    sanitize_http_url,
};
use std::{collections::HashMap, time::Instant};
use zbus::wire::{ObjectPath, OwnedObjectPath, OwnedVariant, Str, Variant};

const MAX_ART_URL_BYTES: usize = 2048;
const SEEK_JUMP_THRESHOLD_US: i64 = 1_500_000;
const VOLUME_EPSILON: f64 = 1e-4;
const RATE_EPSILON: f64 = 1e-4;
pub(super) const MICROS_PER_SEC: f64 = 1_000_000.0;

#[derive(Clone, Debug, PartialEq)]
pub enum MprisSnapshot {
    Inactive,
    Stopped,
    Active(MprisMedia),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MprisMedia {
    pub track_id: String,
    pub title: String,
    pub artist: Vec<String>,
    pub album: Option<String>,
    pub art_url: Option<String>,
    pub length_us: Option<i64>,
    pub position_us: i64,
    pub paused: bool,
    pub rate: f64,
    pub volume: f64,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_seek: bool,
}

fn encode_dbus_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        if byte.is_ascii_alphanumeric() {
            out.push(*byte as char);
        } else {
            out.push('_');
            const HEX: &[u8; 16] = b"0123456789abcdef";
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

pub fn track_id_for_entry(entry: &crate::store::Entry) -> String {
    let kind = encode_dbus_segment(entry.meta.kind.trim());
    let video_id = encode_dbus_segment(&entry.video_id);
    format!("/org/lumenfin/track/t{kind}__{video_id}")
}

fn sanitize_art_url(raw: &str) -> Option<String> {
    sanitize_http_url(raw, MAX_ART_URL_BYTES)
}

fn secs_to_micros(seconds: f64) -> i64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    let micros = (seconds * MICROS_PER_SEC).round();
    if !micros.is_finite() || micros <= 0.0 {
        0
    } else if micros >= i64::MAX as f64 {
        i64::MAX
    } else {
        micros as i64
    }
}

fn clamp_position_us(position_us: i64, length_us: Option<i64>) -> i64 {
    let non_negative = position_us.max(0);
    match length_us {
        Some(len) if len >= 0 => non_negative.min(len),
        _ => non_negative,
    }
}

fn sanitize_rate(speed: f64) -> f64 {
    if speed.is_finite() {
        speed.clamp(
            crate::store::PLAYBACK_SPEED_MIN,
            crate::store::PLAYBACK_SPEED_MAX,
        )
    } else {
        crate::store::PLAYBACK_SPEED_DEFAULT
    }
}

impl MprisSnapshot {
    pub fn from_session(
        playing: Option<&crate::store::Entry>,
        pending_episode: bool,
        playback_state: &crate::player::PlaybackState,
    ) -> Self {
        let Some(entry) = playing else {
            return if pending_episode {
                Self::Stopped
            } else {
                Self::Inactive
            };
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

        let show_name = entry.meta.name.trim();
        let (title, artist, album) = match episode {
            Some(ep) => {
                let code = format_episode_code(ep.season, ep.episode);
                let ep_title = ep.title.trim();
                let title = if is_redundant_episode_title(ep_title, &ep, Some(show_name)) {
                    code
                } else {
                    format!("{code} · {ep_title}")
                };
                let artist = if show_name.is_empty() {
                    Vec::new()
                } else {
                    vec![show_name.to_owned()]
                };
                let album = (ep.season > 0 && !show_name.is_empty())
                    .then(|| format!("{show_name} — Season {}", ep.season));
                (title, artist, album)
            }
            None => {
                let title = if show_name.is_empty() {
                    "Lumenfin".to_owned()
                } else {
                    show_name.to_owned()
                };
                let artist = entry
                    .meta
                    .directors
                    .iter()
                    .map(|d| d.trim())
                    .filter(|d| !d.is_empty())
                    .map(str::to_owned)
                    .collect();
                let album = entry
                    .meta
                    .year
                    .as_deref()
                    .map(str::trim)
                    .filter(|y| !y.is_empty())
                    .map(str::to_owned);
                (title, artist, album)
            }
        };

        let art_url = matched_video
            .and_then(|v| v.thumbnail.as_deref())
            .and_then(sanitize_art_url)
            .or_else(|| entry.meta.poster.as_deref().and_then(sanitize_art_url))
            .or_else(|| entry.meta.background.as_deref().and_then(sanitize_art_url));

        let length_us = (entry.duration.is_finite() && entry.duration > 0.0)
            .then(|| secs_to_micros(entry.duration));
        let position_us = clamp_position_us(secs_to_micros(entry.position), length_us);
        let rate = sanitize_rate(playback_state.speed);
        let volume = if playback_state.muted {
            0.0
        } else {
            crate::store::sanitize_volume(playback_state.volume) / 100.0
        };
        let can_go_next = entry.meta.next_video(&entry.video_id).is_some();
        let can_go_previous = entry.meta.prev_video(&entry.video_id).is_some();
        let can_seek = length_us.is_some();

        Self::Active(MprisMedia {
            track_id: track_id_for_entry(entry),
            title,
            artist,
            album,
            art_url,
            length_us,
            position_us,
            paused: playback_state.paused,
            rate,
            volume,
            can_go_next,
            can_go_previous,
            can_seek,
        })
    }

    pub fn playback_status(&self) -> &'static str {
        match self {
            Self::Inactive | Self::Stopped => "Stopped",
            Self::Active(media) if media.paused => "Paused",
            Self::Active(_) => "Playing",
        }
    }

    pub fn volume(&self) -> f64 {
        match self {
            Self::Active(media) => media.volume,
            Self::Inactive | Self::Stopped => 1.0,
        }
    }

    pub fn rate(&self) -> f64 {
        match self {
            Self::Active(media) => media.rate,
            Self::Inactive | Self::Stopped => crate::store::PLAYBACK_SPEED_DEFAULT,
        }
    }

    pub fn can_go_next(&self) -> bool {
        matches!(self, Self::Active(media) if media.can_go_next)
    }

    pub fn can_go_previous(&self) -> bool {
        matches!(self, Self::Active(media) if media.can_go_previous)
    }

    pub fn can_play(&self) -> bool {
        matches!(self, Self::Active(_))
    }

    pub fn can_pause(&self) -> bool {
        matches!(self, Self::Active(_))
    }

    pub fn can_seek(&self) -> bool {
        matches!(self, Self::Active(media) if media.can_seek)
    }

    fn metadata_key(&self) -> Option<MetadataKey<'_>> {
        match self {
            Self::Active(media) => Some(MetadataKey {
                track_id: &media.track_id,
                title: &media.title,
                artist: &media.artist,
                album: media.album.as_deref(),
                art_url: media.art_url.as_deref(),
                length_us: media.length_us,
            }),
            Self::Inactive | Self::Stopped => None,
        }
    }

    pub fn metadata_map(&self) -> HashMap<String, OwnedVariant> {
        let Self::Active(media) = self else {
            return HashMap::new();
        };
        let mut map = HashMap::with_capacity(6);
        if let Ok(path) = OwnedObjectPath::try_from(media.track_id.as_str()) {
            map.insert(
                "mpris:trackid".to_owned(),
                OwnedVariant::from(ObjectPath::from(path)),
            );
        }
        if let Some(length_us) = media.length_us {
            map.insert("mpris:length".to_owned(), OwnedVariant::from(length_us));
        }
        if let Some(art_url) = &media.art_url {
            map.insert(
                "mpris:artUrl".to_owned(),
                OwnedVariant::from(Str::from(art_url.clone())),
            );
        }
        map.insert(
            "xesam:title".to_owned(),
            OwnedVariant::from(Str::from(media.title.clone())),
        );
        if !media.artist.is_empty()
            && let Ok(artist_val) = OwnedVariant::try_from(Variant::from(media.artist.clone()))
        {
            map.insert("xesam:artist".to_owned(), artist_val);
        }
        if let Some(album) = &media.album {
            map.insert(
                "xesam:album".to_owned(),
                OwnedVariant::from(Str::from(album.clone())),
            );
        }
        map
    }
}

#[derive(PartialEq, Eq)]
struct MetadataKey<'a> {
    track_id: &'a str,
    title: &'a str,
    artist: &'a [String],
    album: Option<&'a str>,
    art_url: Option<&'a str>,
    length_us: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MprisDiff {
    pub playback_status: bool,
    pub metadata: bool,
    pub volume: bool,
    pub rate: bool,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_seek: bool,
}

impl MprisDiff {
    pub fn between(prev: &MprisSnapshot, next: &MprisSnapshot) -> Self {
        Self {
            playback_status: prev.playback_status() != next.playback_status(),
            metadata: prev.metadata_key() != next.metadata_key(),
            volume: (prev.volume() - next.volume()).abs() > VOLUME_EPSILON,
            rate: (prev.rate() - next.rate()).abs() > RATE_EPSILON,
            can_go_next: prev.can_go_next() != next.can_go_next(),
            can_go_previous: prev.can_go_previous() != next.can_go_previous(),
            can_play: prev.can_play() != next.can_play(),
            can_pause: prev.can_pause() != next.can_pause(),
            can_seek: prev.can_seek() != next.can_seek(),
        }
    }

    pub fn any(self) -> bool {
        self.playback_status
            || self.metadata
            || self.volume
            || self.rate
            || self.can_go_next
            || self.can_go_previous
            || self.can_play
            || self.can_pause
            || self.can_seek
    }
}

#[derive(Clone, Copy, Debug)]
struct PositionAnchor {
    base_us: i64,
    anchored_at: Instant,
    rate: f64,
    playing: bool,
    length_us: Option<i64>,
}

impl PositionAnchor {
    fn from_media(media: &MprisMedia, now: Instant) -> Self {
        Self {
            base_us: media.position_us,
            anchored_at: now,
            rate: media.rate,
            playing: !media.paused,
            length_us: media.length_us,
        }
    }

    fn current_us(self, now: Instant) -> i64 {
        if !self.playing {
            return clamp_position_us(self.base_us, self.length_us);
        }
        let elapsed_secs = now
            .saturating_duration_since(self.anchored_at)
            .as_secs_f64();
        let delta_us = (elapsed_secs * self.rate * MICROS_PER_SEC).round();
        let delta = if !delta_us.is_finite() {
            0
        } else if delta_us >= i64::MAX as f64 {
            i64::MAX
        } else if delta_us <= i64::MIN as f64 {
            i64::MIN
        } else {
            delta_us as i64
        };
        clamp_position_us(self.base_us.saturating_add(delta), self.length_us)
    }
}

#[derive(Clone, Debug)]
pub(super) struct MprisState {
    pub(super) snapshot: MprisSnapshot,
    anchor: Option<PositionAnchor>,
}

impl Default for MprisState {
    fn default() -> Self {
        Self {
            snapshot: MprisSnapshot::Inactive,
            anchor: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TransitionEffect {
    pub(super) diff: MprisDiff,
    pub(super) seeked_us: Option<i64>,
}

impl MprisState {
    pub(super) fn apply(&mut self, next: MprisSnapshot, now: Instant) -> TransitionEffect {
        let diff = MprisDiff::between(&self.snapshot, &next);
        let seeked_us = match (&self.snapshot, &next) {
            (MprisSnapshot::Active(prev_media), MprisSnapshot::Active(next_media))
                if prev_media.track_id == next_media.track_id =>
            {
                let expected_us = self
                    .anchor
                    .map_or(prev_media.position_us, |a| a.current_us(now));
                ((next_media.position_us - expected_us).abs() > SEEK_JUMP_THRESHOLD_US)
                    .then_some(next_media.position_us)
            }
            _ => None,
        };
        self.anchor = match &next {
            MprisSnapshot::Active(media) => Some(PositionAnchor::from_media(media, now)),
            MprisSnapshot::Inactive | MprisSnapshot::Stopped => None,
        };
        self.snapshot = next;
        TransitionEffect { diff, seeked_us }
    }

    pub(super) fn current_position_us(&self, now: Instant) -> i64 {
        match (&self.snapshot, self.anchor) {
            (MprisSnapshot::Active(_), Some(anchor)) => anchor.current_us(now),
            (MprisSnapshot::Active(media), None) => media.position_us,
            (MprisSnapshot::Inactive | MprisSnapshot::Stopped, _) => 0,
        }
    }
}
