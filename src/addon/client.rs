use super::{
    models::{
        Addon, Catalog, Meta, MetaRequest, Resource, Stream, Subtitle, http, items, strings, text,
    },
    net::{
        ADDON_CONNECT_TIMEOUT, BreakerDecision, CircuitBreaker, FetchKind, META_HEDGE_DELAY,
        ResponseCache,
    },
};
use crate::{
    http::{ReadBoundedError, is_loopback_url, read_bounded_bytes},
    media_id::{ImdbId, contains_ascii_ignore_case},
};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::{
        Arc, OnceLock,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};
use url::Url;

fn shared_client() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::http::external_with_connect_timeout(
                ADDON_CONNECT_TIMEOUT,
                FetchKind::Stream.timeout(),
            )
            .map_err(|_| "Cannot start HTTP client".to_owned())
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn shared_breaker() -> &'static CircuitBreaker {
    static BREAKER: OnceLock<CircuitBreaker> = OnceLock::new();
    BREAKER.get_or_init(CircuitBreaker::default)
}

fn shared_cache() -> &'static ResponseCache {
    static CACHE: OnceLock<ResponseCache> = OnceLock::new();
    CACHE.get_or_init(ResponseCache::default)
}

pub fn invalidate_cache() {
    shared_cache().invalidate();
}

pub fn reset_addon_state(addon_url: &str) {
    shared_breaker().reset_key(addon_url);
    shared_cache().invalidate();
}

pub fn is_addon_circuit_open(addon_url: &str) -> bool {
    shared_breaker().is_open(addon_url, Instant::now())
}

#[cfg(test)]
pub fn reset_network_state_for_tests() {
    shared_breaker().clear();
    shared_cache().invalidate();
}

struct ProbeGuard<'a> {
    breaker: &'a CircuitBreaker,
    key: &'a str,
    active: bool,
}

impl Drop for ProbeGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            self.breaker.release_probe(self.key);
        }
    }
}

fn fetch_uncached(addon_key: Option<&str>, url: &Url, kind: FetchKind) -> Result<Value, String> {
    let breaker = shared_breaker();
    let mut probe_guard = None;
    if let Some(key) = addon_key {
        match breaker.check(key, Instant::now()) {
            BreakerDecision::Allow => {}
            BreakerDecision::AllowHalfOpenProbe => {
                probe_guard = Some(ProbeGuard {
                    breaker,
                    key,
                    active: true,
                });
            }
            BreakerDecision::RejectOpen => {
                return Err("Add-on temporarily unavailable".to_owned());
            }
        }
    }
    let client = shared_client()?;
    let response = match client.get(url.clone()).timeout(kind.timeout()).send() {
        Ok(resp) => resp,
        Err(e) => {
            if let Some(key) = addon_key {
                breaker.record_failure(key, e.is_timeout(), Instant::now());
            }
            if let Some(guard) = &mut probe_guard {
                guard.active = false;
            }
            return Err(if e.is_timeout() {
                "Add-on timed out".to_owned()
            } else {
                "Cannot reach add-on".to_owned()
            });
        }
    };
    let status = response.status();
    if !status.is_success() {
        if let Some(key) = addon_key {
            let code = status.as_u16();
            if status.is_server_error() || code == 408 || code == 429 {
                breaker.record_failure(key, code == 408, Instant::now());
            } else {
                breaker.record_reachable_client_error(key);
            }
        }
        if let Some(guard) = &mut probe_guard {
            guard.active = false;
        }
        return Err(format!("Add-on returned HTTP {}", status.as_u16()));
    }
    const MAX: u64 = 16 * 1024 * 1024;
    let buf = match read_bounded_bytes(response, MAX) {
        Ok(buf) => buf,
        Err(err) => {
            if let Some(key) = addon_key {
                breaker.record_failure(
                    key,
                    matches!(err, ReadBoundedError::Io),
                    Instant::now(),
                );
            }
            if let Some(guard) = &mut probe_guard {
                guard.active = false;
            }
            return Err(match err {
                ReadBoundedError::Io => "Cannot read add-on response".to_owned(),
                ReadBoundedError::TooLarge => "Add-on response too large".to_owned(),
            });
        }
    };
    match serde_json::from_slice(&buf) {
        Ok(value) => {
            if let Some(key) = addon_key {
                breaker.record_success(key);
            }
            if let Some(guard) = &mut probe_guard {
                guard.active = false;
            }
            Ok(value)
        }
        Err(_) => {
            if let Some(key) = addon_key {
                breaker.record_reachable_client_error(key);
            }
            if let Some(guard) = &mut probe_guard {
                guard.active = false;
            }
            Err("Invalid add-on response".into())
        }
    }
}

