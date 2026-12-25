use super::models::{Addon, Catalog, Meta, Resource, Stream, Subtitle, http, items, strings, text};
use crate::{
    http::{ReadBoundedError, drain_error_response, is_loopback_url, read_bounded_bytes},
    media_id::contains_ascii_ignore_case,
};
use reqwest::{StatusCode, blocking::Client};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Mutex, OnceLock,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};
use url::Url;

const METADATA_REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const STREAM_REQUEST_TIMEOUT: Duration = Duration::from_secs(90);
const RELEASE_STREAM_TIMEOUT: Duration = Duration::from_secs(15);
const META_HEDGE_DELAY: Duration = Duration::from_millis(350);
const ADDON_FAILURE_COOLDOWN: Duration = Duration::from_secs(45);
const ADDON_SLOW_BYPASS_COOLDOWN: Duration = Duration::from_secs(30);
const MAX_HEALTH_ENTRIES: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CooldownKind {
    Failed,
    SlowBypass,
}

#[derive(Clone, Copy)]
struct AddonCooldown {
    until: Instant,
    kind: CooldownKind,
}

fn addon_health_map() -> &'static Mutex<HashMap<(String, &'static str), AddonCooldown>> {
    static HEALTH: OnceLock<Mutex<HashMap<(String, &'static str), AddonCooldown>>> = OnceLock::new();
    HEALTH.get_or_init(|| Mutex::new(HashMap::new()))
}

fn active_cooldown(url: &Url, resource: &'static str) -> Option<CooldownKind> {
    let now = Instant::now();
    let mut guard = addon_health_map().lock().ok()?;
    let key = (url.as_str().to_owned(), resource);
    match guard.get(&key).copied() {
        Some(entry) if entry.until > now => Some(entry.kind),
        Some(_) => {
            guard.remove(&key);
            None
        }
        None => None,
    }
}

pub(crate) fn is_addon_deprioritized(url: &Url, resource: &'static str) -> bool {
    active_cooldown(url, resource).is_some()
}

pub(crate) fn is_addon_in_failure_cooldown(url: &Url, resource: &'static str) -> bool {
    active_cooldown(url, resource) == Some(CooldownKind::Failed)
}

fn record_addon_cooldown(
    url: &Url,
    resource: &'static str,
    kind: CooldownKind,
    duration: Duration,
) {
    let Ok(mut guard) = addon_health_map().lock() else {
        return;
    };
    let now = Instant::now();
    if guard.len() >= MAX_HEALTH_ENTRIES {
        guard.retain(|_, entry| entry.until > now);
    }
    let Some(until) = now.checked_add(duration) else {
        return;
    };
    let key = (url.as_str().to_owned(), resource);
    let keep_existing = guard.get(&key).is_some_and(|existing| {
        existing.until > now
            && ((existing.kind == CooldownKind::Failed && kind == CooldownKind::SlowBypass)
                || (existing.kind == kind && existing.until >= until))
    });
    if !keep_existing {
        guard.insert(key, AddonCooldown { until, kind });
    }
}

fn record_addon_success(url: &Url, resource: &'static str, elapsed: Duration) {
    let Ok(mut guard) = addon_health_map().lock() else {
        return;
    };
    let key = (url.as_str().to_owned(), resource);
    let should_remove = guard.get(&key).is_some_and(|entry| match entry.kind {
        CooldownKind::Failed => true,
        CooldownKind::SlowBypass => elapsed < META_HEDGE_DELAY,
    });
    if should_remove {
        guard.remove(&key);
    }
}

fn shared_client() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::http::external(STREAM_REQUEST_TIMEOUT)
                .map_err(|_| "Cannot start HTTP client".to_owned())
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn fetch_with_timeout(
    url: &Url,
    timeout: Duration,
    health_key: Option<(&Url, &'static str)>,
) -> Result<Value, String> {
    let client = shared_client()?;
    let started = Instant::now();
    let response = client
        .get(url.clone())
        .timeout(timeout)
        .send()
        .map_err(|e| {
            if let Some((addon_url, resource)) = health_key {
                record_addon_cooldown(
                    addon_url,
                    resource,
                    CooldownKind::Failed,
                    ADDON_FAILURE_COOLDOWN,
                );
            }
            if e.is_timeout() {
                "Add-on timed out"
            } else {
                "Cannot reach add-on"
            }
        })?;
    if !response.status().is_success() {
        let status = response.status();
        drain_error_response(response);
        if let Some((addon_url, resource)) = health_key
            && (status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS)
        {
            record_addon_cooldown(
                addon_url,
                resource,
                CooldownKind::Failed,
                ADDON_FAILURE_COOLDOWN,
            );
        }
        return Err(format!("Add-on returned HTTP {}", status.as_u16()));
    }
    const MAX: u64 = 16 * 1024 * 1024;
    let buf = read_bounded_bytes(response, MAX).map_err(|err| match err {
        ReadBoundedError::Io => {
            if let Some((addon_url, resource)) = health_key {
                record_addon_cooldown(
                    addon_url,
                    resource,
                    CooldownKind::Failed,
                    ADDON_FAILURE_COOLDOWN,
                );
            }
            "Cannot read add-on response".to_owned()
        }
        ReadBoundedError::TooLarge => "Add-on response too large".to_owned(),
    })?;
    let parsed = serde_json::from_slice(&buf).map_err(|_| "Invalid add-on response".to_owned())?;
    if let Some((addon_url, resource)) = health_key {
        record_addon_success(addon_url, resource, started.elapsed());
    }
    Ok(parsed)
}

pub(super) fn fetch(url: &Url) -> Result<Value, String> {
    fetch_with_timeout(url, METADATA_REQUEST_TIMEOUT, None)
}

pub(super) fn fetch_meta_matching_with_hedge_delay(
    addons: &[Addon],
    kind: &str,
    id: &str,
    hedge_delay: Duration,
    accept: impl Fn(&Meta) -> bool,
) -> Result<Meta, String> {
    let mut healthy = Vec::new();
    let mut degraded = Vec::new();
    for addon in addons.iter().filter(|a| a.supports("meta", kind, id)) {
        if is_addon_deprioritized(&addon.url, "meta") {
            degraded.push(addon.clone());
        } else {
            healthy.push(addon.clone());
        }
    }
    healthy.extend(degraded);
    let candidates = healthy;

    if candidates.is_empty() {
        return Err("No metadata provider for this title.".into());
    }
    if candidates.len() == 1 {
        let meta = candidates[0].meta(kind, id)?;
        return if accept(&meta) {
            Ok(meta)
        } else {
            Err("Missing title details".into())
        };
    }

    let (tx, rx) = mpsc::channel::<(usize, Result<Meta, String>)>();
    let mut still_pending = vec![false; candidates.len()];
    let mut launched = 0usize;
    let mut completed = 0usize;
    let mut last_err = Err("No metadata provider for this title.".into());

    let spawn_candidate = |idx: usize, still_pending: &mut [bool]| {
        still_pending[idx] = true;
        let addon = candidates[idx].clone();
        let kind = kind.to_owned();
        let id = id.to_owned();
        let tx = tx.clone();
        thread::spawn(move || {
            let result = addon.meta(&kind, &id);
            let _ = tx.send((idx, result));
        });
    };

    spawn_candidate(0, &mut still_pending);
    launched += 1;
    let mut next_hedge_at = Instant::now() + hedge_delay;

    while completed < candidates.len() {
        let received = if launched < candidates.len() {
            let wait = next_hedge_at.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => {
                    spawn_candidate(launched, &mut still_pending);
                    launched += 1;
                    next_hedge_at = Instant::now() + hedge_delay;
                    None
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(msg) => Some(msg),
                Err(_) => break,
            }
        };

        let Some((idx, res)) = received else {
            continue;
        };
        still_pending[idx] = false;
        completed += 1;

        match res {
            Ok(meta) if accept(&meta) => {
                for (earlier, pending) in still_pending.iter().enumerate().take(idx) {
                    if *pending {
                        record_addon_cooldown(
                            &candidates[earlier].url,
                            "meta",
                            CooldownKind::SlowBypass,
                            ADDON_SLOW_BYPASS_COOLDOWN,
                        );
                    }
                }
                return Ok(meta);
            }
            Ok(_) => {
                last_err = Err("Missing title details".into());
            }
            Err(err) => {
                last_err = Err(err);
            }
        }

        if completed == launched && launched < candidates.len() {
            spawn_candidate(launched, &mut still_pending);
            launched += 1;
            next_hedge_at = Instant::now() + hedge_delay;
        }
    }

    last_err
}

pub fn fetch_meta_matching(
    addons: &[Addon],
    kind: &str,
    id: &str,
    accept: impl Fn(&Meta) -> bool,
) -> Result<Meta, String> {
    fetch_meta_matching_with_hedge_delay(addons, kind, id, META_HEDGE_DELAY, accept)
}

pub fn fetch_meta_from_addons(addons: &[Addon], kind: &str, id: &str) -> Result<Meta, String> {
    fetch_meta_matching(addons, kind, id, |_| true)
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
        let endpoint = self.endpoint("catalog", &c.kind, &c.id, &extra)?;
        let result = fetch_with_timeout(
            &endpoint,
            METADATA_REQUEST_TIMEOUT,
            Some((&self.url, "catalog")),
        )?;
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
        let endpoint = self.endpoint("meta", kind, id, &[])?;
        let result = fetch_with_timeout(
            &endpoint,
            METADATA_REQUEST_TIMEOUT,
            Some((&self.url, "meta")),
        )?;
        Meta::parse(&result["meta"], kind).ok_or_else(|| "Missing title details".into())
    }

    fn fetch_streams_with_timeout(
        &self,
        kind: &str,
        id: &str,
        timeout: Duration,
    ) -> Result<Vec<Stream>, String> {
        let endpoint = self.endpoint("stream", kind, id, &[])?;
        let result = fetch_with_timeout(&endpoint, timeout, Some((&self.url, "stream")))?;
        let entries = result["streams"].as_array().ok_or("Missing stream list")?;
        let streams: Vec<_> = entries.iter().filter_map(Stream::parse).collect();
        if !entries.is_empty() && streams.is_empty() {
            return Err("No direct links. Check the add-on service settings.".into());
        }
        Ok(streams)
    }

    pub fn streams(&self, kind: &str, id: &str) -> Result<Vec<Stream>, String> {
        self.fetch_streams_with_timeout(kind, id, STREAM_REQUEST_TIMEOUT)
    }

    pub fn streams_for_release_check(&self, kind: &str, id: &str) -> Result<Vec<Stream>, String> {
        self.fetch_streams_with_timeout(kind, id, RELEASE_STREAM_TIMEOUT)
    }

    pub fn subtitles(&self, kind: &str, id: &str) -> Result<Vec<Subtitle>, String> {
        let endpoint = self.endpoint("subtitles", kind, id, &[])?;
        let result = fetch_with_timeout(
            &endpoint,
            METADATA_REQUEST_TIMEOUT,
            Some((&self.url, "subtitles")),
        )?;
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
