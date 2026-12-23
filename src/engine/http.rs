use super::{
    magnet::{normalize_tracker, parse_engine_torrent_path},
    torrent::{
        EngineState, PreparedTorrentFile, TorrentRequest, mime_for_filename, prepare_torrent_file,
    },
};
use librqbit::Session as RqSession;
use std::{
    io::SeekFrom,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{
        AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt,
        BufReader,
    },
    net::{TcpStream, tcp::OwnedReadHalf},
    sync::watch,
};
use url::Url;

pub(super) const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const HTTP_HEADER_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ByteRange {
    Full,
    Partial { start: u64, end_inclusive: u64 },
    Unsatisfiable,
}

pub(super) fn parse_range_header(header: Option<&str>, total_len: u64) -> ByteRange {
    let Some(raw) = header else {
        return ByteRange::Full;
    };
    let Some(spec) = raw.trim().strip_prefix("bytes=") else {
        return ByteRange::Full;
    };
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((start_s, end_s)) = first.split_once('-') else {
        return ByteRange::Unsatisfiable;
    };
    if total_len == 0 {
        return ByteRange::Unsatisfiable;
    }
    let start_s = start_s.trim();
    let end_s = end_s.trim();
    if start_s.is_empty() {
        let Ok(suffix) = end_s.parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if suffix == 0 {
            return ByteRange::Unsatisfiable;
        }
        let start = total_len.saturating_sub(suffix);
        ByteRange::Partial {
            start,
            end_inclusive: total_len - 1,
        }
    } else {
        let Ok(start) = start_s.parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if start >= total_len {
            return ByteRange::Unsatisfiable;
        }
        let end_inclusive = if end_s.is_empty() {
            total_len - 1
        } else {
            let Ok(end) = end_s.parse::<u64>() else {
                return ByteRange::Unsatisfiable;
            };
            if end < start {
                return ByteRange::Unsatisfiable;
            }
            end.min(total_len - 1)
        };
        ByteRange::Partial {
            start,
            end_inclusive,
        }
    }
}

enum HeaderReadOutcome {
    Eof,
    Parsed {
        method: String,
        target: String,
        range_header: Option<String>,
    },
    TooLarge,
    Malformed,
}

async fn read_line_limited<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if buf.len() + take > limit {
                return Ok(None);
            }
            buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            return Ok(Some(String::from_utf8_lossy(&buf).into_owned()));
        }
        if buf.len() + available.len() > limit {
            return Ok(None);
        }
        buf.extend_from_slice(available);
        let consumed = available.len();
        reader.consume(consumed);
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

async fn read_http_request_headers<R: AsyncBufRead + Unpin>(
    reader: &mut R,
) -> std::io::Result<HeaderReadOutcome> {
    let mut remaining = MAX_HTTP_HEADER_BYTES;
    let Some(request_line) = read_line_limited(reader, remaining).await? else {
        return Ok(HeaderReadOutcome::TooLarge);
    };
    if request_line.is_empty() {
        return Ok(HeaderReadOutcome::Eof);
    }
    remaining -= request_line.len();
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Ok(HeaderReadOutcome::Malformed);
    };
    if !version.starts_with("HTTP/") {
        return Ok(HeaderReadOutcome::Malformed);
    }
    let method = method.to_owned();
    let target = target.to_owned();

    let mut range_header = None;
    loop {
        let Some(line) = read_line_limited(reader, remaining).await? else {
            return Ok(HeaderReadOutcome::TooLarge);
        };
        if line.is_empty() || line == "\r\n" || line == "\n" {
            break;
        }
        remaining -= line.len();
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("range")
        {
            range_header = Some(value.trim().to_owned());
        }
    }

    Ok(HeaderReadOutcome::Parsed {
        method,
        target,
        range_header,
    })
}

fn parse_request_target(target: &str) -> Option<Url> {
    if target.is_empty() || target.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    if target.starts_with('/') {
        if target.starts_with("//") {
            return None;
        }
        Url::parse(&format!("http://127.0.0.1{target}")).ok()
    } else if target.len() >= 7 && target[..7].eq_ignore_ascii_case("http://") {
        let url = Url::parse(target).ok()?;
        if url.scheme() != "http" {
            return None;
        }
        let host = url.host_str()?;
        if host != "127.0.0.1" && host != "localhost" {
            return None;
        }
        Some(url)
    } else {
        None
    }
}

