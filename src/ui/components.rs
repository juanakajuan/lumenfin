use crate::{
    ActiveInput, ContinueWatchingDismissScope, ContinueWatchingTarget, Dropdown, Session,
    addon::{Meta, Video},
    profiles::ProfileAvatarColor,
    store::{Data, Entry, released_episodes},
    ui::{icons, theme::*},
};
use gpui::{prelude::*, *};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

pub fn cmp_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        for (ba, bb) in a.bytes().zip(b.bytes()) {
            let ord = ba.to_ascii_lowercase().cmp(&bb.to_ascii_lowercase());
            if ord != std::cmp::Ordering::Equal {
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
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct TitleHistoryAgg {
    pub last_hist: Option<usize>,
    pub progress: Option<f32>,
}

pub struct HistoryIndex<'a> {
    watched_videos: HashSet<(&'a str, &'a str)>,
    in_progress_videos: HashSet<(&'a str, &'a str)>,
    library_series: HashMap<(&'a str, &'a str), &'a Meta>,
    title_agg: HashMap<(&'a str, &'a str), TitleHistoryAgg>,
    today: chrono::NaiveDate,
}

impl<'a> HistoryIndex<'a> {
    pub fn build(data: &'a Data) -> Self {
        Self::build_on(data, chrono::Utc::now().date_naive())
    }

    pub fn build_on(data: &'a Data, today: chrono::NaiveDate) -> Self {
        let mut watched_videos = HashSet::with_capacity(data.history.len());
        let mut in_progress_videos = HashSet::new();
        let mut title_agg: HashMap<(&'a str, &'a str), TitleHistoryAgg> = HashMap::new();
        for (idx, h) in data.history.iter().enumerate() {
            let vid_key = (h.meta.kind.as_str(), h.video_id.as_str());
            if h.watched {
                watched_videos.insert(vid_key);
            } else if h.position > 0.0 {
                in_progress_videos.insert(vid_key);
            }
            let agg = title_agg
                .entry((h.meta.kind.as_str(), h.meta.id.as_str()))
                .or_default();
            if agg.last_hist.is_none() {
                agg.last_hist = Some(idx);
            }
            if agg.progress.is_none() && !h.watched && h.duration > 0.0 {
                agg.progress = Some((h.position / h.duration) as f32);
            }
        }
        let mut library_series = HashMap::new();
        for m in data.saved_metas.values() {
            if !m.videos.is_empty() {
                library_series
                    .entry((m.kind.as_str(), m.id.as_str()))
                    .or_insert(m);
            }
        }
        Self {
            watched_videos,
            in_progress_videos,
            library_series,
            title_agg,
            today,
        }
    }

    pub fn watched_metas(&self, data: &'a Data) -> Vec<Meta> {
        struct Candidate<'a> {
            best_meta: &'a Meta,
            fallback_name: Option<&'a str>,
            fallback_poster: Option<&'a str>,
            fallback_background: Option<&'a str>,
            has_watched: bool,
            last_watched_at: i64,
            first_watched_idx: usize,
        }

        fn non_blank(s: Option<&str>) -> Option<&str> {
            s.filter(|v| !v.trim().is_empty())
        }

        let mut by_title: HashMap<(&'a str, &'a str), Candidate<'a>> = HashMap::new();
        for (idx, entry) in data.history.iter().enumerate() {
            let key = (entry.meta.kind.as_str(), entry.meta.id.as_str());
            let cand = by_title.entry(key).or_insert_with(|| {
                let saved = data.saved_meta(key.0, key.1);
                let best_meta = saved.unwrap_or(&entry.meta);
                let fallback_name = saved
                    .and_then(|m| non_blank(Some(m.name.as_str())))
                    .or_else(|| non_blank(Some(entry.meta.name.as_str())));
                let fallback_poster = saved
                    .and_then(|m| non_blank(m.poster.as_deref()))
                    .or_else(|| non_blank(entry.meta.poster.as_deref()));
                let fallback_background = saved
                    .and_then(|m| non_blank(m.background.as_deref()))
                    .or_else(|| non_blank(entry.meta.background.as_deref()));
                Candidate {
                    best_meta,
                    fallback_name,
                    fallback_poster,
                    fallback_background,
                    has_watched: false,
                    last_watched_at: i64::MIN,
                    first_watched_idx: usize::MAX,
                }
            });
            if entry.meta.videos.len() > cand.best_meta.videos.len() {
                cand.best_meta = &entry.meta;
            }
            if cand.fallback_name.is_none() {
                cand.fallback_name = non_blank(Some(entry.meta.name.as_str()));
            }
            if cand.fallback_poster.is_none() {
                cand.fallback_poster = non_blank(entry.meta.poster.as_deref());
            }
            if cand.fallback_background.is_none() {
                cand.fallback_background = non_blank(entry.meta.background.as_deref());
            }
            if entry.watched {
                cand.has_watched = true;
                if entry.updated_at > cand.last_watched_at {
                    cand.last_watched_at = entry.updated_at;
                }
                if idx < cand.first_watched_idx {
                    cand.first_watched_idx = idx;
                }
            }
        }

        let mut watched: Vec<(i64, usize, Meta)> = by_title
            .into_iter()
            .filter_map(|(key, cand)| {
                if !cand.has_watched {
                    return None;
                }
                let agg = self.title_agg(key.0, key.1);
                if agg.progress.is_some() || !self.is_meta_watched(cand.best_meta) {
                    return None;
                }
                let mut meta = cand.best_meta.clone();
                if meta.name.trim().is_empty()
                    && let Some(name) = cand.fallback_name
                {
                    meta.name = name.to_owned();
                }
                if non_blank(meta.poster.as_deref()).is_none()
                    && let Some(poster) = cand.fallback_poster
                {
                    meta.poster = Some(poster.to_owned());
                }
                if non_blank(meta.background.as_deref()).is_none()
                    && let Some(bg) = cand.fallback_background
                {
                    meta.background = Some(bg.to_owned());
                }
                Some((cand.last_watched_at, cand.first_watched_idx, meta))
            })
            .collect();

        watched.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.kind.cmp(&b.2.kind))
                .then_with(|| a.2.id.cmp(&b.2.id))
        });
        watched.into_iter().map(|(_, _, m)| m).collect()
    }

    pub fn title_agg(&self, kind: &str, id: &str) -> TitleHistoryAgg {
        self.title_agg.get(&(kind, id)).copied().unwrap_or_default()
    }

    pub fn is_meta_watched(&self, meta: &Meta) -> bool {
        if !meta.videos.is_empty() {
            if meta.videos.iter().any(|v| {
                self.in_progress_videos
                    .contains(&(meta.kind.as_str(), v.id.as_str()))
            }) {
                return false;
            }
            let released = released_episodes(&meta.videos, self.today);
            return !released.is_empty()
                && released.iter().all(|v| {
                    self.watched_videos
                        .contains(&(meta.kind.as_str(), v.id.as_str()))
                });
        }
        if meta.kind == "series" {
            if let Some(saved) = self
                .library_series
                .get(&(meta.kind.as_str(), meta.id.as_str()))
            {
                return self.is_meta_watched(saved);
            }
            return false;
        }
        self.watched_videos
            .contains(&(meta.kind.as_str(), meta.video_id()))
    }
}

const TOOLTIP_DELAY: Duration = Duration::from_millis(750);
const TOOLTIP_ANIM_DURATION: Duration = Duration::from_millis(180);

pub struct Tooltip {
    text: SharedString,
    shortcut: Option<SharedString>,
}

