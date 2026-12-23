use crate::{
    http::{ReadBoundedError, is_loopback_url, read_bounded_bytes},
    media_id::{ImdbId, contains_ascii_ignore_case},
};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::OnceLock, time::Duration};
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
#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Meta {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub local: Option<std::path::PathBuf>,
    pub poster: Option<String>,
    pub background: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub poster_shape: Option<String>,
    pub description: Option<String>,
    pub year: Option<String>,
    pub rating: Option<String>,
    pub genres: Vec<String>,
    pub videos: Vec<Video>,
    #[serde(default)]
    pub default_video: Option<String>,
    pub runtime: Option<String>,
    pub cast: Vec<String>,
    #[serde(default)]
    pub directors: Vec<String>,
    #[serde(default)]
    pub writers: Vec<String>,
    #[serde(default)]
    pub awards: Option<String>,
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
    pub released: Option<String>,
    pub description: Option<String>,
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
#[derive(Clone, Debug)]
pub struct Subtitle {
    pub lang: String,
    pub url: Url,
}

fn text(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
fn number_text(v: &Value) -> Option<String> {
    text(v).or_else(|| v.as_number().map(ToString::to_string))
}
fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn strings(v: &Value) -> Vec<String> {
    items(v).filter_map(text).collect()
}
fn http(v: &Value) -> Option<Url> {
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
    if let Some(url) = http(&v["photo"])
        .or_else(|| http(&v["image"]))
        .or_else(|| http(&v["avatar"]))
        .or_else(|| http(&v["profile"]))
        .or_else(|| http(&v["profile_path"]))
        .or_else(|| http(&v["profilePath"]))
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
fn fetch(url: &Url) -> Result<Value, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            crate::http::external(Duration::from_secs(90))
                .map_err(|_| "Cannot start HTTP client".to_owned())
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let response = client.get(url.clone()).send().map_err(|e| {
        if e.is_timeout() {
            "Add-on timed out"
        } else {
            "Cannot reach add-on"
        }
    })?;
    if !response.status().is_success() {
        return Err(format!(
            "Add-on returned HTTP {}",
            response.status().as_u16()
        ));
    }
    const MAX: u64 = 16 * 1024 * 1024;
    let buf = read_bounded_bytes(response, MAX).map_err(|err| match err {
        ReadBoundedError::Io => "Cannot read add-on response".to_owned(),
        ReadBoundedError::TooLarge => "Add-on response too large".to_owned(),
    })?;
    serde_json::from_slice(&buf).map_err(|_| "Invalid add-on response".into())
}

fn manifest(input: &str) -> Result<Url, String> {
    let input = input.trim();
    let value = input
        .strip_prefix("stremio://")
        .map(|s| format!("https://{s}"));
    let mut url =
        Url::parse(value.as_deref().unwrap_or(input)).map_err(|_| "Invalid manifest URL")?;
    let local = is_loopback_url(&url);
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || !url.path().ends_with("/manifest.json")
    {
        return Err("Use a configured HTTPS or stremio:// link ending in /manifest.json".into());
    }
    url.set_fragment(None);
    Ok(url)
}

impl Catalog {
    fn parse(v: &Value) -> Option<Self> {
        let id = text(&v["id"])?;
        let mut genres = strings(&v["genres"]);
        let mut required = strings(&v["extraRequired"]);
        let mut supported = strings(&v["extraSupported"]);
        for extra in items(&v["extra"]) {
            let Some(name) = text(&extra["name"]) else {
                continue;
            };
            if name == "genre" && genres.is_empty() {
                genres = strings(&extra["options"])
            }
            if extra["isRequired"] == true && !required.contains(&name) {
                required.push(name.clone())
            }
            supported.push(name);
        }
        Some(Self {
            name: text(&v["name"]).unwrap_or_else(|| id.clone()),
            id,
            kind: text(&v["type"])?,
            genres,
            required,
            search: supported.iter().any(|s| s == "search"),
            paginate: supported.iter().any(|s| s == "skip"),
        })
    }
}
impl Addon {
    fn parse_manifest(url: Url, v: &Value) -> Result<Addon, String> {
        if v["behaviorHints"]["configurationRequired"] == true {
            return Err("Configure this add-on first. Then copy its install link.".into());
        }
        let top_types = strings(&v["types"]);
        let top_prefixes = strings(&v["idPrefixes"]);
        let resources = items(&v["resources"])
            .filter_map(|r| {
                let name = text(r).or_else(|| text(&r["name"]))?;
                let types = if r.get("types").is_some_and(Value::is_array) {
                    strings(&r["types"])
                } else {
                    top_types.clone()
                };
                let prefixes = if r.get("idPrefixes").is_some_and(Value::is_array) {
                    strings(&r["idPrefixes"])
                } else {
                    top_prefixes.clone()
                };
                Some(Resource {
                    name,
                    types,
                    prefixes,
                })
            })
            .collect::<Vec<_>>();
        if resources.is_empty() || text(&v["id"]).is_none() {
            return Err("Invalid add-on manifest".into());
        }
        Ok(Self {
            name: text(&v["name"]).ok_or("Missing add-on name")?,
            url,
            version: text(&v["version"]),
            description: text(&v["description"]),
            logo: http(&v["logo"]).map(Into::into),
            types: top_types,
            configurable: v["behaviorHints"]["configurable"] == true,
            catalogs: items(&v["catalogs"]).filter_map(Catalog::parse).collect(),
            resources,
        })
    }

    pub fn install(input: &str) -> Result<Addon, String> {
        let url = manifest(input)?;
        let v = fetch(&url)?;
        Self::parse_manifest(url, &v)
    }
    pub fn is_aiostreams(&self) -> bool {
        contains_ascii_ignore_case(&self.name, "aiostreams")
            || self
                .url
                .host_str()
                .is_some_and(|h| contains_ascii_ignore_case(h, "aiostreams"))
            || self
                .url
                .path_segments()
                .is_some_and(|mut parts| parts.any(|p| contains_ascii_ignore_case(p, "aiostreams")))
    }

    pub fn supports(&self, resource: &str, kind: &str, id: &str) -> bool {
        if resource == "catalog" {
            return self.catalogs.iter().any(|c| c.kind == kind && c.id == id);
        }
        self.resources.iter().any(|r| {
            r.name == resource
                && (r.types.is_empty() || r.types.iter().any(|t| t == kind))
                && (r.prefixes.is_empty() || r.prefixes.iter().any(|p| id.starts_with(p)))
        })
    }
    fn endpoint(
        &self,
        resource: &str,
        kind: &str,
        id: &str,
        extras: &[(&str, &str)],
    ) -> Result<Url, String> {
        if [kind, id].iter().any(|s| matches!(*s, "" | "." | "..")) {
            return Err("Invalid add-on identifier".into());
        }
        let mut url = self.url.clone();
        url.path_segments_mut()
            .map_err(|_| "Invalid add-on address")?
            .pop()
            .extend([resource, kind, id]);
        let mut path = url.path().to_owned();
        if !extras.is_empty() {
            let extra = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(extras.iter().copied())
                .finish()
                .replace('+', "%20");
            path.push('/');
            path.push_str(&extra);
        }
        path.push_str(".json");
        url.set_path(&path);
        Ok(url)
    }
    pub fn catalog(
        &self,
        c: &Catalog,
        search: &str,
        genre: &str,
        skip: usize,
    ) -> Result<Vec<Meta>, String> {
        let mut extra = Vec::new();
        if !search.is_empty() {
            extra.push(("search", search))
        }
        if !genre.is_empty() {
            extra.push(("genre", genre))
        }
        let offset = skip.to_string();
        if skip > 0 {
            extra.push(("skip", &offset))
        }
        let result = fetch(&self.endpoint("catalog", &c.kind, &c.id, &extra)?)?;
        let metas = result["metas"]
            .as_array()
            .or_else(|| result["metasDetailed"].as_array())
            .ok_or("Missing catalog results")?;
        Ok(metas
            .iter()
            .filter_map(|m| Meta::parse(m, &c.kind))
            .collect())
    }
    pub fn meta(&self, kind: &str, id: &str) -> Result<Meta, String> {
        let result = fetch(&self.endpoint("meta", kind, id, &[])?)?;
        Meta::parse(&result["meta"], kind).ok_or_else(|| "Missing title details".into())
    }
    pub fn streams(&self, kind: &str, id: &str) -> Result<Vec<Stream>, String> {
        let result = fetch(&self.endpoint("stream", kind, id, &[])?)?;
        let entries = result["streams"].as_array().ok_or("Missing stream list")?;
        let streams: Vec<_> = entries.iter().filter_map(Stream::parse).collect();
        if !entries.is_empty() && streams.is_empty() {
            return Err("No direct links. Check the add-on service settings.".into());
        }
        Ok(streams)
    }
    pub fn subtitles(&self, kind: &str, id: &str) -> Result<Vec<Subtitle>, String> {
        let result = fetch(&self.endpoint("subtitles", kind, id, &[])?)?;
        Ok(result["subtitles"]
            .as_array()
            .ok_or("Missing subtitle list")?
            .iter()
            .filter_map(Subtitle::parse)
            .collect())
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

    pub fn prev_video(&self, video_id: &str) -> Option<&Video> {
        self.videos
            .windows(2)
            .find(|w| w[1].id == video_id)
            .map(|w| &w[0])
    }

    fn parse(v: &Value, kind: &str) -> Option<Self> {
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
            let (url, default_thumb) = if let Some(id) = youtube_id(&t["ytId"])
                && let Some(u) = youtube(&t["ytId"])
            {
                (u, Some(youtube_thumbnail(id)))
            } else if let Some(u) = http(&t["url"]) {
                (u, None)
            } else {
                continue;
            };
            let kind = text(&t["type"])
                .or_else(|| text(&t["kind"]))
                .unwrap_or_else(|| "Trailer".into());
            let title = text(&t["title"])
                .or_else(|| text(&t["name"]))
                .unwrap_or_else(|| kind.clone());
            let thumbnail = http(&t["thumbnail"]).map(Into::into).or(default_thumb);
            push_trailer_item(
                &mut trailers,
                TrailerItem {
                    title,
                    kind,
                    url,
                    thumbnail,
                },
            );
        }
        for t in items(&v["trailers"]) {
            let Some(id) = youtube_id(&t["source"]) else {
                continue;
            };
            let Some(url) = youtube(&t["source"]) else {
                continue;
            };
            let kind = text(&t["type"])
                .or_else(|| text(&t["kind"]))
                .unwrap_or_else(|| "Trailer".into());
            let title = text(&t["title"])
                .or_else(|| text(&t["name"]))
                .unwrap_or_else(|| kind.clone());
            let thumbnail = http(&t["thumbnail"])
                .map(Into::into)
                .or_else(|| Some(youtube_thumbnail(id)));
            push_trailer_item(
                &mut trailers,
                TrailerItem {
                    title,
                    kind,
                    url,
                    thumbnail,
                },
            );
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
    fn parse(v: &Value) -> Option<Self> {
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
        if n == -1 {
            return Some(None);
        }
        return u16::try_from(n).ok().map(|idx| Some(usize::from(idx)));
    }
    if let Some(n) = v.as_u64() {
        return u16::try_from(n).ok().map(|idx| Some(usize::from(idx)));
    }
    if let Some(s) = text(v) {
        if s == "-1" {
            return Some(None);
        }
        return s.parse::<u16>().ok().map(|idx| Some(usize::from(idx)));
    }
    None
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

    fn parse(v: &Value) -> Option<Self> {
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

#[derive(Clone)]
pub struct Listing {
    pub name: String,
    pub version: Option<String>,
    pub description: String,
    pub logo: Option<String>,
    pub types: Vec<String>,
    pub manifest: Url,
    pub configure: Option<Url>,
    pub required: bool,
}

pub fn directory(community: bool) -> Result<Vec<Listing>, String> {
    let group = if community { "community" } else { "official" };
    let url = Url::parse(&format!(
        "https://v3-cinemeta.strem.io/addon_catalog/all/{group}.json"
    ))
    .map_err(|_| "Invalid directory")?;
    let result = fetch(&url)?;
    let list = result["addons"]
        .as_array()
        .ok_or("Invalid add-on directory")?;
    Ok(list
        .iter()
        .filter_map(|entry| {
            let url = manifest(entry["transportUrl"].as_str()?).ok()?;
            if url.scheme() != "https" {
                return None;
            }
            let m = &entry["manifest"];
            let hints = &m["behaviorHints"];
            let required = hints["configurationRequired"] == true;
            let configure = if required || hints["configurable"] == true {
                url.join("configure").ok()
            } else {
                None
            };
            Some(Listing {
                name: text(&m["name"])?,
                version: text(&m["version"]),
                description: text(&m["description"]).unwrap_or_default(),
                logo: http(&m["logo"]).map(Into::into),
                types: strings(&m["types"]),
                manifest: url,
                configure,
                required,
            })
        })
        .collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn configured_url_preserves_path_and_query() {
        let url = manifest("stremio://nightly.example/stremio/user/a%2Fb%3D/manifest.json?k=cv%3D")
            .unwrap();
        let addon = Addon {
            name: "Nightly".into(),
            url,
            version: None,
            description: None,
            logo: None,
            types: vec![],
            configurable: false,
            catalogs: vec![],
            resources: vec![],
        };
        assert_eq!(
            addon
                .endpoint("stream", "series", "tt0903747:2:5", &[])
                .unwrap()
                .as_str(),
            "https://nightly.example/stremio/user/a%2Fb%3D/stream/series/tt0903747:2:5.json?k=cv%3D"
        );
        assert_eq!(
            addon
                .endpoint(
                    "catalog",
                    "movie",
                    "a/b",
                    &[("search", "A & B + C/D"), ("skip", "40")]
                )
                .unwrap()
                .path(),
            "/stremio/user/a%2Fb%3D/catalog/movie/a%2Fb/search=A%20%26%20B%20%2B%20C%2FD&skip=40.json"
        );
        assert!(manifest("file:///manifest.json").is_err());
        assert!(manifest("https://nightly.example/configure").is_err());
    }

    #[test]
    fn recognizes_provider_in_nightly_path_and_matches_binge_group() {
        let stream=Stream::parse(&json!({"name":"1080p","url":"https://nightly.example/play/torbox/token","behaviorHints":{"bingeGroup":"demo"}})).unwrap();
        assert!(stream.is_torbox());
        assert!(!stream.label.contains("token"));
        assert!(stream.can_continue("demo"));
        assert!(!stream.can_continue("other"));
        assert!(
            !Stream::parse(&json!({"url":"https://nightly.example/play/file?search=torbox"}))
                .unwrap()
                .is_torbox()
        );
    }
    #[test]
    fn sorts_out_of_order_episodes_without_rebuilding_video_ids() {
        let m = Meta::parse(
            &json!({"id":"series","name":"Demo","behaviorHints":{"defaultVideoId":"six"},"videos":[
                {"id":"seven","episode":7,"season":1},
                {"id":"next","episode":1,"season":2},
                {"id":"six","episode":6,"season":1}
            ]}),
            "series",
        )
        .unwrap();
        assert_eq!(m.video_id(), "six");
        assert_eq!(
            m.videos.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
            ["six", "seven", "next"]
        );
    }
    #[test]
    fn builds_torrent_source() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let stream = Stream::parse(
            &json!({"infoHash":hash,"sources":["tracker:http://test/"],"fileMustInclude":["A B"]}),
        )
        .unwrap();
        assert_eq!(
            stream.source,
            StreamSource::Torrent {
                info_hash: hash.to_owned(),
                file_idx: None,
                trackers: vec!["tracker:http://test/".into()],
                file_filters: vec!["A B".into()],
            }
        );
        assert!(Stream::parse(&json!({"infoHash":"invalid"})).is_none());
        assert_eq!(
            Stream::parse(&json!({"infoHash":hash,"fileIdx":2}))
                .unwrap()
                .source,
            StreamSource::Torrent {
                info_hash: hash.to_owned(),
                file_idx: Some(2),
                trackers: vec![],
                file_filters: vec![],
            }
        );
    }
    #[test]
    fn rejects_unsafe_media_and_headers() {
        assert!(Stream::parse(&json!({"url":"file:///etc/passwd"})).is_none());
        assert!(Stream::parse(&json!({"url":"https://example.org/a","behaviorHints":{"proxyHeaders":{"request":{"X":"secret\r\nCookie:token"}}}})).is_none());
    }

    #[test]
    fn configured_nightly_torbox_fixture() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let serve = std::thread::spawn(move || {
            for (path, body) in [
                (
                    "manifest.json",
                    json!({"id":"nightly","name":"AIOStreams Nightly","resources":[{"name":"stream","types":["movie","series"],"idPrefixes":["tt"]},"subtitles"],"types":["movie"],"idPrefixes":["kitsu:"]}),
                ),
                (
                    "stream/series/tt0903747:2:5.json",
                    json!({"streams":[{"name":"TorBox","description":"1080p","url":"https://nightly.example/play?id=1%2F2","behaviorHints":{"notWebReady":true,"proxyHeaders":{"request":{"Referer":"https://example.org/"}}},"subtitles":[{"lang":"eng","url":"https://example.org/english.vtt"}]}]}),
                ),
            ] {
                let (mut conn, _) = server.accept().unwrap();
                let mut lines = BufReader::new(&conn).lines();
                assert_eq!(
                    lines.next().unwrap().unwrap(),
                    format!("GET /stremio/private/{path} HTTP/1.1")
                );
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                let data = body.to_string();
                write!(
                    conn,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                    data.len()
                )
                .unwrap();
            }
        });
        let addon =
            Addon::install(&format!("http://{address}/stremio/private/manifest.json")).unwrap();
        let id = "tt0903747:2:5";
        assert!(addon.supports("stream", "series", id));
        assert!(!addon.supports("stream", "movie", "kitsu:1"));
        assert!(addon.supports("subtitles", "movie", "kitsu:1"));
        let result = addon.streams("series", id).unwrap();
        serve.join().unwrap();
        let s = &result[0];
        assert!(!s.is_external());
        assert!(s.label.contains("TorBox"));
        assert_eq!(
            s.direct_url().map(Url::as_str),
            Some("https://nightly.example/play?id=1%2F2")
        );
        assert_eq!(s.headers["Referer"], "https://example.org/");
        assert_eq!(s.subtitles[0].lang, "eng");
    }

    #[test]
    #[ignore = "Requires network access to public Cinemeta"]
    fn live_cinemeta() {
        for community in [true, false] {
            assert!(!directory(community).unwrap().is_empty());
        }
        let addon = Addon::install("https://v3-cinemeta.strem.io/manifest.json").unwrap();
        let c = addon
            .catalogs
            .iter()
            .find(|c| c.kind == "movie" && c.id == "top")
            .unwrap();
        assert!(c.search);
        assert!(!addon.catalog(c, "", "", 0).unwrap().is_empty());
        assert!(
            addon
                .catalog(c, "The Matrix", "", 0)
                .unwrap()
                .iter()
                .any(|m| m.id == "tt0133093")
        );
        let meta = addon.meta("series", "tt0903747").unwrap();
        assert!(
            meta.videos
                .iter()
                .any(|v| v.id == "tt0903747:1:1" && v.episode == 1)
        );
    }

    #[test]
    fn object_resources_inherit_missing_top_level_types_and_prefixes() {
        let manifest_url = Url::parse("https://addon.example/manifest.json").unwrap();
        let addon = Addon::parse_manifest(
            manifest_url,
            &json!({
                "id": "demo.inherit",
                "name": "Demo",
                "types": ["movie", "series"],
                "idPrefixes": ["tt", "kitsu:"],
                "resources": [
                    {"name": "meta", "types": ["series"]},
                    {"name": "stream", "idPrefixes": ["tt"]},
                    {"name": "subtitles", "types": ["movie"], "idPrefixes": []},
                    "catalog"
                ],
                "catalogs": []
            }),
        )
        .unwrap();

        assert!(addon.supports("meta", "series", "tt123"));
        assert!(addon.supports("meta", "series", "kitsu:99"));
        assert!(!addon.supports("meta", "movie", "tt123"));
        assert!(!addon.supports("meta", "series", "tmdb:1"));

        assert!(addon.supports("stream", "movie", "tt123"));
        assert!(addon.supports("stream", "series", "tt123"));
        assert!(!addon.supports("stream", "movie", "kitsu:99"));

        assert!(addon.supports("subtitles", "movie", "anything:1"));
        assert!(!addon.supports("subtitles", "series", "anything:1"));
    }

    #[test]
    fn torrent_accepts_string_filters_filename_fallback_and_flexible_file_idx() {
        let hash = "0123456789abcdef0123456789abcdef01234567";

        let s_str = Stream::parse(&json!({
            "name": "4K",
            "infoHash": hash,
            "fileIdx": -1,
            "fileMustInclude": "S01E02.*1080p"
        }))
        .unwrap();
        assert_eq!(s_str.name, "P2P Torrent · 4K");
        assert_eq!(
            s_str.source,
            StreamSource::Torrent {
                info_hash: hash.to_owned(),
                file_idx: None,
                trackers: vec![],
                file_filters: vec!["S01E02.*1080p".into()],
            }
        );

        let s_num_str = Stream::parse(&json!({
            "infoHash": hash,
            "fileIdx": "7",
            "behaviorHints": {"filename": "Show.S01E07.mkv"}
        }))
        .unwrap();
        assert_eq!(
            s_num_str.source,
            StreamSource::Torrent {
                info_hash: hash.to_owned(),
                file_idx: Some(7),
                trackers: vec![],
                file_filters: vec!["Show.S01E07.mkv".into()],
            }
        );

        let s_neg_str = Stream::parse(&json!({
            "infoHash": hash,
            "fileIdx": "-1"
        }))
        .unwrap();
        assert_eq!(
            s_neg_str.source,
            StreamSource::Torrent {
                info_hash: hash.to_owned(),
                file_idx: None,
                trackers: vec![],
                file_filters: vec![],
            }
        );

        assert!(Stream::parse(&json!({"infoHash": hash, "fileIdx": -2})).is_none());
        assert!(Stream::parse(&json!({"infoHash": hash, "fileIdx": "abc"})).is_none());
        assert!(Stream::parse(&json!({"infoHash": hash, "fileIdx": 70000})).is_none());
    }

    #[test]
    fn meta_sorts_videos_using_resolved_kind_or_numbered_episodes() {
        let m_resolved = Meta::parse(
            &json!({
                "id": "show1",
                "type": "series",
                "name": "Resolved Series",
                "videos": [
                    {"id": "e2", "season": 1, "episode": 2},
                    {"id": "e1", "season": 1, "episode": 1}
                ]
            }),
            "other",
        )
        .unwrap();
        assert_eq!(m_resolved.kind, "series");
        assert_eq!(
            m_resolved
                .videos
                .iter()
                .map(|v| v.id.as_str())
                .collect::<Vec<_>>(),
            ["e1", "e2"]
        );

        let m_anime = Meta::parse(
            &json!({
                "id": "anime1",
                "type": "anime",
                "name": "Anime",
                "videos": [
                    {"id": "ep10", "season": 1, "episode": 10},
                    {"id": "ep2", "season": 1, "episode": 2}
                ]
            }),
            "anime",
        )
        .unwrap();
        assert_eq!(
            m_anime
                .videos
                .iter()
                .map(|v| v.id.as_str())
                .collect::<Vec<_>>(),
            ["ep2", "ep10"]
        );
    }

    #[test]
    fn redirect_policy_blocks_downgrades_ssrf_and_excess_hops() {
        use crate::http::redirect_allowed;
        let ext_https = Url::parse("https://addon.example/manifest.json").unwrap();
        let ext_https_2 = Url::parse("https://cdn.example/manifest.json").unwrap();
        let ext_http = Url::parse("http://cdn.example/manifest.json").unwrap();
        let local_http = Url::parse("http://127.0.0.1:8080/secret").unwrap();
        let local_https = Url::parse("https://localhost:8443/secret").unwrap();
        let local_v6 = Url::parse("https://[::1]/secret").unwrap();
        let unspec = Url::parse("https://0.0.0.0/secret").unwrap();

        assert!(redirect_allowed(std::slice::from_ref(&ext_https), &ext_https_2).is_ok());
        assert!(redirect_allowed(&vec![ext_https.clone(); 5], &ext_https_2).is_ok());
        assert!(redirect_allowed(&vec![ext_https.clone(); 6], &ext_https_2).is_err());

        assert!(redirect_allowed(std::slice::from_ref(&ext_https), &ext_http).is_err());
        assert!(redirect_allowed(std::slice::from_ref(&ext_https), &local_https).is_err());
        assert!(redirect_allowed(std::slice::from_ref(&ext_http), &local_http).is_err());
        assert!(redirect_allowed(std::slice::from_ref(&ext_https), &local_v6).is_err());
        assert!(redirect_allowed(std::slice::from_ref(&ext_https), &unspec).is_err());

        assert!(redirect_allowed(std::slice::from_ref(&local_http), &local_http).is_ok());

        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let task = std::thread::spawn(move || {
            for hop in 0..6 {
                let (mut conn, _) = server.accept().unwrap();
                let mut reader = BufReader::new(&conn);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                for l in reader.lines() {
                    if l.unwrap().is_empty() {
                        break;
                    }
                }
                let next = hop + 1;
                write!(
                    conn,
                    "HTTP/1.1 302 Found\r\nLocation: http://{addr}/hop/{next}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
        });
        let start_url = Url::parse(&format!("http://{addr}/hop/0")).unwrap();
        assert!(fetch(&start_url).is_err());
        task.join().unwrap();
    }

    #[test]
    fn parses_extended_meta_and_video_details_fields() {
        let meta = Meta::parse(
            &json!({
                "id": "tmdb:12345",
                "imdb_id": "tt0903747",
                "type": "series",
                "name": "Example Show",
                "status": "Continuing",
                "contentRating": "TV-MA",
                "country": "US",
                "originalLanguage": "EN",
                "cast": ["Bryan Cranston", {"name": "Aaron Paul", "character": "Jesse Pinkman"}],
                "app_extras": {
                    "cast": [
                        {
                            "name": "Bryan Cranston",
                            "character": "Walter White",
                            "photo": "https://img.example/bryan.jpg"
                        },
                        {
                            "name": "Anna Gunn",
                            "role": "Skyler White",
                            "image": "https://img.example/anna.jpg"
                        }
                    ]
                },
                "trailerStreams": [
                    {"title": "Official Trailer", "ytId": "abc123_XY"},
                    {"title": "Duplicate Trailer", "ytId": "abc123_XY"}
                ],
                "trailers": [
                    {"source": "abc123_XY", "type": "Trailer"},
                    {"source": "teaser_99", "type": "Teaser", "title": "Season 2 Teaser"}
                ],
                "seasonPosters": {
                    "1": "https://img.example/s1.jpg"
                },
                "videos": [
                    {
                        "id": "tt0903747:1:1",
                        "title": "Pilot",
                        "season": 1,
                        "episode": 1,
                        "rating": "9.1",
                        "runtime": 58,
                        "seasonPoster": "https://img.example/s1-fallback.jpg"
                    },
                    {
                        "id": "tt0903747:2:1",
                        "title": "Seven Thirty-Seven",
                        "season": 2,
                        "episode": 1,
                        "imdbRating": 0,
                        "runtime": "47",
                        "seasonPoster": "https://img.example/s2.jpg"
                    }
                ]
            }),
            "series",
        )
        .unwrap();

        assert_eq!(meta.status.as_deref(), Some("Continuing"));
        assert_eq!(meta.certification.as_deref(), Some("TV-MA"));
        assert_eq!(meta.country.as_deref(), Some("US"));
        assert_eq!(meta.language.as_deref(), Some("EN"));
        assert_eq!(meta.imdb_id.as_deref(), Some("tt0903747"));
        assert_eq!(meta.cast, vec!["Bryan Cranston", "Anna Gunn", "Aaron Paul"]);
        assert_eq!(meta.cast_members.len(), 3);
        assert_eq!(meta.cast_members[0].name, "Bryan Cranston");
        assert_eq!(meta.cast_members[0].role.as_deref(), Some("Walter White"));
        assert_eq!(
            meta.cast_members[0].photo.as_deref(),
            Some("https://img.example/bryan.jpg")
        );
        assert_eq!(meta.cast_members[1].name, "Anna Gunn");
        assert_eq!(meta.cast_members[1].role.as_deref(), Some("Skyler White"));
        assert_eq!(meta.cast_members[2].name, "Aaron Paul");
        assert_eq!(meta.cast_members[2].role.as_deref(), Some("Jesse Pinkman"));

        assert_eq!(meta.trailers.len(), 2);
        assert_eq!(meta.trailers[0].title, "Official Trailer");
        assert_eq!(meta.trailers[0].kind, "Trailer");
        assert_eq!(
            meta.trailers[0].url.as_str(),
            "https://www.youtube.com/watch?v=abc123_XY"
        );
        assert_eq!(
            meta.trailers[0].thumbnail.as_deref(),
            Some("https://img.youtube.com/vi/abc123_XY/mqdefault.jpg")
        );
        assert_eq!(meta.trailers[1].kind, "Teaser");
        assert_eq!(meta.trailers[1].title, "Season 2 Teaser");
        assert_eq!(
            meta.trailer.as_ref().map(Url::as_str),
            Some("https://www.youtube.com/watch?v=abc123_XY")
        );

        assert_eq!(
            meta.season_posters.get(&1).map(String::as_str),
            Some("https://img.example/s1.jpg")
        );
        assert_eq!(
            meta.season_posters.get(&2).map(String::as_str),
            Some("https://img.example/s2.jpg")
        );

        assert_eq!(meta.videos[0].rating.as_deref(), Some("9.1"));
        assert_eq!(meta.videos[0].runtime.as_deref(), Some("58m"));
        assert_eq!(meta.videos[1].rating, None);
        assert_eq!(meta.videos[1].runtime.as_deref(), Some("47m"));

        let serialized = serde_json::to_value(Meta::default()).unwrap();
        assert!(serialized.get("status").is_none());
        assert!(serialized.get("cast_members").is_none());
        assert!(serialized.get("trailers").is_none());
        assert!(serialized.get("season_posters").is_none());
    }

    #[test]
    fn parse_cast_member_resolves_relative_tmdb_profile_paths_and_aliases() {
        let meta = Meta::parse(
            &json!({
                "id": "tt0372784",
                "type": "movie",
                "name": "Batman Begins",
                "credits_cast": [
                    {
                        "name": "Christian Bale",
                        "character": "Bruce Wayne",
                        "profile_path": "/b7fTC9WFkgqGOv77mLQtmD4Htuy.jpg"
                    },
                    {
                        "name": "Michael Caine",
                        "role": "Alfred",
                        "profilePath": "/bVZRMlpjTAO2pJK6v90buFgVbSW.jpg"
                    },
                    {
                        "name": "Ken Watanabe",
                        "avatar": "https://img.example/ken.jpg"
                    }
                ]
            }),
            "movie",
        )
        .unwrap();

        assert_eq!(meta.cast_members.len(), 3);
        assert_eq!(
            meta.cast_members[0].photo.as_deref(),
            Some("https://image.tmdb.org/t/p/w300/b7fTC9WFkgqGOv77mLQtmD4Htuy.jpg")
        );
        assert_eq!(
            meta.cast_members[1].photo.as_deref(),
            Some("https://image.tmdb.org/t/p/w300/bVZRMlpjTAO2pJK6v90buFgVbSW.jpg")
        );
        assert_eq!(
            meta.cast_members[2].photo.as_deref(),
            Some("https://img.example/ken.jpg")
        );
    }

    #[test]
    fn parses_app_extras_certification_fallback() {
        let meta = Meta::parse(
            &json!({
                "id": "tt0114388",
                "type": "movie",
                "name": "Sense and Sensibility",
                "app_extras": {
                    "certification": "PG"
                }
            }),
            "movie",
        )
        .unwrap();
        assert_eq!(meta.certification.as_deref(), Some("PG"));

        let top_level_wins = Meta::parse(
            &json!({
                "id": "tt0114388",
                "type": "movie",
                "name": "Sense and Sensibility",
                "certification": "PG-13",
                "app_extras": {
                    "certification": "PG"
                }
            }),
            "movie",
        )
        .unwrap();
        assert_eq!(top_level_wins.certification.as_deref(), Some("PG-13"));
    }
}
