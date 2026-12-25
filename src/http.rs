use reqwest::blocking::{Client, Response};
use serde_json::Value;
use std::{
    io::{self, Read},
    net::IpAddr,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use url::{Host, Url};

pub const USER_AGENT: &str = "Lumenfin/0.1";
const MAX_REDIRECTS: usize = 5;
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_DRAIN_ERROR_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadBoundedError {
    Io,
    TooLarge,
}

fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_unspecified(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|v4| v4.is_loopback() || v4.is_unspecified())
        }
    }
}

pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim();
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return is_loopback_ip(ip);
    }
    trimmed.eq_ignore_ascii_case("localhost")
        || trimmed.to_ascii_lowercase().ends_with(".localhost")
}

pub fn is_loopback_url(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => is_loopback_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_loopback_ip(IpAddr::V6(ip)),
        Some(Host::Domain(domain)) => is_loopback_host(domain),
        None => false,
    }
}

pub fn redirect_allowed(previous: &[Url], next: &Url) -> Result<(), &'static str> {
    if previous.len() > MAX_REDIRECTS {
        return Err("Too many redirects");
    }
    if !matches!(next.scheme(), "http" | "https") {
        return Err("Unsupported redirect scheme");
    }
    if previous.iter().any(|u| u.scheme() == "https") && next.scheme() != "https" {
        return Err("Blocked HTTPS-to-HTTP redirect");
    }
    if previous.iter().any(|u| !is_loopback_url(u)) && is_loopback_url(next) {
        return Err("Blocked redirect to loopback host");
    }
    Ok(())
}

fn safe_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        match redirect_allowed(attempt.previous(), attempt.url()) {
            Ok(()) => attempt.follow(),
            Err(reason) => attempt.error(reason),
        }
    })
}

pub fn external(timeout: Duration) -> Result<Client, String> {
    external_with_headers(timeout, reqwest::header::HeaderMap::new())
}

pub fn external_with_headers(
    timeout: Duration,
    headers: reqwest::header::HeaderMap,
) -> Result<Client, String> {
    Client::builder()
        .connect_timeout(timeout.min(DEFAULT_CONNECT_TIMEOUT))
        .timeout(timeout)
        .redirect(safe_redirect_policy())
        .referer(false)
        .user_agent(USER_AGENT)
        .default_headers(headers)
        .build()
        .map_err(|e| format!("Cannot start HTTP client: {e}"))
}

pub fn streaming() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .redirect(safe_redirect_policy())
        .referer(false)
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("Could not initialize download client: {e}"))
}

pub fn lan_no_redirect(timeout: Option<Duration>) -> Result<Client, String> {
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .user_agent(USER_AGENT);
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    builder
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

pub fn lan_relay(timeout: Duration) -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .no_gzip()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(timeout)
        .tcp_keepalive(Some(Duration::from_secs(30)))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("Cannot initialize relay HTTP client: {e}"))
}

