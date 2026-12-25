use super::models::{Addon, Catalog, Meta, Resource, Stream, Subtitle, http, items, strings, text};
use crate::{
    http::{ReadBoundedError, is_loopback_url, read_bounded_bytes},
    media_id::contains_ascii_ignore_case,
};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{sync::OnceLock, time::Duration};
use url::Url;

const ADDON_TIMEOUT: Duration = Duration::from_secs(90);
const SUBTITLE_ADDON_TIMEOUT: Duration = Duration::from_secs(10);

fn fetch_with_client(client: &Client, url: &Url) -> Result<Value, String> {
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

pub(super) fn fetch(url: &Url) -> Result<Value, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            crate::http::external(ADDON_TIMEOUT)
                .map_err(|_| "Cannot start HTTP client".to_owned())
        })
        .as_ref()
        .map_err(Clone::clone)?;
    fetch_with_client(client, url)
}

fn fetch_subtitles(url: &Url) -> Result<Value, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            crate::http::external(SUBTITLE_ADDON_TIMEOUT)
                .map_err(|_| "Cannot start HTTP client".to_owned())
        })
        .as_ref()
        .map_err(Clone::clone)?;
    fetch_with_client(client, url)
}

pub(super) fn manifest(input: &str) -> Result<Url, String> {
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
    pub(super) fn parse_manifest(url: Url, v: &Value) -> Result<Addon, String> {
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

    pub(super) fn endpoint(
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
        let result = fetch_subtitles(&self.endpoint("subtitles", kind, id, &[])?)?;
        Ok(result["subtitles"]
            .as_array()
            .ok_or("Missing subtitle list")?
            .iter()
            .filter_map(Subtitle::parse)
            .collect())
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