async fn wait_for_shutdown(shutdown_rx: &mut watch::Receiver<bool>) {
    if *shutdown_rx.borrow() {
        return;
    }
    while shutdown_rx.changed().await.is_ok() {
        if *shutdown_rx.borrow() {
            return;
        }
    }
}

pub(super) struct CancelSignal<'a> {
    pub(super) reader: &'a mut BufReader<OwnedReadHalf>,
    pub(super) shutdown_rx: &'a mut watch::Receiver<bool>,
}

impl CancelSignal<'_> {
    pub(super) async fn cancelled(&mut self) {
        if *self.shutdown_rx.borrow() {
            return;
        }
        let mut discard = [0u8; 64];
        loop {
            tokio::select! {
                changed = self.shutdown_rx.changed() => {
                    if changed.is_err() || *self.shutdown_rx.borrow() {
                        return;
                    }
                }
                read = self.reader.read(&mut discard) => {
                    match read {
                        Ok(0) | Err(_) => return,
                        Ok(_) => {}
                    }
                }
            }
        }
    }

    pub(super) async fn is_cancelled_now(&mut self) -> bool {
        tokio::select! {
            biased;
            _ = self.cancelled() => true,
            _ = std::future::ready(()) => false,
        }
    }
}

async fn write_simple_response<W: AsyncWrite + Unpin>(
    stream: &mut W,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

pub(super) async fn handle_http_connection(
    stream: TcpStream,
    session: Arc<RqSession>,
    state: Arc<Mutex<EngineState>>,
    cache_dir: PathBuf,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), String> {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);

    let header_outcome = tokio::select! {
        biased;
        _ = wait_for_shutdown(&mut shutdown_rx) => return Ok(()),
        res = tokio::time::timeout(HTTP_HEADER_TIMEOUT, read_http_request_headers(&mut reader)) => {
            res.map_err(|_| "HTTP request timeout".to_owned())?
                .map_err(|e| format!("HTTP read error: {e}"))?
        }
    };

    let (method, target, range_header) = match header_outcome {
        HeaderReadOutcome::Eof => return Ok(()),
        HeaderReadOutcome::TooLarge => {
            let _ = write_simple_response(
                &mut write_half,
                "431 Request Header Fields Too Large",
                "text/plain",
                b"Request header fields too large",
            )
            .await;
            return Ok(());
        }
        HeaderReadOutcome::Malformed => {
            let _ = write_simple_response(
                &mut write_half,
                "400 Bad Request",
                "text/plain",
                b"Bad request",
            )
            .await;
            return Ok(());
        }
        HeaderReadOutcome::Parsed {
            method,
            target,
            range_header,
        } => (method, target, range_header),
    };

    if method != "GET" && method != "HEAD" {
        let _ = write_simple_response(
            &mut write_half,
            "405 Method Not Allowed",
            "text/plain",
            b"Method not allowed",
        )
        .await;
        return Ok(());
    }

    let Some(full_url) = parse_request_target(&target) else {
        let _ = write_simple_response(
            &mut write_half,
            "400 Bad Request",
            "text/plain",
            b"Invalid request path",
        )
        .await;
        return Ok(());
    };

    if full_url.path() == "/health" {
        let body = br#"{"ok":true,"engine":"lumenfin-rust"}"#;
        if method == "HEAD" {
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = write_half.write_all(header.as_bytes()).await;
            let _ = write_half.flush().await;
        } else {
            let _ =
                write_simple_response(&mut write_half, "200 OK", "application/json", body).await;
        }
        return Ok(());
    }

    let Some((info_hash, idx_str)) = parse_engine_torrent_path(&full_url) else {
        let _ = write_simple_response(&mut write_half, "404 Not Found", "text/plain", b"Not found")
            .await;
        return Ok(());
    };

    let explicit_idx: Option<usize> = if idx_str == "-1" {
        None
    } else {
        match idx_str.parse::<usize>() {
            Ok(i) => Some(i),
            Err(_) => {
                let _ = write_simple_response(
                    &mut write_half,
                    "400 Bad Request",
                    "text/plain",
                    b"Invalid file index",
                )
                .await;
                return Ok(());
            }
        }
    };

    let mut trackers: Vec<String> = Vec::new();
    let mut file_must_include: Vec<String> = Vec::new();
    let mut initial_peers: Vec<SocketAddr> = Vec::new();
    for (k, v) in full_url.query_pairs() {
        match k.as_ref() {
            "tr" => {
                if let Some(tr) = normalize_tracker(&v) {
                    trackers.push(tr);
                }
            }
            "f" => file_must_include.push(v.into_owned()),
            "peer" => {
                if let Ok(addr) = v.parse::<SocketAddr>()
                    && addr.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST)
                {
                    initial_peers.push(addr);
                }
            }
            _ => {}
        }
    }

    let mut cancel = CancelSignal {
        reader: &mut reader,
        shutdown_rx: &mut shutdown_rx,
    };

    let prepared = match prepare_torrent_file(
        &session,
        &state,
        &cache_dir,
        &mut cancel,
        TorrentRequest {
            info_hash: &info_hash,
            explicit_idx,
            trackers: &trackers,
            file_must_include: &file_must_include,
            initial_peers: &initial_peers,
        },
    )
    .await
    {
        Ok(res) => res,
        Err(e) => {
            if !cancel.is_cancelled_now().await {
                let _ = write_simple_response(
                    &mut write_half,
                    "503 Service Unavailable",
                    "text/plain",
                    e.as_bytes(),
                )
                .await;
            }
            return Err(e);
        }
    };

    serve_torrent_response(
        &mut write_half,
        &mut cancel,
        prepared,
        &method,
        range_header.as_deref(),
    )
    .await
}

