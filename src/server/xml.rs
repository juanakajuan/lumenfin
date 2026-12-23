pub(super) fn xml_escape(input: &str) -> String {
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

pub(super) fn xml_unescape(input: &str) -> String {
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

pub(super) fn find_xml_text(xml: &str, local_name: &str) -> Option<String> {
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

pub(super) fn find_xml_elements<'a>(xml: &'a str, local_name: &str) -> Vec<&'a str> {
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
