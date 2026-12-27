use crate::media_id::{ImdbId, contains_ascii_ignore_case};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use url::Url;

#[derive(Clone, Serialize, Deserialize)]
pub struct Addon {
    pub name: String,
    pub url: Url,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub configurable: bool,
    pub catalogs: Vec<Catalog>,
    pub resources: Vec<Resource>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Resource {
    pub name: String,
    pub types: Vec<String>,
    pub prefixes: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub genres: Vec<String>,
    pub search: bool,
    pub required: Vec<String>,
    pub paginate: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CastMember {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TrailerItem {
    pub title: String,
    pub kind: String,
    pub url: Url,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaRequest {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub year: Option<String>,
    pub imdb_id: Option<String>,
}

impl MetaRequest {
    pub fn from_meta(meta: &Meta) -> Self {
        Self {
            kind: meta.kind.clone(),
            id: meta.id.clone(),
            name: meta.name.clone(),
            year: meta.year.clone(),
            imdb_id: meta.imdb_id.clone(),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Meta {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<std::path::PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster_shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub videos: Vec<Video>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_video: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    #[serde(default)]
    pub cast: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awards: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trailer: Option<Url>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imdb_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cast_members: Vec<CastMember>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trailers: Vec<TrailerItem>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub season_posters: BTreeMap<u32, String>,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub season: u32,
    pub episode: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_poster: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamSource {
    Direct(Url),
    External(Url),
    Torrent {
        info_hash: String,
        file_idx: Option<usize>,
        trackers: Vec<String>,
        file_filters: Vec<String>,
    },
}

impl StreamSource {
    pub fn is_direct(&self) -> bool {
        matches!(self, Self::Direct(_))
    }

    pub fn is_external(&self) -> bool {
        matches!(self, Self::External(_))
    }

    pub fn is_torrent(&self) -> bool {
        matches!(self, Self::Torrent { .. })
    }

    pub fn direct_url(&self) -> Option<&Url> {
        match self {
            Self::Direct(url) => Some(url),
            _ => None,
        }
    }

    pub fn external_url(&self) -> Option<&Url> {
        match self {
            Self::External(url) => Some(url),
            _ => None,
        }
    }

    pub fn canonical_key(&self) -> String {
        match self {
            Self::Direct(url) | Self::External(url) => url.as_str().to_owned(),
            Self::Torrent {
                info_hash,
                file_idx,
                ..
            } => {
                let idx = file_idx.map_or_else(|| "-1".to_owned(), |i| i.to_string());
                format!("torrent:{}:{}", info_hash.to_ascii_lowercase(), idx)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Stream {
    pub binge_group: Option<String>,
    pub name: String,
    pub description: String,
    pub label: String,
    pub source: StreamSource,
    pub informational: bool,
    pub headers: BTreeMap<String, String>,
    pub subtitles: Vec<Subtitle>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subtitle {
    pub lang: String,
    pub url: Url,
}

pub(super) fn text(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn number_text(v: &Value) -> Option<String> {
    text(v).or_else(|| v.as_number().map(ToString::to_string))
}

pub(super) fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

pub(super) fn strings(v: &Value) -> Vec<String> {
    items(v).filter_map(text).collect()
}

pub(super) fn http(v: &Value) -> Option<Url> {
    let url = Url::parse(v.as_str()?).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

fn youtube_id(v: &Value) -> Option<&str> {
    let id = v.as_str()?.trim();
    if id.is_empty()
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return None;
    }
    Some(id)
}

fn youtube_thumbnail(id: &str) -> String {
    format!("https://img.youtube.com/vi/{id}/mqdefault.jpg")
}

fn youtube(v: &Value) -> Option<Url> {
    let id = youtube_id(v)?;
    Url::parse(&format!("https://www.youtube.com/watch?v={id}")).ok()
}

fn positive_rating(v: &Value) -> Option<String> {
    let raw = number_text(v)?;
    let parsed = raw.parse::<f64>().ok()?;
    (parsed.is_finite() && parsed > 0.0).then_some(raw)
}

fn format_runtime(v: &Value) -> Option<String> {
    if let Some(mins) = v.as_u64() {
        return (mins > 0).then(|| format!("{mins}m"));
    }
    let raw = text(v)?;
    if let Ok(mins) = raw.parse::<u64>() {
        return (mins > 0).then(|| format!("{mins}m"));
    }
    Some(raw)
}

fn parse_cast_photo(v: &Value) -> Option<String> {
    if let Some(url) = [
        "photo",
        "image",
        "avatar",
        "profile",
        "profile_path",
        "profilePath",
    ]
    .into_iter()
    .find_map(|key| http(&v[key]))
    {
        return Some(url.into());
    }
    let path = text(&v["profile_path"]).or_else(|| text(&v["profilePath"]))?;
    if path.starts_with('/') && path.len() > 1 && !path.chars().any(char::is_whitespace) {
        return Url::parse(&format!("https://image.tmdb.org/t/p/w300{path}"))
            .ok()
            .map(Into::into);
    }
    None
}

fn parse_cast_member(v: &Value) -> Option<CastMember> {
    if !v.is_object() {
        return None;
    }
    let name = text(&v["name"])?;
    let role = text(&v["character"]).or_else(|| text(&v["role"]));
    let photo = parse_cast_photo(v);
    Some(CastMember { name, role, photo })
}

fn push_cast_member(out: &mut Vec<CastMember>, member: CastMember) {
    if let Some(existing) = out
        .iter_mut()
        .find(|m| m.name.eq_ignore_ascii_case(&member.name))
    {
        if existing.role.is_none() {
            existing.role = member.role;
        }
        if existing.photo.is_none() {
            existing.photo = member.photo;
        }
    } else {
        out.push(member);
    }
}

fn push_trailer_item(out: &mut Vec<TrailerItem>, item: TrailerItem) {
    if !out.iter().any(|existing| existing.url == item.url) {
        out.push(item);
    }
}

fn build_trailer_item(t: &Value, url: Url, default_thumb: Option<String>) -> TrailerItem {
    let kind = text(&t["type"])
        .or_else(|| text(&t["kind"]))
        .unwrap_or_else(|| "Trailer".into());
    let title = text(&t["title"])
        .or_else(|| text(&t["name"]))
        .unwrap_or_else(|| kind.clone());
    let thumbnail = http(&t["thumbnail"]).map(Into::into).or(default_thumb);
    TrailerItem {
        title,
        kind,
        url,
        thumbnail,
    }
}

impl Meta {
    pub fn video_id(&self) -> &str {
        self.default_video.as_deref().unwrap_or(&self.id)
    }

    pub fn imdb_id(&self) -> Option<ImdbId> {
        self.imdb_id
            .as_deref()
            .and_then(ImdbId::parse)
            .or_else(|| ImdbId::parse(&self.id))
    }

    pub fn is_episodic(&self) -> bool {
        self.local.is_none()
            && (self.kind == "series"
                || self.kind == "anime"
                || (self.kind != "movie" && !self.videos.is_empty()))
    }

    pub fn is_movie_candidate(&self) -> bool {
        self.local.is_none() && !self.is_episodic() && self.videos.is_empty()
    }

    pub fn next_video(&self, video_id: &str) -> Option<&Video> {
        self.videos
            .windows(2)
            .find(|w| w[0].id == video_id)
            .map(|w| &w[1])
    }

    pub fn is_finished_by(&self, video_id: &str) -> bool {
        if self.local.is_some() {
            false
        } else if self.is_episodic() {
            self.videos.last().is_some_and(|video| video.id == video_id)
        } else {
            self.kind == "movie"
        }
    }

    pub fn prev_video(&self, video_id: &str) -> Option<&Video> {
        self.videos
            .windows(2)
            .find(|w| w[1].id == video_id)
            .map(|w| &w[0])
    }

    pub fn has_heavy_history_fields(&self) -> bool {
        !self.videos.is_empty()
            || self.description.is_some()
            || !self.cast.is_empty()
            || !self.directors.is_empty()
            || !self.writers.is_empty()
            || self.awards.is_some()
            || !self.cast_members.is_empty()
            || !self.trailers.is_empty()
            || !self.season_posters.is_empty()
    }

    pub fn slim_for_history(&self) -> Self {
        Self {
            id: self.id.clone(),
            kind: self.kind.clone(),
            name: self.name.clone(),
            local: self.local.clone(),
            poster: self.poster.clone(),
            background: self.background.clone(),
            logo: self.logo.clone(),
            poster_shape: self.poster_shape.clone(),
            description: None,
            year: self.year.clone(),
            rating: self.rating.clone(),
            genres: self.genres.clone(),
            videos: Vec::new(),
            default_video: self.default_video.clone(),
            runtime: self.runtime.clone(),
            cast: Vec::new(),
            directors: Vec::new(),
            writers: Vec::new(),
            awards: None,
            trailer: self.trailer.clone(),
            status: self.status.clone(),
            certification: self.certification.clone(),
            country: self.country.clone(),
            language: self.language.clone(),
            imdb_id: self.imdb_id.clone(),
            cast_members: Vec::new(),
            trailers: Vec::new(),
            season_posters: BTreeMap::new(),
        }
    }

    pub fn strip_heavy_history_fields(&mut self) -> bool {
        if !self.has_heavy_history_fields() {
            return false;
        }
        self.videos.clear();
        self.videos.shrink_to_fit();
        self.description = None;
        self.cast.clear();
        self.cast.shrink_to_fit();
        self.directors.clear();
        self.directors.shrink_to_fit();
        self.writers.clear();
        self.writers.shrink_to_fit();
        self.awards = None;
        self.cast_members.clear();
        self.cast_members.shrink_to_fit();
        self.trailers.clear();
        self.trailers.shrink_to_fit();
        self.season_posters.clear();
        true
    }

    pub(super) fn parse(v: &Value, kind: &str) -> Option<Self> {
        let resolved_kind = text(&v["type"]).unwrap_or_else(|| kind.to_owned());
        let mut videos: Vec<_> = items(&v["videos"]).filter_map(Video::parse).collect();
        if resolved_kind == "series"
            || videos
                .iter()
                .any(|video| video.season > 0 || video.episode > 0)
        {
            videos.sort_by_key(|video| (video.season, video.episode));
        }
        let genres = if v["genres"].is_array() {
            strings(&v["genres"])
        } else {
            strings(&v["genre"])
        };
        let mut directors = strings(&v["director"]);
        if directors.is_empty() {
            directors = items(&v["links"])
                .filter(|l| {
                    text(&l["category"]).is_some_and(|c| {
                        c.eq_ignore_ascii_case("director") || c.eq_ignore_ascii_case("directors")
                    })
                })
                .filter_map(|l| text(&l["name"]))
                .collect();
        }
        let writers = strings(&v["writer"]);
        let mut cast = strings(&v["cast"]);
        let mut cast_members = Vec::new();
        for entry in items(&v["app_extras"]["cast"])
            .chain(items(&v["credits_cast"]))
            .chain(items(&v["cast"]))
        {
            if let Some(member) = parse_cast_member(entry) {
                if !cast.iter().any(|c| c.eq_ignore_ascii_case(&member.name)) {
                    cast.push(member.name.clone());
                }
                push_cast_member(&mut cast_members, member);
            }
        }

        let mut trailers = Vec::new();
        for t in items(&v["trailerStreams"]) {
            let pair = youtube_id(&t["ytId"])
                .and_then(|id| youtube(&t["ytId"]).map(|u| (u, Some(youtube_thumbnail(id)))))
                .or_else(|| http(&t["url"]).map(|u| (u, None)));
            if let Some((url, thumb)) = pair {
                push_trailer_item(&mut trailers, build_trailer_item(t, url, thumb));
            }
        }
        for t in items(&v["trailers"]) {
            if let Some(id) = youtube_id(&t["source"])
                && let Some(url) = youtube(&t["source"])
            {
                let thumb = Some(youtube_thumbnail(id));
                push_trailer_item(&mut trailers, build_trailer_item(t, url, thumb));
            }
        }

        let mut season_posters = BTreeMap::new();
        if let Some(map) = v["seasonPosters"].as_object() {
            for (k, val) in map {
                if let Ok(season_num) = k.trim().parse::<u32>()
                    && let Some(url) = http(val)
                {
                    season_posters.insert(season_num, url.into());
                }
            }
        }
        for video in &videos {
            if let Some(poster) = &video.season_poster {
                season_posters
                    .entry(video.season)
                    .or_insert_with(|| poster.clone());
            }
        }

        let trailer = trailers.first().map(|t| t.url.clone());

        Some(Self {
            id: text(&v["id"])?,
            kind: resolved_kind,
            name: text(&v["name"])?,
            local: None,
            poster: http(&v["poster"]).map(Into::into),
            background: http(&v["background"]).map(Into::into),
            logo: http(&v["logo"]).map(Into::into),
            poster_shape: text(&v["posterShape"]),
            description: text(&v["description"]),
            year: number_text(&v["releaseInfo"]).or_else(|| number_text(&v["year"])),
            rating: number_text(&v["imdbRating"]),
            genres,
            videos,
            default_video: text(&v["behaviorHints"]["defaultVideoId"]),
            runtime: text(&v["runtime"]),
            cast,
            directors,
            writers,
            awards: text(&v["awards"]),
            trailer,
            status: text(&v["status"]),
            certification: text(&v["certification"])
                .or_else(|| text(&v["ageRating"]))
                .or_else(|| text(&v["contentRating"]))
                .or_else(|| text(&v["app_extras"]["certification"])),
            country: text(&v["country"]),
            language: text(&v["language"]).or_else(|| text(&v["originalLanguage"])),
            imdb_id: text(&v["imdb_id"]).or_else(|| text(&v["imdbId"])),
            cast_members,
            trailers,
            season_posters,
        })
    }
}

impl Video {
    fn parse(v: &Value) -> Option<Self> {
        fn num(v: &Value) -> Option<u32> {
            number_text(v)?.parse().ok()
        }
        let id = text(&v["id"])?;
        Some(Self {
            title: text(&v["title"])
                .or_else(|| text(&v["name"]))
                .unwrap_or_else(|| id.clone()),
            id,
            season: num(&v["season"]).unwrap_or_default(),
            episode: num(&v["episode"])
                .or_else(|| num(&v["number"]))
                .unwrap_or_default(),
            released: text(&v["released"]).or_else(|| text(&v["firstAired"])),
            description: text(&v["description"]).or_else(|| text(&v["overview"])),
            thumbnail: http(&v["thumbnail"]).map(Into::into),
            rating: positive_rating(&v["rating"]).or_else(|| positive_rating(&v["imdbRating"])),
            runtime: format_runtime(&v["runtime"]),
            season_poster: http(&v["seasonPoster"]).map(Into::into),
        })
    }
}

impl Subtitle {
    pub(super) fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            lang: text(&v["lang"])?,
            url: http(&v["url"])?,
        })
    }
}

fn parse_file_idx(v: &Value) -> Option<Option<usize>> {
    if v.is_null() {
        return Some(None);
    }
    if let Some(n) = v.as_i64() {
        return (n == -1)
            .then_some(None)
            .or_else(|| u16::try_from(n).ok().map(|idx| Some(usize::from(idx))));
    }
    if let Some(n) = v.as_u64() {
        return u16::try_from(n).ok().map(|idx| Some(usize::from(idx)));
    }
    let s = text(v)?;
    (s == "-1")
        .then_some(None)
        .or_else(|| s.parse::<u16>().ok().map(|idx| Some(usize::from(idx))))
}

fn torrent(v: &Value) -> Option<StreamSource> {
    let hash = v["infoHash"].as_str()?;
    if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let file_idx = parse_file_idx(&v["fileIdx"])?;
    let trackers_val = if v["announce"].is_array() {
        &v["announce"]
    } else {
        &v["sources"]
    };
    let trackers: Vec<String> = items(trackers_val).filter_map(text).collect();
    let mut file_filters = if let Some(single) = text(&v["fileMustInclude"]) {
        vec![single]
    } else {
        strings(&v["fileMustInclude"])
    };
    if file_filters.is_empty()
        && let Some(filename) = text(&v["behaviorHints"]["filename"])
    {
        file_filters.push(filename);
    }
    Some(StreamSource::Torrent {
        info_hash: hash.to_ascii_lowercase(),
        file_idx,
        trackers,
        file_filters,
    })
}

impl Stream {
    pub fn is_external(&self) -> bool {
        self.source.is_external()
    }

    pub fn direct_url(&self) -> Option<&Url> {
        self.source.direct_url()
    }

    pub fn external_url(&self) -> Option<&Url> {
        self.source.external_url()
    }

    pub fn is_torbox(&self) -> bool {
        let url = self
            .source
            .direct_url()
            .or_else(|| self.source.external_url());
        contains_ascii_ignore_case(&self.label, "torbox")
            || contains_ascii_ignore_case(&self.label, "tor box")
            || url.is_some_and(|u| {
                u.host_str()
                    .is_some_and(|h| h == "torbox.app" || h.ends_with(".torbox.app"))
                    || u.path_segments()
                        .is_some_and(|mut parts| parts.any(|p| p.eq_ignore_ascii_case("torbox")))
            })
    }

    pub fn is_playable_release_stream(&self) -> bool {
        !self.is_external() && !self.informational
    }

    pub fn can_continue(&self, group: &str) -> bool {
        self.source.is_direct() && self.binge_group.as_deref() == Some(group)
    }

    pub(super) fn parse(v: &Value) -> Option<Self> {
        let source = http(&v["url"])
            .map(StreamSource::Direct)
            .or_else(|| torrent(v))
            .or_else(|| {
                http(&v["externalUrl"])
                    .or_else(|| http(&v["playerFrameUrl"]))
                    .or_else(|| youtube(&v["ytId"]))
                    .map(StreamSource::External)
            })?;
        let mut headers = BTreeMap::new();
        if let Some(request) = v["behaviorHints"]["proxyHeaders"]["request"].as_object() {
            for (k, value) in request {
                let s = value.as_str()?;
                reqwest::header::HeaderName::from_bytes(k.as_bytes()).ok()?;
                reqwest::header::HeaderValue::from_str(s).ok()?;
                headers.insert(k.clone(), s.to_owned());
            }
        }
        let mut name = text(&v["name"]).unwrap_or_else(|| "Play".into());
        if source.is_torrent() {
            name = format!("P2P Torrent · {name}");
        }
        let description = text(&v["description"])
            .or_else(|| text(&v["title"]))
            .unwrap_or_default();
        let informational = text(&v["streamData"]["type"]).is_some_and(|kind| {
            kind.eq_ignore_ascii_case("error")
                || kind.eq_ignore_ascii_case("statistic")
                || kind.eq_ignore_ascii_case("info")
        });
        let label = if description.is_empty() {
            name.clone()
        } else {
            format!("{name}  ·  {description}")
        };
        Some(Self {
            binge_group: text(&v["behaviorHints"]["bingeGroup"]),
            name,
            description,
            label,
            source,
            informational,
            headers,
            subtitles: items(&v["subtitles"]).filter_map(Subtitle::parse).collect(),
        })
    }
}
