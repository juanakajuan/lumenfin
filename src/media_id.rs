use serde::Serialize;
use std::{
    cmp::Ordering,
    fmt,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImdbId(String);

impl ImdbId {
    pub fn parse(raw: &str) -> Option<Self> {
        let candidate = raw.trim().split(':').next()?.trim();
        let prefix = candidate.get(..2)?;
        let digits = candidate.get(2..)?;
        if prefix.eq_ignore_ascii_case("tt")
            && (7..=10).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit())
        {
            Some(Self(format!("tt{digits}")))
        } else {
            None
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for ImdbId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ImdbId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeInfo {
    pub season: u32,
    pub episode: u32,
    pub title: String,
}

pub fn parse_episode_from_video_id(video_id: &str) -> Option<EpisodeInfo> {
    let (rest, ep_str) = video_id.rsplit_once(':')?;
    let (prefix, season_str) = rest.rsplit_once(':')?;
    if prefix.is_empty() {
        return None;
    }
    let season = season_str.parse::<u32>().ok()?;
    let episode = ep_str.parse::<u32>().ok()?;
    if season == 0 && episode == 0 {
        return None;
    }
    Some(EpisodeInfo {
        season,
        episode,
        title: String::new(),
    })
}

pub fn format_episode_code(season: u32, episode: u32) -> String {
    format!("S{season:02}E{episode:02}")
}

pub fn is_redundant_episode_title(
    ep_title: &str,
    ep: &EpisodeInfo,
    show_name: Option<&str>,
) -> bool {
    let trimmed = ep_title.trim();
    if trimmed.is_empty() {
        return true;
    }
    if show_name.is_some_and(|name| !name.is_empty() && trimmed.eq_ignore_ascii_case(name)) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("episode")
        .or_else(|| lower.strip_prefix("ep."))
        .or_else(|| lower.strip_prefix("ep"))
        .or_else(|| lower.strip_prefix('e'));
    if let Some(after) = rest {
        let after_ws = after.trim_start();
        let digits = after_ws.strip_prefix('#').unwrap_or(after_ws).trim();
        if !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && digits.parse::<u32>().ok() == Some(ep.episode)
        {
            return true;
        }
    }
    lower == format!("s{:02}e{:02}", ep.season, ep.episode)
        || lower == format!("s{}e{}", ep.season, ep.episode)
}

pub fn sanitize_http_url(raw: &str, max_bytes: usize) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > max_bytes {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

pub fn cmp_ignore_case(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        for (ba, bb) in a.bytes().zip(b.bytes()) {
            let ord = ba.to_ascii_lowercase().cmp(&bb.to_ascii_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
        }
        return a.len().cmp(&b.len());
    }
    let mut ca = a.chars().flat_map(char::to_lowercase);
    let mut cb = b.chars().flat_map(char::to_lowercase);
    loop {
        match (ca.next(), cb.next()) {
            (Some(x), Some(y)) => {
                let ord = x.cmp(&y);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

pub fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let hay = haystack.as_bytes();
    let pat = needle.as_bytes();
    if pat.is_empty() {
        return true;
    }
    if hay.len() < pat.len() {
        return false;
    }
    hay.windows(pat.len())
        .any(|window| window.eq_ignore_ascii_case(pat))
}

pub fn mime_for_path_or_url(path_or_url: &str, default_mime: &'static str) -> &'static str {
    let path = Url::parse(path_or_url)
        .map(|u| u.path().to_owned())
        .unwrap_or_else(|_| {
            path_or_url
                .split(['?', '#'])
                .next()
                .unwrap_or(path_or_url)
                .to_owned()
        });
    let ext = path
        .rsplit(['/', '\\'])
        .next()
        .and_then(|segment| segment.rsplit_once('.'))
        .map(|(_, ext)| ext.to_ascii_lowercase());
    match ext.as_deref() {
        Some("mkv") => "video/x-matroska",
        Some("mp4") => "video/mp4",
        Some("m4v") => "video/x-m4v",
        Some("webm") => "video/webm",
        Some("m3u8") => "application/vnd.apple.mpegurl",
        Some("avi") => "video/x-msvideo",
        Some("mov") => "video/quicktime",
        Some("ts" | "m2ts") => "video/mp2t",
        Some("wmv") => "video/x-ms-wmv",
        Some("flv") => "video/x-flv",
        Some("mpg" | "mpeg") => "video/mpeg",
        Some("ogv") => "video/ogg",
        Some("3gp") => "video/3gpp",
        _ => default_mime,
    }
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T, pretty: bool) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing parent directory"))?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    {
        let mut writer = BufWriter::new(&mut tmp);
        if pretty {
            serde_json::to_writer_pretty(&mut writer, value).map_err(io::Error::other)?;
        } else {
            serde_json::to_writer(&mut writer, value).map_err(io::Error::other)?;
        }
        writer.flush()?;
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imdb_id_parses_case_insensitively_strips_suffix_and_checks_length() {
        assert_eq!(
            ImdbId::parse("tt0903747:2:5").map(ImdbId::into_inner),
            Some("tt0903747".into())
        );
        assert_eq!(
            ImdbId::parse("  TT15239678 ").map(ImdbId::into_inner),
            Some("tt15239678".into())
        );
        assert_eq!(ImdbId::parse("tt123456"), None);
        assert_eq!(ImdbId::parse("tt12345678901"), None);
        assert_eq!(ImdbId::parse("kitsu:12345"), None);
    }

    #[test]
    fn episode_helpers_parse_format_and_detect_redundant_titles() {
        let ep = parse_episode_from_video_id("tt0903747:2:5").unwrap();
        assert_eq!(ep.season, 2);
        assert_eq!(ep.episode, 5);
        assert_eq!(format_episode_code(ep.season, ep.episode), "S02E05");
        assert!(is_redundant_episode_title(
            "S02E05",
            &ep,
            Some("Breaking Bad")
        ));
        assert!(is_redundant_episode_title("Episode 5", &ep, None));
        assert!(is_redundant_episode_title(
            "Breaking Bad",
            &ep,
            Some("Breaking Bad")
        ));
        assert!(!is_redundant_episode_title(
            "Breakage",
            &ep,
            Some("Breaking Bad")
        ));
    }

    #[test]
    fn ascii_case_insensitive_search_and_url_sanitization() {
        assert!(contains_ascii_ignore_case(
            "AIOStreams Nightly",
            "aiostreams"
        ));
        assert!(!contains_ascii_ignore_case("short", "longer-needle"));
        assert_eq!(
            sanitize_http_url("https://img.example/p.jpg", 64).as_deref(),
            Some("https://img.example/p.jpg")
        );
        assert_eq!(sanitize_http_url("file:///etc/passwd", 64), None);
        assert_eq!(sanitize_http_url("https://img.example/p.jpg", 10), None);
    }
}