impl Tooltip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            shortcut: None,
        }
    }

    pub fn with_shortcut(text: impl Into<SharedString>, shortcut: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            shortcut: Some(shortcut.into()),
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut inner = div()
            .px(sp(11.))
            .py(sp(7.))
            .max_w(sp(300.))
            .rounded(sp(10.))
            .bg(glass_tooltip_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow())
            .flex()
            .items_center()
            .gap(sp(8.))
            .child(
                div()
                    .min_w_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .child(self.text.clone()),
            );

        if let Some(shortcut) = &self.shortcut {
            inner = inner.child(
                div()
                    .px(sp(5.))
                    .py(sp(1.))
                    .rounded(sp(4.))
                    .bg(ca(SURFACE_HOVER))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .text_size(sp(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_SECONDARY))
                    .whitespace_nowrap()
                    .flex_shrink_0()
                    .child(shortcut.clone()),
            );
        }

        div().pl(sp(10.)).pt(sp(14.)).child(inner).with_animation(
            "tooltip-enter",
            Animation::new(TOOLTIP_ANIM_DURATION).with_easing(ease_out_quint()),
            |el, delta| {
                let top_offset = 14.0 + (1.0 - delta) * 5.0;
                el.opacity(delta).pt(sp(top_offset))
            },
        )
    }
}

pub trait TooltipExt: StatefulInteractiveElement + Sized {
    fn tip(self, text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        self.tooltip_show_delay(TOOLTIP_DELAY)
            .tooltip(move |_, cx| {
                let text = text.clone();
                cx.new(|_| Tooltip::new(text)).into()
            })
    }

    fn tip_with_shortcut(
        self,
        text: impl Into<SharedString>,
        shortcut: impl Into<SharedString>,
    ) -> Self {
        let text: SharedString = text.into();
        let shortcut: SharedString = shortcut.into();
        self.tooltip_show_delay(TOOLTIP_DELAY)
            .tooltip(move |_, cx| {
                let text = text.clone();
                let shortcut = shortcut.clone();
                cx.new(|_| Tooltip::with_shortcut(text, shortcut)).into()
            })
    }
}

impl<E: StatefulInteractiveElement + Sized> TooltipExt for E {}

pub const SHORTCUTS_GENERAL: &[(&str, &[&str])] = &[
    ("Search", &["Ctrl", "K"]),
    ("Quick Search", &["0"]),
    ("Board", &["1"]),
    ("Discover", &["2"]),
    ("Watchlist", &["3"]),
    ("Calendar", &["4"]),
    ("Add-ons", &["5"]),
    ("Settings", &["6"]),
    ("Navigate Back", &["Esc", "Backspace", "Mouse 4"]),
    ("Navigate Forward", &["Alt+→", "Mouse 5"]),
    ("Toggle Fullscreen", &["F"]),
    ("Paste URL / Text", &["Ctrl", "V"]),
    ("Zoom In / Out / Reset", &["Ctrl", "+ / - / 0"]),
    ("Keyboard Shortcuts", &["Ctrl", "/"]),
];

pub const SHORTCUTS_PLAYER: &[(&str, &[&str])] = &[
    ("Play / Pause", &["Space"]),
    ("Seek Backward / Forward", &["←", "→"]),
    ("Fine Seek (Half Step)", &["Shift", "← / →"]),
    ("Skip Intro / Recap", &["Enter"]),
    ("Volume Up / Down", &["↑", "↓"]),
    ("Mute / Unmute", &["M"]),
    ("Picture-in-Picture", &["P"]),
    ("Toggle Fullscreen", &["F"]),
    ("Audio Menu", &["A"]),
    ("Subtitles Menu", &["S"]),
    ("Cycle Subtitles", &["J", "C"]),
    ("Subtitle Delay - / +", &["G", "H"]),
    ("Subtitle Scale - / +", &["-", "="]),
    ("Playback Speed Menu", &["R"]),
    ("Playback Speed - / +", &["[", "]"]),
    ("Episode Drawer (Series)", &["I"]),
    ("Debug Telemetry", &["D"]),
    ("Close Menu / Exit Player", &["Esc", "Q"]),
];

pub fn row() -> Div {
    div().flex().items_center().gap(sp(8.))
}

pub fn column() -> Div {
    div().flex().flex_col().gap(sp(12.))
}

pub fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .text_color(ca(FG_SECONDARY))
        .child(text.into())
}

pub fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .text_color(ca(FG_TERTIARY))
        .child(text.into())
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_xl()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .child(text.into())
}

pub fn clock(seconds: f64) -> String {
    let secs = std::time::Duration::try_from_secs_f64(seconds.max(0.))
        .unwrap_or_default()
        .as_secs();
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

pub fn status_badge(
    label: impl Into<SharedString>,
    bg: impl IntoRgba,
    border: impl IntoRgba,
    fg: Hsla,
) -> Div {
    div()
        .px(sp(8.))
        .py(sp(3.))
        .rounded_full()
        .bg(ca(bg))
        .border_1()
        .border_color(ca(border))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .flex_shrink_0()
        .child(label.into())
}

pub fn watched_badge() -> Div {
    div()
        .px(sp(7.))
        .py(sp(2.))
        .rounded_full()
        .bg(ca(ACTION_SOFT))
        .border_1()
        .border_color(ca(ACTION_BORDER))
        .flex()
        .items_center()
        .gap(sp(4.))
        .whitespace_nowrap()
        .flex_shrink_0()
        .child(icons::icon(icons::CHECK, 10., ch(ACTION)))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(ACTION))
                .child("Watched"),
        )
}

pub fn imdb_badge(rating: &str) -> Div {
    row()
        .gap(sp(8.))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .child(rating.to_owned()),
        )
        .child(
            div()
                .px(sp(6.))
                .py(sp(2.))
                .rounded(sp(4.))
                .bg(c(IMDB_GOLD))
                .text_xs()
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(c(PURE_BLACK))
                .child("IMDb"),
        )
}

pub fn keycap(text: impl Into<SharedString>) -> Div {
    div()
        .h(sp(28.))
        .min_w(sp(28.))
        .px(sp(9.))
        .rounded(sp(6.))
        .bg(ca(SURFACE_HOVER))
        .border_1()
        .border_color(ca(BORDER_MEDIUM))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .child(text.into())
}

pub fn surface_pill_btn(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(40.))
        .px(sp(16.))
        .rounded_full()
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(ca(FG_PRIMARY))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)));
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_PRIMARY)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn accent_pill_btn(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(44.))
        .px(sp(20.))
        .rounded_full()
        .bg(c(ACCENT))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(|s| s.bg(c(ACCENT_HOVER)));
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_PRIMARY)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn action_pill_btn(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(44.))
        .px(sp(20.))
        .rounded_full()
        .bg(c(ACTION))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(|s| s.bg(c(ACTION_HOVER)));
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_PRIMARY)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn danger_pill_btn(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(40.))
        .px(sp(16.))
        .rounded_full()
        .bg(ca(DANGER_SOFT))
        .border_1()
        .border_color(ca(DANGER_BORDER))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(DANGER))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(|s| {
            s.bg(c(DANGER))
                .border_color(c(DANGER))
                .text_color(ca(FG_PRIMARY))
        });
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., ch(DANGER)));
    }
    d.child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn disabled_pill_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(42.))
        .px(sp(18.))
        .rounded_full()
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_MUTED))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_default()
        .child(label.into())
}

pub struct InputFieldProps<'a> {
    pub id: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub value: &'a str,
    pub masked: bool,
    pub target: ActiveInput,
}

