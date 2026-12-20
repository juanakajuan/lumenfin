use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, hash_map::RandomState},
    hash::{BuildHasher, Hasher},
    io::{ErrorKind, Read, Write},
    net::{
        IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket,
    },
    sync::{
        Arc, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::{Host, Url};

pub const LOCAL: &str = "http://127.0.0.1:11470/";

const UNAVAILABLE: &str = "Start Stremio Service on port 11470 and try again.";
const SSDP_MULTICAST: &str = "239.255.255.250:1900";
const SSDP_TARGETS: [&str; 2] = [
    "urn:schemas-upnp-org:device:MediaRenderer:1",
    "urn:schemas-upnp-org:service:AVTransport:1",
];
const SSDP_MX_SECS: u64 = 1;
const SSDP_LISTEN_WINDOW: Duration = Duration::from_millis(1800);
const SSDP_READ_TIMEOUT: Duration = Duration::from_millis(200);
const DESCRIPTOR_TIMEOUT: Duration = Duration::from_secs(2);
const STREMIO_PROBE_TIMEOUT: Duration = Duration::from_millis(300);
const SOAP_TIMEOUT: Duration = Duration::from_secs(10);
const RELAY_HEADER_TIMEOUT: Duration = Duration::from_secs(10);
const RELAY_UPSTREAM_READ_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_DESCRIPTOR_BYTES: usize = 256 * 1024;
const MAX_FAULT_BYTES: u64 = 16 * 1024;
const MAX_RELAY_HEADER_BYTES: usize = 16 * 1024;
const MAX_RELAY_CONNECTIONS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Dlna {
        control_url: Url,
        service_type: String,
    },
    StremioService,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
}

impl Device {
    pub fn protocol_label(&self) -> &'static str {
        match self.kind {
            DeviceKind::Dlna { .. } => "DLNA",
            DeviceKind::StremioService => "Service",
        }
    }
}

#[derive(Deserialize)]
struct StremioDevice {
    id: String,
    name: String,
}

#[derive(Serialize)]
struct Cast<'a> {
    source: &'a Url,
    time: u64,
}

fn shared_http_client() -> Result<Client, String> {
    static SHARED: OnceLock<Result<Client, String>> = OnceLock::new();
    SHARED
        .get_or_init(|| {
            Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
        })
        .clone()
}

#[cfg(test)]
fn http_client(timeout: Duration) -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

fn relay_http_client() -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .no_gzip()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(RELAY_UPSTREAM_READ_TIMEOUT)
        .tcp_keepalive(Some(Duration::from_secs(30)))
        .build()
        .map_err(|e| format!("Cannot initialize relay HTTP client: {e}"))
}

pub fn devices() -> Result<Vec<Device>, String> {
    let (dlna, stremio) = thread::scope(|scope| {
        let dlna_handle = scope.spawn(discover_dlna);
        let stremio = discover_stremio_service(LOCAL);
        let dlna = dlna_handle
            .join()
            .unwrap_or_else(|_| Err("LAN discovery failed.".to_owned()));
        (dlna, stremio)
    });
    match (dlna, stremio) {
        (Ok(dlna_devices), Ok(stremio_devices)) => Ok(merge_devices(dlna_devices, stremio_devices)),
        (Ok(dlna_devices), Err(_)) => Ok(dlna_devices),
        (Err(_), Ok(stremio_devices)) => Ok(stremio_devices),
        (Err(err), Err(_)) => Err(err),
    }
}

pub fn cast(device: &Device, url: &Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Invalid casting URL.".into());
    }
    match &device.kind {
        DeviceKind::Dlna {
            control_url,
            service_type,
        } => cast_dlna_with_relay(None, control_url, service_type, url),
        DeviceKind::StremioService => send(LOCAL, device, url),
    }
}

fn cast_dlna_with_relay(
    relay: Option<&RelayServer>,
    control_url: &Url,
    service_type: &str,
    url: &Url,
) -> Result<(), String> {
    if is_loopback_url(url) {
        let relay = match relay {
            Some(server) => server,
            None => global_relay()?,
        };
        let (media_url, token, previous) = relay.publish_with_previous(url, control_url)?;
        let result = cast_dlna(control_url, service_type, &media_url);
        if result.is_err() {
            relay.restore(previous, &token);
        }
        result
    } else {
        cast_dlna(control_url, service_type, url)
    }
}

fn merge_devices(mut dlna: Vec<Device>, stremio: Vec<Device>) -> Vec<Device> {
    for candidate in stremio {
        let duplicate = dlna
            .iter()
            .any(|d| d.id == candidate.id || d.name.eq_ignore_ascii_case(&candidate.name));
        if !duplicate {
            dlna.push(candidate);
        }
    }
    dlna
}

fn discover_stremio_service(base: &str) -> Result<Vec<Device>, String> {
    let response = shared_http_client()?
        .get(format!("{base}casting"))
        .timeout(STREMIO_PROBE_TIMEOUT)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let raw: Vec<StremioDevice> =
        serde_json::from_reader(response.take(MAX_DESCRIPTOR_BYTES as u64))
            .map_err(|_| "Invalid casting device list.".to_owned())?;
    Ok(raw
        .into_iter()
        .map(|d| Device {
            id: d.id,
            name: d.name,
            kind: DeviceKind::StremioService,
        })
        .collect())
}

fn build_ssdp_search_packet(target: &str) -> String {
    format!(
        "M-SEARCH * HTTP/1.1\r\n\
         HOST: {SSDP_MULTICAST}\r\n\
         MAN: \"ssdp:discover\"\r\n\
         MX: {SSDP_MX_SECS}\r\n\
         ST: {target}\r\n\
         USER-AGENT: Lumenfin/0.1 UPnP/1.1\r\n\
         \r\n"
    )
}

