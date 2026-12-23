mod relay;
#[cfg(test)]
mod tests;
mod xml;

use crate::http::{is_loopback_url, parallel_map_bounded, read_bounded_bytes};
use relay::{RelayServer, global_relay};
use reqwest::blocking::Client;
use std::{
    collections::HashSet,
    io::{ErrorKind, Read},
    net::{Ipv4Addr, Ipv6Addr, UdpSocket},
    sync::OnceLock,
    time::{Duration, Instant},
};
use url::{Host, Url};
use xml::{find_xml_elements, find_xml_text, xml_escape};

const SSDP_MULTICAST: &str = "239.255.255.250:1900";
const SSDP_TARGETS: [&str; 2] = [
    "urn:schemas-upnp-org:device:MediaRenderer:1",
    "urn:schemas-upnp-org:service:AVTransport:1",
];
const SSDP_MX_SECS: u64 = 1;
const SSDP_LISTEN_WINDOW: Duration = Duration::from_millis(1800);
const SSDP_READ_TIMEOUT: Duration = Duration::from_millis(200);
const DESCRIPTOR_TIMEOUT: Duration = Duration::from_secs(2);
const SOAP_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_DESCRIPTOR_BYTES: usize = 256 * 1024;
const MAX_FAULT_BYTES: u64 = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Dlna {
        control_url: Url,
        service_type: String,
    },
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
        }
    }
}

fn shared_http_client() -> Result<Client, String> {
    static SHARED: OnceLock<Result<Client, String>> = OnceLock::new();
    SHARED
        .get_or_init(|| crate::http::lan_no_redirect(None))
        .clone()
}

#[cfg(test)]
fn http_client(timeout: Duration) -> Result<Client, String> {
    crate::http::lan_no_redirect(Some(timeout))
}

pub fn devices() -> Result<Vec<Device>, String> {
    discover_dlna()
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
    let fetched = parallel_map_bounded(&locations, 8, |location| {
        fetch_dlna_device(&client, location)
    });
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
    let body = read_bounded_bytes(response, MAX_DESCRIPTOR_BYTES as u64).ok()?;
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
    post_soap_with_timeout(
        client,
        control_url,
        service_type,
        action,
        body,
        SOAP_TIMEOUT,
    )
}

fn post_soap_with_timeout(
    client: &Client,
    control_url: &Url,
    service_type: &str,
    action: &str,
    body: String,
    timeout: Duration,
) -> Result<(), String> {
    let soap_action = format!("\"{service_type}#{action}\"");
    let response = client
        .post(control_url.clone())
        .timeout(timeout)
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
    crate::media_id::mime_for_path_or_url(url.as_str(), "video/mp4")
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