pub fn form_input_field(props: InputFieldProps<'_>, focused: bool, cx: &Context<Session>) -> Div {
    let display = if props.value.is_empty() {
        if focused {
            "│".to_owned()
        } else {
            props.placeholder.to_owned()
        }
    } else {
        let shown = if props.masked {
            "•".repeat(props.value.chars().count())
        } else {
            props.value.to_owned()
        };
        if focused {
            format!("{shown}│")
        } else {
            shown
        }
    };
    let target = props.target;
    column()
        .w_full()
        .gap(sp(6.))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_SECONDARY))
                .child(props.label),
        )
        .child(
            div()
                .id(props.id)
                .w_full()
                .h(sp(40.))
                .px(sp(14.))
                .rounded(sp(10.))
                .bg(ca(SURFACE_HOVER))
                .border_1()
                .border_color(if focused {
                    c(ACCENT)
                } else {
                    ca(BORDER_SUBTLE)
                })
                .flex()
                .items_center()
                .cursor_text()
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.active_input = target;
                    s.dropdown = Dropdown::None;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(if props.value.is_empty() {
                            ca(FG_TERTIARY)
                        } else {
                            ca(FG_PRIMARY)
                        })
                        .child(display),
                ),
        )
}

pub fn inline_error_banner(message: &str) -> Div {
    row()
        .w_full()
        .px(sp(12.))
        .py(sp(10.))
        .rounded(sp(10.))
        .bg(ca(DANGER_SOFT))
        .border_1()
        .border_color(ca(DANGER_BORDER))
        .gap(sp(8.))
        .child(icons::icon(icons::WARNING, 15., ch(DANGER)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(ca(FG_PRIMARY))
                .child(message.to_owned()),
        )
}

pub fn profile_avatar_circle(
    color: ProfileAvatarColor,
    diameter: f32,
    icon_size: f32,
    has_pin: bool,
    active_ring: bool,
) -> Div {
    let badge_size = (diameter * 0.34).clamp(16., 28.);
    let lock_icon_size = (badge_size * 0.56).clamp(10., 15.);
    div()
        .relative()
        .size(sp(diameter))
        .flex_shrink_0()
        .rounded_full()
        .bg(c(color.hex()))
        .border_2()
        .border_color(if active_ring {
            ca(FG_PRIMARY)
        } else {
            ca(BORDER_GLASS)
        })
        .flex()
        .items_center()
        .justify_center()
        .child(icons::icon(icons::PERSON, icon_size, cha(FG_PRIMARY)))
        .when(has_pin, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom(sp(-2.))
                    .right(sp(-2.))
                    .size(sp(badge_size))
                    .rounded_full()
                    .bg(c(BG_PRIMARY))
                    .border_1()
                    .border_color(ca(BORDER_MEDIUM))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::LOCK, lock_icon_size, cha(FG_PRIMARY))),
            )
        })
}

pub fn pin_dots_display(entered_len: usize, focused: bool, has_error: bool) -> Div {
    let mut dots = row().justify_center().gap(sp(10.));
    for idx in 0..4usize {
        let filled = idx < entered_len;
        let active_slot = focused && idx == entered_len;
        dots = dots.child(
            div()
                .size(sp(44.))
                .rounded(sp(12.))
                .bg(if filled {
                    ca(SURFACE_HOVER)
                } else {
                    ca(SURFACE)
                })
                .border_1()
                .border_color(if has_error {
                    c(DANGER)
                } else if active_slot {
                    c(ACCENT)
                } else if filled {
                    ca(BORDER_MEDIUM)
                } else {
                    ca(BORDER_SUBTLE)
                })
                .flex()
                .items_center()
                .justify_center()
                .when(filled, |d| {
                    d.child(div().size(sp(12.)).rounded_full().bg(ca(FG_PRIMARY)))
                }),
        );
    }
    dots
}

pub fn pin_keypad(
    id_prefix: &'static str,
    cx: &Context<Session>,
    on_digit: fn(&mut Session, char),
    on_clear: fn(&mut Session),
    on_backspace: fn(&mut Session),
) -> Div {
    let make_key =
        |suffix: &'static str, label: &'static str, action: SessionAction| -> Stateful<Div> {
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "{id_prefix}-{suffix}"
                ))))
                .h(sp(46.))
                .rounded(sp(12.))
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)).border_color(ca(BORDER_MEDIUM)))
                .child(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    action(s, cx);
                    cx.notify();
                }))
        };

    let mut grid = div().w(sp(234.)).grid().grid_cols(3).gap(sp(8.));
    for (suffix, digit) in [
        ("1", '1'),
        ("2", '2'),
        ("3", '3'),
        ("4", '4'),
        ("5", '5'),
        ("6", '6'),
        ("7", '7'),
        ("8", '8'),
        ("9", '9'),
    ] {
        grid = grid.child(make_key(
            suffix,
            suffix,
            Box::new(move |s, _| on_digit(s, digit)),
        ));
    }
    grid.child(make_key("clear", "Clear", Box::new(move |s, _| on_clear(s))).text_xs())
        .child(make_key("0", "0", Box::new(move |s, _| on_digit(s, '0'))))
        .child(make_key("back", "⌫", Box::new(move |s, _| on_backspace(s))))
}

pub fn skeleton_card(width: f32) -> Div {
    let height = width * 1.464;
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(sp(8.))
        .child(
            div()
                .w_full()
                .h(sp(height))
                .rounded(sp(12.))
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE)),
        )
        .child(
            div()
                .w_full()
                .h(sp(38.))
                .px(sp(4.))
                .pt(sp(4.))
                .flex()
                .flex_col()
                .items_center()
                .gap(sp(6.))
                .child(
                    div()
                        .w(relative(0.82))
                        .h(sp(10.))
                        .rounded_full()
                        .bg(ca(SURFACE_HOVER)),
                )
                .child(
                    div()
                        .w(relative(0.54))
                        .h(sp(10.))
                        .rounded_full()
                        .bg(ca(SURFACE)),
                ),
        )
}

pub fn toast_banner_pill(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    cx: &Context<Session>,
    on_dismiss: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(sp(18.))
        .py(sp(10.))
        .max_w(relative(0.85))
        .rounded_full()
        .bg(glass_modal_bg())
        .border_1()
        .border_color(ca(BORDER_GLASS))
        .shadow(glass_shadow())
        .occlude()
        .flex()
        .items_center()
        .gap(sp(10.))
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)))
        .child(
            div()
                .size(sp(8.))
                .flex_shrink_0()
                .rounded_full()
                .bg(c(ACCENT)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_PRIMARY))
                .child(text.into()),
        )
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            on_dismiss(s, cx);
            cx.notify();
        }))
        .tip("Click to dismiss")
}

pub struct IconHalf {
    pub id: ElementId,
    pub icon: &'static [u8],
    pub active: bool,
    pub tooltip: SharedString,
    pub action: SessionAction,
}

impl IconHalf {
    pub fn new(
        id: impl Into<ElementId>,
        icon: &'static [u8],
        active: bool,
        tooltip: impl Into<SharedString>,
        action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            active,
            tooltip: tooltip.into(),
            action: Box::new(action),
        }
    }
}

pub fn joined_icon_pill(left: IconHalf, right: IconHalf, cx: &Context<Session>) -> Div {
    let render_half = |item: IconHalf| -> Stateful<Div> {
        let cb = item.action;
        div()
            .id(item.id)
            .relative()
            .w(sp(42.))
            .h(sp(36.))
            .rounded_full()
            .bg(if item.active {
                ca(SURFACE_HOVER)
            } else {
                ca(TRANSPARENT)
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_STRONG)))
            .child(icons::icon(
                item.icon,
                18.,
                if item.active {
                    ch(NOTICE)
                } else {
                    cha(FG_PRIMARY)
                },
            ))
            .when(item.active, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(sp(5.))
                        .right(sp(6.))
                        .size(sp(7.))
                        .rounded_full()
                        .bg(c(NOTICE)),
                )
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                cb(s, cx);
                cx.notify();
            }))
            .tip(item.tooltip)
    };

    div()
        .h(sp(44.))
        .px(sp(4.))
        .rounded_full()
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .gap(sp(2.))
        .flex_shrink_0()
        .child(render_half(left))
        .child(div().w(sp(1.)).h(sp(20.)).bg(ca(BORDER_SUBTLE)))
        .child(render_half(right))
}