fn discover_dlna() -> Result<Vec<Device>, String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|e| format!("LAN discovery failed: {e}"))?;
    socket
        .set_read_timeout(Some(SSDP_READ_TIMEOUT))
        .map_err(|e| format!("LAN discovery failed: {e}"))?;

    let mut sent = 0usize;
    let mut last_send_err = None;
    for target in SSDP_TARGETS {
        let packet = build_ssdp_search_packet(target);
        match socket.send_to(packet.as_bytes(), SSDP_MULTICAST) {
            Ok(_) => sent += 1,
            Err(e) => last_send_err = Some(e),
        }
    }
    if sent == 0 {
        return Err(format!(
            "LAN discovery failed: {}",
            last_send_err.map_or_else(|| "unable to send SSDP search".into(), |e| e.to_string())
        ));
    }

    let mut seen_locations = HashSet::new();
    let mut locations = Vec::new();
    let mut buf = [0u8; 4096];
    let deadline = Instant::now() + SSDP_LISTEN_WINDOW;

    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        let _ = socket.set_read_timeout(Some(remaining.min(SSDP_READ_TIMEOUT)));
        match socket.recv_from(&mut buf) {
            Ok((n, _)) => {
                let text = String::from_utf8_lossy(&buf[..n]);
                if let Some(loc) = parse_ssdp_location(&text)
                    && seen_locations.insert(loc.as_str().to_owned())
                {
                    locations.push(loc);
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => continue,
            Err(_) => break,
        }
    }

    let client = shared_http_client()?;
    let fetched: Vec<Option<Device>> = if locations.len() <= 1 {
        locations
            .iter()
            .map(|location| fetch_dlna_device(&client, location))
            .collect()
    } else {
        let worker_count = locations.len().min(8);
        let next_idx = AtomicUsize::new(0);
        let results: Vec<std::sync::Mutex<Option<Device>>> = (0..locations.len())
            .map(|_| std::sync::Mutex::new(None))
            .collect();
        thread::scope(|scope| {
            for _ in 0..worker_count {
                let client = &client;
                let locations = &locations;
                let next_idx = &next_idx;
                let results = &results;
                scope.spawn(move || {
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        let Some(location) = locations.get(idx) else {
                            break;
                        };
                        let device = fetch_dlna_device(client, location);
                        if let Ok(mut slot) = results[idx].lock() {
                            *slot = device;
                        }
                    }
                });
            }
        });
        results
            .into_iter()
            .map(|slot| slot.into_inner().ok().flatten())
            .collect()
    };
    let mut seen_ids = HashSet::new();
    let mut devices = Vec::new();
    for device in fetched.into_iter().flatten() {
        if seen_ids.insert(device.id.clone()) {
            devices.push(device);
        }
    }
    Ok(devices)
}

fn fetch_dlna_device(client: &Client, location: &Url) -> Option<Device> {
    if !is_lan_or_loopback_location(location) {
        return None;
    }
    let response = client
        .get(location.clone())
        .timeout(DESCRIPTOR_TIMEOUT)
        .send()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    response
        .take((MAX_DESCRIPTOR_BYTES + 1) as u64)
        .read_to_end(&mut body)
        .ok()?;
    if body.len() > MAX_DESCRIPTOR_BYTES {
        return None;
    }
    let xml = String::from_utf8_lossy(&body);
    parse_upnp_device_description(&xml, location)
}

fn parse_ssdp_location(packet: &str) -> Option<Url> {
    let mut lines = packet.lines();
    let first = lines.next()?.trim();
    let first_upper = first.to_ascii_uppercase();
    if !(first_upper.starts_with("HTTP/1.") && first_upper.contains(" 200"))
        && !first_upper.starts_with("NOTIFY * HTTP/1.")
    {
        return None;
    }
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("location")
        {
            let url = Url::parse(value.trim()).ok()?;
            return is_lan_or_loopback_location(&url).then_some(url);
        }
    }
    None
}

fn parse_upnp_device_description(xml: &str, location: &Url) -> Option<Device> {
    let base = find_xml_text(xml, "URLBase")
        .and_then(|raw| Url::parse(&raw).ok())
        .filter(is_lan_or_loopback_location)
        .unwrap_or_else(|| location.clone());

    let mut matched = None;
    for service_xml in find_xml_elements(xml, "service") {
        let Some(service_type) = find_xml_text(service_xml, "serviceType") else {
            continue;
        };
        if !service_type.to_ascii_lowercase().contains("avtransport:") {
            continue;
        }
        let Some(control_raw) = find_xml_text(service_xml, "controlURL") else {
            continue;
        };
        if control_raw.is_empty() {
            continue;
        }
        let Ok(control_url) = base.join(&control_raw) else {
            continue;
        };
        if !is_lan_or_loopback_location(&control_url) {
            continue;
        }
        matched = Some((control_url, service_type));
        break;
    }

    let (control_url, service_type) = matched?;
    let name = find_xml_text(xml, "friendlyName")
        .filter(|s| !s.is_empty())
        .or_else(|| location.host_str().map(str::to_owned))
        .unwrap_or_else(|| "DLNA Renderer".to_owned());
    let id = find_xml_text(xml, "UDN")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| control_url.as_str().to_owned());

    Some(Device {
        id,
        name,
        kind: DeviceKind::Dlna {
            control_url,
            service_type,
        },
    })
}

fn is_lan_or_loopback_location(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        Some(Host::Ipv6(ip)) => is_lan_or_loopback_ipv6(ip),
        Some(Host::Domain(domain)) => {
            domain.eq_ignore_ascii_case("localhost")
                || domain.to_ascii_lowercase().ends_with(".local")
        }
        None => false,
    }
}