fn fetch_resource(
    addon_key: Option<&str>,
    url: &Url,
    kind: FetchKind,
    bypass_cache: bool,
) -> Result<Arc<Value>, String> {
    shared_cache().fetch_or_coalesce(kind, url.as_str(), bypass_cache, || {
        fetch_uncached(addon_key, url, kind)
    })
}

#[cfg(test)]
pub(super) fn fetch(url: &Url) -> Result<Value, String> {
    fetch_uncached(None, url, FetchKind::Manifest)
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
        reset_addon_state(url.as_str());
        let v = fetch_uncached(None, &url, FetchKind::Manifest)?;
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
        let url = self.endpoint("catalog", &c.kind, &c.id, &extra)?;
        let result = fetch_resource(Some(self.url.as_str()), &url, FetchKind::Catalog, false)?;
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
        self.meta_with_options(kind, id, false)
    }

    fn meta_with_options(&self, kind: &str, id: &str, bypass_cache: bool) -> Result<Meta, String> {
        let url = self.endpoint("meta", kind, id, &[])?;
        let result = fetch_resource(Some(self.url.as_str()), &url, FetchKind::Meta, bypass_cache)?;
        Meta::parse(&result["meta"], kind).ok_or_else(|| "Missing title details".into())
    }

    fn parse_streams_response(result: &Value) -> Result<Vec<Stream>, String> {
        let entries = result["streams"].as_array().ok_or("Missing stream list")?;
        let streams: Vec<_> = entries.iter().filter_map(Stream::parse).collect();
        if !entries.is_empty() && streams.is_empty() {
            return Err("No direct links. Check the add-on service settings.".into());
        }
        Ok(streams)
    }

    pub(crate) fn cached_streams(&self, kind: &str, id: &str) -> Option<Vec<Stream>> {
        let url = self.endpoint("stream", kind, id, &[]).ok()?;
        let value = shared_cache().get_cached(FetchKind::Stream, url.as_str(), Instant::now())?;
        if value["streams"].as_array()?.len() > 128 {
            return None;
        }
        Self::parse_streams_response(&value).ok()
    }

    pub(crate) fn stream_response(&self, kind: &str, id: &str) -> Result<Arc<Value>, String> {
        let url = self.endpoint("stream", kind, id, &[])?;
        fetch_resource(Some(self.url.as_str()), &url, FetchKind::Stream, false)
    }

    pub fn streams(&self, kind: &str, id: &str) -> Result<Vec<Stream>, String> {
        let result = self.stream_response(kind, id)?;
        Self::parse_streams_response(&result)
    }

    pub fn streams_fresh(&self, kind: &str, id: &str) -> Result<Vec<Stream>, String> {
        let url = self.endpoint("stream", kind, id, &[])?;
        let result = fetch_resource(
            Some(self.url.as_str()),
            &url,
            FetchKind::ReleaseStream,
            true,
        )?;
        Self::parse_streams_response(&result)
    }

    pub fn subtitles(&self, kind: &str, id: &str) -> Result<Vec<Subtitle>, String> {
        let url = self.endpoint("subtitles", kind, id, &[])?;
        let result = fetch_resource(Some(self.url.as_str()), &url, FetchKind::Subtitles, false)?;
        Ok(result["subtitles"]
            .as_array()
            .ok_or("Missing subtitle list")?
            .iter()
            .filter_map(Subtitle::parse)
            .collect())
    }
}