pub fn metadata_pill_group(
    prefix: &'static str,
    label: &'static str,
    items: &[String],
    limit: usize,
    cx: &Context<Session>,
    on_click: impl Fn(&mut Session, String, &mut Context<Session>) + 'static,
) -> Div {
    let cb = Rc::new(on_click);
    let mut chips = div().flex().flex_wrap().gap(sp(6.));
    for (idx, item) in items.iter().take(limit).enumerate() {
        let value = item.clone();
        let cb_item = Rc::clone(&cb);
        chips = chips.child(
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "{prefix}-{idx}"
                ))))
                .px(sp(10.))
                .py(sp(4.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_SECONDARY))
                .cursor_pointer()
                .hover(|s| {
                    s.bg(ca(SURFACE_HOVER))
                        .border_color(ca(BORDER_MEDIUM))
                        .text_color(ca(FG_PRIMARY))
                })
                .child(item.clone())
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    cb_item(s, value.clone(), cx);
                    cx.notify();
                }))
                .tip(format!("Search {item}")),
        );
    }
    column()
        .gap(sp(6.))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(ca(FG_TERTIARY))
                .child(label),
        )
        .child(chips)
}

pub struct CircleIconButton {
    pub diameter: f32,
    pub icon: &'static [u8],
    pub icon_size: f32,
    pub active: bool,
    pub tooltip: SharedString,
}

pub fn circle_icon_btn(
    id: impl Into<ElementId>,
    opts: CircleIconButton,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(sp(opts.diameter))
        .rounded_full()
        .bg(if opts.active {
            ca(SURFACE_HOVER)
        } else {
            ca(SURFACE)
        })
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_STRONG)))
        .child(icons::icon(
            opts.icon,
            opts.icon_size,
            if opts.active {
                ch(ACCENT)
            } else {
                cha(FG_PRIMARY)
            },
        ))
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
        .tip(opts.tooltip)
}

pub fn chip_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(38.))
        .px(sp(18.))
        .rounded_full()
        .bg(if active { c(ACCENT) } else { ca(TRANSPARENT) })
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if active {
            ca(FG_PRIMARY)
        } else {
            ca(FG_SECONDARY)
        })
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s.bg(c(ACCENT_HOVER))
            } else {
                s.bg(ca(SURFACE)).text_color(ca(FG_PRIMARY))
            }
        })
        .child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(sp(46.))
        .h(sp(26.))
        .p(sp(3.))
        .rounded_full()
        .bg(if checked {
            c(ACTION)
        } else {
            ca(SURFACE_STRONG)
        })
        .flex()
        .items_center()
        .when(checked, |d| d.justify_end())
        .cursor_pointer()
        .hover(move |s| {
            if checked {
                s.bg(c(ACTION_HOVER))
            } else {
                s.bg(ca(BORDER_MEDIUM))
            }
        })
        .child(div().size(sp(20.)).rounded_full().bg(ca(FG_PRIMARY)))
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s, cx);
            cx.notify();
        }))
}

pub fn dropdown_trigger(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    width: f32,
    open: bool,
    target: Dropdown,
    cx: &Context<Session>,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(sp(width))
        .max_w_full()
        .h(sp(42.))
        .px(sp(16.))
        .rounded_full()
        .bg(if open { ca(SURFACE_HOVER) } else { ca(SURFACE) })
        .border_1()
        .border_color(if open {
            ca(BORDER_MEDIUM)
        } else {
            ca(BORDER_SUBTLE)
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(sp(8.))
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_PRIMARY))
                .child(label.into()),
        )
        .child(icons::icon(icons::CARET_DOWN, 16., cha(FG_SECONDARY)))
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.active_input = ActiveInput::None;
            s.cw_context_menu = None;
            if s.dropdown == target {
                s.dropdown = Dropdown::None;
            } else {
                s.dropdown = target.clone();
            }
            cx.notify();
        }))
}

pub fn dropdown_option(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(sp(40.))
        .px(sp(14.))
        .rounded(sp(8.))
        .flex()
        .items_center()
        .justify_between()
        .gap(sp(10.))
        .text_sm()
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(if selected {
            ca(FG_PRIMARY)
        } else {
            ca(FG_SECONDARY)
        })
        .bg(if selected {
            ca(SURFACE)
        } else {
            ca(TRANSPARENT)
        })
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
        .child(div().flex_1().min_w_0().truncate().child(label.clone()))
        .when(selected, |d| {
            d.child(div().size(sp(8.)).rounded_full().bg(c(ACTION)))
        })
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.dropdown = Dropdown::None;
            action(s, cx);
            cx.notify();
        }))
        .tip(label)
}

pub fn dropdown_panel(width: f32) -> Div {
    div()
        .absolute()
        .top(sp(48.))
        .left_0()
        .w(sp(width))
        .max_h(sp(300.))
        .overflow_hidden()
        .p(sp(6.))
        .rounded(sp(12.))
        .bg(glass_modal_bg())
        .border_1()
        .border_color(ca(BORDER_GLASS))
        .shadow(glass_shadow_lg())
        .occlude()
}

pub fn dropdown_scroll_panel(id: impl Into<ElementId>, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top(sp(48.))
        .left_0()
        .w(sp(width))
        .max_h(sp(300.))
        .overflow_y_scroll()
        .p(sp(6.))
        .rounded(sp(12.))
        .bg(glass_modal_bg())
        .border_1()
        .border_color(ca(BORDER_GLASS))
        .shadow(glass_shadow_lg())
        .occlude()
        .on_click(|_, _, cx| cx.stop_propagation())
}

pub type SessionAction = Box<dyn Fn(&mut Session, &mut Context<Session>) + 'static>;

pub struct CardOptions {
    pub width: f32,
    pub selected: bool,
    pub progress: Option<f32>,
    pub watched: bool,
    pub show_dismiss: bool,
}

impl Default for CardOptions {
    fn default() -> Self {
        Self {
            width: 162.,
            selected: false,
            progress: None,
            watched: false,
            show_dismiss: false,
        }
    }
}

pub fn contained_logo(
    image: std::sync::Arc<RenderImage>,
    max_width: Option<Rems>,
    height: Rems,
) -> Img {
    let node = img(image).h(height).object_fit(ObjectFit::Contain);
    match max_width {
        Some(width) => node.max_w(width),
        None => node.max_w_full(),
    }
}

impl Session {
    pub fn art_cover_chain_loaded(&self, candidates: &[Option<&String>]) -> Div {
        let mut node = div().size_full().bg(c(CARD_BG)).overflow_hidden();
        if let Some(image) = self.loaded_art_chain(candidates).cloned() {
            node = node.child(img(image).size_full().object_fit(ObjectFit::Cover));
        }
        node
    }

    pub fn art_cover_chain(&mut self, candidates: &[Option<&String>]) -> Div {
        self.request_art_chain(candidates);
        self.art_cover_chain_loaded(candidates)
    }

    pub fn is_in_list(&self, list_id: &str, m: &Meta) -> bool {
        self.data.is_in_list(list_id, &m.kind, &m.id)
    }

    pub fn is_in_watch_later(&self, m: &Meta) -> bool {
        self.data.is_in_watch_later(&m.kind, &m.id)
    }

    pub fn is_following(&self, m: &Meta) -> bool {
        self.data.is_following(&m.kind, &m.id)
    }

    pub fn is_in_favorites(&self, m: &Meta) -> bool {
        self.data.is_in_favorites(&m.kind, &m.id)
    }

    pub fn is_video_watched(&self, kind: &str, video_id: &str) -> bool {
        self.data.is_video_watched(kind, video_id)
    }

    pub fn is_meta_watched(&self, meta: &Meta) -> bool {
        let today = chrono::Utc::now().date_naive();
        self.is_meta_watched_on(meta, today)
    }