fn is_lan_or_loopback_ipv6(ip: Ipv6Addr) -> bool {
    let seg0 = ip.segments()[0];
    ip.is_loopback() || (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80
}

fn is_loopback_url(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

fn cast_dlna(control_url: &Url, service_type: &str, media_url: &Url) -> Result<(), String> {
    if !matches!(media_url.scheme(), "http" | "https") {
        return Err("Invalid casting URL.".into());
    }
    let client = shared_http_client()?;
    let set_uri_body = build_set_av_transport_uri_soap(service_type, media_url);
    post_soap(
        &client,
        control_url,
        service_type,
        "SetAVTransportURI",
        set_uri_body,
    )?;
    let play_body = build_play_soap(service_type);
    post_soap(&client, control_url, service_type, "Play", play_body)?;
    Ok(())
}

fn post_soap(
    client: &Client,
    control_url: &Url,
    service_type: &str,
    action: &str,
    body: String,
) -> Result<(), String> {
    let soap_action = format!("\"{service_type}#{action}\"");
    let response = client
        .post(control_url.clone())
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPACTION", soap_action)
        .header("Connection", "close")
        .body(body)
        .send()
        .map_err(|e| format!("DLNA {action} failed: {e}"))?;

    if !response.status().is_success() {
        let status = response.status().as_u16();
        let mut fault_bytes = Vec::new();
        let _ = response.take(MAX_FAULT_BYTES).read_to_end(&mut fault_bytes);
        let fault_xml = String::from_utf8_lossy(&fault_bytes);
        let detail = find_xml_text(&fault_xml, "errorDescription")
            .filter(|s| !s.is_empty())
            .map(|desc| format!(": {desc}"))
            .unwrap_or_default();
        return Err(format!(
            "DLNA device rejected {action} (HTTP {status}){detail}."
        ));
    }
    Ok(())
}

fn build_didl_lite(media_url: &Url) -> String {
    let escaped_url = xml_escape(media_url.as_str());
    let title = media_url
        .path_segments()
        .and_then(|mut segs| segs.next_back())
        .filter(|s| !s.is_empty() && *s != "media")
        .unwrap_or("Lumenfin Stream");
    let escaped_title = xml_escape(title);
    let mime = mime_for_url(media_url);
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\">\
         <item id=\"0\" parentID=\"-1\" restricted=\"1\">\
         <dc:title>{escaped_title}</dc:title>\
         <upnp:class>object.item.videoItem</upnp:class>\
         <res protocolInfo=\"http-get:*:{mime}:*\">{escaped_url}</res>\
         </item></DIDL-Lite>"
    )
}

fn mime_for_url(url: &Url) -> &'static str {
    let path = url.path().to_ascii_lowercase();
    if path.ends_with(".mkv") {
        "video/x-matroska"
    } else if path.ends_with(".webm") {
        "video/webm"
    } else if path.ends_with(".m3u8") {
        "application/vnd.apple.mpegurl"
    } else {
        "video/mp4"
    }
}

fn build_set_av_transport_uri_soap(service_type: &str, media_url: &Url) -> String {
    let escaped_service = xml_escape(service_type);
    let escaped_uri = xml_escape(media_url.as_str());
    let escaped_didl = xml_escape(&build_didl_lite(media_url));
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
         <s:Body>\
         <u:SetAVTransportURI xmlns:u=\"{escaped_service}\">\
         <InstanceID>0</InstanceID>\
         <CurrentURI>{escaped_uri}</CurrentURI>\
         <CurrentURIMetaData>{escaped_didl}</CurrentURIMetaData>\
         </u:SetAVTransportURI>\
         </s:Body>\
         </s:Envelope>"
    )
}

fn build_play_soap(service_type: &str) -> String {
    let escaped_service = xml_escape(service_type);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
         <s:Body>\
         <u:Play xmlns:u=\"{escaped_service}\">\
         <InstanceID>0</InstanceID>\
         <Speed>1</Speed>\
         </u:Play>\
         </s:Body>\
         </s:Envelope>"
    )
}

fn send(server: &str, device: &Device, url: &Url) -> Result<(), String> {
    if matches!(device.id.as_str(), "" | "." | "..") || !matches!(url.scheme(), "http" | "https") {
        return Err("Invalid casting device or URL.".into());
    }
    let mut endpoint = Url::parse(server).map_err(|_| UNAVAILABLE)?;
    endpoint
        .path_segments_mut()
        .map_err(|_| UNAVAILABLE)?
        .extend(["casting", &device.id, "player"]);
    let body = serde_json::to_vec(&Cast {
        source: url,
        time: 0,
    })
    .map_err(|_| "Cannot prepare cast.")?;
    let response = shared_http_client()?
        .post(endpoint)
        .timeout(SOAP_TIMEOUT)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .map_err(|_| UNAVAILABLE)?;
    if !response.status().is_success() {
        return Err("Device rejected the stream.".into());
    }
    Ok(())
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_unescape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';') {
            let entity = &rest[1..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn find_xml_text(xml: &str, local_name: &str) -> Option<String> {
    let inner = find_xml_elements(xml, local_name).into_iter().next()?;
    let trimmed = inner.trim();
    let content = trimmed
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .map(str::trim)
        .map(str::to_owned)
        .unwrap_or_else(|| xml_unescape(trimmed));
    Some(content)
}

fn skip_xml_special(xml: &str, i: usize) -> Option<Option<usize>> {
    for (open, close) in [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")] {
        if xml[i..].starts_with(open) {
            return Some(
                xml[i + open.len()..]
                    .find(close)
                    .map(|end| i + open.len() + end + close.len()),
            );
        }
    }
    None
}

fn find_xml_elements<'a>(xml: &'a str, local_name: &str) -> Vec<&'a str> {
    let bytes = xml.as_bytes();
    let mut results = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        let Some(rel_lt) = xml[i..].find('<') else {
            break;
        };
        i += rel_lt;

        if let Some(next) = skip_xml_special(xml, i) {
            match next {
                Some(pos) => {
                    i = pos;
                    continue;
                }
                None => break,
            }
        }
        if xml[i..].starts_with("<!") || xml[i..].starts_with("</") {
            let Some(end) = find_tag_end(xml, i + 2) else {
                break;
            };
            i = end + 1;
            continue;
        }

        let Some(tag_end) = find_tag_end(xml, i + 1) else {
            break;
        };
        let raw_tag = &xml[i + 1..tag_end];
        let self_closing = raw_tag.trim_end().ends_with('/');
        let tag_name = raw_tag
            .trim_start()
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or("");

        if xml_local_name(tag_name).eq_ignore_ascii_case(local_name) {
            if self_closing {
                results.push("");
                i = tag_end + 1;
                continue;
            }
            let content_start = tag_end + 1;
            if let Some((content_end, next_pos)) =
                find_matching_close(xml, content_start, local_name)
            {
                results.push(&xml[content_start..content_end]);
                i = next_pos;
                continue;
            }
            break;
        }
        i = tag_end + 1;
    }

    results
}