pub fn fetch_meta_from_addons(addons: &[Addon], request: &MetaRequest) -> Result<Meta, String> {
    fetch_meta_request_with_options(addons, request, false, META_HEDGE_DELAY)
}

pub fn fetch_meta_from_addons_fresh(
    addons: &[Addon],
    request: &MetaRequest,
) -> Result<Meta, String> {
    fetch_meta_request_with_options(addons, request, true, META_HEDGE_DELAY)
}

pub fn can_lookup_meta(addons: &[Addon], request: &MetaRequest) -> bool {
    let supported = |id: &str| {
        lookup_kinds(&request.kind)
            .into_iter()
            .any(|kind| addons.iter().any(|addon| addon.supports("meta", kind, id)))
    };
    if supported(&request.id) {
        return true;
    }
    if let Some(imdb) = request.imdb_id.as_deref().and_then(ImdbId::parse)
        && supported(imdb.as_str())
    {
        return true;
    }
    if request.name.trim().is_empty() {
        return false;
    }
    let can_search = addons.iter().any(|addon| {
        addon.catalogs.iter().any(|catalog| {
            catalog.search
                && catalog.required.iter().all(|required| required == "search")
                && kinds_match(&request.kind, &catalog.kind)
        })
    });
    let has_provider = addons.iter().any(|addon| {
        addon.resources.iter().any(|resource| {
            resource.name == "meta"
                && (resource.types.is_empty()
                    || resource
                        .types
                        .iter()
                        .any(|kind| kinds_match(&request.kind, kind)))
        })
    });
    can_search && has_provider
}

fn fetch_meta_request_with_options(
    addons: &[Addon],
    request: &MetaRequest,
    bypass_cache: bool,
    hedge_delay: Duration,
) -> Result<Meta, String> {
    let direct = fetch_meta_from_addons_with_options(
        addons,
        &request.kind,
        &request.id,
        bypass_cache,
        hedge_delay,
    );
    let err = match direct {
        Ok(meta) => return Ok(meta),
        Err(err) => err,
    };
    if addons
        .iter()
        .any(|addon| addon.supports("meta", &request.kind, &request.id))
    {
        return Err(err);
    }
    resolve_meta_request(addons, request, bypass_cache, hedge_delay).ok_or(err)
}

fn resolve_meta_request(
    addons: &[Addon],
    request: &MetaRequest,
    bypass_cache: bool,
    hedge_delay: Duration,
) -> Option<Meta> {
    let mut tried = HashSet::new();
    tried.insert(request.id.clone());
    if let Some(meta) = fetch_resolved_meta(
        addons,
        request,
        &request.id,
        None,
        bypass_cache,
        hedge_delay,
    ) {
        return Some(meta);
    }
    if let Some(imdb) = request.imdb_id.as_deref().and_then(ImdbId::parse) {
        let imdb = imdb.into_inner();
        if tried.insert(imdb.clone())
            && let Some(meta) =
                fetch_resolved_meta(addons, request, &imdb, None, bypass_cache, hedge_delay)
        {
            return Some(meta);
        }
    }
    let wanted_name = normalize_title(&request.name);
    if wanted_name.is_empty() {
        return None;
    }
    let wanted_year = request.year.as_deref().and_then(parse_year);
    let mut candidates: Vec<(u8, String, String)> = Vec::new();
    for addon in addons {
        for catalog in &addon.catalogs {
            if !catalog.search
                || !catalog.required.iter().all(|required| required == "search")
                || !kinds_match(&request.kind, &catalog.kind)
            {
                continue;
            }
            let Ok(items) = addon.catalog(catalog, request.name.trim(), "", 0) else {
                continue;
            };
            for item in items {
                if normalize_title(&item.name) != wanted_name
                    || !kinds_match(&request.kind, &item.kind)
                {
                    continue;
                }
                let item_year = item.year.as_deref().and_then(parse_year);
                let score = match (wanted_year, item_year) {
                    (Some(wanted), Some(actual)) if wanted == actual => 2,
                    (Some(_), Some(_)) => continue,
                    (Some(_), None) => 1,
                    (None, _) => 2,
                };
                let mut ids = vec![item.id];
                if let Some(imdb) = item.imdb_id.as_deref().and_then(ImdbId::parse) {
                    let imdb = imdb.into_inner();
                    if !ids.contains(&imdb) {
                        ids.push(imdb);
                    }
                }
                let item_kind = item.kind;
                for id in ids {
                    if !tried.contains(&id) {
                        candidates.push((score, id, item_kind.clone()));
                    }
                }
            }
        }
    }
    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0));
    for (_, id, kind) in candidates {
        if !tried.insert(id.clone()) {
            continue;
        }
        if let Some(meta) =
            fetch_resolved_meta(addons, request, &id, Some(&kind), bypass_cache, hedge_delay)
        {
            return Some(meta);
        }
    }
    None
}