    fn is_meta_watched_on(&self, meta: &Meta, today: chrono::NaiveDate) -> bool {
        if !meta.videos.is_empty() {
            if meta.videos.iter().any(|v| {
                self.data
                    .history_entry(&meta.kind, &v.id)
                    .is_some_and(|e| !e.watched && e.position > 0.0)
            }) {
                return false;
            }
            let released = released_episodes(&meta.videos, today);
            return !released.is_empty()
                && released
                    .iter()
                    .all(|v| self.data.is_video_watched(&meta.kind, &v.id));
        }
        if meta.kind == "series" {
            if let Some(saved) = self
                .data
                .saved_meta(&meta.kind, &meta.id)
                .filter(|m| !m.videos.is_empty())
            {
                return self.is_meta_watched_on(saved, today);
            }
            return false;
        }
        self.data.is_video_watched(&meta.kind, meta.video_id())
    }

    pub fn toggle_list_item(&mut self, list_id: &str, meta: Meta) {
        let now = chrono::Utc::now().timestamp_millis();
        let added = self.data.toggle_list_item(list_id, meta, now);
        if list_id == crate::store::LIST_FOLLOWING {
            self.calendar_fetched = false;
        }
        let toast = match list_id {
            crate::store::LIST_WATCH_LATER => {
                if added {
                    "Added to Watch Later.".to_owned()
                } else {
                    "Removed from Watch Later.".to_owned()
                }
            }
            crate::store::LIST_FOLLOWING => {
                if added {
                    "Following · Added to Calendar.".to_owned()
                } else {
                    "Unfollowed.".to_owned()
                }
            }
            crate::store::LIST_FAVORITES => {
                if added {
                    "Added to Favorites.".to_owned()
                } else {
                    "Removed from Favorites.".to_owned()
                }
            }
            other => {
                let list_name = self
                    .data
                    .custom_list_by_id(other)
                    .map(|l| l.name.clone())
                    .unwrap_or_else(|| "List".to_owned());
                if added {
                    format!("Added to {list_name}.")
                } else {
                    format!("Removed from {list_name}.")
                }
            }
        };
        self.show_toast(toast);
        self.save();
        self.sync_lists_now();
    }

    pub fn toggle_watch_later(&mut self, meta: Meta) {
        self.toggle_list_item(crate::store::LIST_WATCH_LATER, meta);
    }

    pub fn toggle_following(&mut self, meta: Meta) {
        self.toggle_list_item(crate::store::LIST_FOLLOWING, meta);
    }

    pub fn toggle_favorites(&mut self, meta: Meta) {
        self.toggle_list_item(crate::store::LIST_FAVORITES, meta);
    }

    fn sync_playing_watched(&mut self, kind: &str, video_ids: &[String], watched: bool) {
        if let Some(playing) = self.playing.as_mut()
            && playing.meta.kind == kind
            && video_ids.iter().any(|vid| vid == &playing.video_id)
        {
            playing.watched = watched;
            self.playing_auto_watch = if watched {
                crate::AutoWatchState::Marked
            } else {
                crate::AutoWatchState::Suppressed
            };
        }
    }

    pub fn toggle_watched(&mut self, meta: Meta, video_id: String) {
        let now = chrono::Utc::now().timestamp_millis();
        let watched = !self.data.is_video_watched(&meta.kind, &video_id);
        let ids = [video_id];
        let records = self.data.set_videos_watched(&meta, &ids, watched, now);
        self.sync_playing_watched(&meta.kind, &ids, watched);
        let transition = if watched {
            self.data
                .apply_watch_later_auto_transition(&meta, true, true, now)
        } else {
            crate::store::WatchLaterTransition::None
        };
        if transition == crate::store::WatchLaterTransition::MovedSeriesToFollowing {
            self.calendar_fetched = false;
        }
        self.push_records_to_sync(records);
        if transition != crate::store::WatchLaterTransition::None {
            self.sync_lists_now();
        }
        let toast = match transition {
            crate::store::WatchLaterTransition::RemovedCompletedMovie => {
                "Marked watched · Removed from Watch Later."
            }
            crate::store::WatchLaterTransition::MovedSeriesToFollowing => {
                "Moved from Watch Later to Following."
            }
            crate::store::WatchLaterTransition::None => {
                if watched {
                    "Marked as watched."
                } else {
                    "Marked as unwatched."
                }
            }
        };
        self.show_toast(toast);
        self.save();
    }

    pub fn toggle_season_watched(&mut self, meta: Meta, season: u32) {
        let season_videos: Vec<Video> = meta
            .videos
            .iter()
            .filter(|v| v.season == season)
            .cloned()
            .collect();
        let today = chrono::Utc::now().date_naive();
        let released: Vec<String> = released_episodes(&season_videos, today)
            .into_iter()
            .map(|v| v.id.clone())
            .collect();
        if released.is_empty() {
            return;
        }
        let all_watched = released
            .iter()
            .all(|vid| self.data.is_video_watched(&meta.kind, vid));
        let watched = !all_watched;
        let now = chrono::Utc::now().timestamp_millis();
        let records = self.data.set_videos_watched(&meta, &released, watched, now);
        self.sync_playing_watched(&meta.kind, &released, watched);
        let transition = if watched {
            self.data
                .apply_watch_later_auto_transition(&meta, true, true, now)
        } else {
            crate::store::WatchLaterTransition::None
        };
        if transition == crate::store::WatchLaterTransition::MovedSeriesToFollowing {
            self.calendar_fetched = false;
        }
        self.push_records_to_sync(records);
        if transition != crate::store::WatchLaterTransition::None {
            self.sync_lists_now();
        }
        let label = if season == 0 {
            "Specials".to_owned()
        } else {
            format!("Season {season}")
        };
        let toast = match transition {
            crate::store::WatchLaterTransition::RemovedCompletedMovie => {
                "Marked watched · Removed from Watch Later.".to_owned()
            }
            crate::store::WatchLaterTransition::MovedSeriesToFollowing => {
                "Moved from Watch Later to Following.".to_owned()
            }
            crate::store::WatchLaterTransition::None => {
                if watched {
                    format!("Marked {label} as watched.")
                } else {
                    format!("Marked {label} as unwatched.")
                }
            }
        };
        self.show_toast(toast);
        self.save();
    }

    pub fn toggle_series_watched(&mut self, meta: Meta) {
        let videos: Vec<Video> = if !meta.videos.is_empty() {
            meta.videos.clone()
        } else if let Some(saved) = self
            .data
            .saved_meta(&meta.kind, &meta.id)
            .filter(|m| !m.videos.is_empty())
        {
            saved.videos.clone()
        } else {
            let vid = meta.video_id().to_owned();
            self.toggle_watched(meta, vid);
            return;
        };
        let today = chrono::Utc::now().date_naive();
        let released: Vec<String> = released_episodes(&videos, today)
            .into_iter()
            .map(|v| v.id.clone())
            .collect();
        if released.is_empty() {
            return;
        }
        let all_watched = released
            .iter()
            .all(|vid| self.data.is_video_watched(&meta.kind, vid));
        let watched = !all_watched;
        let now = chrono::Utc::now().timestamp_millis();
        let records = self.data.set_videos_watched(&meta, &released, watched, now);
        self.sync_playing_watched(&meta.kind, &released, watched);
        let transition = if watched {
            self.data
                .apply_watch_later_auto_transition(&meta, true, true, now)
        } else {
            crate::store::WatchLaterTransition::None
        };
        if transition == crate::store::WatchLaterTransition::MovedSeriesToFollowing {
            self.calendar_fetched = false;
        }
        self.push_records_to_sync(records);
        if transition != crate::store::WatchLaterTransition::None {
            self.sync_lists_now();
        }
        let toast = match transition {
            crate::store::WatchLaterTransition::RemovedCompletedMovie => {
                "Marked watched · Removed from Watch Later."
            }
            crate::store::WatchLaterTransition::MovedSeriesToFollowing => {
                "Moved from Watch Later to Following."
            }
            crate::store::WatchLaterTransition::None => {
                if watched {
                    "Marked all episodes as watched."
                } else {
                    "Marked series as unwatched."
                }
            }
        };
        self.show_toast(toast);
        self.save();
    }