fn find_matching_close(xml: &str, start: usize, local_name: &str) -> Option<(usize, usize)> {
    let bytes = xml.as_bytes();
    let mut i = start;
    let mut depth = 1usize;

    while i < bytes.len() {
        let rel_lt = xml[i..].find('<')?;
        i += rel_lt;

        if let Some(next) = skip_xml_special(xml, i) {
            i = next?;
            continue;
        }

        let tag_end = find_tag_end(xml, i + 1)?;
        if xml[i..].starts_with("</") {
            let close_name = xml[i + 2..tag_end].trim();
            if xml_local_name(close_name).eq_ignore_ascii_case(local_name) {
                depth -= 1;
                if depth == 0 {
                    return Some((i, tag_end + 1));
                }
            }
        } else if !xml[i..].starts_with("<!") {
            let raw_tag = &xml[i + 1..tag_end];
            if !raw_tag.trim_end().ends_with('/') {
                let open_name = raw_tag
                    .trim_start()
                    .split(|c: char| c.is_ascii_whitespace() || c == '/')
                    .next()
                    .unwrap_or("");
                if xml_local_name(open_name).eq_ignore_ascii_case(local_name) {
                    depth += 1;
                }
            }
        }
        i = tag_end + 1;
    }
    None
}

fn find_tag_end(xml: &str, start: usize) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn xml_local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

#[derive(Clone)]
struct RelayTarget {
    token: String,
    upstream: Url,
}

struct RelayServer {
    port: u16,
    target: Arc<RwLock<Option<RelayTarget>>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

struct ActiveConnectionGuard(Arc<AtomicUsize>);

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl RelayServer {
    fn start() -> Result<Self, String> {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))
            .map_err(|e| format!("Cannot start LAN stream relay: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Cannot inspect LAN relay port: {e}"))?
            .port();
        let target: Arc<RwLock<Option<RelayTarget>>> = Arc::new(RwLock::new(None));
        let shutdown = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicUsize::new(0));
        let client = relay_http_client()?;

        let target_bg = Arc::clone(&target);
        let shutdown_bg = Arc::clone(&shutdown);
        let handle = thread::Builder::new()
            .name("lumenfin-cast-relay".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if shutdown_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(stream) = incoming else {
                        continue;
                    };
                    if shutdown_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let prev = active.fetch_add(1, Ordering::AcqRel);
                    if prev >= MAX_RELAY_CONNECTIONS {
                        active.fetch_sub(1, Ordering::AcqRel);
                        let mut s = stream;
                        let _ = write_simple_http_response(&mut s, "503 Service Unavailable");
                        continue;
                    }
                    let guard = ActiveConnectionGuard(Arc::clone(&active));
                    let target_conn = Arc::clone(&target_bg);
                    let client_conn = client.clone();
                    let _ = thread::Builder::new()
                        .name("lumenfin-cast-relay-conn".into())
                        .spawn(move || {
                            let _guard = guard;
                            handle_relay_connection(stream, target_conn, client_conn);
                        });
                }
            })
            .map_err(|e| format!("Cannot spawn LAN stream relay thread: {e}"))?;

        Ok(Self {
            port,
            target,
            shutdown,
            handle: Some(handle),
        })
    }

    #[cfg(test)]
    fn publish(&self, upstream: &Url, renderer_url: &Url) -> Result<Url, String> {
        self.publish_with_previous(upstream, renderer_url)
            .map(|(url, _, _)| url)
    }

    fn publish_with_previous(
        &self,
        upstream: &Url,
        renderer_url: &Url,
    ) -> Result<(Url, String, Option<RelayTarget>), String> {
        let lan_ip = local_ip_for_renderer(renderer_url)?;
        let host = ipv4_relay_host(lan_ip)?;
        let token = random_hex_token();
        let url = Url::parse(&format!("http://{host}:{}/cast/{token}/media", self.port))
            .map_err(|e| format!("Cannot construct LAN relay URL: {e}"))?;
        let previous = {
            let mut guard = self
                .target
                .write()
                .map_err(|_| "LAN relay state poisoned.".to_owned())?;
            guard.replace(RelayTarget {
                token: token.clone(),
                upstream: upstream.clone(),
            })
        };
        Ok((url, token, previous))
    }

    fn restore(&self, previous: Option<RelayTarget>, expected_token: &str) {
        if let Ok(mut guard) = self.target.write()
            && guard.as_ref().is_some_and(|t| t.token == expected_token)
        {
            *guard = previous;
        }
    }
}

fn ipv4_relay_host(lan_ip: IpAddr) -> Result<Ipv4Addr, String> {
    match lan_ip {
        IpAddr::V4(v4) => Ok(v4),
        IpAddr::V6(v6) => Err(format!(
            "Cannot relay local stream to IPv6 renderer address {v6}: LAN stream relay listens on IPv4 only."
        )),
    }
}

impl Drop for RelayServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn global_relay() -> Result<&'static RelayServer, String> {
    static RELAY: OnceLock<Result<RelayServer, String>> = OnceLock::new();
    match RELAY.get_or_init(RelayServer::start) {
        Ok(server) => Ok(server),
        Err(err) => Err(err.clone()),
    }
}

fn local_ip_for_renderer(renderer_url: &Url) -> Result<IpAddr, String> {
    let host = renderer_url
        .host_str()
        .ok_or_else(|| "Renderer URL has no host.".to_owned())?;
    let port = renderer_url.port_or_known_default().unwrap_or(80);
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("Cannot resolve renderer host {host}: {e}"))?
        .collect();
    let target = addrs
        .iter()
        .copied()
        .find(SocketAddr::is_ipv4)
        .or_else(|| addrs.first().copied())
        .ok_or_else(|| format!("Renderer host {host} resolved to no address."))?;

    let bind_addr: SocketAddr = match target {
        SocketAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        SocketAddr::V6(_) => SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
    };
    let socket =
        UdpSocket::bind(bind_addr).map_err(|e| format!("Cannot determine local LAN IP: {e}"))?;
    socket
        .connect(target)
        .map_err(|e| format!("Cannot determine route to renderer {target}: {e}"))?;
    socket
        .local_addr()
        .map(|addr| addr.ip())
        .map_err(|e| format!("Cannot read local LAN IP: {e}"))
}

