mod calendar;
mod discover;
mod downloads;
mod library;
mod profiles;

pub(super) use discover::DiscoverLayout;
pub(super) use library::LibraryLayout;

use crate::{Page, Session};

pub(super) fn kind_label(kind: &str) -> String {
    match kind {
        "movie" => "Movie".into(),
        "series" => "Series".into(),
        "tv" => "TV".into(),
        "channel" => "Channel".into(),
        "local" => "Local".into(),
        "other" => "Other".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "All".into(),
            }
        }
    }
}

pub(super) fn kind_plural(kind: &str) -> String {
    match kind {
        "movie" => "Movies".into(),
        "channel" => "Channels".into(),
        _ => kind_label(kind),
    }
}

pub(super) fn open_discover_series(s: &mut Session) {
    let series_cat = s
        .catalogs()
        .find(|(_, c)| c.kind == "series" && c.required.iter().all(|r| r == "genre"))
        .or_else(|| s.catalogs().find(|(_, c)| c.kind == "series"))
        .map(|(i, c)| (i, c.clone()));
    if let Some((addon_idx, cat)) = series_cat {
        s.discover(addon_idx, cat, String::new());
    } else {
        s.navigate(Page::Discover);
        s.screen.discover_type = "series".into();
    }
}