fn fetch_resolved_meta(
    addons: &[Addon],
    request: &MetaRequest,
    id: &str,
    candidate_kind: Option<&str>,
    bypass_cache: bool,
    hedge_delay: Duration,
) -> Option<Meta> {
    let mut kinds = lookup_kinds(&request.kind);
    if let Some(candidate_kind) = candidate_kind {
        for kind in lookup_kinds(candidate_kind) {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
    }
    for kind in kinds {
        if !addons.iter().any(|addon| addon.supports("meta", kind, id)) {
            continue;
        }
        if let Ok(mut meta) =
            fetch_meta_from_addons_with_options(addons, kind, id, bypass_cache, hedge_delay)
        {
            rebase_resolved_meta(&mut meta, request);
            return Some(meta);
        }
    }
    None
}

fn rebase_resolved_meta(meta: &mut Meta, request: &MetaRequest) {
    let resolved_id = meta.id.clone();
    if resolved_id != request.id {
        let old_prefix = format!("{resolved_id}:");
        let new_prefix = format!("{}:", request.id);
        for video in &mut meta.videos {
            if let Some(rest) = video.id.strip_prefix(&old_prefix) {
                video.id = format!("{new_prefix}{rest}");
            } else if video.id == resolved_id {
                video.id = request.id.clone();
            }
        }
        if let Some(default_video) = meta.default_video.take() {
            meta.default_video = Some(
                if let Some(rest) = default_video.strip_prefix(&old_prefix) {
                    format!("{new_prefix}{rest}")
                } else if default_video == resolved_id {
                    request.id.clone()
                } else {
                    default_video
                },
            );
        }
        if meta.imdb_id.is_none()
            && let Some(imdb) = ImdbId::parse(&resolved_id)
        {
            meta.imdb_id = Some(imdb.into_inner());
        }
        meta.id = request.id.clone();
    }
    meta.kind = request.kind.clone();
}

fn lookup_kinds(kind: &str) -> Vec<&str> {
    match kind {
        "tv" | "anime" => vec![kind, "series"],
        _ => vec![kind],
    }
}

fn kinds_match(left: &str, right: &str) -> bool {
    let episodic = |kind: &str| matches!(kind, "series" | "anime" | "tv");
    left == right || (episodic(left) && episodic(right))
}

fn normalize_title(raw: &str) -> String {
    let mut normalized = String::with_capacity(raw.len());
    let mut pending_space = false;
    for ch in raw.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            if pending_space && !normalized.is_empty() {
                normalized.push(' ');
            }
            pending_space = false;
            normalized.push(ch);
        } else {
            pending_space = true;
        }
    }
    normalized
}

fn parse_year(raw: &str) -> Option<u32> {
    let bytes = raw.as_bytes();
    bytes
        .windows(4)
        .find(|window| window.iter().all(u8::is_ascii_digit))
        .and_then(|window| std::str::from_utf8(window).ok()?.parse().ok())
}