pub fn no_redirect(timeout: Duration, loopback: bool) -> Result<Client, String> {
    let mut builder = Client::builder()
        .connect_timeout(timeout.min(DEFAULT_CONNECT_TIMEOUT))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .user_agent(USER_AGENT);
    if loopback {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

pub fn read_bounded_bytes(reader: impl Read, max_bytes: u64) -> Result<Vec<u8>, ReadBoundedError> {
    let mut buf = Vec::new();
    reader
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| ReadBoundedError::Io)?;
    if buf.len() as u64 > max_bytes {
        return Err(ReadBoundedError::TooLarge);
    }
    Ok(buf)
}

pub fn drain_error_response(response: Response) {
    if response
        .content_length()
        .is_some_and(|len| len > MAX_DRAIN_ERROR_BYTES)
    {
        return;
    }
    let _ = io::copy(
        &mut response.take(MAX_DRAIN_ERROR_BYTES.saturating_add(1)),
        &mut io::sink(),
    );
}

pub fn get_json(client: &Client, url: &Url, max_bytes: u64) -> Option<Value> {
    let response = client.get(url.clone()).send().ok()?;
    if !response.status().is_success() {
        drain_error_response(response);
        return None;
    }
    let buf = read_bounded_bytes(response, max_bytes).ok()?;
    serde_json::from_slice(&buf).ok()
}

pub fn post_json(client: &Client, url: &Url, body: &Value, max_bytes: u64) -> Option<Value> {
    let encoded = serde_json::to_vec(body).ok()?;
    let response = client
        .post(url.clone())
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(encoded)
        .send()
        .ok()?;
    if !response.status().is_success() {
        drain_error_response(response);
        return None;
    }
    let buf = read_bounded_bytes(response, max_bytes).ok()?;
    serde_json::from_slice(&buf).ok()
}

pub fn parallel_map_bounded<T, R>(
    items: &[T],
    max_workers: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R>
where
    T: Sync,
    R: Send,
{
    if items.is_empty() {
        return Vec::new();
    }
    let worker_count = items.len().min(max_workers.max(1));
    if worker_count <= 1 {
        return items.iter().map(f).collect();
    }
    let next_index = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<R>>> = (0..items.len()).map(|_| Mutex::new(None)).collect();
    thread::scope(|scope| {
        for _ in 0..worker_count {
            let f = &f;
            let next_index = &next_index;
            let slots = &slots;
            scope.spawn(move || {
                loop {
                    let idx = next_index.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(idx) else {
                        break;
                    };
                    let value = f(item);
                    if let Ok(mut guard) = slots[idx].lock() {
                        *guard = Some(value);
                    }
                }
            });
        }
    });
    slots
        .into_iter()
        .filter_map(|slot| slot.into_inner().ok().flatten())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_detection_handles_v4_v6_mapped_unspecified_and_localhost() {
        for host in [
            "127.0.0.1",
            "127.0.0.2",
            "0.0.0.0",
            "::1",
            "[::1]",
            "::",
            "[::]",
            "::ffff:127.0.0.1",
            "[::ffff:127.0.0.1]",
            "::ffff:0.0.0.0",
            "localhost",
            "LOCALHOST",
            "app.localhost",
        ] {
            assert!(is_loopback_host(host), "expected loopback: {host}");
        }
        for host in [
            "example.com",
            "notlocalhost",
            "localhost.example.com",
            "192.168.1.10",
            "8.8.8.8",
            "2001:4860:4860::8888",
        ] {
            assert!(!is_loopback_host(host), "expected non-loopback: {host}");
        }
        assert!(is_loopback_url(
            &Url::parse("http://127.0.0.1:8080/x").unwrap()
        ));
        assert!(is_loopback_url(&Url::parse("http://[::1]:8080/x").unwrap()));
        assert!(is_loopback_url(
            &Url::parse("http://[::ffff:127.0.0.1]:8080/x").unwrap()
        ));
        assert!(is_loopback_url(
            &Url::parse("https://sub.localhost/x").unwrap()
        ));
        assert!(!is_loopback_url(
            &Url::parse("https://example.com/x").unwrap()
        ));
    }

    #[test]
    fn read_bounded_bytes_enforces_exact_limit() {
        assert_eq!(read_bounded_bytes(&b"abc"[..], 3), Ok(b"abc".to_vec()));
        assert_eq!(
            read_bounded_bytes(&b"abcd"[..], 3),
            Err(ReadBoundedError::TooLarge)
        );
    }

    #[test]
    fn parallel_map_bounded_preserves_order() {
        let items: Vec<usize> = (0..25).collect();
        let doubled = parallel_map_bounded(&items, 4, |&n| n * 2);
        let expected: Vec<usize> = (0..25).map(|n| n * 2).collect();
        assert_eq!(doubled, expected);
        assert!(parallel_map_bounded::<usize, usize>(&[], 4, |&n| n).is_empty());
        assert_eq!(parallel_map_bounded(&[7], 4, |&n| n + 1), vec![8]);
    }

    #[test]
    fn get_json_reuses_keep_alive_connection_after_non_2xx_response() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            sync::{Arc, atomic::AtomicUsize},
        };

        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let accepts = Arc::new(AtomicUsize::new(0));
        let handled = Arc::new(AtomicUsize::new(0));
        let accepts_srv = Arc::clone(&accepts);
        let handled_srv = Arc::clone(&handled);

        let serve = thread::spawn(move || {
            server.set_nonblocking(false).unwrap();
            while handled_srv.load(Ordering::Acquire) < 12 {
                let (mut conn, _) = server.accept().unwrap();
                accepts_srv.fetch_add(1, Ordering::AcqRel);
                let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
                let mut reader = BufReader::new(conn.try_clone().unwrap());
                loop {
                    let mut req_line = String::new();
                    match reader.read_line(&mut req_line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    loop {
                        let mut hdr = String::new();
                        match reader.read_line(&mut hdr) {
                            Ok(0) | Err(_) => break,
                            Ok(_) if hdr == "\r\n" || hdr == "\n" => break,
                            Ok(_) => {}
                        }
                    }
                    let count = handled_srv.fetch_add(1, Ordering::AcqRel) + 1;
                    if req_line.contains("/missing") {
                        let body = r#"{"error":"not found"}"#;
                        write!(
                            conn,
                            "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                            body.len()
                        )
                        .unwrap();
                    } else {
                        let body = r#"{"ok":true}"#;
                        write!(
                            conn,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                            body.len()
                        )
                        .unwrap();
                    }
                    let _ = conn.flush();
                    if count >= 12 {
                        return;
                    }
                }
            }
        });

        let client = external(Duration::from_secs(5)).unwrap();
        let missing = Url::parse(&format!("http://{addr}/missing")).unwrap();
        let ok = Url::parse(&format!("http://{addr}/ok")).unwrap();
        for _ in 0..6 {
            assert!(get_json(&client, &missing, 1024).is_none());
            assert_eq!(
                get_json(&client, &ok, 1024).and_then(|v| v["ok"].as_bool()),
                Some(true)
            );
        }
        serve.join().unwrap();
        assert_eq!(accepts.load(Ordering::Acquire), 1);
    }
}