fn random_hex_token() -> String {
    let mut bytes = [0u8; 16];
    let filled = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !filled {
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        let c1 = COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut h1 = RandomState::new().build_hasher();
        h1.write_u64(now);
        h1.write_u64(c1);
        let mut h2 = RandomState::new().build_hasher();
        h2.write_u64(now.rotate_left(17));
        h2.write_u64(c1.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        bytes[..8].copy_from_slice(&h1.finish().to_ne_bytes());
        bytes[8..].copy_from_slice(&h2.finish().to_ne_bytes());
    }
    let mut hex = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn handle_relay_connection(
    mut stream: TcpStream,
    target: Arc<RwLock<Option<RelayTarget>>>,
    client: Client,
) {
    let _ = stream.set_read_timeout(Some(RELAY_HEADER_TIMEOUT));
    let _ = stream.set_write_timeout(Some(RELAY_HEADER_TIMEOUT));

    let Some(req_bytes) = read_http_header_block(&mut stream, RELAY_HEADER_TIMEOUT) else {
        return;
    };
    let req_text = String::from_utf8_lossy(&req_bytes);
    let mut lines = req_text.lines();
    let Some(request_line) = lines.next() else {
        let _ = write_simple_http_response(&mut stream, "400 Bad Request");
        return;
    };
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(raw_target), Some(_version)) =
        (parts.next(), parts.next(), parts.next())
    else {
        let _ = write_simple_http_response(&mut stream, "400 Bad Request");
        return;
    };

    if method != "GET" && method != "HEAD" {
        let _ = write_simple_http_response(&mut stream, "405 Method Not Allowed");
        return;
    }

    let path = raw_target.split('?').next().unwrap_or(raw_target);
    let mut range_header: Option<String> = None;
    for line in lines {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            break;
        }
        if let Some((name, val)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("range")
        {
            let v = val.trim();
            if !v.is_empty() && !v.contains(['\r', '\n']) {
                range_header = Some(v.to_owned());
            }
        }
    }

    let upstream = {
        let Ok(guard) = target.read() else {
            let _ = write_simple_http_response(&mut stream, "500 Internal Server Error");
            return;
        };
        match guard.as_ref() {
            Some(active) if path == format!("/cast/{}/media", active.token) => {
                active.upstream.clone()
            }
            _ => {
                let _ = write_simple_http_response(&mut stream, "404 Not Found");
                return;
            }
        }
    };

    let mut req = if method == "HEAD" {
        client.head(upstream)
    } else {
        client.get(upstream)
    };
    if let Some(range) = range_header {
        req = req.header("Range", range);
    }

    let mut upstream_resp = match req.send() {
        Ok(resp) => resp,
        Err(_) => {
            let _ = write_simple_http_response(&mut stream, "502 Bad Gateway");
            return;
        }
    };

    let status = upstream_resp.status();
    let reason = status.canonical_reason().unwrap_or("OK");
    let mut head = format!("HTTP/1.1 {} {reason}\r\n", status.as_u16());

    let mut has_accept_ranges = false;
    for header_name in [
        "content-type",
        "content-length",
        "content-range",
        "accept-ranges",
    ] {
        if let Some(val) = upstream_resp
            .headers()
            .get(header_name)
            .and_then(|v| v.to_str().ok())
            && !val.contains(['\r', '\n'])
        {
            let canonical = match header_name {
                "content-type" => "Content-Type",
                "content-length" => "Content-Length",
                "content-range" => "Content-Range",
                "accept-ranges" => {
                    has_accept_ranges = true;
                    "Accept-Ranges"
                }
                _ => header_name,
            };
            head.push_str(&format!("{canonical}: {val}\r\n"));
        }
    }
    if !has_accept_ranges {
        head.push_str("Accept-Ranges: bytes\r\n");
    }
    head.push_str("transferMode.dlna.org: Streaming\r\nConnection: close\r\n\r\n");

    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    if method == "GET" {
        let _ = stream.set_write_timeout(None);
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match upstream_resp.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if stream.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    }
    let _ = stream.flush();
}

fn read_http_header_block(stream: &mut TcpStream, timeout: Duration) -> Option<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    loop {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        let _ = stream.set_read_timeout(Some(remaining));
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            return Some(buf);
        }
        if buf.len() > MAX_RELAY_HEADER_BYTES {
            return None;
        }
    }
}

