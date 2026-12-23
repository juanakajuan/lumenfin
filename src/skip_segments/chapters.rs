use super::{MediaChapter, SkipSegment, SkipSegmentKind, SkipSegmentSource, sanitize};

pub fn segments_from_chapters(chapters: &[MediaChapter], duration: f64) -> Vec<SkipSegment> {
    if chapters.is_empty() {
        return Vec::new();
    }

    let mut sorted: Vec<&MediaChapter> = chapters
        .iter()
        .filter(|c| c.start.is_finite() && c.start >= 0.0)
        .collect();
    sorted.sort_by(|a, b| a.start.total_cmp(&b.start));

    let mut results: Vec<SkipSegment> = Vec::new();
    for (index, chapter) in sorted.iter().enumerate() {
        let inferred_end = if chapter.end.is_finite() && chapter.end > chapter.start {
            chapter.end
        } else if let Some(next) = sorted.get(index + 1) {
            next.start
        } else if duration.is_finite() && duration > chapter.start {
            duration
        } else {
            continue;
        };

        let Some(kind) = classify_chapter_title(&chapter.title, chapter.start) else {
            continue;
        };

        let candidate = SkipSegment {
            kind,
            start_time: chapter.start,
            end_time: inferred_end,
            source: SkipSegmentSource::Chapter,
        };
        let Some(validated) = sanitize(&candidate, duration, true) else {
            continue;
        };

        if !results
            .iter()
            .any(|existing| existing.kind == validated.kind)
        {
            results.push(validated);
        }
    }

    results.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    results
}

pub fn classify_chapter_title(raw_title: &str, start_time: f64) -> Option<SkipSegmentKind> {
    let normalized = normalize_chapter_title(raw_title);
    if normalized.is_empty() {
        return None;
    }

    const BLOCKED_SUBSTRINGS: &[&str] = &[
        "outro",
        "ending",
        "end credits",
        "closing",
        "post credits",
        "after credits",
        "next episode",
        "preview",
        "teaser",
        "trailer",
        "epilogue",
        "opening scene",
        "opening act",
        "intro scene",
        "no recap",
        "no intro",
    ];
    if BLOCKED_SUBSTRINGS
        .iter()
        .any(|blocked| normalized.contains(blocked))
    {
        return None;
    }

    const RECAP_EXACT: &[&str] = &[
        "recap",
        "episode recap",
        "season recap",
        "series recap",
        "previously",
        "previously on",
        "last time",
        "the story so far",
        "story so far",
    ];
    if RECAP_EXACT.contains(&normalized.as_str())
        || normalized.starts_with("previously on ")
        || normalized.starts_with("last time on ")
        || normalized.starts_with("recap ")
        || normalized.ends_with(" recap")
    {
        return Some(SkipSegmentKind::Recap);
    }
    if normalized == "summary" && start_time < 180.0 {
        return Some(SkipSegmentKind::Recap);
    }

    const INTRO_EXACT: &[&str] = &[
        "intro",
        "introduction",
        "opening",
        "opening theme",
        "opening credits",
        "opening sequence",
        "opening title",
        "opening titles",
        "op",
        "op1",
        "op2",
        "op 1",
        "op 2",
        "op theme",
        "title sequence",
        "main title",
        "main titles",
        "theme song",
        "theme",
        "title card",
    ];
    if INTRO_EXACT.contains(&normalized.as_str())
        || normalized.starts_with("intro ")
        || normalized.starts_with("opening theme")
        || normalized.starts_with("opening credits")
        || normalized.starts_with("opening sequence")
        || normalized.starts_with("opening title")
        || normalized.starts_with("op ")
        || normalized.ends_with(" intro")
        || normalized.ends_with(" opening")
    {
        return Some(SkipSegmentKind::Intro);
    }

    None
}

fn normalize_chapter_title(raw: &str) -> String {
    let replaced = raw.trim().to_lowercase().replace(['_', '-', ':', '/'], " ");

    let trimmed = replaced
        .trim_matches(['[', ']', '(', ')', '{', '}', '•', '·', '.'])
        .trim();

    let mut tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() >= 2 {
        let first = tokens[0].trim_matches('.');
        if matches!(first, "chapter" | "ch" | "part") {
            tokens.remove(0);
            if tokens.len() >= 2 {
                let next = tokens[0].trim_matches('.');
                if !next.is_empty() && next.chars().all(char::is_numeric) {
                    tokens.remove(0);
                }
            }
        } else if !first.is_empty() && first.chars().all(char::is_numeric) {
            tokens.remove(0);
        }
    }

    tokens.join(" ")
}
