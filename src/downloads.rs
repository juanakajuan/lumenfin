use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;

const CHUNK_SIZE: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
const MAX_FILENAME_CHARS: usize = 96;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadKind {
    #[default]
    Video,
    Subtitle,
}

impl DownloadKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Subtitle => "Subtitle",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    #[default]
    InProgress,
    Completed,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DownloadsFilter {
    #[default]
    All,
    InProgress,
    Completed,
}

impl DownloadsFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::InProgress, Self::Completed];

    pub fn matches(self, item: &DownloadItem) -> bool {
        match self {
            Self::All => true,
            Self::InProgress => matches!(item.status, DownloadStatus::InProgress),
            Self::Completed => matches!(item.status, DownloadStatus::Completed),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadItem {
    pub id: String,
    #[serde(default)]
    pub kind: DownloadKind,
    pub title: String,
    #[serde(default)]
    pub meta_id: String,
    #[serde(default)]
    pub meta_kind: String,
    #[serde(default)]
    pub video_id: String,
    #[serde(default)]
    pub poster: Option<String>,
    pub source_url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    pub file_path: PathBuf,
    #[serde(default)]
    pub bytes_downloaded: u64,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    #[serde(default)]
    pub status: DownloadStatus,
    #[serde(default)]
    pub created_at_ms: i64,
}

impl DownloadItem {
    pub fn progress_fraction(&self) -> Option<f32> {
        let total = self.total_bytes.filter(|t| *t > 0)?;
        Some((self.bytes_downloaded as f64 / total as f64).clamp(0.0, 1.0) as f32)
    }

    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        self.title.to_ascii_lowercase().contains(&q)
            || self.kind.label().to_ascii_lowercase().contains(&q)
            || self
                .file_path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains(&q))
    }
}

#[derive(Clone, Debug)]
pub enum DownloadEvent {
    Progress {
        id: String,
        bytes_downloaded: u64,
        total_bytes: Option<u64>,
    },
    Completed {
        id: String,
        bytes_downloaded: u64,
        file_path: PathBuf,
    },
    Failed {
        id: String,
        error: String,
    },
    Cancelled {
        id: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum DownloadError {
    Cancelled,
    Message(String),
}

pub fn downloads_dir() -> Result<PathBuf, String> {
    let base = dirs::download_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| "Could not locate Downloads or Home directory.".to_owned())?;
    let dir = base.join("Lumenfin");
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create downloads folder: {e}"))?;
    Ok(dir)
}

pub fn sanitize_filename(raw: &str) -> String {
    let mut out = String::new();
    let mut char_count = 0usize;
    let mut prev_space = false;
    for ch in raw.chars() {
        let safe = if ch.is_control()
            || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        {
            ' '
        } else {
            ch
        };
        if safe.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                char_count += 1;
                prev_space = true;
            }
        } else {
            out.push(safe);
            char_count += 1;
            prev_space = false;
        }
        if char_count >= MAX_FILENAME_CHARS {
            break;
        }
    }
    let trimmed = out.trim().trim_matches('.');
    if trimmed.is_empty() {
        "lumenfin-media".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub fn infer_extension(url: &str, content_type: Option<&str>, kind: DownloadKind) -> &'static str {
    if let Ok(parsed) = Url::parse(url)
        && let Some(ext) = parsed
            .path_segments()
            .and_then(|mut s| s.next_back())
            .and_then(|seg| seg.rsplit_once('.'))
            .map(|(_, e)| e.to_ascii_lowercase())
    {
        match (kind, ext.as_str()) {
            (DownloadKind::Video, "mkv") => return "mkv",
            (DownloadKind::Video, "mp4" | "m4v") => return "mp4",
            (DownloadKind::Video, "webm") => return "webm",
            (DownloadKind::Video, "mov") => return "mov",
            (DownloadKind::Video, "avi") => return "avi",
            (DownloadKind::Video, "ts" | "m2ts") => return "ts",
            (DownloadKind::Subtitle, "vtt") => return "vtt",
            (DownloadKind::Subtitle, "srt") => return "srt",
            (DownloadKind::Subtitle, "ass") => return "ass",
            (DownloadKind::Subtitle, "ssa") => return "ssa",
            _ => {}
        }
    }
    if let Some(ct) = content_type {
        let lower = ct.to_ascii_lowercase();
        match kind {
            DownloadKind::Video => {
                if lower.contains("matroska") {
                    return "mkv";
                }
                if lower.contains("webm") {
                    return "webm";
                }
                if lower.contains("mp4") {
                    return "mp4";
                }
            }
            DownloadKind::Subtitle => {
                if lower.contains("vtt") {
                    return "vtt";
                }
                if lower.contains("ass") || lower.contains("ssa") {
                    return "ass";
                }
                if lower.contains("subrip") || lower.contains("srt") {
                    return "srt";
                }
            }
        }
    }
    match kind {
        DownloadKind::Video => "mp4",
        DownloadKind::Subtitle => "srt",
    }
}