fn write_simple_http_response(stream: &mut TcpStream, status: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader},
    };

    fn read_http_request(stream: &TcpStream) -> (String, HashMap<String, String>, Vec<u8>) {
        let mut reader = BufReader::new(stream);
        let mut request_line = String::new();
        reader.read_line(&mut request_line).unwrap();
        let mut headers = HashMap::new();
        for line in reader.by_ref().lines() {
            let line = line.unwrap();
            if line.is_empty() {
                break;
            }
            if let Some((name, val)) = line.split_once(':') {
                headers.insert(name.trim().to_ascii_lowercase(), val.trim().to_owned());
            }
        }
        let len: usize = headers
            .get("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut body = vec![0u8; len];
        if len > 0 {
            reader.read_exact(&mut body).unwrap();
        }
        (request_line, headers, body)
    }

    #[test]
    fn parses_upnp_device_description_and_resolves_relative_control_url() {
        let xml_with_base = r#"<?xml version="1.0" encoding="utf-8"?>
<root xmlns="urn:schemas-upnp-org:device-1-0" xmlns:upnp="urn:schemas-upnp-org:device-1-0">
  <!-- comment with <friendlyName>Ignored</friendlyName> -->
  <URLBase>http://192.168.1.42:8200/upnp/</URLBase>
  <device>
    <deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
    <upnp:friendlyName>Living Room &amp; OLED TV</upnp:friendlyName>
    <UDN>uuid:1234-5678-oled</UDN>
    <serviceList>
      <service>
        <serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType>
        <controlURL>control/RenderingControl</controlURL>
      </service>
      <service>
        <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
        <controlURL>control/AVTransport1</controlURL>
      </service>
    </serviceList>
  </device>
</root>"#;

        let location = Url::parse("http://192.168.1.42:8200/rootDesc.xml").unwrap();
        let dev = parse_upnp_device_description(xml_with_base, &location).unwrap();
        assert_eq!(dev.id, "uuid:1234-5678-oled");
        assert_eq!(dev.name, "Living Room & OLED TV");
        assert_eq!(dev.protocol_label(), "DLNA");
        assert_eq!(
            dev.kind,
            DeviceKind::Dlna {
                control_url: Url::parse("http://192.168.1.42:8200/upnp/control/AVTransport1")
                    .unwrap(),
                service_type: "urn:schemas-upnp-org:service:AVTransport:1".into(),
            }
        );

        let xml_without_base = r#"<root><device>
            <friendlyName>Bedroom TV</friendlyName>
            <UDN>uuid:bedroom-1</UDN>
            <serviceList>
                <service>
                    <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
                    <controlURL>/MediaRenderer/AVTransport/Control</controlURL>
                </service>
            </serviceList>
        </device></root>"#;
        let loc2 = Url::parse("http://10.0.0.15:1400/xml/device_description.xml").unwrap();
        let dev2 = parse_upnp_device_description(xml_without_base, &loc2).unwrap();
        assert_eq!(
            dev2.kind,
            DeviceKind::Dlna {
                control_url: Url::parse("http://10.0.0.15:1400/MediaRenderer/AVTransport/Control")
                    .unwrap(),
                service_type: "urn:schemas-upnp-org:service:AVTransport:1".into(),
            }
        );

        let xml_no_av = r#"<root><device><friendlyName>Router</friendlyName></device></root>"#;
        assert!(parse_upnp_device_description(xml_no_av, &loc2).is_none());
    }

    #[test]
    fn casts_via_dlna_soap_set_uri_and_play_with_xml_escaping() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let control_url = Url::parse(&format!("http://{addr}/upnp/control/AVTransport1")).unwrap();
        let service_type = "urn:schemas-upnp-org:service:AVTransport:1";
        let media_url =
            Url::parse("https://cdn.example.org/watch/movie.mp4?token=a&quality=1080&sub=en")
                .unwrap();

        let expected_url = media_url.clone();
        let task = thread::spawn(move || {
            let (mut s1, _) = server.accept().unwrap();
            let (req_line1, headers1, body1) = read_http_request(&s1);
            assert_eq!(req_line1, "POST /upnp/control/AVTransport1 HTTP/1.1\r\n");
            assert_eq!(
                headers1.get("soapaction").map(String::as_str),
                Some("\"urn:schemas-upnp-org:service:AVTransport:1#SetAVTransportURI\"")
            );
            assert!(
                headers1
                    .get("content-type")
                    .is_some_and(|v| v.to_ascii_lowercase().starts_with("text/xml"))
            );
            let body1_str = String::from_utf8(body1).unwrap();
            assert!(body1_str.contains("<InstanceID>0</InstanceID>"));
            assert!(body1_str.contains("token=a&amp;quality=1080&amp;sub=en"));
            assert!(!body1_str.contains("token=a&quality="));
            assert_eq!(
                find_xml_text(&body1_str, "CurrentURI").as_deref(),
                Some(expected_url.as_str())
            );
            let didl = find_xml_text(&body1_str, "CurrentURIMetaData").unwrap();
            assert!(didl.contains("<DIDL-Lite"));
            assert!(didl.contains("protocolInfo=\"http-get:*:video/mp4:*\""));
            assert!(didl.contains("token=a&amp;quality=1080&amp;sub=en"));
            assert_eq!(
                find_xml_text(&didl, "res").as_deref(),
                Some(expected_url.as_str())
            );
            write!(
                s1,
                "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();

            let (mut s2, _) = server.accept().unwrap();
            let (req_line2, headers2, body2) = read_http_request(&s2);
            assert_eq!(req_line2, "POST /upnp/control/AVTransport1 HTTP/1.1\r\n");
            assert_eq!(
                headers2.get("soapaction").map(String::as_str),
                Some("\"urn:schemas-upnp-org:service:AVTransport:1#Play\"")
            );
            let body2_str = String::from_utf8(body2).unwrap();
            assert!(body2_str.contains("<InstanceID>0</InstanceID>"));
            assert!(body2_str.contains("<Speed>1</Speed>"));
            write!(
                s2,
                "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();

            let (mut s3, _) = server.accept().unwrap();
            let _ = read_http_request(&s3);
            write!(
                s3,
                "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            let (mut s4, _) = server.accept().unwrap();
            let _ = read_http_request(&s4);
            let fault = "<s:Fault><detail><UPnPError><errorDescription>Transition not available</errorDescription></UPnPError></detail></s:Fault>";
            write!(
                s4,
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{fault}",
                fault.len()
            )
            .unwrap();
        });

        assert_eq!(
            xml_escape("a&b<c>d\"e'f"),
            "a&amp;b&lt;c&gt;d&quot;e&apos;f"
        );
        assert_eq!(
            xml_unescape("a&amp;b&lt;c&gt;d&quot;e&apos;f&#38;&#x21;"),
            "a&b<c>d\"e'f&!"
        );

        let device = Device {
            id: "uuid:tv-1".into(),
            name: "Living Room TV".into(),
            kind: DeviceKind::Dlna {
                control_url,
                service_type: service_type.into(),
            },
        };
        cast(&device, &media_url).unwrap();

        let err = cast(&device, &media_url).unwrap_err();
        assert!(err.contains("500"), "expected HTTP status in error: {err}");
        assert!(
            err.contains("Transition not available"),
            "expected fault detail in error: {err}"
        );
        task.join().unwrap();
    }

    #[test]
    fn relays_loopback_stream_with_range_headers_to_lan_renderer() {
        let payload: Vec<u8> = (0u8..64).map(|i| b'A' + (i % 26)).collect();
        let origin_payload = payload.clone();
        let origin = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin_addr = origin.local_addr().unwrap();
        let origin_url = Url::parse(&format!("http://{origin_addr}/torrent/abc/0")).unwrap();

        let origin_task = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = origin.accept().unwrap();
                let (req_line, headers, _) = read_http_request(&stream);
                let method = req_line.split_whitespace().next().unwrap();
                if method == "HEAD" {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\n\
                         Content-Type: video/x-matroska\r\n\
                         Content-Length: {}\r\n\
                         Accept-Ranges: bytes\r\n\
                         Connection: close\r\n\r\n",
                        origin_payload.len()
                    )
                    .unwrap();
                } else if let Some(range) = headers.get("range") {
                    assert_eq!(range, "bytes=0-9");
                    let slice = &origin_payload[0..10];
                    write!(
                        stream,
                        "HTTP/1.1 206 Partial Content\r\n\
                         Content-Type: video/x-matroska\r\n\
                         Content-Length: {}\r\n\
                         Content-Range: bytes 0-9/{}\r\n\
                         Accept-Ranges: bytes\r\n\
                         Connection: close\r\n\r\n",
                        slice.len(),
                        origin_payload.len()
                    )
                    .unwrap();
                    stream.write_all(slice).unwrap();
                }
            }
        });

        let renderer = TcpListener::bind("127.0.0.1:0").unwrap();
        let renderer_addr = renderer.local_addr().unwrap();
        let control_url = Url::parse(&format!("http://{renderer_addr}/control")).unwrap();

        let renderer_task = thread::spawn(move || {
            let (mut s1, _) = renderer.accept().unwrap();
            let (_, _, body1) = read_http_request(&s1);
            let body1_str = String::from_utf8(body1).unwrap();
            let relayed_uri = find_xml_text(&body1_str, "CurrentURI").unwrap();
            write!(
                s1,
                "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();

            let (mut s2, _) = renderer.accept().unwrap();
            let _ = read_http_request(&s2);
            write!(
                s2,
                "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            relayed_uri
        });

        let device = Device {
            id: "uuid:tv-relay".into(),
            name: "LAN TV".into(),
            kind: DeviceKind::Dlna {
                control_url: control_url.clone(),
                service_type: "urn:schemas-upnp-org:service:AVTransport:1".into(),
            },
        };
        cast(&device, &origin_url).unwrap();

        let relayed_uri = renderer_task.join().unwrap();
        let relayed_url = Url::parse(&relayed_uri).unwrap();
        assert_ne!(relayed_url, origin_url);
        assert!(relayed_url.path().starts_with("/cast/"));
        assert!(relayed_url.path().ends_with("/media"));

        let client = relay_http_client().unwrap();

        let head_resp = client.head(relayed_url.clone()).send().unwrap();
        assert_eq!(head_resp.status().as_u16(), 200);
        assert_eq!(
            head_resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("video/x-matroska")
        );
        assert_eq!(
            head_resp
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok()),
            Some("64")
        );
        assert_eq!(
            head_resp
                .headers()
                .get("accept-ranges")
                .and_then(|v| v.to_str().ok()),
            Some("bytes")
        );

        let range_resp = client
            .get(relayed_url.clone())
            .header("Range", "bytes=0-9")
            .send()
            .unwrap();
        assert_eq!(range_resp.status().as_u16(), 206);
        assert_eq!(
            range_resp
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok()),
            Some("bytes 0-9/64")
        );
        assert_eq!(
            range_resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("video/x-matroska")
        );
        let bytes = range_resp.bytes().unwrap();
        assert_eq!(&bytes[..], &payload[0..10]);

        let mut bad_token_url = relayed_url.clone();
        bad_token_url.set_path("/cast/deadbeef/media");
        let not_found = client.get(bad_token_url).send().unwrap();
        assert_eq!(not_found.status().as_u16(), 404);

        origin_task.join().unwrap();

        let isolated = RelayServer::start().unwrap();
        let first_url = isolated.publish(&origin_url, &control_url).unwrap();
        let second_url = isolated.publish(&origin_url, &control_url).unwrap();
        assert_ne!(first_url, second_url);
        let stale = client.get(first_url).send().unwrap();
        assert_eq!(stale.status().as_u16(), 404);
    }

    #[test]
    fn discovers_dlna_renderer_from_ssdp_response_packet() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let desc_xml = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <device>
    <friendlyName>Studio Shield TV</friendlyName>
    <UDN>uuid:shield-tv-99</UDN>
    <serviceList>
      <service>
        <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
        <controlURL>/upnp/avtransport/control</controlURL>
      </service>
    </serviceList>
  </device>