    pub fn poster_card(
        &self,
        id: impl Into<ElementId>,
        meta: &Meta,
        opts: CardOptions,
        cx: &Context<Self>,
        on_click: impl Fn(&mut Session, &mut Context<Self>) + 'static,
        on_dismiss: Option<SessionAction>,
    ) -> Stateful<Div> {
        let card_id: ElementId = id.into();
        let height = opts.width * 1.464;
        let art_candidates = [meta.poster.as_ref(), meta.background.as_ref()];
        let mut poster = div()
            .relative()
            .w_full()
            .h(sp(height))
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .border_2()
            .border_color(if opts.selected {
                ca(BORDER_ACTIVE)
            } else {
                ca(TRANSPARENT)
            })
            .hover(|s| s.border_color(ca(BORDER_ACTIVE)))
            .child(crate::ui::board::art_cover_rounded_chain_loaded(
                self,
                &art_candidates,
                12.,
                None,
            ));

        if opts.watched {
            poster = poster.child(
                div()
                    .absolute()
                    .top(sp(8.))
                    .left(sp(8.))
                    .size(sp(24.))
                    .rounded_full()
                    .bg(c(NOTICE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::CHECK, 13., ch(NOTICE_FG))),
            );
        }

        if opts.show_dismiss
            && let Some(dismiss_fn) = on_dismiss
        {
            let dismiss_id = ElementId::Name(SharedString::from(format!(
                "dismiss-{card_id:?}-{}-{}",
                meta.kind, meta.id
            )));
            poster = poster.child(
                div()
                    .id(dismiss_id)
                    .absolute()
                    .top(sp(8.))
                    .right(sp(8.))
                    .size(sp(26.))
                    .rounded_full()
                    .bg(ca(OVERLAY_BADGE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(c(DANGER)))
                    .child(icons::icon(icons::CLOSE, 13., cha(FG_PRIMARY)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        dismiss_fn(s, cx);
                        cx.notify();
                    }))
                    .tip("Remove"),
            );
        }

        if let Some(progress) = opts.progress {
            let pct = progress.clamp(0.02, 1.0);
            poster = poster.child(
                div()
                    .absolute()
                    .left(sp(10.))
                    .right(sp(10.))
                    .bottom(sp(10.))
                    .h(sp(5.))
                    .rounded_full()
                    .bg(ca(PROGRESS_TRACK))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(pct))
                            .rounded_full()
                            .bg(ca(FG_PRIMARY)),
                    ),
            );
        }

        let footer = div()
            .w_full()
            .h(sp(38.))
            .px(sp(4.))
            .flex()
            .items_start()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .text_center()
                    .text_ellipsis()
                    .line_clamp(2)
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(meta.name.clone()),
            );

        div()
            .id(card_id)
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(sp(8.))
            .cursor_pointer()
            .child(poster)
            .child(footer)
            .on_click(cx.listener(move |s, _, _, cx| {
                on_click(s, cx);
                cx.notify();
            }))
            .tip(meta.name.clone())
    }

    pub fn continue_watching_card(
        &self,
        id: impl Into<ElementId>,
        entry: &Entry,
        width: f32,
        dismiss_scope: ContinueWatchingDismissScope,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let card_id: ElementId = id.into();
        let dismiss_id = ElementId::Name(SharedString::from(format!("cw-dismiss-{card_id:?}")));
        let details_id = ElementId::Name(SharedString::from(format!("cw-details-{card_id:?}")));
        let group_name = SharedString::from(format!("cw-group-{card_id:?}"));
        let height = width * 0.5625;

        let target = ContinueWatchingTarget {
            kind: entry.meta.kind.clone(),
            id: entry.meta.id.clone(),
            video_id: entry.video_id.clone(),
        };
        let target_click = target.clone();
        let target_ctx = target.clone();
        let target_dismiss = target.clone();
        let target_details = target;

        let (ep_label, ep_title, ep_thumb) =
            continue_watching_episode_info(&entry.meta, &entry.video_id);
        let fallback_icon = if entry.meta.kind == "series"
            || entry.meta.kind == "anime"
            || !entry.meta.videos.is_empty()
            || entry.video_id != entry.meta.id
        {
            icons::TV
        } else {
            icons::TRAILER
        };
        let time_left = remaining_time_label(entry.position, entry.duration);
        let progress = (entry.duration > 0.).then(|| (entry.position / entry.duration) as f32);

        let cw_tip = match (&ep_label, &ep_title) {
            (Some(code), Some(title)) => format!("Resume {} · {code} — {title}", entry.meta.name),
            (Some(code), None) => format!("Resume {} · {code}", entry.meta.name),
            _ => format!("Resume {}", entry.meta.name),
        };

        let mut text_stack = div().w_full().min_w_0().flex().flex_col().gap(sp(1.));
        if let Some(code) = ep_label {
            text_stack = text_stack.child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_size(sp(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_SECONDARY))
                    .child(code),
            );
        }
        text_stack = text_stack.child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_size(sp(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(ca(FG_PRIMARY))
                .child(entry.meta.name.clone()),
        );
        if let Some(title) = ep_title {
            text_stack = text_stack.child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_size(sp(12.))
                    .text_color(ca(FG_SECONDARY))
                    .child(title),
            );
        }

        let mut bottom = div()
            .absolute()
            .left(sp(12.))
            .right(sp(12.))
            .bottom(sp(10.))
            .flex()
            .flex_col()
            .gap(sp(8.))
            .child(text_stack);

        if let Some(progress) = progress {
            let pct = progress.clamp(0.02, 1.0);
            bottom = bottom.child(
                div()
                    .w_full()
                    .h(sp(3.))
                    .rounded_full()
                    .bg(ca(0xffffff3d))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(pct))
                            .rounded_full()
                            .bg(ca(FG_PRIMARY)),
                    ),
            );
        }

        let mut card = div()
            .id(card_id)
            .group(group_name.clone())
            .relative()
            .w_full()
            .min_w_0()
            .h(sp(height))
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .border_2()
            .border_color(ca(TRANSPARENT))
            .cursor_pointer()
            .hover(|s| s.border_color(ca(BORDER_ACTIVE)))
            .child(crate::ui::board::art_cover_rounded_chain_loaded(
                self,
                &[
                    ep_thumb,
                    entry.meta.background.as_ref(),
                    entry.meta.poster.as_ref(),
                ],
                12.,
                Some((fallback_icon, 24.)),
            ))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(sp(12.))
                    .bg(cw_card_scrim()),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.0)
                    .group_hover(group_name.clone(), |s| s.opacity(1.0))
                    .child(
                        div()
                            .size(sp(38.))
                            .rounded_full()
                            .bg(ca(OVERLAY_BADGE))
                            .border_1()
                            .border_color(ca(BORDER_GLASS))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::PLAY, 16., cha(FG_PRIMARY))),
                    ),
            )
            .child(bottom);

        if let Some(label) = time_left {
            card = card.child(
                div()
                    .absolute()
                    .top(sp(10.))
                    .right(sp(10.))
                    .px(sp(8.))
                    .py(sp(3.))
                    .rounded(sp(6.))
                    .bg(ca(0x0b0b0bcc))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(label),
            );
        }

        card = card.child(
            row()
                .gap(sp(6.))
                .absolute()
                .top(sp(10.))
                .left(sp(10.))
                .opacity(0.0)
                .group_hover(group_name, |s| s.opacity(1.0))
                .child(
                    div()
                        .id(dismiss_id)
                        .size(sp(24.))
                        .rounded_full()
                        .bg(ca(OVERLAY_BADGE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c(DANGER)))
                        .child(icons::icon(icons::CLOSE, 12., cha(FG_PRIMARY)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.dismiss_continue_watching(&target_dismiss, dismiss_scope);
                            cx.notify();
                        }))
                        .tip("Dismiss from Continue Watching"),
                )
                .child(
                    div()
                        .id(details_id)
                        .size(sp(24.))
                        .rounded_full()
                        .bg(ca(OVERLAY_BADGE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c(ACCENT)))
                        .child(icons::icon(icons::INFO, 13., cha(FG_PRIMARY)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.open_continue_watching_details(&target_details);
                            cx.notify();
                        }))
                        .tip("Open Details"),
                ),
        );

        card.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                s.open_cw_context_menu(target_ctx.clone(), e.position, dismiss_scope);
                cx.notify();
            }),
        )
        .on_click(cx.listener(move |s, _, _, cx| {
            s.resume_continue_watching(target_click.clone());
            cx.notify();
        }))
        .tip(cw_tip)
    }

    pub fn render_cw_context_menu(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let menu = self.cw_context_menu.as_ref()?;
        let scale = self.ui_scale_factor();
        let vp = window.viewport_size();
        let menu_w = 272.0 * scale;
        let menu_h = 92.0 * scale;
        let margin = 12.0 * scale;
        let max_x = (f32::from(vp.width) - menu_w - margin).max(margin);
        let max_y = (f32::from(vp.height) - menu_h - margin).max(margin);
        let left = f32::from(menu.position.x).clamp(margin, max_x);
        let top = f32::from(menu.position.y).clamp(margin, max_y);

        let target_details = menu.target.clone();
        let target_dismiss = menu.target.clone();
        let dismiss_scope = menu.dismiss_scope;

        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("cw-context-menu")
                        .w(sp(272.))
                        .p(sp(6.))
                        .rounded(sp(10.))
                        .bg(glass_modal_bg())
                        .border_1()
                        .border_color(ca(BORDER_GLASS))
                        .shadow(glass_shadow_lg())
                        .occlude()
                        .flex()
                        .flex_col()
                        .gap(sp(2.))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .id("cw-ctx-details")
                                .h(sp(38.))
                                .px(sp(10.))
                                .rounded(sp(7.))
                                .flex()
                                .items_center()
                                .gap(sp(8.))
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_PRIMARY))
                                .whitespace_nowrap()
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                                .child(icons::icon(icons::INFO, 15., cha(FG_PRIMARY)))
                                .child("Details")
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.open_continue_watching_details(&target_details);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("cw-ctx-remove")
                                .h(sp(38.))
                                .px(sp(10.))
                                .rounded(sp(7.))
                                .flex()
                                .items_center()
                                .gap(sp(8.))
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(DANGER))
                                .whitespace_nowrap()
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(DANGER_SOFT)))
                                .child(icons::icon(icons::CLOSE, 15., ch(DANGER)))
                                .child("Remove from Continue Watching")
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.dismiss_continue_watching(&target_dismiss, dismiss_scope);
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }
}