fn part_path_for(dest: &Path) -> PathBuf {
    let mut name = dest
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("download"));
    name.push(".part");
    dest.with_file_name(name)
}

pub fn unique_destination(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let clean_stem = sanitize_filename(stem);
    let clean_ext = ext.trim_start_matches('.');
    for idx in 1u32..10_000 {
        let file_name = if idx == 1 {
            format!("{clean_stem}.{clean_ext}")
        } else {
            format!("{clean_stem} ({idx}).{clean_ext}")
        };
        let candidate = dir.join(file_name);
        if !candidate.exists() && !part_path_for(&candidate).exists() {
            return candidate;
        }
    }
    dir.join(format!(
        "{clean_stem}-{}.{clean_ext}",
        chrono::Utc::now().timestamp_millis()
    ))
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn http_client() -> Result<Client, String> {
    static SHARED: OnceLock<Result<Client, String>> = OnceLock::new();
    SHARED.get_or_init(crate::http::streaming).clone()
}

pub fn download_http_to_file<F>(
    raw_url: &str,
    headers: &BTreeMap<String, String>,
    dest: &Path,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(u64, PathBuf), DownloadError>
where
    F: FnMut(u64, Option<u64>),
{
    let parsed = Url::parse(raw_url)
        .map_err(|_| DownloadError::Message("Invalid download URL.".to_owned()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(DownloadError::Message(
            "Only HTTP(S) and local engine streams can be downloaded.".to_owned(),
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(DownloadError::Cancelled);
    }

    let client = http_client().map_err(DownloadError::Message)?;
    let mut req = client.get(parsed);
    for (k, v) in headers {
        if !k.is_empty() && !v.is_empty() {
            req = req.header(k.as_str(), v.as_str());
        }
    }
    let mut response = req
        .send()
        .map_err(|e| DownloadError::Message(format!("Download request failed: {e}")))?;
    if !response.status().is_success() {
        return Err(DownloadError::Message(format!(
            "Server returned HTTP {}.",
            response.status().as_u16()
        )));
    }
    let total_bytes = response.content_length();
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| DownloadError::Message(format!("Could not create folder: {e}")))?;
    }

    let part = part_path_for(dest);
    let mut file = File::create(&part)
        .map_err(|e| DownloadError::Message(format!("Could not create output file: {e}")))?;

    let mut downloaded = 0u64;
    let mut last_reported = 0u64;
    let mut last_tick = Instant::now();
    let mut buf = vec![0u8; CHUNK_SIZE];
    on_progress(0, total_bytes);

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err(DownloadError::Cancelled);
        }
        let read = match response.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(&part);
                return Err(DownloadError::Message(format!("Download interrupted: {e}")));
            }
        };
        if let Err(e) = file.write_all(&buf[..read]) {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err(DownloadError::Message(format!("Failed writing file: {e}")));
        }
        downloaded = downloaded.saturating_add(read as u64);
        if downloaded > last_reported && last_tick.elapsed() >= PROGRESS_INTERVAL {
            on_progress(downloaded, total_bytes);
            last_reported = downloaded;
            last_tick = Instant::now();
        }
    }

    if let Some(expected) = total_bytes
        && downloaded < expected
    {
        drop(file);
        let _ = fs::remove_file(&part);
        return Err(DownloadError::Message(
            "Download ended before the full file was received.".to_owned(),
        ));
    }

    if let Err(e) = file.flush() {
        drop(file);
        let _ = fs::remove_file(&part);
        return Err(DownloadError::Message(format!("Failed flushing file: {e}")));
    }
    drop(file);

    fs::rename(&part, dest).map_err(|e| {
        let _ = fs::remove_file(&part);
        DownloadError::Message(format!("Could not finalize download: {e}"))
    })?;
    on_progress(downloaded, total_bytes.or(Some(downloaded)));
    Ok((downloaded, dest.to_path_buf()))
}

