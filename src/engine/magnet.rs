use url::Url;

fn is_valid_hex_hash(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn parse_engine_torrent_path(url: &Url) -> Option<(String, String)> {
    let segs: Vec<&str> = url.path_segments()?.collect();
    match segs.as_slice() {
        ["torrent", hash, idx] if is_valid_hex_hash(hash) => {
            Some((hash.to_ascii_lowercase(), (*idx).to_owned()))
        }
        [hash, idx] if is_valid_hex_hash(hash) => {
            Some((hash.to_ascii_lowercase(), (*idx).to_owned()))
        }
        _ => None,
    }
}

pub fn torrent_url(
    engine_base: &Url,
    info_hash: &str,
    file_idx: Option<usize>,
    trackers: &[String],
    file_filters: &[String],
) -> Url {
    let idx = file_idx.map_or_else(|| "-1".to_owned(), |i| i.to_string());
    let mut url = engine_base.clone();
    {
        let mut segs = url.path_segments_mut().expect("valid engine base URL");
        segs.clear();
        segs.extend(["torrent", &info_hash.to_ascii_lowercase(), idx.as_str()]);
    }
    if !trackers.is_empty() || !file_filters.is_empty() {
        let mut qp = url.query_pairs_mut();
        for tr in trackers {
            qp.append_pair("tr", tr);
        }
        for filter in file_filters {
            qp.append_pair("f", filter);
        }
    }
    url
}

pub fn magnet_to_engine_url(magnet: &str, engine_base: &Url) -> Result<Url, String> {
    let trimmed = magnet.trim();
    let parsed = Url::parse(trimmed).map_err(|_| "Invalid magnet link.".to_owned())?;
    if parsed.scheme() != "magnet" {
        return Err("Not a magnet link.".into());
    }
    let mut info_hash: Option<String> = None;
    let mut trackers: Vec<String> = Vec::new();
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "xt" => {
                if let Some(rest) = v
                    .strip_prefix("urn:btih:")
                    .or_else(|| v.strip_prefix("URN:BTIH:"))
                {
                    if is_valid_hex_hash(rest) {
                        info_hash = Some(rest.to_ascii_lowercase());
                    } else if let Some(hex) = decode_base32_btih(rest) {
                        info_hash = Some(hex);
                    }
                }
            }
            "tr" if !v.trim().is_empty() => trackers.push(v.into_owned()),
            _ => {}
        }
    }
    let hash = info_hash
        .ok_or_else(|| "Magnet link is missing a valid BitTorrent infoHash.".to_owned())?;
    if engine_base.cannot_be_a_base() {
        return Err("Invalid engine base URL.".to_owned());
    }
    Ok(torrent_url(engine_base, &hash, None, &trackers, &[]))
}

fn decode_base32_btih(input: &str) -> Option<String> {
    if input.len() != 32 {
        return None;
    }
    let mut bits = 0u64;
    let mut bit_count = 0u32;
    let mut bytes = Vec::with_capacity(20);
    for ch in input.bytes() {
        let val = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a',
            b'2'..=b'7' => ch - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | u64::from(val);
        bit_count += 5;
        if bit_count >= 8 {
            bit_count -= 8;
            bytes.push(((bits >> bit_count) & 0xff) as u8);
        }
    }
    if bytes.len() != 20 {
        return None;
    }
    let mut hex = String::with_capacity(40);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Some(hex)
}

pub(super) fn normalize_tracker(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix("tracker:").unwrap_or(trimmed).trim();
    if stripped.starts_with("dht:") {
        return None;
    }
    let parsed = Url::parse(stripped).ok()?;
    match parsed.scheme() {
        "udp" | "http" | "https" | "ws" | "wss" => Some(parsed.to_string()),
        _ => None,
    }
}