pub(super) fn fetch_meta_from_addons_with_options(
    addons: &[Addon],
    kind: &str,
    id: &str,
    bypass_cache: bool,
    hedge_delay: Duration,
) -> Result<Meta, String> {
    let supporting: Vec<&Addon> = addons
        .iter()
        .filter(|addon| addon.supports("meta", kind, id))
        .collect();
    if supporting.is_empty() {
        return Err("No metadata provider for this title.".into());
    }

    let now = Instant::now();
    let breaker = shared_breaker();
    let mut healthy = Vec::new();
    let mut deprioritized = Vec::new();
    let mut open = Vec::new();
    for addon in supporting {
        match breaker.health_rank(addon.url.as_str(), now) {
            0 => healthy.push(addon),
            1 => deprioritized.push(addon),
            _ => open.push(addon),
        }
    }

    let mut candidates = healthy;
    candidates.extend(deprioritized);
    if candidates.is_empty() {
        for addon in open {
            if !breaker.is_open(addon.url.as_str(), now) {
                candidates.push(addon);
            }
        }
    }
    if candidates.is_empty() {
        return Err("Add-on temporarily unavailable".into());
    }

    if !bypass_cache {
        for addon in &candidates {
            if let Ok(url) = addon.endpoint("meta", kind, id, &[])
                && let Some(cached) = shared_cache().get_cached(FetchKind::Meta, url.as_str(), now)
                && let Some(meta) = Meta::parse(&cached["meta"], kind)
            {
                return Ok(meta);
            }
        }
    }

    if candidates.len() == 1 {
        return candidates[0].meta_with_options(kind, id, bypass_cache);
    }

    let (tx, rx) = mpsc::channel::<(usize, Result<Meta, String>)>();
    let mut finished = vec![false; candidates.len()];
    let mut last_err: Option<String> = None;

    let launch_one = |idx: usize,
                      candidates: &[&Addon],
                      tx: &mpsc::Sender<(usize, Result<Meta, String>)>| {
        let addon = candidates[idx].clone();
        let kind_owned = kind.to_owned();
        let id_owned = id.to_owned();
        let tx = tx.clone();
        thread::spawn(move || {
            let res = addon.meta_with_options(&kind_owned, &id_owned, bypass_cache);
            let _ = tx.send((idx, res));
        });
    };

    launch_one(0, &candidates, &tx);
    let mut next_to_launch = 1usize;
    let mut in_flight = 1usize;
    let mut next_hedge_at = Instant::now() + hedge_delay;

    loop {
        if next_to_launch < candidates.len() {
            if in_flight == 0 {
                launch_one(next_to_launch, &candidates, &tx);
                next_to_launch += 1;
                in_flight += 1;
                next_hedge_at = Instant::now() + hedge_delay;
                continue;
            }
            let wait = next_hedge_at.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok((idx, Ok(meta))) => {
                    if idx > 0 {
                        let win_now = Instant::now();
                        for (earlier, done) in finished.iter().enumerate().take(idx) {
                            if !done {
                                breaker.record_hedge_loss(candidates[earlier].url.as_str(), win_now);
                            }
                        }
                    }
                    return Ok(meta);
                }
                Ok((idx, Err(err))) => {
                    finished[idx] = true;
                    in_flight = in_flight.saturating_sub(1);
                    last_err = Some(err);
                    if in_flight == 0 && next_to_launch < candidates.len() {
                        launch_one(next_to_launch, &candidates, &tx);
                        next_to_launch += 1;
                        in_flight += 1;
                        next_hedge_at = Instant::now() + hedge_delay;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    launch_one(next_to_launch, &candidates, &tx);
                    next_to_launch += 1;
                    in_flight += 1;
                    next_hedge_at = Instant::now() + hedge_delay;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            if in_flight == 0 {
                break;
            }
            match rx.recv() {
                Ok((idx, Ok(meta))) => {
                    if idx > 0 {
                        let win_now = Instant::now();
                        for (earlier, done) in finished.iter().enumerate().take(idx) {
                            if !done {
                                breaker.record_hedge_loss(candidates[earlier].url.as_str(), win_now);
                            }
                        }
                    }
                    return Ok(meta);
                }
                Ok((idx, Err(err))) => {
                    finished[idx] = true;
                    in_flight = in_flight.saturating_sub(1);
                    last_err = Some(err);
                }
                Err(_) => break,
            }
        }
    }

    Err(last_err.unwrap_or_else(|| "No metadata provider for this title.".into()))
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
    let result = fetch_resource(None, &url, FetchKind::Directory, false)?;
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