pub fn delete_file(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    let target = path.parent().filter(|p| p.exists()).unwrap_or(path);
    Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open folder: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::Arc;

    #[test]
    fn deletion_accepts_missing_files_but_reports_other_errors() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("download");
        fs::write(&file, b"data").unwrap();
        delete_file(&file).unwrap();
        assert!(!file.exists());
        delete_file(&file).unwrap();
        assert!(delete_file(dir.path()).is_err());
    }

    #[test]
    fn filename_sanitization_extension_and_collision_avoidance() {
        assert_eq!(
            sanitize_filename("Movie: Part 1 / Director's Cut?"),
            "Movie Part 1 Director's Cut"
        );
        assert_eq!(sanitize_filename("   ///... "), "lumenfin-media");
        let long_unicode = "日本語".repeat(60);
        let sanitized_unicode = sanitize_filename(&long_unicode);
        assert_eq!(sanitized_unicode.chars().count(), MAX_FILENAME_CHARS);
        assert_eq!(
            infer_extension(
                "https://cdn.example/video.mkv?token=1",
                None,
                DownloadKind::Video
            ),
            "mkv"
        );
        assert_eq!(
            infer_extension("https://subs.example/en.vtt", None, DownloadKind::Subtitle),
            "vtt"
        );
        assert_eq!(
            infer_extension(
                "https://cdn.example/stream",
                Some("video/webm"),
                DownloadKind::Video
            ),
            "webm"
        );

        let dir = tempfile::tempdir().unwrap();
        let first = unique_destination(dir.path(), "Clip", "mp4");
        assert_eq!(first.file_name().unwrap(), "Clip.mp4");
        fs::write(&first, b"a").unwrap();
        let second = unique_destination(dir.path(), "Clip", "mp4");
        assert_eq!(second.file_name().unwrap(), "Clip (2).mp4");
    }

    #[test]
    fn http_download_writes_file_reports_progress_and_supports_cancel() {
        let payload = vec![b'x'; 200_000];
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let server_payload = payload.clone();
        let handle = std::thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&conn);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut saw_custom = false;
            for header in reader.lines() {
                let h = header.unwrap();
                if h.is_empty() {
                    break;
                }
                if h.to_ascii_lowercase().starts_with("x-test-token: ok") {
                    saw_custom = true;
                }
            }
            assert!(saw_custom);
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                server_payload.len()
            )
            .unwrap();
            conn.write_all(&server_payload).unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("video.mp4");
        let cancel = Arc::new(AtomicBool::new(false));
        let mut headers = BTreeMap::new();
        headers.insert("X-Test-Token".into(), "ok".into());
        let mut updates = Vec::new();
        let (written, saved_path) = download_http_to_file(
            &format!("http://{addr}/video.mp4"),
            &headers,
            &dest,
            &cancel,
            |done, total| updates.push((done, total)),
        )
        .unwrap();
        handle.join().unwrap();

        assert_eq!(written, payload.len() as u64);
        assert_eq!(saved_path, dest);
        assert_eq!(fs::read(&dest).unwrap(), payload);
        assert!(!part_path_for(&dest).exists());
        assert!(updates.last() == Some(&(payload.len() as u64, Some(payload.len() as u64))));

        let cancelled = Arc::new(AtomicBool::new(true));
        let dest2 = dir.path().join("cancelled.mp4");
        let err = download_http_to_file(
            &format!("http://{addr}/cancelled.mp4"),
            &BTreeMap::new(),
            &dest2,
            &cancelled,
            |_, _| {},
        )
        .unwrap_err();
        assert_eq!(err, DownloadError::Cancelled);
        assert!(!dest2.exists());
    }

    #[test]
    fn fast_download_caps_progress_callbacks_to_interval() {
        let payload = vec![b'z'; 4 * 1024 * 1024];
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let server_payload = payload.clone();
        let handle = std::thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&conn);
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                server_payload.len()
            )
            .unwrap();
            conn.write_all(&server_payload).unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("fast.mp4");
        let cancel = AtomicBool::new(false);
        let mut updates = Vec::new();
        let (written, saved_path) = download_http_to_file(
            &format!("http://{addr}/fast.mp4"),
            &BTreeMap::new(),
            &dest,
            &cancel,
            |done, total| updates.push((done, total)),
        )
        .unwrap();
        handle.join().unwrap();

        assert_eq!(written, payload.len() as u64);
        assert_eq!(saved_path, dest);
        assert_eq!(fs::metadata(&dest).unwrap().len(), payload.len() as u64);
        assert!(
            updates.len() <= 5,
            "expected time-capped progress callbacks, got {}",
            updates.len()
        );
        assert_eq!(updates.first(), Some(&(0, Some(payload.len() as u64))));
        assert_eq!(
            updates.last(),
            Some(&(payload.len() as u64, Some(payload.len() as u64)))
        );
    }

    #[test]
    fn dropped_download_returns_error_and_cleans_up_part_file() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&conn);
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Length: 2097152\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            let _ = conn.write_all(&vec![b'a'; 32_768]);
        });

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("dropped.mp4");
        let cancel = AtomicBool::new(false);
        let err = download_http_to_file(
            &format!("http://{addr}/dropped.mp4"),
            &BTreeMap::new(),
            &dest,
            &cancel,
            |_, _| {},
        )
        .unwrap_err();
        handle.join().unwrap();

        assert!(matches!(err, DownloadError::Message(_)));
        assert!(!dest.exists());
        assert!(!part_path_for(&dest).exists());
    }
}
