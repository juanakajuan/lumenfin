use super::relay::{RelayServer, ipv4_relay_host, local_ip_for_renderer, relay_http_client};
use super::xml::{find_xml_text, xml_escape, xml_unescape};
use super::{
    DESCRIPTOR_TIMEOUT, Device, DeviceKind, SSDP_LISTEN_WINDOW, SSDP_MX_SECS, SSDP_TARGETS,
    build_play_soap, build_ssdp_search_packet, cast, cast_dlna_with_relay, fetch_dlna_device,
    http_client, mime_for_url, parse_ssdp_location, parse_upnp_device_description,
    post_soap_with_timeout, shared_http_client,
};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv6Addr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};
use url::Url;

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
            control_url: Url::parse("http://192.168.1.42:8200/upnp/control/AVTransport1").unwrap(),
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
        Url::parse("https://cdn.example.org/watch/movie.mp4?token=a&quality=1080&sub=en").unwrap();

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
            control_url: Url::parse(&format!("http://{addr}/upnp/avtransport/control")).unwrap(),
            service_type: "urn:schemas-upnp-org:service:AVTransport:1".into(),
        }
    );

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

#[test]
fn mime_for_url_matches_video_extensions() {
    let cases = [
        ("http://127.0.0.1/movie.mkv", "video/x-matroska"),
        ("http://127.0.0.1/movie.mp4", "video/mp4"),
        ("http://127.0.0.1/movie.m4v", "video/x-m4v"),
        ("http://127.0.0.1/movie.webm", "video/webm"),
        (
            "http://127.0.0.1/live.m3u8",
            "application/vnd.apple.mpegurl",
        ),
        ("http://127.0.0.1/movie.AVI?token=1", "video/x-msvideo"),
        ("http://127.0.0.1/clip.mov", "video/quicktime"),
        ("http://127.0.0.1/stream.ts", "video/mp2t"),
        ("http://127.0.0.1/bluray.m2ts", "video/mp2t"),
        ("http://127.0.0.1/clip.wmv", "video/x-ms-wmv"),
        ("http://127.0.0.1/clip.flv", "video/x-flv"),
        ("http://127.0.0.1/clip.mpg", "video/mpeg"),
        ("http://127.0.0.1/clip.mpeg", "video/mpeg"),
        ("http://127.0.0.1/clip.ogv", "video/ogg"),
        ("http://127.0.0.1/clip.3gp", "video/3gpp"),
        ("http://127.0.0.1/relay/token/media", "video/mp4"),
    ];
    for (raw, expected) in cases {
        let url = Url::parse(raw).unwrap();
        assert_eq!(mime_for_url(&url), expected, "for {raw}");
    }
}

#[test]
fn post_soap_times_out_when_renderer_stalls() {
    let stalled_renderer = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = stalled_renderer.local_addr().unwrap();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let server_task = thread::spawn(move || {
        let (_stream, _) = stalled_renderer.accept().unwrap();
        let _ = done_rx.recv_timeout(Duration::from_secs(2));
    });

    let client = shared_http_client().unwrap();
    let control_url = Url::parse(&format!("http://{addr}/control")).unwrap();
    let started = Instant::now();
    let err = post_soap_with_timeout(
        &client,
        &control_url,
        "urn:schemas-upnp-org:service:AVTransport:1",
        "Play",
        build_play_soap("urn:schemas-upnp-org:service:AVTransport:1"),
        Duration::from_millis(150),
    )
    .unwrap_err();
    let elapsed = started.elapsed();
    let _ = done_tx.send(());
    server_task.join().unwrap();

    assert!(err.contains("DLNA Play failed"), "unexpected error: {err}");
    assert!(elapsed < Duration::from_secs(2), "timeout took {elapsed:?}");
}