pub(super) async fn serve_torrent_response<W: AsyncWrite + Unpin>(
    write_half: &mut W,
    cancel: &mut CancelSignal<'_>,
    prepared: PreparedTorrentFile,
    method: &str,
    range_header: Option<&str>,
) -> Result<(), String> {
    let PreparedTorrentFile {
        handle,
        file_id,
        file_name,
        file_len,
    } = prepared;
    let mime = mime_for_filename(&file_name);
    let range = parse_range_header(range_header, file_len);
    let (status_line, start, length, content_range_hdr) = match range {
        ByteRange::Unsatisfiable => {
            let hdr = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{file_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = write_half.write_all(hdr.as_bytes()).await;
            return Ok(());
        }
        ByteRange::Full => ("200 OK", 0u64, file_len, None),
        ByteRange::Partial {
            start,
            end_inclusive,
        } => (
            "206 Partial Content",
            start,
            end_inclusive - start + 1,
            Some(format!(
                "Content-Range: bytes {start}-{end_inclusive}/{file_len}\r\n"
            )),
        ),
    };

    let mut opened_stream = if method != "HEAD" && length > 0 {
        let mut file_stream = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Ok(()),
            res = handle.stream(file_id) => match res {
                Ok(fs) => fs,
                Err(e) => {
                    let msg = format!("Cannot open torrent stream: {e}");
                    let _ = write_simple_response(
                        write_half,
                        "503 Service Unavailable",
                        "text/plain",
                        msg.as_bytes(),
                    )
                    .await;
                    return Err(msg);
                }
            }
        };
        if start > 0 {
            let seek_res = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Ok(()),
                res = file_stream.seek(SeekFrom::Start(start)) => res,
            };
            if let Err(e) = seek_res {
                let msg = format!("Seek failed: {e}");
                let _ = write_simple_response(
                    write_half,
                    "503 Service Unavailable",
                    "text/plain",
                    msg.as_bytes(),
                )
                .await;
                return Err(msg);
            }
        }
        Some(file_stream)
    } else {
        None
    };

    let mut headers = format!(
        "HTTP/1.1 {status_line}\r\nAccept-Ranges: bytes\r\nContent-Type: {mime}\r\nContent-Length: {length}\r\nConnection: close\r\n"
    );
    if let Some(cr) = content_range_hdr {
        headers.push_str(&cr);
    }
    headers.push_str("\r\n");
    if write_half.write_all(headers.as_bytes()).await.is_err() {
        return Ok(());
    }
    let Some(mut file_stream) = opened_stream.take() else {
        let _ = write_half.flush().await;
        return Ok(());
    };

    let mut remaining = length;
    let mut buf = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let want = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
        let n = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            res = file_stream.read(&mut buf[..want]) => match res {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => break,
            }
        };
        if write_half.write_all(&buf[..n]).await.is_err() {
            break;
        }
        remaining -= n as u64;
    }
    let _ = write_half.flush().await;
    Ok(())
}