</root>"#;

        let task = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let (req_line, _, _) = read_http_request(&stream);
            assert_eq!(req_line, "GET /description.xml HTTP/1.1\r\n");
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\r\n{desc_xml}",
                desc_xml.len()
            )
            .unwrap();
        });

        let ssdp_packet = format!(
            "HTTP/1.1 200 OK\r\n\
             CACHE-CONTROL: max-age=1800\r\n\
             LOCATION: http://{addr}/description.xml\r\n\
             ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\
             USN: uuid:shield-tv-99::urn:schemas-upnp-org:device:MediaRenderer:1\r\n\
             \r\n"
        );
        let location = parse_ssdp_location(&ssdp_packet).unwrap();
        assert_eq!(location.as_str(), format!("http://{addr}/description.xml"));

        let public_packet = "HTTP/1.1 200 OK\r\nLOCATION: http://8.8.8.8/desc.xml\r\n\r\n";
        assert!(parse_ssdp_location(public_packet).is_none());

        let client = http_client(DESCRIPTOR_TIMEOUT).unwrap();
        let device = fetch_dlna_device(&client, &location).unwrap();
        assert_eq!(device.id, "uuid:shield-tv-99");
        assert_eq!(device.name, "Studio Shield TV");
        assert_eq!(device.protocol_label(), "DLNA");
        assert_eq!(
            device.kind,
            DeviceKind::Dlna {
                control_url: Url::parse(&format!("http://{addr}/upnp/avtransport/control"))
                    .unwrap(),
                service_type: "urn:schemas-upnp-org:service:AVTransport:1".into(),
            }
        );

        task.join().unwrap();
    }

    #[test]
    fn merges_dlna_and_stremio_devices_without_duplicates() {
        let dlna = vec![Device {
            id: "uuid:tv-1".into(),
            name: "Living Room TV".into(),
            kind: DeviceKind::Dlna {
                control_url: Url::parse("http://192.168.1.20:8200/ctl").unwrap(),
                service_type: "urn:schemas-upnp-org:service:AVTransport:1".into(),
            },
        }];
        let stremio = vec![
            Device {
                id: "svc-dup-name".into(),
                name: "living room tv".into(),
                kind: DeviceKind::StremioService,
            },
            Device {
                id: "chromecast-1".into(),
                name: "Bedroom Chromecast".into(),
                kind: DeviceKind::StremioService,
            },
        ];

        let merged = merge_devices(dlna, stremio);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "Living Room TV");
        assert_eq!(merged[0].protocol_label(), "DLNA");
        assert_eq!(merged[1].name, "Bedroom Chromecast");
        assert_eq!(merged[1].protocol_label(), "Service");
    }

    #[test]
    fn sends_to_the_selected_device() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", server.local_addr().unwrap());
        let task = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut path = String::new();
            reader.read_line(&mut path).unwrap();
            assert_eq!(path, "POST /casting/living%20room/player HTTP/1.1\r\n");
            let mut len = 0;
            for header in reader.by_ref().lines() {
                let header = header.unwrap().to_lowercase();
                if header.is_empty() {
                    break;
                }
                if let Some(value) = header.strip_prefix("content-length: ") {
                    len = value.parse().unwrap()
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                serde_json::json!({"source":"https://example.org/demo.mp4","time":0})
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        send(
            &base,
            &Device {
                id: "living room".into(),
                name: "TV".into(),
                kind: DeviceKind::StremioService,
            },
            &Url::parse("https://example.org/demo.mp4").unwrap(),
        )
        .unwrap();
        task.join().unwrap();
    }

    #[test]
    fn ssdp_listen_window_strictly_exceeds_mx_and_uses_mx_1() {
        assert!(SSDP_LISTEN_WINDOW > Duration::from_secs(SSDP_MX_SECS));
        assert_eq!(SSDP_MX_SECS, 1);
        let packet = build_ssdp_search_packet(SSDP_TARGETS[0]);
        assert!(packet.contains("MX: 1\r\n"));
    }

    #[test]
    fn relay_rejects_ipv6_renderer_without_overwriting_active_target() {
        let err = ipv4_relay_host(IpAddr::V6(Ipv6Addr::LOCALHOST)).unwrap_err();
        assert!(err.contains("IPv4 only"));

        let relay = RelayServer::start().unwrap();
        let origin = Url::parse("http://127.0.0.1:11470/torrent/a/0").unwrap();
        let v4_renderer = Url::parse("http://127.0.0.1:8200/control").unwrap();
        let active_url = relay.publish(&origin, &v4_renderer).unwrap();
        let active_token = relay.target.read().unwrap().as_ref().unwrap().token.clone();

        let v6_renderer = Url::parse("http://[::1]:8200/control").unwrap();
        if local_ip_for_renderer(&v6_renderer).is_ok() {
            assert!(relay.publish(&origin, &v6_renderer).is_err());
        }
        assert_eq!(
            relay.target.read().unwrap().as_ref().unwrap().token,
            active_token
        );
        assert!(active_url.path().contains(&active_token));
    }

    #[test]
    fn failed_dlna_cast_restores_previous_relay_target() {
        let origin = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin_addr = origin.local_addr().unwrap();
        let origin_url = Url::parse(&format!("http://{origin_addr}/torrent/prev/0")).unwrap();
        let origin_task = thread::spawn(move || {
            let (mut stream, _) = origin.accept().unwrap();
            let _ = read_http_request(&stream);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: 4\r\nConnection: close\r\n\r\nprev"
            )
            .unwrap();
        });

        let failing_renderer = TcpListener::bind("127.0.0.1:0").unwrap();
        let renderer_addr = failing_renderer.local_addr().unwrap();
        let control_url = Url::parse(&format!("http://{renderer_addr}/control")).unwrap();
        let renderer_task = thread::spawn(move || {
            let (mut stream, _) = failing_renderer.accept().unwrap();
            let (_, _, body) = read_http_request(&stream);
            let body_str = String::from_utf8(body).unwrap();
            let failed_uri = find_xml_text(&body_str, "CurrentURI").unwrap();
            write!(
                stream,
                "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            failed_uri
        });

        let relay = RelayServer::start().unwrap();
        let previous_url = relay.publish(&origin_url, &control_url).unwrap();
        let replacement_origin = Url::parse("http://127.0.0.1:11470/torrent/new/0").unwrap();

        let err = cast_dlna_with_relay(
            Some(&relay),
            &control_url,
            "urn:schemas-upnp-org:service:AVTransport:1",
            &replacement_origin,
        )
        .unwrap_err();
        assert!(err.contains("500"));

        let failed_url = Url::parse(&renderer_task.join().unwrap()).unwrap();
        assert_ne!(failed_url, previous_url);

        let client = relay_http_client().unwrap();
        let failed_resp = client.get(failed_url).send().unwrap();
        assert_eq!(failed_resp.status().as_u16(), 404);

        let restored_resp = client.get(previous_url).send().unwrap();
        assert_eq!(restored_resp.status().as_u16(), 200);
        assert_eq!(restored_resp.bytes().unwrap().as_ref(), b"prev");

        origin_task.join().unwrap();
    }
}
