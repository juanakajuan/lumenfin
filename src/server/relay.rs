use reqwest::blocking::Client;
use std::{
    io::{ErrorKind, Read, Write},
    net::{
        IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket,
    },
    sync::{
        Arc, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use url::Url;

const RELAY_HEADER_TIMEOUT: Duration = Duration::from_secs(10);
const RELAY_UPSTREAM_READ_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RELAY_HEADER_BYTES: usize = 16 * 1024;
const MAX_RELAY_CONNECTIONS: usize = 16;

pub(super) fn relay_http_client() -> Result<Client, String> {
    crate::http::lan_relay(RELAY_UPSTREAM_READ_TIMEOUT)
}

#[derive(Clone)]
pub(super) struct RelayTarget {
    pub(super) token: String,
    upstream: Url,
}

pub(super) struct RelayServer {
    port: u16,
    pub(super) target: Arc<RwLock<Option<RelayTarget>>>,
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
    pub(super) fn start() -> Result<Self, String> {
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
    pub(super) fn publish(&self, upstream: &Url, renderer_url: &Url) -> Result<Url, String> {
        self.publish_with_previous(upstream, renderer_url)
            .map(|(url, _, _)| url)
    }

    pub(super) fn publish_with_previous(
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

    pub(super) fn restore(&self, previous: Option<RelayTarget>, expected_token: &str) {
        if let Ok(mut guard) = self.target.write()
            && guard.as_ref().is_some_and(|t| t.token == expected_token)
        {
            *guard = previous;
        }
    }
}

pub(super) fn ipv4_relay_host(lan_ip: IpAddr) -> Result<Ipv4Addr, String> {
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

pub(super) fn global_relay() -> Result<&'static RelayServer, String> {
    static RELAY: OnceLock<Result<RelayServer, String>> = OnceLock::new();
    match RELAY.get_or_init(RelayServer::start) {
        Ok(server) => Ok(server),
        Err(err) => Err(err.clone()),
    }
}

pub(super) fn local_ip_for_renderer(renderer_url: &Url) -> Result<IpAddr, String> {
    let port = renderer_url.port_or_known_default().unwrap_or(80);
    let target = match renderer_url
        .host()
        .ok_or_else(|| "Renderer URL has no host.".to_owned())?
    {
        url::Host::Ipv4(v4) => SocketAddr::from((v4, port)),
        url::Host::Ipv6(v6) => SocketAddr::from((v6, port)),
        url::Host::Domain(host) => {
            let addrs: Vec<SocketAddr> = (host, port)
                .to_socket_addrs()
                .map_err(|e| format!("Cannot resolve renderer host {host}: {e}"))?
                .collect();
            addrs
                .iter()
                .copied()
                .find(SocketAddr::is_ipv4)
                .or_else(|| addrs.first().copied())
                .ok_or_else(|| format!("Renderer host {host} resolved to no address."))?
        }
    };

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
    getrandom::fill(&mut bytes).expect("OS random number generator unavailable");
    hex::encode(bytes)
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