fn remaining_time_label(position: f64, duration: f64) -> Option<String> {
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let pos = if position.is_finite() {
        position.max(0.0)
    } else {
        0.0
    };
    let rem_secs = (duration - pos).max(0.0);
    if rem_secs <= 0.0 {
        return None;
    }
    let total_mins = ((rem_secs / 60.0).ceil() as u64).max(1);
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours > 0 && mins > 0 {
        Some(format!("{hours}h {mins}m left"))
    } else if hours > 0 {
        Some(format!("{hours}h left"))
    } else {
        Some(format!("{mins}m left"))
    }
}

pub(crate) fn continue_watching_episode_info<'a>(
    meta: &'a Meta,
    video_id: &str,
) -> (Option<String>, Option<String>, Option<&'a String>) {
    if let Some(v) = meta.videos.iter().find(|v| v.id == video_id) {
        let label =
            (v.season > 0 || v.episode > 0).then(|| format!("S{} E{}", v.season, v.episode));
        let title = v.title.trim();
        let ep_title = (!title.is_empty() && title != meta.name.trim()).then(|| title.to_owned());
        return (label, ep_title, v.thumbnail.as_ref());
    }
    if video_id == meta.id {
        return (None, None, None);
    }
    if let Some(rest) = video_id
        .strip_prefix(meta.id.as_str())
        .and_then(|s| s.strip_prefix(':'))
        && let Some((season_s, ep_s)) = rest.split_once(':')
        && let (Ok(season), Ok(ep)) = (season_s.parse::<u32>(), ep_s.parse::<u32>())
    {
        return (Some(format!("S{season} E{ep}")), None, None);
    }
    if meta.kind == "series" {
        let mut parts = video_id.split(':');
        if let (Some(prefix), Some(season_s), Some(ep_s), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
            && !prefix.is_empty()
            && let (Ok(season), Ok(ep)) = (season_s.parse::<u32>(), ep_s.parse::<u32>())
        {
            return (Some(format!("S{season} E{ep}")), None, None);
        }
    }
    (None, None, None)
}

#[cfg(test)]
mod cw_tests {
    use super::{continue_watching_episode_info, remaining_time_label};
    use crate::addon::{Meta, Video};

    #[test]
    fn remaining_time_formats_minutes_and_hours() {
        assert_eq!(remaining_time_label(0.0, 0.0), None);
        assert_eq!(remaining_time_label(100.0, 100.0), None);
        assert_eq!(remaining_time_label(2.0, 8.0).as_deref(), Some("1m left"));
        assert_eq!(
            remaining_time_label(1800.0, 2460.0).as_deref(),
            Some("11m left")
        );
        assert_eq!(
            remaining_time_label(0.0, 3600.0).as_deref(),
            Some("1h left")
        );
        assert_eq!(
            remaining_time_label(600.0, 6240.0).as_deref(),
            Some("1h 34m left")
        );
    }

    #[test]
    fn episode_info_extracts_label_title_and_thumbnail() {
        let meta = Meta {
            id: "tt0460681".into(),
            kind: "series".into(),
            name: "Supernatural".into(),
            videos: vec![Video {
                id: "tt0460681:15:5".into(),
                title: "Proverbs 17:3".into(),
                season: 15,
                episode: 5,
                thumbnail: Some("https://example.test/ep.jpg".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let (label, title, thumb) = continue_watching_episode_info(&meta, "tt0460681:15:5");
        assert_eq!(label.as_deref(), Some("S15 E5"));
        assert_eq!(title.as_deref(), Some("Proverbs 17:3"));
        assert_eq!(
            thumb.map(String::as_str),
            Some("https://example.test/ep.jpg")
        );

        let movie = Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Default::default()
        };
        assert_eq!(
            continue_watching_episode_info(&movie, "tt0133093"),
            (None, None, None)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::HistoryIndex;
    use crate::{
        addon::{Meta, Video},
        store::{Data, Entry},
    };
    use chrono::NaiveDate;
    use std::path::PathBuf;

    fn make_entry(meta: Meta, video_id: &str, watched: bool, position: f64, duration: f64, updated_at: i64) -> Entry {
        Entry {
            meta,
            video_id: video_id.into(),
            position,
            duration,
            watched,
            times_watched: u32::from(watched),
            last_stream: None,
            updated_at,
        }
    }

    fn episode(id: &str, season: u32, ep: u32, released: &str) -> Video {
        Video {
            id: id.into(),
            title: format!("Ep {ep}"),
            season,
            episode: ep,
            released: Some(released.into()),
            ..Default::default()
        }
    }

    #[test]
    fn watched_metas_movies_filter_watched_only_without_saved_meta() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut data = Data::default();

        let done = Meta {
            id: "tt_done".into(),
            kind: "movie".into(),
            name: "Done Movie".into(),
            poster: Some("https://img.example/done.jpg".into()),
            ..Default::default()
        };
        let in_prog = Meta {
            id: "tt_prog".into(),
            kind: "movie".into(),
            name: "In Progress".into(),
            ..Default::default()
        };
        let unwatched = Meta {
            id: "tt_un".into(),
            kind: "movie".into(),
            name: "Unwatched".into(),
            ..Default::default()
        };
        data.history.push(make_entry(done, "tt_done", true, 0.0, 5400.0, 200));
        data.history.push(make_entry(in_prog, "tt_prog", false, 300.0, 5400.0, 300));
        data.history.push(make_entry(unwatched, "tt_un", false, 0.0, 5400.0, 400));

        let idx = HistoryIndex::build_on(&data, today);
        let ids: Vec<String> = idx.watched_metas(&data).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, vec!["tt_done"]);

        data.history.clear();
        let idx = HistoryIndex::build_on(&data, today);
        assert!(idx.watched_metas(&data).is_empty());
    }

    #[test]
    fn watched_metas_series_respects_released_and_in_progress_episodes() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let future_today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let mut data = Data::default();

        let ep1 = episode("tt_s1:1:1", 1, 1, "2026-05-01");
        let ep2 = episode("tt_s1:1:2", 1, 2, "2026-05-15");
        let ep3_future = episode("tt_s1:1:3", 1, 3, "2026-06-10");
        let series_only_in_history = Meta {
            id: "tt_s1".into(),
            kind: "series".into(),
            name: "History Only Series".into(),
            videos: vec![ep1.clone(), ep2.clone(), ep3_future],
            ..Default::default()
        };
        data.history.push(make_entry(
            series_only_in_history.clone(),
            "tt_s1:1:2",
            true,
            0.0,
            1800.0,
            500,
        ));
        data.history.push(make_entry(
            Meta {
                id: "tt_s1".into(),
                kind: "series".into(),
                ..Default::default()
            },
            "tt_s1:1:1",
            true,
            0.0,
            1800.0,
            100,
        ));

        let idx = HistoryIndex::build_on(&data, today);
        let ids: Vec<String> = idx.watched_metas(&data).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, vec!["tt_s1"]);

        let idx_later = HistoryIndex::build_on(&data, future_today);
        assert!(idx_later.watched_metas(&data).is_empty());

        let mut incomplete = Data::default();
        let s2 = Meta {
            id: "tt_s2".into(),
            kind: "series".into(),
            name: "Incomplete".into(),
            videos: vec![
                episode("tt_s2:1:1", 1, 1, "2026-05-01"),
                episode("tt_s2:1:2", 1, 2, "2026-05-10"),
            ],
            ..Default::default()
        };
        incomplete.upsert_saved_meta(s2.clone());
        incomplete
            .history
            .push(make_entry(s2, "tt_s2:1:1", true, 0.0, 1800.0, 100));
        let idx = HistoryIndex::build_on(&incomplete, today);
        assert!(idx.watched_metas(&incomplete).is_empty());

        let mut with_prog = incomplete;
        let s2_ep2 = with_prog.saved_meta("series", "tt_s2").unwrap().clone();
        with_prog
            .history
            .push(make_entry(s2_ep2, "tt_s2:1:2", false, 120.0, 1800.0, 200));
        let idx = HistoryIndex::build_on(&with_prog, today);
        assert!(idx.watched_metas(&with_prog).is_empty());

        let mut done_with_in_prog_future = Data::default();
        let s3 = Meta {
            id: "tt_s3".into(),
            kind: "series".into(),
            name: "Rewatching".into(),
            videos: vec![
                episode("tt_s3:1:1", 1, 1, "2026-05-01"),
                episode("tt_s3:1:2", 1, 2, "2026-06-20"),
            ],
            ..Default::default()
        };
        done_with_in_prog_future
            .history
            .push(make_entry(s3.clone(), "tt_s3:1:1", true, 0.0, 1800.0, 100));
        done_with_in_prog_future
            .history
            .push(make_entry(s3, "tt_s3:1:2", false, 60.0, 1800.0, 150));
        let idx = HistoryIndex::build_on(&done_with_in_prog_future, today);
        assert!(idx.watched_metas(&done_with_in_prog_future).is_empty());
    }

    #[test]
    fn watched_metas_orders_by_updated_at_and_falls_back_to_history_order() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut data = Data::default();

        let m = |id: &str| Meta {
            id: id.into(),
            kind: "movie".into(),
            name: id.into(),
            ..Default::default()
        };
        data.history.push(make_entry(m("tt_old_ts"), "tt_old_ts", true, 0.0, 100.0, 100));
        data.history.push(make_entry(m("tt_new_ts"), "tt_new_ts", true, 0.0, 100.0, 500));
        data.history.push(make_entry(m("tt_legacy_first"), "tt_legacy_first", true, 0.0, 100.0, 0));
        data.history.push(make_entry(m("tt_legacy_second"), "tt_legacy_second", true, 0.0, 100.0, 0));

        let idx = HistoryIndex::build_on(&data, today);
        let ids: Vec<String> = idx.watched_metas(&data).into_iter().map(|m| m.id).collect();
        assert_eq!(
            ids,
            vec!["tt_new_ts", "tt_old_ts", "tt_legacy_first", "tt_legacy_second"]
        );
    }

    #[test]
    fn watched_metas_fills_missing_metadata_and_includes_local_movies() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut data = Data::default();

        data.upsert_saved_meta(Meta {
            id: "tt_saved".into(),
            kind: "movie".into(),
            name: "From Saved".into(),
            poster: Some("https://img.example/saved.jpg".into()),
            ..Default::default()
        });
        data.history.push(make_entry(
            Meta {
                id: "tt_saved".into(),
                kind: "movie".into(),
                name: "".into(),
                poster: None,
                ..Default::default()
            },
            "tt_saved",
            true,
            0.0,
            100.0,
            300,
        ));

        data.history.push(make_entry(
            Meta {
                id: "tt_sibling".into(),
                kind: "movie".into(),
                name: "   ".into(),
                poster: None,
                ..Default::default()
            },
            "tt_sibling",
            true,
            0.0,
            100.0,
            200,
        ));
        data.history.push(make_entry(
            Meta {
                id: "tt_sibling".into(),
                kind: "movie".into(),
                name: "From Sibling".into(),
                poster: Some("https://img.example/sibling.jpg".into()),
                ..Default::default()
            },
            "tt_sibling",
            false,
            0.0,
            0.0,
            100,
        ));

        data.history.push(make_entry(
            Meta {
                id: "file:///tmp/watched.mkv".into(),
                kind: "local".into(),
                name: "watched.mkv".into(),
                local: Some(PathBuf::from("/tmp/watched.mkv")),
                ..Default::default()
            },
            "file:///tmp/watched.mkv",
            true,
            0.0,
            100.0,
            100,
        ));

        let idx = HistoryIndex::build_on(&data, today);
        let metas = idx.watched_metas(&data);
        assert_eq!(metas.len(), 3);
        assert_eq!(metas[0].id, "tt_saved");
        assert_eq!(metas[0].name, "From Saved");
        assert_eq!(metas[0].poster.as_deref(), Some("https://img.example/saved.jpg"));
        assert_eq!(metas[1].id, "tt_sibling");
        assert_eq!(metas[1].name, "From Sibling");
        assert_eq!(metas[1].poster.as_deref(), Some("https://img.example/sibling.jpg"));
        assert_eq!(metas[2].id, "file:///tmp/watched.mkv");
    }
}
