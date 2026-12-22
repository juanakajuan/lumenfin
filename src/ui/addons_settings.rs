use crate::{
    ActiveInput, AddonDetailInfo, AddonsCatalog, CINEMA, Dropdown, Modal, PinSetupMode, Session,
    SettingsSection,
    discord::{self, ClientIdSource, Status as DiscordStatus},
    i18n::{InterfaceLanguage, TextKey, tr},
    profiles::ProfileLockTimeout,
    store::{
        AudioChannels, AudioLeveler, HwdecMode, NEXT_VIDEO_COUNTDOWN_OPTIONS, NavStyle,
        PLAYBACK_SPEED_PRESETS, SUB_BG_COLORS, SUB_OFFSET_MAX, SUB_OFFSET_MIN, SUB_OFFSET_STEP,
        SUB_OUTLINE_COLORS, SUB_SIZE_MAX, SUB_SIZE_MIN, SUB_SIZE_STEP, SUB_TEXT_COLORS,
        TorrentProfile, UI_SCALE_MAX, UI_SCALE_MIN, custom_mpv_config_path,
        display_path_with_tilde, parse_css_hex_rgba,
    },
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

const ADDON_TYPES: [(Option<&str>, &str); 6] = [
    (None, "All"),
    (Some("movie"), "Movie"),
    (Some("series"), "Series"),
    (Some("channel"), "Channel"),
    (Some("tv"), "TV"),
    (Some("other"), "Other"),
];

const LANGUAGES: [(&str, &str); 7] = [
    ("", "Default"),
    ("eng", "English"),
    ("spa", "Spanish"),
    ("fra", "French"),
    ("deu", "German"),
    ("jpn", "Japanese"),
    ("por", "Portuguese"),
];

const SEEK_OPTIONS: [i64; 5] = [5, 10, 15, 20, 30];

const UI_SCALES: [u16; 5] = [75, 100, 125, 150, 175];

struct SettingsSearchItem {
    title: &'static str,
    subtitle: &'static str,
    keywords: &'static str,
    section: SettingsSection,
}

const SETTINGS_SEARCH_INDEX: &[SettingsSearchItem] = &[
    SettingsSearchItem {
        title: "Lumenfin Account & Sync",
        subtitle: "Sign in, sync watch progress, change password, manage sessions, export or delete account",
        keywords: "account login sign in link sync import export unlink password security sessions active devices delete clear history",
        section: SettingsSection::Account,
    },
    SettingsSearchItem {
        title: "Interface Language",
        subtitle: "Display language for menus and labels",
        keywords: "language locale english interface",
        section: SettingsSection::Interface,
    },
    SettingsSearchItem {
        title: "Theme",
        subtitle: "Monochrome dark theme and theme previews",
        keywords: "theme color monochrome blueberry night ocean lime vulcano paper dark",
        section: SettingsSection::Interface,
    },
    SettingsSearchItem {
        title: "UI Scale",
        subtitle: "Interface zoom scale percentage",
        keywords: "scale zoom dpi size 75 100 125 150 175",
        section: SettingsSection::Interface,
    },
    SettingsSearchItem {
        title: "Navigation Style",
        subtitle: "Switch between Minimalistic floating pill bar and Standard side rail",
        keywords: "navigation style minimalistic standard sidebar floating pill bar layout",
        section: SettingsSection::Interface,
    },
    SettingsSearchItem {
        title: "Show Spotlight",
        subtitle: "Toggle featured hero banner on Board",
        keywords: "board spotlight hero banner featured",
        section: SettingsSection::Interface,
    },
    SettingsSearchItem {
        title: "Blur unwatched episode images",
        subtitle: "Hide episode thumbnail spoilers until watched",
        keywords: "blur spoiler unwatched episodes thumbnails",
        section: SettingsSection::Interface,
    },
    SettingsSearchItem {
        title: "Subtitles & Default Language",
        subtitle: "Default subtitle/audio language and subtitle appearance",
        keywords: "subtitles language english spanish french german japanese portuguese size text color bold ass captions",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Secondary Subtitle Language",
        subtitle: "Fallback subtitle language when primary is unavailable",
        keywords: "secondary subtitle language fallback captions",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Vertical Position",
        subtitle: "Distance of subtitles from the bottom edge of the video",
        keywords: "vertical position subtitle offset bottom margin height",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Subtitle Background Color",
        subtitle: "Backdrop box behind subtitle text",
        keywords: "subtitle background color backdrop box opacity",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Subtitle Outline Color",
        subtitle: "Border stroke around subtitle glyphs",
        keywords: "subtitle outline color border stroke",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Audio Tracks",
        subtitle: "Default and secondary audio language",
        keywords: "audio track language sound",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Volume Leveling",
        subtitle: "Balance loud action scenes and quiet dialogue with dynamic compression",
        keywords: "audio volume leveling compression dynamic range night mode dialogue loud quiet",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Seek Time Duration",
        subtitle: "Set arrow-key seek step (5s to 30s)",
        keywords: "seek skip forward backward duration 5s 10s 15s 20s 30s controls",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Default Playback Speed",
        subtitle: "Initial playback rate applied when starting videos",
        keywords: "default playback speed rate 0.5x 0.75x 1x 1.25x 1.5x 1.75x 2x 2.5x fast slow",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Show Clock in Player",
        subtitle: "Display current wall-clock time in player HUD",
        keywords: "clock time hud player overlay",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Debug & Frame-Drop Overlay",
        subtitle: "Show FPS and frame-drop diagnostics by default (press D)",
        keywords: "debug stats fps frame drop overlay diagnostics",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Skip Intro & Recap",
        subtitle: "Highlight intros and recaps on the timeline and show a skip button",
        keywords: "skip intro recap segments opening timeline highlight",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Auto-Play Next Episode",
        subtitle: "Automatically advance to the next episode",
        keywords: "autoplay auto play next episode binge",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Next Video Popup Duration",
        subtitle: "How early the Up Next overlay appears before credits end",
        keywords: "next video popup duration up next countdown overlay autoplay credits",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Use Separate External mpv Window",
        subtitle: "Launch standalone mpv with native GPU video output",
        keywords: "external player mpv window gpu hwdec embedded lumenfin-video",
        section: SettingsSection::Player,
    },
    SettingsSearchItem {
        title: "Audio Channels",
        subtitle: "Choose auto, stereo, 5.1, or 7.1 surround sound output",
        keywords: "device playback audio channels surround sound stereo 5.1 7.1",
        section: SettingsSection::Device,
    },
    SettingsSearchItem {
        title: "Hardware-Accelerated Decoding",
        subtitle: "Select automatic, software, VA-API, or NVDEC video decoding",
        keywords: "device playback hardware-accelerated decoding hwdec vaapi nvdec cpu lumenfin-video",
        section: SettingsSection::Device,
    },
    SettingsSearchItem {
        title: "Pause on Minimize",
        subtitle: "Pause embedded playback automatically when the window is minimized or hidden",
        keywords: "device playback pause minimize hidden window",
        section: SettingsSection::Device,
    },
    SettingsSearchItem {
        title: "Custom MPV Config",
        subtitle: "Load custom mpv.conf parameters on next playback",
        keywords: "device playback custom mpv config mpv.conf include",
        section: SettingsSection::Device,
    },
    SettingsSearchItem {
        title: "Discord Rich Presence",
        subtitle: "Show your current title, episode, and playback progress on Discord",
        keywords: "desktop app discord rich presence rpc status activity watching client application id",
        section: SettingsSection::Device,
    },
    SettingsSearchItem {
        title: "Streaming Server",
        subtitle: "Built-in Rust BitTorrent engine status, cache size, and torrent profile",
        keywords: "streaming server rust engine bittorrent p2p torrent clear cache disk cache caching size profile peers online offline reload",
        section: SettingsSection::Streaming,
    },
    SettingsSearchItem {
        title: "Manage Profiles",
        subtitle: "Create profiles, switch profiles, set PIN lock, lock timeout, clone add-ons",
        keywords: "profiles pin lock timeout clone addons add-ons household switch edit delete",
        section: SettingsSection::ManageProfiles,
    },
    SettingsSearchItem {
        title: "Keyboard Shortcuts",
        subtitle: "General navigation and video player hotkeys",
        keywords: "shortcuts hotkeys keyboard keys space fullscreen seek",
        section: SettingsSection::Shortcuts,
    },
    SettingsSearchItem {
        title: "Help & About Lumenfin",
        subtitle: "Version info, renderer details, diagnostics, and third-party legal notices",
        keywords: "help about version support renderer copy details diagnostics legal terms privacy",
        section: SettingsSection::Help,
    },
];

struct AddonCardData {
    name: String,
    version: Option<String>,
    description: String,
    logo: Option<String>,
    types: Vec<String>,
    resources: Vec<String>,
    manifest_url: String,
    configure_url: Option<String>,
    installed: bool,
    required: bool,
}

fn format_addon_version(version: &str) -> Option<String> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        None
    } else {
        Some(format!("v{trimmed}"))
    }
}

fn format_speed(speed: f64) -> String {
    let rounded = (speed * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 0.005 {
        format!("{}x", rounded.round() as i64)
    } else if ((rounded * 10.0) - (rounded * 10.0).round()).abs() < 0.05 {
        format!("{rounded:.1}x")
    } else {
        format!("{rounded:.2}x")
    }
}

fn format_account_summary(library: usize, history: usize, addons: usize) -> String {
    format!(
        "{library} library {} · {history} history {} · {addons} {}",
        if library == 1 { "title" } else { "titles" },
        if history == 1 { "entry" } else { "entries" },
        if addons == 1 { "add-on" } else { "add-ons" },
    )
}

fn format_type_name(ty: &str) -> String {
    if ty.eq_ignore_ascii_case("tv") {
        return "TV".to_owned();
    }
    let mut chars = ty.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn format_types_list(types: &[String]) -> String {
    if types.is_empty() {
        return "All".to_owned();
    }
    let mut formatted: Vec<String> = Vec::new();
    for ty in types {
        let label = format_type_name(ty);
        if !label.is_empty() && !formatted.contains(&label) {
            formatted.push(label);
        }
    }
    if formatted.is_empty() {
        "All".to_owned()
    } else {
        formatted.join(", ")
    }
}

fn matches_addon_type(types: &[String], selected: Option<&str>) -> bool {
    let Some(target) = selected else {
        return true;
    };
    if types.is_empty() {
        return true;
    }
    if target.eq_ignore_ascii_case("other") {
        types.iter().any(|t| {
            t.eq_ignore_ascii_case("other")
                || !matches!(
                    t.to_ascii_lowercase().as_str(),
                    "movie" | "series" | "channel" | "tv"
                )
        })
    } else {
        types.iter().any(|t| t.eq_ignore_ascii_case(target))
    }
}

fn matches_addon_query(name: &str, description: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    name.to_lowercase().contains(query) || description.to_lowercase().contains(query)
}

fn settings_search_matches(query: &str) -> Vec<&'static SettingsSearchItem> {
    let tokens: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    SETTINGS_SEARCH_INDEX
        .iter()
        .filter(|item| {
            let haystack = format!(
                "{} {} {} {}",
                item.title.to_lowercase(),
                item.subtitle.to_lowercase(),
                item.keywords.to_lowercase(),
                item.section.label().to_lowercase(),
            );
            tokens.iter().all(|token| haystack.contains(token.as_str()))
        })
        .collect()
}

fn language_label(code: &str) -> &'static str {
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or("Default", |(_, label)| *label)
}

fn settings_group(title: &str, rows: Vec<AnyElement>) -> Div {
    let mut card = div()
        .w_full()
        .rounded(sp(16.))
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .overflow_hidden()
        .flex()
        .flex_col();
    for (idx, item) in rows.into_iter().enumerate() {
        card = card.child(
            div()
                .w_full()
                .when(idx > 0, |d| d.border_t_1().border_color(ca(BORDER_SUBTLE)))
                .child(item),
        );
    }
    column()
        .w_full()
        .gap(sp(10.))
        .child(
            div()
                .px(sp(4.))
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .child(title.to_owned()),
        )
        .child(card)
}

fn settings_row_with_dimmed(
    title: &str,
    subtitle: Option<&str>,
    dimmed: bool,
    right: impl IntoElement,
) -> Div {
    let mut left = column().flex_1().min_w(sp(180.)).gap(sp(2.)).child(
        div()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(if dimmed {
                ca(FG_SECONDARY)
            } else {
                ca(FG_PRIMARY)
            })
            .child(title.to_owned()),
    );
    if let Some(sub) = subtitle {
        left = left.child(
            div()
                .text_xs()
                .text_color(if dimmed {
                    ca(FG_MUTED)
                } else {
                    ca(FG_TERTIARY)
                })
                .child(sub.to_owned()),
        );
    }
    div()
        .w_full()
        .min_h(sp(58.))
        .px(sp(18.))
        .py(sp(12.))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(sp(12.))
        .child(left)
        .child(div().flex_shrink_0().max_w_full().child(right))
}

fn settings_row(title: &str, subtitle: Option<&str>, right: impl IntoElement) -> Div {
    settings_row_with_dimmed(title, subtitle, false, right)
}

fn settings_stacked_row(
    title: &str,
    subtitle: Option<&str>,
    dimmed: bool,
    right: Option<AnyElement>,
    body: impl IntoElement,
) -> Div {
    let mut left = column().flex_1().min_w_0().gap(sp(2.)).child(
        div()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(if dimmed {
                ca(FG_SECONDARY)
            } else {
                ca(FG_PRIMARY)
            })
            .child(title.to_owned()),
    );
    if let Some(sub) = subtitle {
        left = left.child(
            div()
                .text_xs()
                .text_color(if dimmed {
                    ca(FG_MUTED)
                } else {
                    ca(FG_TERTIARY)
                })
                .child(sub.to_owned()),
        );
    }
    let mut header = row()
        .w_full()
        .flex_wrap()
        .justify_between()
        .gap(sp(12.))
        .child(left);
    if let Some(right_el) = right {
        header = header.child(div().flex_shrink_0().child(right_el));
    }
    column()
        .w_full()
        .px(sp(18.))
        .py(sp(14.))
        .gap(sp(10.))
        .child(header)
        .child(body)
}

fn settings_option_pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    dimmed: bool,
    cx: &Context<Session>,
    on_click: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(sp(32.))
        .px(sp(12.))
        .rounded_full()
        .bg(if active {
            if dimmed { ca(ACCENT_SOFT) } else { c(ACCENT) }
        } else {
            c(CARD_BG)
        })
        .border_1()
        .border_color(if active {
            if dimmed { ca(ACCENT_BORDER) } else { c(ACCENT) }
        } else {
            ca(BORDER_SUBTLE)
        })
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if dimmed {
            if active {
                ca(FG_SECONDARY)
            } else {
                ca(FG_TERTIARY)
            }
        } else if active {
            ca(FG_PRIMARY)
        } else {
            ca(FG_SECONDARY)
        })
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |s| {
            if active {
                if dimmed {
                    s.bg(ca(ACCENT_SOFT))
                } else {
                    s.bg(c(ACCENT_HOVER)).border_color(c(ACCENT_HOVER))
                }
            } else {
                s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
            }
        })
        .child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            on_click(s, cx);
            cx.notify();
        }))
}

struct EnumPillRow<'a, T: Copy + Eq + 'static> {
    id_prefix: &'static str,
    title: &'a str,
    subtitle: &'a str,
    tip_prefix: &'static str,
    options: &'static [T],
    selected: T,
    label: fn(T) -> &'static str,
    description: fn(T) -> &'static str,
    on_select: fn(&mut Session, T),
}

fn settings_enum_pill_row<T: Copy + Eq + 'static>(
    cfg: EnumPillRow<'_, T>,
    cx: &Context<Session>,
) -> Div {
    let mut pills = div().w_full().flex().flex_wrap().gap(sp(6.));
    for (idx, option) in cfg.options.iter().copied().enumerate() {
        let label = (cfg.label)(option);
        let description = (cfg.description)(option);
        let on_select = cfg.on_select;
        pills = pills.child(
            settings_option_pill(
                (cfg.id_prefix, idx),
                label,
                cfg.selected == option,
                false,
                cx,
                move |s, _| on_select(s, option),
            )
            .tip(format!("{}: {label} — {description}", cfg.tip_prefix)),
        );
    }
    settings_stacked_row(cfg.title, Some(cfg.subtitle), false, None, pills)
}

struct StepperConfig {
    dec_id: ElementId,
    inc_id: ElementId,
    dec_tip: SharedString,
    inc_tip: SharedString,
    value: SharedString,
    at_min: bool,
    at_max: bool,
    on_dec: SessionAction,
    on_inc: SessionAction,
}

fn settings_stepper(cfg: StepperConfig, cx: &Context<Session>) -> Div {
    let StepperConfig {
        dec_id,
        inc_id,
        dec_tip,
        inc_tip,
        value,
        at_min,
        at_max,
        on_dec,
        on_inc,
    } = cfg;
    let mut dec_btn = div()
        .id(dec_id)
        .size(sp(32.))
        .flex_shrink_0()
        .rounded_full()
        .bg(if at_min { ca(SURFACE) } else { c(CARD_BG) })
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(if at_min { ca(FG_MUTED) } else { ca(FG_PRIMARY) })
        .child("−")
        .tip(dec_tip);
    if at_min {
        dec_btn = dec_btn.cursor_default();
    } else {
        dec_btn = dec_btn
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .on_click(cx.listener(move |s, _, _, cx| {
                on_dec(s, cx);
                cx.notify();
            }));
    }

    let mut inc_btn = div()
        .id(inc_id)
        .size(sp(32.))
        .flex_shrink_0()
        .rounded_full()
        .bg(if at_max { ca(SURFACE) } else { c(CARD_BG) })
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(if at_max { ca(FG_MUTED) } else { ca(FG_PRIMARY) })
        .child("+")
        .tip(inc_tip);
    if at_max {
        inc_btn = inc_btn.cursor_default();
    } else {
        inc_btn = inc_btn
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .on_click(cx.listener(move |s, _, _, cx| {
                on_inc(s, cx);
                cx.notify();
            }));
    }

    row()
        .flex_shrink_0()
        .gap(sp(6.))
        .child(dec_btn)
        .child(
            div()
                .h(sp(32.))
                .min_w(sp(56.))
                .px(sp(10.))
                .rounded_full()
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ca(FG_PRIMARY))
                .whitespace_nowrap()
                .child(value),
        )
        .child(inc_btn)
}

fn settings_readout_pill(label: impl Into<SharedString>, accent: bool) -> Div {
    div()
        .px(sp(10.))
        .py(sp(3.))
        .rounded_full()
        .bg(if accent {
            ca(ACCENT_SOFT)
        } else {
            ca(SURFACE_HOVER)
        })
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .whitespace_nowrap()
        .flex_shrink_0()
        .child(label.into())
}

fn disabled_surface_pill(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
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
        .text_color(ca(FG_MUTED))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_default();
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_MUTED)));
    }
    d.child(label.into())
}

fn disabled_tinted_pill(
    id: impl Into<ElementId>,
    icon_bytes: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    bg: impl IntoRgba,
    border: impl IntoRgba,
) -> Stateful<Div> {
    let mut d = div()
        .id(id)
        .h(sp(40.))
        .px(sp(16.))
        .rounded_full()
        .bg(ca(bg))
        .border_1()
        .border_color(ca(border))
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_TERTIARY))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_default();
    if let Some(svg_bytes) = icon_bytes {
        d = d.child(icons::icon(svg_bytes, 16., cha(FG_TERTIARY)));
    }
    d.child(label.into())
}

fn shortcut_row(label: &str, keys: &[&str]) -> AnyElement {
    let mut caps = row().flex_wrap().gap(sp(6.));
    for k in keys {
        caps = caps.child(keycap(*k));
    }
    settings_row(label, None, caps).into_any_element()
}

impl Session {
    pub fn render_addons(&mut self, cx: &Context<Self>) -> Div {
        let catalog = self.screen.addons_catalog;
        let selected_type = self.screen.addons_type.clone();
        let type_label = ADDON_TYPES
            .iter()
            .find(|(val, _)| *val == selected_type.as_deref())
            .map_or("All", |(_, label)| *label);
        let filter_raw = self.screen.addons_filter.clone();
        let filter_query = filter_raw.trim().to_lowercase();
        let search_focused = self.active_input == ActiveInput::AddonsSearch;
        let catalog_open = self.dropdown == Dropdown::AddonsCatalog;
        let type_open = self.dropdown == Dropdown::AddonsType;
        let installing = self.installing;

        let catalog_menu = catalog_open.then(|| {
            let mut panel = dropdown_scroll_panel("addons-catalog-menu", 180.)
                .flex()
                .flex_col()
                .gap(sp(2.));
            for (idx, item) in AddonsCatalog::ALL.into_iter().enumerate() {
                panel = panel.child(dropdown_option(
                    ("addons-cat-opt", idx),
                    item.label(),
                    catalog == item,
                    cx,
                    move |s, _| {
                        s.screen.addons_catalog = item;
                        match item {
                            AddonsCatalog::Installed => {
                                s.generation = s.generation.wrapping_add(1);
                                s.screen.pending = 0;
                            }
                            AddonsCatalog::Official => s.list_addons(false),
                            AddonsCatalog::Community => s.list_addons(true),
                        }
                    },
                ));
            }
            panel
        });

        let type_menu = type_open.then(|| {
            let mut panel = dropdown_scroll_panel("addons-type-menu", 160.)
                .flex()
                .flex_col()
                .gap(sp(2.));
            for (idx, (val, label)) in ADDON_TYPES.into_iter().enumerate() {
                panel = panel.child(dropdown_option(
                    ("addons-type-opt", idx),
                    label,
                    selected_type.as_deref() == val,
                    cx,
                    move |s, _| {
                        s.screen.addons_type = val.map(str::to_owned);
                    },
                ));
            }
            panel
        });

        let catalog_dropdown = div()
            .relative()
            .flex_shrink_0()
            .child(
                dropdown_trigger(
                    "addons-catalog-trigger",
                    catalog.label(),
                    180.,
                    catalog_open,
                    Dropdown::AddonsCatalog,
                    cx,
                )
                .tip("Filter add-ons by catalog source"),
            )
            .when_some(catalog_menu, |d, menu| {
                d.child(deferred(menu).with_priority(1))
            });

        let type_dropdown = div()
            .relative()
            .flex_shrink_0()
            .child(
                dropdown_trigger(
                    "addons-type-trigger",
                    type_label,
                    160.,
                    type_open,
                    Dropdown::AddonsType,
                    cx,
                )
                .tip("Filter add-ons by content type"),
            )
            .when_some(type_menu, |d, menu| {
                d.child(deferred(menu).with_priority(1))
            });

        let search_box = div()
            .id("addons-search-box")
            .flex_1()
            .min_w(sp(160.))
            .max_w(sp(260.))
            .h(sp(42.))
            .px(sp(14.))
            .rounded_full()
            .bg(ca(SURFACE))
            .border_1()
            .border_color(if search_focused {
                ca(BORDER_ACTIVE)
            } else {
                ca(BORDER_SUBTLE)
            })
            .flex()
            .items_center()
            .gap(sp(8.))
            .cursor_text()
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.active_input = ActiveInput::AddonsSearch;
                s.dropdown = Dropdown::None;
                cx.notify();
            }))
            .tip("Search add-ons by name or description")
            .child(icons::icon(icons::SEARCH, 16., cha(FG_SECONDARY)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(if filter_raw.is_empty() {
                        ca(FG_TERTIARY)
                    } else {
                        ca(FG_PRIMARY)
                    })
                    .child(if filter_raw.is_empty() {
                        if search_focused {
                            "│".to_owned()
                        } else {
                            "Search add-ons…".to_owned()
                        }
                    } else if search_focused {
                        format!("{filter_raw}│")
                    } else {
                        filter_raw.clone()
                    }),
            )
            .when(!filter_raw.is_empty(), |d| {
                d.child(
                    div()
                        .id("addons-search-clear")
                        .size(sp(22.))
                        .flex_shrink_0()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::CLOSE, 13., cha(FG_SECONDARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.screen.addons_filter.clear();
                            s.active_input = ActiveInput::None;
                            cx.notify();
                        }))
                        .tip("Clear add-on search"),
                )
            });

        let top_bar = div()
            .w_full()
            .py(sp(14.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(sp(12.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(sp(12.))
                    .child(catalog_dropdown)
                    .child(type_dropdown),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(sp(316.))
                    .max_w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(sp(12.))
                    .child(
                        action_pill_btn(
                            "addons-add-btn",
                            Some(icons::ADD),
                            "Add Add-on",
                            cx,
                            |s, _| {
                                s.addon_url_input.clear();
                                s.open_modal(Modal::AddAddon);
                            },
                        )
                        .h(sp(42.))
                        .tip("Install an add-on from a manifest URL"),
                    )
                    .child(search_box),
            );

        let is_loading = catalog != AddonsCatalog::Installed && self.screen.pending > 0;
        let cards: Vec<AddonCardData> = if catalog == AddonsCatalog::Installed {
            self.data
                .addons
                .iter()
                .filter_map(|addon| {
                    let mut types = addon.types.clone();
                    if types.is_empty() {
                        for c in &addon.catalogs {
                            if !types.contains(&c.kind) {
                                types.push(c.kind.clone());
                            }
                        }
                        for r in &addon.resources {
                            for t in &r.types {
                                if !types.contains(t) {
                                    types.push(t.clone());
                                }
                            }
                        }
                    }
                    let description = addon.description.clone().unwrap_or_default();
                    if !matches_addon_type(&types, selected_type.as_deref())
                        || !matches_addon_query(&addon.name, &description, &filter_query)
                    {
                        return None;
                    }
                    let configure_url = if addon.configurable {
                        addon.url.join("configure").ok().map(|u| u.to_string())
                    } else {
                        None
                    };
                    let mut resources: Vec<String> = Vec::new();
                    for r in &addon.resources {
                        if !resources.contains(&r.name) {
                            resources.push(r.name.clone());
                        }
                    }
                    Some(AddonCardData {
                        name: addon.name.clone(),
                        version: addon.version.clone(),
                        description,
                        logo: addon.logo.clone(),
                        types,
                        resources,
                        manifest_url: addon.url.to_string(),
                        configure_url,
                        installed: true,
                        required: false,
                    })
                })
                .collect()
        } else {
            let installed_urls: std::collections::HashSet<&url::Url> =
                self.data.addons.iter().map(|a| &a.url).collect();
            self.screen
                .listings
                .iter()
                .filter_map(|listing| {
                    if !matches_addon_type(&listing.types, selected_type.as_deref())
                        || !matches_addon_query(&listing.name, &listing.description, &filter_query)
                    {
                        return None;
                    }
                    let installed = installed_urls.contains(&listing.manifest);
                    Some(AddonCardData {
                        name: listing.name.clone(),
                        version: listing.version.clone(),
                        description: listing.description.clone(),
                        logo: listing.logo.clone(),
                        types: listing.types.clone(),
                        resources: vec![],
                        manifest_url: listing.manifest.to_string(),
                        configure_url: listing.configure.as_ref().map(ToString::to_string),
                        installed,
                        required: listing.required,
                    })
                })
                .collect()
        };

        let mut list_inner = div().w_full().pb(sp(32.)).flex().flex_col().gap(sp(14.));

        if is_loading {
            for idx in 0..5usize {
                list_inner = list_inner.child(
                    div()
                        .id(("addon-skeleton", idx))
                        .w_full()
                        .p(sp(20.))
                        .rounded(sp(14.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .gap(sp(20.))
                        .child(
                            div()
                                .size(sp(88.))
                                .flex_shrink_0()
                                .rounded(sp(12.))
                                .overflow_hidden()
                                .bg(c(CARD_BG)),
                        )
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap(sp(10.))
                                .child(
                                    div()
                                        .w(sp(220.))
                                        .max_w_full()
                                        .h(sp(20.))
                                        .rounded(sp(6.))
                                        .bg(ca(SURFACE_HOVER)),
                                )
                                .child(
                                    div()
                                        .w(sp(120.))
                                        .h(sp(12.))
                                        .rounded(sp(4.))
                                        .bg(ca(SURFACE_HOVER)),
                                )
                                .child(
                                    div()
                                        .w(sp(420.))
                                        .max_w_full()
                                        .h(sp(14.))
                                        .rounded(sp(4.))
                                        .bg(ca(SURFACE_HOVER)),
                                ),
                        )
                        .child(
                            column()
                                .w(sp(216.))
                                .flex_shrink_0()
                                .items_end()
                                .gap(sp(8.))
                                .child(
                                    div()
                                        .w(sp(168.))
                                        .h(sp(40.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER)),
                                )
                                .child(div().w(sp(120.)).h(sp(30.)).rounded_full().bg(ca(SURFACE))),
                        ),
                );
            }
        } else if cards.is_empty() {
            let has_filters = !filter_query.is_empty() || selected_type.is_some();
            let empty_title = if has_filters {
                "No add-ons match your current filters."
            } else if catalog == AddonsCatalog::Installed {
                "No add-ons installed yet."
            } else {
                "No add-ons loaded from this catalog."
            };
            let mut empty_card = column()
                .w_full()
                .py(sp(56.))
                .px(sp(24.))
                .rounded(sp(14.))
                .bg(ca(SURFACE))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .items_center()
                .justify_center()
                .gap(sp(12.))
                .child(icons::icon(icons::ADDONS_OUTLINE, 40., cha(FG_TERTIARY)))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child(empty_title),
                );
            let mut empty_actions = row().flex_wrap().justify_center().gap(sp(10.));
            let mut has_actions = false;
            if has_filters {
                has_actions = true;
                empty_actions = empty_actions.child(
                    surface_pill_btn(
                        "addons-clear-filters",
                        Some(icons::CLOSE),
                        "Clear Filters",
                        cx,
                        |s, _| {
                            s.screen.addons_filter.clear();
                            s.screen.addons_type = None;
                            s.active_input = ActiveInput::None;
                        },
                    )
                    .tip("Reset add-on search and type filter"),
                );
            }
            if catalog != AddonsCatalog::Installed
                && (!has_filters || self.screen.listings.is_empty())
            {
                has_actions = true;
                let is_community = catalog == AddonsCatalog::Community;
                empty_actions = empty_actions.child(
                    surface_pill_btn(
                        "addons-reload-catalog",
                        Some(icons::REFRESH),
                        "Reload Catalog",
                        cx,
                        move |s, _| s.list_addons(is_community),
                    )
                    .tip("Reload add-on directory from server"),
                );
            }
            if has_actions {
                empty_card = empty_card.child(empty_actions);
            }
            list_inner = list_inner.child(empty_card);
        } else {
            for (idx, card) in cards.into_iter().enumerate() {
                let detail_info = AddonDetailInfo {
                    name: card.name.clone(),
                    version: card.version.clone(),
                    description: card.description.clone(),
                    logo: card.logo.clone(),
                    types: card.types.clone(),
                    resources: card.resources.clone(),
                    manifest_url: card.manifest_url.clone(),
                    configure_url: card.configure_url.clone(),
                    installed: card.installed,
                    required: card.required,
                };
                let logo_inner = if let Some(url) = card.logo.as_ref() {
                    self.request_art(url);
                    if let Some(image) = self.loaded_art(url).cloned() {
                        div().size_full().rounded(sp(12.)).overflow_hidden().child(
                            img(image)
                                .size_full()
                                .rounded(sp(12.))
                                .object_fit(ObjectFit::Contain),
                        )
                    } else {
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::ADDONS, 36., cha(FG_SECONDARY)))
                    }
                } else {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icons::ADDONS, 36., cha(FG_SECONDARY)))
                };
                let logo_node = div()
                    .size(sp(88.))
                    .flex_shrink_0()
                    .rounded(sp(12.))
                    .bg(c(CARD_BG))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(logo_inner);

                let types_str = format_types_list(&card.types);
                let desc_text = if card.description.is_empty() {
                    "No description provided.".to_owned()
                } else {
                    card.description.clone()
                };
                let version_label = card.version.as_deref().and_then(format_addon_version);

                let center_info = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(sp(6.))
                    .child(
                        row()
                            .w_full()
                            .min_w_0()
                            .gap(sp(10.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(card.name.clone()),
                            )
                            .when_some(version_label, |d, v| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .text_xs()
                                        .text_color(ca(FG_TERTIARY))
                                        .child(v),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(ca(FG_TERTIARY))
                            .child(types_str),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_sm()
                            .text_color(ca(FG_SECONDARY))
                            .line_clamp(2)
                            .child(desc_text),
                    );

                let is_core = card.manifest_url == CINEMA;
                let mut top_actions = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(sp(8.));
                if card.installed {
                    if let Some(cfg_url) = card.configure_url.clone() {
                        top_actions = top_actions.child(
                            circle_icon_btn(
                                ("addon-cfg", idx),
                                CircleIconButton {
                                    diameter: 40.,
                                    icon: icons::SETTINGS_OUTLINE,
                                    icon_size: 16.,
                                    active: false,
                                    tooltip: format!("Configure {} in browser", card.name).into(),
                                },
                                cx,
                                move |_, cx| cx.open_url(&cfg_url),
                            )
                            .flex_shrink_0(),
                        );
                    }
                    let refresh_url = card.manifest_url.clone();
                    let refresh_btn = if installing {
                        div()
                            .id(("addon-refresh", idx))
                            .size(sp(40.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(ca(SURFACE))
                            .border_1()
                            .border_color(ca(BORDER_SUBTLE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_default()
                            .child(icons::icon(icons::REFRESH, 16., cha(FG_MUTED)))
                            .tip("Installing another add-on…")
                    } else {
                        circle_icon_btn(
                            ("addon-refresh", idx),
                            CircleIconButton {
                                diameter: 40.,
                                icon: icons::REFRESH,
                                icon_size: 16.,
                                active: false,
                                tooltip: format!("Refresh {} manifest", card.name).into(),
                            },
                            cx,
                            move |s, _| s.install(refresh_url.clone(), false),
                        )
                        .flex_shrink_0()
                    };
                    top_actions = top_actions.child(refresh_btn);
                    if is_core {
                        top_actions = top_actions.child(
                            div()
                                .w(sp(120.))
                                .h(sp(40.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(status_badge(
                                    "Core",
                                    ACCENT_SOFT,
                                    ACCENT_BORDER,
                                    ch(ACCENT),
                                )),
                        );
                    } else {
                        let remove_url = card.manifest_url.clone();
                        top_actions = top_actions.child(
                            danger_pill_btn(
                                ("addon-uninstall", idx),
                                None,
                                "Uninstall",
                                cx,
                                move |s, _| s.uninstall_addon(&remove_url),
                            )
                            .w(sp(120.))
                            .tip(format!("Uninstall {}", card.name)),
                        );
                    }
                } else {
                    if let Some(cfg_url) = card.configure_url.clone() {
                        if card.required {
                            top_actions = top_actions.child(
                                accent_pill_btn(
                                    ("addon-cfg-req", idx),
                                    Some(icons::SETTINGS_OUTLINE),
                                    "Configure",
                                    cx,
                                    move |_, cx| cx.open_url(&cfg_url),
                                )
                                .h(sp(40.))
                                .w_full()
                                .tip(format!(
                                    "Configure {} in browser before installing",
                                    card.name
                                )),
                            );
                        } else {
                            top_actions = top_actions.child(
                                circle_icon_btn(
                                    ("addon-dir-cfg", idx),
                                    CircleIconButton {
                                        diameter: 40.,
                                        icon: icons::SETTINGS_OUTLINE,
                                        icon_size: 16.,
                                        active: false,
                                        tooltip: format!("Configure {} in browser", card.name)
                                            .into(),
                                    },
                                    cx,
                                    move |_, cx| cx.open_url(&cfg_url),
                                )
                                .flex_shrink_0(),
                            );
                        }
                    }
                    if !card.required {
                        let install_url = card.manifest_url.clone();
                        let install_btn = if installing {
                            disabled_tinted_pill(
                                ("addon-install", idx),
                                None,
                                "Install",
                                ACTION_SOFT,
                                ACTION_BORDER,
                            )
                            .w(sp(120.))
                            .tip("Installing another add-on…")
                        } else {
                            action_pill_btn(
                                ("addon-install", idx),
                                None,
                                "Install",
                                cx,
                                move |s, _| s.install(install_url.clone(), false),
                            )
                            .h(sp(40.))
                            .w(sp(120.))
                            .tip(format!("Install {}", card.name))
                        };
                        top_actions = top_actions.child(install_btn);
                    }
                }

                let share_title = card.name.clone();
                let share_url = card.manifest_url.clone();
                let share_btn = div()
                    .id(("addon-share", idx))
                    .h(sp(32.))
                    .px(sp(12.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(sp(6.))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_SECONDARY))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                    .child(icons::icon(icons::SHARE, 14., cha(FG_SECONDARY)))
                    .child("Share Add-on")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.open_modal(Modal::Share {
                            title: share_title.clone(),
                            url: share_url.clone(),
                        });
                        cx.notify();
                    }))
                    .tip(format!("Share {} manifest link", card.name));

                let right_actions = div()
                    .id(("addon-actions", idx))
                    .w(sp(216.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(sp(8.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(top_actions)
                    .child(share_btn);

                list_inner = list_inner.child(
                    div()
                        .id(("addon-card", idx))
                        .w_full()
                        .p(sp(20.))
                        .rounded(sp(14.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .gap(sp(20.))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.open_modal(Modal::AddonDetails(detail_info.clone()));
                            cx.notify();
                        }))
                        .tip(format!("View details for {}", card.name))
                        .child(logo_node)
                        .child(center_info)
                        .child(right_actions),
                );
            }
        }

        let list = div()
            .id(("addons-list", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(list_inner);

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .px(sp(28.))
            .child(top_bar)
            .child(list)
    }

    pub fn render_settings(&mut self, cx: &Context<Self>) -> Div {
        let section = self.screen.settings_section;
        let search_raw = self.screen.settings_search.clone();
        let search_trimmed = search_raw.trim().to_owned();
        let search_focused = self.active_input == ActiveInput::SettingsSearch;
        let is_linked = self.data.account.is_some();
        let sync_email = self.data.sync_account.as_ref().map(|a| a.email.clone());
        let active_profile = self.data.active_profile();
        let sidebar_account_title = active_profile.name.clone();
        let sidebar_account_color = active_profile.avatar_color;
        let sidebar_account_has_pin = active_profile.has_pin();
        let sidebar_account_sub = if let Some(email) = sync_email {
            email
        } else if is_linked {
            "Stremio linked".to_owned()
        } else {
            "Local profile · Sign in".to_owned()
        };

        let account_selected = section == SettingsSection::Account && search_trimmed.is_empty();
        let account_row = div()
            .id("settings-account-row")
            .w_full()
            .min_h(sp(60.))
            .px(sp(12.))
            .py(sp(10.))
            .rounded_full()
            .bg(if account_selected {
                ca(SURFACE_HOVER)
            } else {
                ca(TRANSPARENT)
            })
            .flex()
            .items_center()
            .gap(sp(12.))
            .cursor_pointer()
            .hover(move |s| {
                if account_selected {
                    s.bg(ca(SURFACE_HOVER))
                } else {
                    s.bg(ca(SURFACE))
                }
            })
            .child(profile_avatar_circle(
                sidebar_account_color,
                38.,
                18.,
                sidebar_account_has_pin,
                true,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(sidebar_account_title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(ca(FG_TERTIARY))
                            .child(sidebar_account_sub),
                    ),
            )
            .child(icons::icon(icons::CHEVRON_FORWARD, 16., cha(FG_TERTIARY)))
            .on_click(cx.listener(|s, _, _, cx| {
                s.screen.settings_section = SettingsSection::Account;
                s.screen.settings_search.clear();
                s.active_input = ActiveInput::None;
                cx.notify();
            }))
            .tip(if self.data.sync_account.is_some() {
                "Manage your Lumenfin account"
            } else {
                "Sign in or create a Lumenfin account"
            });

        let search_field = div()
            .id("settings-search-box")
            .w_full()
            .h(sp(42.))
            .px(sp(14.))
            .my(sp(6.))
            .rounded_full()
            .bg(ca(SURFACE))
            .border_1()
            .border_color(if search_focused {
                ca(BORDER_ACTIVE)
            } else {
                ca(BORDER_SUBTLE)
            })
            .flex()
            .items_center()
            .gap(sp(8.))
            .cursor_text()
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.active_input = ActiveInput::SettingsSearch;
                s.dropdown = Dropdown::None;
                cx.notify();
            }))
            .tip("Search all settings")
            .child(icons::icon(icons::SEARCH, 16., cha(FG_SECONDARY)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(if search_raw.is_empty() {
                        ca(FG_TERTIARY)
                    } else {
                        ca(FG_PRIMARY)
                    })
                    .child(if search_raw.is_empty() {
                        if search_focused {
                            "│".to_owned()
                        } else {
                            "Search settings…".to_owned()
                        }
                    } else if search_focused {
                        format!("{search_raw}│")
                    } else {
                        search_raw.clone()
                    }),
            )
            .when(!search_raw.is_empty(), |d| {
                d.child(
                    div()
                        .id("settings-search-clear")
                        .size(sp(22.))
                        .flex_shrink_0()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                        .child(icons::icon(icons::CLOSE, 13., cha(FG_SECONDARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.screen.settings_search.clear();
                            s.active_input = ActiveInput::None;
                            cx.notify();
                        }))
                        .tip("Clear settings search"),
                )
            });

        type NavGroup<'a> = (&'a str, &'a [(SettingsSection, &'a [u8])]);
        let nav_groups: [NavGroup<'_>; 4] = [
            (
                "PREFERENCES",
                &[
                    (SettingsSection::Interface, icons::GRID),
                    (SettingsSection::Player, icons::TRAILER),
                ],
            ),
            (
                "THIS DEVICE",
                &[
                    (SettingsSection::Device, icons::TV),
                    (SettingsSection::Streaming, icons::SERVER),
                ],
            ),
            (
                "ACCOUNT",
                &[(SettingsSection::ManageProfiles, icons::PERSON)],
            ),
            (
                "HELP",
                &[
                    (SettingsSection::Shortcuts, icons::KEYBOARD),
                    (SettingsSection::Help, icons::HELP),
                ],
            ),
        ];

        let mut sidebar_inner = div()
            .w_full()
            .pr(sp(8.))
            .pb(sp(32.))
            .flex()
            .flex_col()
            .gap(sp(6.))
            .child(account_row)
            .child(search_field);

        for (group_title, items) in nav_groups {
            sidebar_inner = sidebar_inner.child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_TERTIARY))
                    .mt(sp(12.))
                    .mb(sp(4.))
                    .px(sp(12.))
                    .child(group_title),
            );
            for (target, icon_bytes) in items {
                let target = *target;
                let selected = section == target && search_trimmed.is_empty();
                sidebar_inner = sidebar_inner.child(
                    div()
                        .id(("settings-nav", target as usize))
                        .w_full()
                        .h(sp(42.))
                        .px(sp(14.))
                        .rounded_full()
                        .bg(if selected {
                            ca(SURFACE_HOVER)
                        } else {
                            ca(TRANSPARENT)
                        })
                        .flex()
                        .items_center()
                        .gap(sp(12.))
                        .text_sm()
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if selected {
                            ca(FG_PRIMARY)
                        } else {
                            ca(FG_SECONDARY)
                        })
                        .cursor_pointer()
                        .hover(move |s| {
                            if selected {
                                s.bg(ca(SURFACE_HOVER))
                            } else {
                                s.bg(ca(SURFACE)).text_color(ca(FG_PRIMARY))
                            }
                        })
                        .child(icons::icon(
                            icon_bytes,
                            18.,
                            if selected {
                                cha(FG_PRIMARY)
                            } else {
                                cha(FG_SECONDARY)
                            },
                        ))
                        .child(div().flex_1().min_w_0().truncate().child(target.label()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.screen.settings_section = target;
                            s.screen.settings_search.clear();
                            s.active_input = ActiveInput::None;
                            cx.notify();
                        }))
                        .tip(format!("Open {} settings", target.label())),
                );
            }
        }

        let sidebar = div()
            .id("settings-sidebar")
            .w(sp(268.))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .child(sidebar_inner);

        let content = if !search_trimmed.is_empty() {
            self.render_settings_search(&search_trimmed, cx)
        } else {
            match section {
                SettingsSection::Interface => self.render_settings_interface(cx),
                SettingsSection::Player => self.render_settings_player(cx),
                SettingsSection::Device => self.render_settings_device(cx),
                SettingsSection::Streaming => self.render_settings_streaming(cx),
                SettingsSection::ManageProfiles => self.render_settings_profiles(cx),
                SettingsSection::Account => self.render_settings_account(cx),
                SettingsSection::Shortcuts => self.render_settings_shortcuts(),
                SettingsSection::Help => self.render_settings_help(cx),
            }
        };

        let pane_id = if !search_trimmed.is_empty() {
            usize::MAX
        } else {
            section as usize
        };

        let pane = div()
            .id(("settings-pane", pane_id))
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .pr(sp(16.))
            .child(
                div()
                    .w_full()
                    .max_w(sp(740.))
                    .pb(sp(48.))
                    .flex()
                    .flex_col()
                    .gap(sp(22.))
                    .child(content),
            );

        div()
            .flex()
            .size_full()
            .px(sp(24.))
            .gap(sp(28.))
            .child(sidebar)
            .child(pane)
    }

    fn render_settings_search(&self, query: &str, cx: &Context<Self>) -> Div {
        let matches = settings_search_matches(query);

        let header = row()
            .w_full()
            .flex_wrap()
            .justify_between()
            .gap(sp(12.))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(4.))
                    .child(
                        heading(format!("Search: \"{query}\""))
                            .w_full()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(caption(format!(
                        "{} matching setting{}",
                        matches.len(),
                        if matches.len() == 1 { "" } else { "s" }
                    ))),
            )
            .child(
                surface_pill_btn(
                    "settings-search-reset",
                    Some(icons::CLOSE),
                    "Clear Search",
                    cx,
                    |s, _| {
                        s.screen.settings_search.clear();
                        s.active_input = ActiveInput::None;
                    },
                )
                .tip("Clear search and return to settings"),
            );

        if matches.is_empty() {
            return column().w_full().gap(sp(18.)).child(header).child(
                column()
                    .w_full()
                    .py(sp(48.))
                    .px(sp(24.))
                    .rounded(sp(16.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .items_center()
                    .gap(sp(8.))
                    .child(icons::icon(icons::SEARCH, 28., cha(FG_TERTIARY)))
                    .child(caption(format!("No settings match \"{query}\"."))),
            );
        }

        let rows: Vec<AnyElement> = matches
            .into_iter()
            .enumerate()
            .map(|(idx, item)| {
                let target = item.section;
                div()
                    .id(("settings-search-hit", idx))
                    .w_full()
                    .min_h(sp(62.))
                    .px(sp(18.))
                    .py(sp(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(14.))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(2.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(item.title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(ca(FG_TERTIARY))
                                    .child(item.subtitle),
                            ),
                    )
                    .child(
                        row()
                            .flex_shrink_0()
                            .gap(sp(10.))
                            .child(
                                div()
                                    .px(sp(10.))
                                    .py(sp(4.))
                                    .rounded_full()
                                    .bg(ca(SURFACE_HOVER))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ca(FG_SECONDARY))
                                    .whitespace_nowrap()
                                    .flex_shrink_0()
                                    .child(target.label()),
                            )
                            .child(icons::icon(icons::CHEVRON_FORWARD, 16., cha(FG_TERTIARY))),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.screen.settings_section = target;
                        s.screen.settings_search.clear();
                        s.active_input = ActiveInput::None;
                        cx.notify();
                    }))
                    .tip(format!("Jump to {} → {}", target.label(), item.title))
                    .into_any_element()
            })
            .collect();

        column()
            .w_full()
            .gap(sp(18.))
            .child(header)
            .child(settings_group("Results", rows))
    }

    fn render_settings_interface(&self, cx: &Context<Self>) -> Div {
        let current_theme = ThemeId::from_id(&self.data.theme_id);
        let mut theme_pills = div().w_full().flex().flex_wrap().gap(sp(8.));
        for (idx, theme) in ThemeId::ALL.into_iter().enumerate() {
            let active = theme == current_theme;
            theme_pills = theme_pills.child(
                div()
                    .id(("set-theme", idx))
                    .h(sp(32.))
                    .px(sp(12.))
                    .rounded_full()
                    .bg(if active {
                        ca(SURFACE_HOVER)
                    } else {
                        ca(SURFACE)
                    })
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                    .flex()
                    .items_center()
                    .gap(sp(8.))
                    .text_xs()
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
                    .whitespace_nowrap()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                    .child(
                        div()
                            .size(sp(12.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(c(theme.swatch()))
                            .border_1()
                            .border_color(if active {
                                ca(BORDER_MEDIUM)
                            } else {
                                ca(BORDER_SUBTLE)
                            }),
                    )
                    .child(theme.label())
                    .when(active, |d| {
                        d.child(icons::icon(icons::CHECK, 12., ch(ACTION)))
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.set_theme(theme);
                        cx.notify();
                    }))
                    .tip(format!("Switch theme to {}", theme.label())),
            );
        }

        let theme_block = settings_stacked_row(
            tr(TextKey::SettingsTheme),
            Some(tr(TextKey::SettingsThemeSubtitle)),
            false,
            None,
            theme_pills,
        );

        let current_lang = self.data.interface_language;
        let mut lang_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, lang) in InterfaceLanguage::ALL.into_iter().enumerate() {
            lang_pills = lang_pills.child(
                settings_option_pill(
                    ("set-interface-lang", idx),
                    lang.label(),
                    current_lang == lang,
                    false,
                    cx,
                    move |s, _| s.set_interface_language(lang),
                )
                .tip(format!("Set interface language to {}", lang.label())),
            );
        }

        let lang_block = settings_stacked_row(
            tr(TextKey::SettingsInterfaceLanguage),
            Some(tr(TextKey::SettingsInterfaceLanguageSubtitle)),
            false,
            None,
            lang_pills,
        );

        let current_scale = self.data.ui_scale;
        let mut scale_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, scale_pct) in UI_SCALES.into_iter().enumerate() {
            scale_pills = scale_pills.child(
                settings_option_pill(
                    ("set-ui-scale", idx),
                    format!("{scale_pct}%"),
                    current_scale == scale_pct,
                    false,
                    cx,
                    move |s, _| s.set_ui_scale(scale_pct),
                )
                .tip(format!("Set UI scale to {scale_pct}%")),
            );
        }

        let scale_stepper = settings_stepper(
            StepperConfig {
                dec_id: "set-ui-scale-dec".into(),
                inc_id: "set-ui-scale-inc".into(),
                dec_tip: "Decrease UI scale (Ctrl+-)".into(),
                inc_tip: "Increase UI scale (Ctrl++)".into(),
                value: format!("{current_scale}%").into(),
                at_min: current_scale <= UI_SCALE_MIN,
                at_max: current_scale >= UI_SCALE_MAX,
                on_dec: Box::new(|s, _| s.zoom_out()),
                on_inc: Box::new(|s, _| s.zoom_in()),
            },
            cx,
        );

        let scale_block = settings_stacked_row(
            tr(TextKey::SettingsUiScale),
            Some("Adjust interface zoom (Ctrl++ / Ctrl+- / Ctrl+0). Saved across restarts."),
            false,
            Some(scale_stepper.into_any_element()),
            scale_pills,
        );

        let lang_display_group = settings_group(
            tr(TextKey::SettingsLanguageAndDisplay),
            vec![
                lang_block.into_any_element(),
                theme_block.into_any_element(),
                scale_block.into_any_element(),
            ],
        );

        let is_minimal = self.data.nav_style == NavStyle::Minimalistic;
        let nav_card = |id: &'static str,
                        title: &'static str,
                        subtitle: &'static str,
                        selected: bool,
                        style: NavStyle,
                        preview: Div| {
            div()
                .id(id)
                .flex_1()
                .min_w(sp(220.))
                .max_w_full()
                .p(sp(14.))
                .rounded(sp(14.))
                .bg(if selected {
                    ca(SURFACE_HOVER)
                } else {
                    c(CARD_BG)
                })
                .border_2()
                .border_color(if selected {
                    c(ACCENT)
                } else {
                    ca(BORDER_SUBTLE)
                })
                .flex()
                .flex_col()
                .gap(sp(12.))
                .cursor_pointer()
                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                .child(preview)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .gap(sp(10.))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap(sp(2.))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(ca(FG_PRIMARY))
                                        .child(title),
                                )
                                .child(muted(subtitle)),
                        )
                        .child(
                            div()
                                .size(sp(20.))
                                .flex_shrink_0()
                                .rounded_full()
                                .border_2()
                                .border_color(if selected {
                                    c(ACCENT)
                                } else {
                                    ca(BORDER_MEDIUM)
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(selected, |d| {
                                    d.child(div().size(sp(10.)).rounded_full().bg(c(ACCENT)))
                                }),
                        ),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.data.nav_style = style;
                    s.save();
                    cx.notify();
                }))
                .tip(format!("Use {title} navigation ({subtitle})"))
        };

        let minimal_preview = div()
            .w_full()
            .h(sp(88.))
            .p(sp(10.))
            .rounded(sp(10.))
            .bg(c(BG_PRIMARY))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(sp(10.))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().size(sp(14.)).rounded_full().bg(ca(SURFACE_STRONG)))
                    .child(
                        div()
                            .w(sp(84.))
                            .h(sp(14.))
                            .rounded_full()
                            .bg(ca(SURFACE_STRONG))
                            .p(sp(2.))
                            .flex()
                            .items_center()
                            .child(div().w(sp(22.)).h_full().rounded_full().bg(c(ACCENT))),
                    )
                    .child(div().size(sp(14.)).rounded_full().bg(ca(SURFACE_STRONG))),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .rounded(sp(6.))
                    .bg(ca(SURFACE))
                    .flex()
                    .gap(sp(6.))
                    .p(sp(6.))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .rounded(sp(4.))
                            .bg(ca(SURFACE_HOVER)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .rounded(sp(4.))
                            .bg(ca(SURFACE_HOVER)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .rounded(sp(4.))
                            .bg(ca(SURFACE_HOVER)),
                    ),
            );

        let standard_preview = div()
            .w_full()
            .h(sp(88.))
            .p(sp(10.))
            .rounded(sp(10.))
            .bg(c(BG_PRIMARY))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .gap(sp(8.))
            .child(
                div()
                    .w(sp(20.))
                    .h_full()
                    .rounded(sp(6.))
                    .bg(ca(SURFACE_STRONG))
                    .py(sp(6.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(5.))
                    .child(div().size(sp(8.)).rounded_full().bg(c(ACCENT)))
                    .child(div().size(sp(7.)).rounded_full().bg(ca(SURFACE_HOVER)))
                    .child(div().size(sp(7.)).rounded_full().bg(ca(SURFACE_HOVER))),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(sp(8.))
                    .child(
                        div()
                            .w_full()
                            .h(sp(14.))
                            .rounded(sp(4.))
                            .bg(ca(SURFACE_STRONG)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .w_full()
                            .rounded(sp(6.))
                            .bg(ca(SURFACE))
                            .flex()
                            .gap(sp(6.))
                            .p(sp(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .h_full()
                                    .rounded(sp(4.))
                                    .bg(ca(SURFACE_HOVER)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h_full()
                                    .rounded(sp(4.))
                                    .bg(ca(SURFACE_HOVER)),
                            ),
                    ),
            );

        let nav_style_group = settings_group(
            "Navigation Style",
            vec![
                div()
                    .w_full()
                    .p(sp(16.))
                    .flex()
                    .flex_wrap()
                    .gap(sp(14.))
                    .child(nav_card(
                        "nav-style-minimal",
                        "Minimalistic",
                        "Floating pill bar",
                        is_minimal,
                        NavStyle::Minimalistic,
                        minimal_preview,
                    ))
                    .child(nav_card(
                        "nav-style-standard",
                        "Standard",
                        "Top bar + Left icon rail",
                        !is_minimal,
                        NavStyle::Standard,
                        standard_preview,
                    ))
                    .into_any_element(),
            ],
        );

        let board_group = settings_group(
            "Board",
            vec![
                settings_row(
                    "Show Spotlight",
                    Some("Display the featured hero banner at the top of Board"),
                    toggle_switch(
                        "set-show-spotlight",
                        self.data.show_spotlight,
                        cx,
                        |s, _| {
                            s.data.show_spotlight = !s.data.show_spotlight;
                            s.save();
                        },
                    )
                    .tip(if self.data.show_spotlight {
                        "Hide featured hero banner on Board"
                    } else {
                        "Show featured hero banner on Board"
                    }),
                )
                .into_any_element(),
            ],
        );

        let behavior_group = settings_group(
            "Behavior",
            vec![
                settings_row(
                    "Blur unwatched episode images",
                    Some("Blur episode thumbnails on Details until marked watched"),
                    toggle_switch(
                        "set-blur-unwatched",
                        self.data.blur_unwatched,
                        cx,
                        |s, _| {
                            s.data.blur_unwatched = !s.data.blur_unwatched;
                            s.save();
                        },
                    )
                    .tip(if self.data.blur_unwatched {
                        "Disable unwatched episode thumbnail blur"
                    } else {
                        "Enable unwatched episode thumbnail blur"
                    }),
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(
                column()
                    .gap(sp(4.))
                    .child(heading("Interface"))
                    .child(caption(
                        "Customize appearance, navigation layout, and board behavior.",
                    )),
            )
            .child(lang_display_group)
            .child(nav_style_group)
            .child(board_group)
            .child(behavior_group)
    }

    fn render_settings_player(&self, cx: &Context<Self>) -> Div {
        let current_lang = self.data.language.clone();
        let current_lang_label = language_label(&current_lang);
        let prefs = self.data.player_prefs.sanitized();

        let secondary_sub_label = if prefs.secondary_sub_language.is_empty() {
            "None"
        } else {
            language_label(&prefs.secondary_sub_language)
        };
        let secondary_audio_label = if prefs.secondary_audio_language.is_empty() {
            "None"
        } else {
            language_label(&prefs.secondary_audio_language)
        };

        let preview_text_rgba = parse_css_hex_rgba(&prefs.sub_color).unwrap_or(0xFFFFFFFF);
        let preview_bg_rgba = parse_css_hex_rgba(&prefs.sub_bg_color).unwrap_or(0x000000B3);
        let preview_outline_rgba =
            parse_css_hex_rgba(&prefs.sub_outline_color).unwrap_or(0x000000FF);
        let has_outline = (preview_outline_rgba & 0xFF) > 0;
        let preview_font_px = (15.0 * f32::from(prefs.sub_size_pct) / 100.0).clamp(8.0, 28.0);
        let preview_bottom_pad = 10.0 + f32::from(prefs.sub_offset_pct) * 1.3;

        let subs_preview = div().w_full().p(sp(16.)).child(
            div()
                .relative()
                .w_full()
                .min_h(sp(184.))
                .rounded(sp(12.))
                .bg(c(BG_PRIMARY))
                .border_1()
                .border_color(ca(BORDER_SUBTLE))
                .overflow_hidden()
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .pt(sp(44.))
                .pb(sp(preview_bottom_pad))
                .child(
                    div()
                        .absolute()
                        .top(sp(12.))
                        .left(sp(14.))
                        .px(sp(10.))
                        .py(sp(4.))
                        .rounded_full()
                        .bg(ca(SURFACE))
                        .text_xs()
                        .text_color(ca(FG_TERTIARY))
                        .whitespace_nowrap()
                        .child(format!("Subtitles Preview · {current_lang_label}")),
                )
                .child(
                    div()
                        .absolute()
                        .top(sp(12.))
                        .right(sp(14.))
                        .px(sp(10.))
                        .py(sp(4.))
                        .rounded_full()
                        .bg(ca(SURFACE))
                        .text_xs()
                        .text_color(ca(FG_TERTIARY))
                        .whitespace_nowrap()
                        .child(format!(
                            "{}% · +{}%{}",
                            prefs.sub_size_pct,
                            prefs.sub_offset_pct,
                            if prefs.sub_bold { " · Bold" } else { "" }
                        )),
                )
                .child(
                    div()
                        .max_w(relative(0.92))
                        .px(sp(14.))
                        .py(sp(6.))
                        .rounded(sp(6.))
                        .bg(ca(preview_bg_rgba))
                        .when(has_outline, |d| {
                            d.border_1().border_color(ca(preview_outline_rgba))
                        })
                        .text_center()
                        .text_size(sp(preview_font_px))
                        .font_weight(if prefs.sub_bold {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(ca(preview_text_rgba))
                        .child("The quick brown fox jumps over the lazy dog."),
                ),
        );

        let mut lang_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, (code, label)) in LANGUAGES.into_iter().enumerate() {
            lang_pills = lang_pills.child(
                settings_option_pill(
                    ("set-lang", idx),
                    label,
                    current_lang == code,
                    false,
                    cx,
                    move |s, _| {
                        s.data.language = code.to_owned();
                        s.save();
                    },
                )
                .tip(format!("Set default subtitle & audio language to {label}")),
            );
        }

        let default_lang_row = settings_stacked_row(
            "Default Language",
            Some("Preferred subtitle and audio track language"),
            false,
            Some(settings_readout_pill(current_lang_label, true).into_any_element()),
            lang_pills,
        );

        let mut sec_sub_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, (code, label)) in LANGUAGES.into_iter().enumerate() {
            let display = if code.is_empty() { "None" } else { label };
            let tip = if code.is_empty() {
                "Disable secondary subtitle language".to_owned()
            } else {
                format!("Set secondary subtitle language to {display}")
            };
            sec_sub_pills = sec_sub_pills.child(
                settings_option_pill(
                    ("set-sec-sub-lang", idx),
                    display,
                    prefs.secondary_sub_language == code,
                    false,
                    cx,
                    move |s, _| s.set_secondary_sub_language(code),
                )
                .tip(tip),
            );
        }

        let secondary_sub_row = settings_stacked_row(
            "Secondary Language",
            Some("Fallback subtitle language when primary is unavailable"),
            false,
            Some(settings_readout_pill(secondary_sub_label, false).into_any_element()),
            sec_sub_pills,
        );

        let current_size = prefs.sub_size_pct;
        let size_presets: [u16; 4] = [75, 100, 125, 150];
        let mut size_preset_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, pct) in size_presets.into_iter().enumerate() {
            size_preset_pills = size_preset_pills.child(
                settings_option_pill(
                    ("set-sub-size-preset", idx),
                    format!("{pct}%"),
                    current_size == pct,
                    false,
                    cx,
                    move |s, _| s.set_sub_size_pct(pct),
                )
                .tip(format!("Set subtitle size to {pct}%")),
            );
        }
        let size_stepper = settings_stepper(
            StepperConfig {
                dec_id: "set-sub-size-dec".into(),
                inc_id: "set-sub-size-inc".into(),
                dec_tip: "Decrease subtitle size".into(),
                inc_tip: "Increase subtitle size".into(),
                value: format!("{current_size}%").into(),
                at_min: current_size <= SUB_SIZE_MIN,
                at_max: current_size >= SUB_SIZE_MAX,
                on_dec: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .sub_size_pct
                        .saturating_sub(SUB_SIZE_STEP)
                        .max(SUB_SIZE_MIN);
                    s.set_sub_size_pct(next);
                }),
                on_inc: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .sub_size_pct
                        .saturating_add(SUB_SIZE_STEP)
                        .min(SUB_SIZE_MAX);
                    s.set_sub_size_pct(next);
                }),
            },
            cx,
        );

        let sub_size_row = settings_stacked_row(
            "Subtitle Size",
            Some("Scale captions from 50% to 200% (live in player)"),
            false,
            Some(size_stepper.into_any_element()),
            size_preset_pills,
        );

        let current_offset = prefs.sub_offset_pct;
        let offset_stepper = settings_stepper(
            StepperConfig {
                dec_id: "set-sub-offset-dec".into(),
                inc_id: "set-sub-offset-inc".into(),
                dec_tip: "Move subtitles lower".into(),
                inc_tip: "Move subtitles higher".into(),
                value: format!("{current_offset}%").into(),
                at_min: current_offset == SUB_OFFSET_MIN,
                at_max: current_offset >= SUB_OFFSET_MAX,
                on_dec: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .sub_offset_pct
                        .saturating_sub(SUB_OFFSET_STEP);
                    s.set_sub_offset_pct(next);
                }),
                on_inc: Box::new(|s, _| {
                    let next = s
                        .data
                        .player_prefs
                        .sub_offset_pct
                        .saturating_add(SUB_OFFSET_STEP)
                        .min(SUB_OFFSET_MAX);
                    s.set_sub_offset_pct(next);
                }),
            },
            cx,
        );

        let build_swatches = |id_prefix: &'static str,
                              kind: &'static str,
                              presets: &[(&'static str, &'static str)],
                              selected: &str,
                              apply: fn(&mut Session, &str)| {
            let mut swatches = div().w_full().flex().flex_wrap().gap(sp(8.));
            for (idx, &(hex, label)) in presets.iter().enumerate() {
                let active = selected.eq_ignore_ascii_case(hex);
                let fill = parse_css_hex_rgba(hex).unwrap_or(0x00000000);
                let transparent = (fill & 0xFF) == 0;
                swatches = swatches.child(
                    div()
                        .id((id_prefix, idx))
                        .h(sp(32.))
                        .px(sp(10.))
                        .rounded_full()
                        .bg(if active {
                            ca(SURFACE_HOVER)
                        } else {
                            c(CARD_BG)
                        })
                        .border_1()
                        .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                        .flex()
                        .items_center()
                        .gap(sp(6.))
                        .text_xs()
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
                        .whitespace_nowrap()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
                        .child(
                            div()
                                .size(sp(14.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(if transparent {
                                    ca(TRANSPARENT)
                                } else {
                                    ca(fill)
                                })
                                .border_1()
                                .border_color(if transparent {
                                    ca(FG_TERTIARY)
                                } else {
                                    ca(BORDER_MEDIUM)
                                }),
                        )
                        .child(label)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            apply(s, hex);
                            cx.notify();
                        }))
                        .tip(format!("{kind}: {label}")),
                );
            }
            swatches
        };

        let text_color_row = settings_stacked_row(
            "Text Color",
            Some("Foreground color for rendered captions"),
            false,
            None,
            build_swatches(
                "set-sub-color",
                "Subtitle text color",
                &SUB_TEXT_COLORS,
                &prefs.sub_color,
                Session::set_sub_color,
            ),
        );

        let bg_color_row = settings_stacked_row(
            "Background Color",
            Some("Backdrop box behind subtitle text"),
            false,
            None,
            build_swatches(
                "set-sub-bg",
                "Subtitle background",
                &SUB_BG_COLORS,
                &prefs.sub_bg_color,
                Session::set_sub_bg_color,
            ),
        );

        let outline_color_row = settings_stacked_row(
            "Outline Color",
            Some("Border stroke around subtitle glyphs"),
            false,
            None,
            build_swatches(
                "set-sub-outline",
                "Subtitle outline",
                &SUB_OUTLINE_COLORS,
                &prefs.sub_outline_color,
                Session::set_sub_outline_color,
            ),
        );

        let subtitles_group = settings_group(
            "Subtitles",
            vec![
                subs_preview.into_any_element(),
                default_lang_row.into_any_element(),
                secondary_sub_row.into_any_element(),
                sub_size_row.into_any_element(),
                settings_row(
                    "Vertical Position",
                    Some("Distance from the bottom edge of the video (0%–30%)"),
                    offset_stepper,
                )
                .into_any_element(),
                text_color_row.into_any_element(),
                bg_color_row.into_any_element(),
                outline_color_row.into_any_element(),
                settings_row(
                    "Bold",
                    Some("Render subtitle captions in bold weight"),
                    toggle_switch("set-sub-bold", prefs.sub_bold, cx, |s, _| {
                        let next = !s.data.player_prefs.sub_bold;
                        s.set_sub_bold(next);
                    })
                    .tip(if prefs.sub_bold {
                        "Disable bold subtitles"
                    } else {
                        "Enable bold subtitles"
                    }),
                )
                .into_any_element(),
                settings_row(
                    "ASS Subtitles Styling",
                    Some("Preserve embedded Advanced SubStation Alpha styling"),
                    toggle_switch("set-ass-styling", prefs.ass_styling, cx, |s, _| {
                        let next = !s.data.player_prefs.ass_styling;
                        s.set_ass_styling(next);
                    })
                    .tip(if prefs.ass_styling {
                        "Disable embedded ASS subtitle styling"
                    } else {
                        "Enable embedded ASS subtitle styling"
                    }),
                )
                .into_any_element(),
            ],
        );

        let mut sec_audio_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, (code, label)) in LANGUAGES.into_iter().enumerate() {
            let display = if code.is_empty() { "None" } else { label };
            let tip = if code.is_empty() {
                "Disable secondary audio language".to_owned()
            } else {
                format!("Set secondary audio language to {display}")
            };
            sec_audio_pills = sec_audio_pills.child(
                settings_option_pill(
                    ("set-sec-audio-lang", idx),
                    display,
                    prefs.secondary_audio_language == code,
                    false,
                    cx,
                    move |s, _| s.set_secondary_audio_language(code),
                )
                .tip(tip),
            );
        }

        let secondary_audio_row = settings_stacked_row(
            "Secondary Audio Track",
            Some("Fallback audio language when default is unavailable"),
            false,
            Some(settings_readout_pill(secondary_audio_label, false).into_any_element()),
            sec_audio_pills,
        );

        let leveler_subtitle = format!(
            "Balance loud scenes and quiet dialogue · {}",
            prefs.audio_leveler.description()
        );
        let leveler_row = settings_enum_pill_row(
            EnumPillRow {
                id_prefix: "set-audio-leveler",
                title: "Volume Leveling",
                subtitle: &leveler_subtitle,
                tip_prefix: "Volume leveling",
                options: &AudioLeveler::ALL,
                selected: prefs.audio_leveler,
                label: AudioLeveler::label,
                description: AudioLeveler::description,
                on_select: Session::set_audio_leveler,
            },
            cx,
        );

        let audio_group = settings_group(
            "Audio",
            vec![
                settings_row(
                    "Default Audio Language",
                    Some("Synced with Default Language above"),
                    settings_readout_pill(current_lang_label, false),
                )
                .into_any_element(),
                secondary_audio_row.into_any_element(),
                leveler_row.into_any_element(),
            ],
        );

        let mut seek_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, secs) in SEEK_OPTIONS.into_iter().enumerate() {
            seek_pills = seek_pills.child(
                settings_option_pill(
                    ("set-seek", idx),
                    format!("{secs}s"),
                    self.data.seek_seconds == secs,
                    false,
                    cx,
                    move |s, _| {
                        s.data.seek_seconds = secs;
                        s.save();
                    },
                )
                .tip(format!("Set seek step to {secs} seconds")),
            );
        }
        let seek_row = settings_stacked_row(
            "Seek Time Duration",
            Some("Seconds jumped when pressing Left/Right arrows or skip buttons"),
            false,
            None,
            seek_pills,
        );

        let mut speed_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, &val) in PLAYBACK_SPEED_PRESETS.iter().enumerate() {
            let active = (prefs.playback_speed - val).abs() < 0.01;
            let label = format_speed(val);
            speed_pills = speed_pills.child(
                settings_option_pill(
                    ("set-speed", idx),
                    label.clone(),
                    active,
                    false,
                    cx,
                    move |s, _| s.set_playback_speed(val),
                )
                .tip(format!("Set default playback speed to {label}")),
            );
        }
        let speed_row = settings_stacked_row(
            "Default Playback Speed",
            Some("Initial playback rate applied when starting videos"),
            false,
            Some(
                settings_readout_pill(format_speed(prefs.playback_speed), true).into_any_element(),
            ),
            speed_pills,
        );

        let controls_group = settings_group(
            "Controls",
            vec![
                seek_row.into_any_element(),
                speed_row.into_any_element(),
                settings_row(
                    "Show Clock in Player",
                    Some("Display the current time in the player overlay"),
                    toggle_switch(
                        "set-player-clock",
                        self.data.show_player_clock,
                        cx,
                        |s, _| {
                            s.data.show_player_clock = !s.data.show_player_clock;
                            s.save();
                        },
                    )
                    .tip(if self.data.show_player_clock {
                        "Hide clock in player overlay"
                    } else {
                        "Show clock in player overlay"
                    }),
                )
                .into_any_element(),
                settings_row(
                    "Show Debug & Frame-Drop Overlay by Default",
                    Some("Press D anytime during playback"),
                    toggle_switch(
                        "set-player-stats",
                        self.data.show_player_stats,
                        cx,
                        |s, _| {
                            s.data.show_player_stats = !s.data.show_player_stats;
                            let show = s.data.show_player_stats;
                            s.set_player_stats_open(show);
                            s.save();
                        },
                    )
                    .tip(if self.data.show_player_stats {
                        "Disable debug overlay by default"
                    } else {
                        "Enable debug overlay by default"
                    }),
                )
                .into_any_element(),
                settings_row(
                    "Skip Intro & Recap",
                    Some("Highlight intros and recaps on the timeline and show a skip button"),
                    toggle_switch(
                        "set-skip-segments",
                        self.data.skip_segments_enabled,
                        cx,
                        |s, _| {
                            let next = !s.data.skip_segments_enabled;
                            s.set_skip_segments_enabled(next);
                        },
                    )
                    .tip(if self.data.skip_segments_enabled {
                        "Disable Skip Intro & Recap highlights and button"
                    } else {
                        "Enable Skip Intro & Recap highlights and button"
                    }),
                )
                .into_any_element(),
            ],
        );

        let autoplay_disabled = !self.data.autoplay;
        let mut countdown_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, secs) in NEXT_VIDEO_COUNTDOWN_OPTIONS.into_iter().enumerate() {
            let label: SharedString = if secs == 0 {
                "Off".into()
            } else {
                format!("{secs}s").into()
            };
            let tip = if secs == 0 {
                "Disable Up Next countdown popup".to_owned()
            } else {
                format!("Show Up Next popup {secs}s before episode ends")
            };
            countdown_pills = countdown_pills.child(
                settings_option_pill(
                    ("set-next-countdown", idx),
                    label,
                    prefs.next_video_countdown_secs == secs,
                    autoplay_disabled,
                    cx,
                    move |s, _| s.set_next_video_countdown_secs(secs),
                )
                .tip(tip),
            );
        }
        let countdown_subtitle = if autoplay_disabled {
            "Requires Auto-Play Next Episode — pre-configure how early Up Next appears"
        } else {
            "How early the Up Next overlay appears before credits end"
        };
        let countdown_badge = autoplay_disabled.then(|| {
            status_badge("Auto-Play off", SURFACE, BORDER_SUBTLE, cha(FG_TERTIARY))
                .into_any_element()
        });
        let countdown_row = settings_stacked_row(
            "Next Video Popup Duration",
            Some(countdown_subtitle),
            autoplay_disabled,
            countdown_badge,
            countdown_pills,
        );

        let autoplay_group = settings_group(
            "Auto-Play",
            vec![
                settings_row(
                    "Auto-Play Next Episode",
                    Some("Automatically start the next episode when the current one finishes"),
                    toggle_switch("set-autoplay", self.data.autoplay, cx, |s, _| {
                        s.data.autoplay = !s.data.autoplay;
                        s.save();
                    })
                    .tip(if self.data.autoplay {
                        "Disable auto-play next episode"
                    } else {
                        "Enable auto-play next episode"
                    }),
                )
                .into_any_element(),
                countdown_row.into_any_element(),
            ],
        );

        let advanced_group = settings_group(
            "Advanced",
            vec![
                settings_row(
                    "Use Separate External mpv Window",
                    Some(
                        "Launch standalone mpv with native GPU video output instead of embedded lumenfin-video over shared memory; stop playback before switching",
                    ),
                    toggle_switch(
                        "set-external-player",
                        self.data.external_player,
                        cx,
                        |s, _| {
                            if s.playing.is_none() {
                                s.data.external_player = !s.data.external_player;
                                s.save();
                            } else {
                                s.show_toast("Stop current playback before switching player mode.");
                            }
                        },
                    )
                    .tip(if self.data.external_player {
                        "Switch to embedded video player"
                    } else {
                        "Switch to separate external mpv window"
                    }),
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(column().gap(sp(4.)).child(heading("Player")).child(caption(
                "Configure subtitles, audio tracks, seek behavior, and playback mode.",
            )))
            .child(subtitles_group)
            .child(audio_group)
            .child(controls_group)
            .child(autoplay_group)
            .child(advanced_group)
    }

    fn render_settings_device(&self, cx: &Context<Self>) -> Div {
        let prefs = self.data.player_prefs.sanitized();
        let config_display = custom_mpv_config_path().map(|p| display_path_with_tilde(&p));
        let custom_config_note = match (prefs.custom_mpv_config, config_display.as_deref()) {
            (true, Some(display)) => {
                format!("Custom mpv.conf ({display}) is enabled for both modes.")
            }
            (true, None) => {
                "Custom mpv.conf is enabled, but the config directory is unavailable on this system."
                    .to_owned()
            }
            (false, _) => "Custom mpv.conf is disabled.".to_owned(),
        };
        let hw_note_text = format!(
            "Embedded playback uses zero-copy Wayland EGL GPU video with hwdec={} (or lumenfin-video shared memory with hwdec={} fallback). External mpv mode (Player → Use Separate External mpv Window) launches standalone mpv with hwdec={}. {custom_config_note}",
            prefs.hwdec_mode.mpv_external_value(),
            prefs.hwdec_mode.mpv_embedded_value(),
            prefs.hwdec_mode.mpv_external_value(),
        );
        let hw_note = row()
            .w_full()
            .flex_wrap()
            .p(sp(14.))
            .gap(sp(12.))
            .rounded(sp(12.))
            .bg(ca(ACCENT_SOFT))
            .border_1()
            .border_color(ca(ACCENT_BORDER))
            .child(icons::icon(icons::TV, 18., ch(ACCENT)))
            .child(
                div()
                    .flex_1()
                    .min_w(sp(200.))
                    .text_xs()
                    .text_color(ca(FG_PRIMARY))
                    .child(hw_note_text),
            )
            .child(
                surface_pill_btn("device-open-player", None, "Player Settings", cx, |s, _| {
                    s.screen.settings_section = SettingsSection::Player;
                    s.active_input = ActiveInput::None;
                })
                .tip("Open Player settings"),
            );

        let audio_channels_subtitle =
            format!("{} · Applies live", prefs.audio_channels.description());
        let audio_channels_row = settings_enum_pill_row(
            EnumPillRow {
                id_prefix: "set-audio-channels",
                title: "Audio Channels",
                subtitle: &audio_channels_subtitle,
                tip_prefix: "Audio channels",
                options: &AudioChannels::ALL,
                selected: prefs.audio_channels,
                label: AudioChannels::label,
                description: AudioChannels::description,
                on_select: Session::set_audio_channels,
            },
            cx,
        );

        let hwdec_subtitle = format!(
            "{} (embedded: {}, external: {}) · Applies on next playback",
            prefs.hwdec_mode.description(),
            prefs.hwdec_mode.mpv_embedded_value(),
            prefs.hwdec_mode.mpv_external_value(),
        );
        let hwdec_row = settings_enum_pill_row(
            EnumPillRow {
                id_prefix: "set-hwdec-mode",
                title: "Hardware-Accelerated Decoding",
                subtitle: &hwdec_subtitle,
                tip_prefix: "Hardware decoding",
                options: &HwdecMode::ALL,
                selected: prefs.hwdec_mode,
                label: HwdecMode::label,
                description: HwdecMode::description,
                on_select: Session::set_hwdec_mode,
            },
            cx,
        );

        let (custom_mpv_subtitle, custom_mpv_unavailable, open_config_btn) = match config_display
            .as_deref()
        {
            Some(display) => (
                format!("Load {display} on next playback; core playback options stay protected"),
                false,
                surface_pill_btn(
                    "open-custom-mpv-config",
                    None,
                    "Open Config",
                    cx,
                    |s, cx| s.open_custom_mpv_config(cx),
                )
                .tip("Create if needed and open mpv.conf")
                .into_any_element(),
            ),
            None => (
                "Config directory unavailable on this system".to_owned(),
                true,
                disabled_surface_pill("open-custom-mpv-config", None, "Open Config")
                    .tip("Config directory unavailable on this system")
                    .into_any_element(),
            ),
        };

        let playback_group = settings_group(
            "Playback",
            vec![
                audio_channels_row.into_any_element(),
                hwdec_row.into_any_element(),
                settings_row(
                    "Pause on Minimize",
                    Some("Pause embedded playback automatically when the window is minimized or hidden"),
                    toggle_switch(
                        "set-pause-on-minimize",
                        prefs.pause_on_minimize,
                        cx,
                        |s, _| {
                            let next = !s.data.player_prefs.pause_on_minimize;
                            s.set_pause_on_minimize(next);
                        },
                    )
                    .tip(if prefs.pause_on_minimize {
                        "Disable automatic pause on minimize"
                    } else {
                        "Pause embedded playback when minimized"
                    }),
                )
                .into_any_element(),
                settings_row_with_dimmed(
                    "Custom MPV Config",
                    Some(&custom_mpv_subtitle),
                    custom_mpv_unavailable,
                    row()
                        .gap(sp(10.))
                        .child(open_config_btn)
                        .child(
                            toggle_switch(
                                "set-custom-mpv-config",
                                prefs.custom_mpv_config,
                                cx,
                                |s, _| {
                                    let next = !s.data.player_prefs.custom_mpv_config;
                                    s.set_custom_mpv_config(next);
                                },
                            )
                            .tip(if prefs.custom_mpv_config {
                                "Disable loading custom mpv.conf"
                            } else {
                                "Enable loading custom mpv.conf"
                            }),
                        ),
                )
                .into_any_element(),
            ],
        );

        let discord_id_source = discord::current_client_id_source(&self.data.discord_client_id);
        let discord_env_override = matches!(
            discord_id_source,
            ClientIdSource::EnvOverride(_) | ClientIdSource::InvalidEnvOverride
        );
        let discord_status_pill =
            (self.data.discord_rich_presence || discord_env_override).then(|| {
                match &self.discord_status {
                    DiscordStatus::Connected => {
                        status_badge("Connected", ACTION_SOFT, ACTION_BORDER, ch(ACTION))
                    }
                    DiscordStatus::WaitingForDiscord => status_badge(
                        "Waiting for Discord",
                        ACCENT_SOFT,
                        ACCENT_BORDER,
                        ch(ACCENT),
                    ),
                    DiscordStatus::NeedsClientId => {
                        status_badge("App ID required", WARNING_SOFT, WARNING_BORDER, ch(WARNING))
                    }
                    DiscordStatus::InvalidClientId => {
                        status_badge("Invalid App ID", DANGER_SOFT, DANGER_BORDER, ch(DANGER))
                    }
                    DiscordStatus::Error(_) => {
                        status_badge("Connection error", DANGER_SOFT, DANGER_BORDER, ch(DANGER))
                    }
                    DiscordStatus::Disabled => match discord_id_source {
                        ClientIdSource::InvalidEnvOverride => {
                            status_badge("Invalid env ID", DANGER_SOFT, DANGER_BORDER, ch(DANGER))
                        }
                        _ => status_badge("Off", SURFACE_HOVER, BORDER_SUBTLE, cha(FG_SECONDARY)),
                    },
                }
            });
        let discord_row_subtitle = match &self.discord_status {
            DiscordStatus::Error(err) => format!("Discord IPC error: {err}"),
            _ => "Show your current title, episode, and playback progress on Discord".to_owned(),
        };

        let discord_id_focused = self.active_input == ActiveInput::DiscordClientId;
        let discord_id_display = if self.discord_client_id_input.is_empty() {
            if discord_id_focused {
                "│".to_owned()
            } else {
                "e.g. 1234567890123456789".to_owned()
            }
        } else if discord_id_focused {
            format!("{}│", self.discord_client_id_input)
        } else {
            self.discord_client_id_input.clone()
        };
        let discord_id_subtitle = match discord_id_source {
            ClientIdSource::EnvOverride(_) => {
                "Using LUMENFIN_DISCORD_CLIENT_ID from the environment; saved value applies when unset"
            }
            ClientIdSource::InvalidEnvOverride => {
                "LUMENFIN_DISCORD_CLIENT_ID is invalid; fix or unset it to use a saved Application ID"
            }
            _ => {
                "Paste your Discord Application ID from discord.com/developers/applications (or set LUMENFIN_DISCORD_CLIENT_ID)"
            }
        };
        let discord_env_badge = discord_env_override.then(|| {
            status_badge("Env override", ACCENT_SOFT, ACCENT_BORDER, ch(ACCENT)).into_any_element()
        });
        let show_discord_clear =
            !self.discord_client_id_input.is_empty() || !self.data.discord_client_id.is_empty();
        let discord_id_controls = row()
            .w_full()
            .flex_wrap()
            .gap(sp(10.))
            .child(
                div()
                    .id("set-discord-client-id")
                    .flex_1()
                    .min_w(sp(220.))
                    .h(sp(40.))
                    .px(sp(14.))
                    .rounded(sp(10.))
                    .bg(ca(SURFACE_HOVER))
                    .border_1()
                    .border_color(if discord_id_focused {
                        c(ACCENT)
                    } else {
                        ca(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .cursor_text()
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.active_input = ActiveInput::DiscordClientId;
                        s.dropdown = Dropdown::None;
                        cx.notify();
                    }))
                    .tip("Click to enter your Discord Application ID")
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(if self.discord_client_id_input.is_empty() {
                                ca(FG_TERTIARY)
                            } else {
                                ca(FG_PRIMARY)
                            })
                            .child(discord_id_display),
                    ),
            )
            .child(
                accent_pill_btn("save-discord-client-id", None, "Save", cx, |s, _| {
                    s.save_discord_client_id();
                })
                .h(sp(40.))
                .tip("Save Discord Application ID"),
            )
            .when(show_discord_clear, |d| {
                d.child(
                    surface_pill_btn(
                        "clear-discord-client-id",
                        Some(icons::CLOSE),
                        "Clear",
                        cx,
                        |s, _| s.clear_discord_client_id(),
                    )
                    .h(sp(40.))
                    .tip("Clear saved Discord Application ID"),
                )
            });
        let desktop_group = settings_group(
            "Desktop App",
            vec![
                settings_row(
                    "Discord Rich Presence",
                    Some(&discord_row_subtitle),
                    row().gap(sp(10.)).children(discord_status_pill).child(
                        toggle_switch(
                            "set-discord-rich-presence",
                            self.data.discord_rich_presence,
                            cx,
                            |s, _| s.toggle_discord_rich_presence(),
                        )
                        .tip(if self.data.discord_rich_presence {
                            "Disable Discord Rich Presence"
                        } else {
                            "Enable Discord Rich Presence"
                        }),
                    ),
                )
                .into_any_element(),
                settings_stacked_row(
                    "Discord Application ID",
                    Some(discord_id_subtitle),
                    false,
                    discord_env_badge,
                    discord_id_controls,
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(
                column()
                    .gap(sp(4.))
                    .child(heading("Playback & App"))
                    .child(caption(
                        "Device-specific playback capabilities and desktop app behavior.",
                    )),
            )
            .child(hw_note)
            .child(playback_group)
            .child(desktop_group)
    }

    fn render_settings_streaming(&self, cx: &Context<Self>) -> Div {
        let eng = &self.engine_stats;
        let (dot_color, status_text, status_color) = match self.server_online {
            Some(true) => (c(ACTION), "Online (Built-in Rust)", c(ACTION)),
            Some(false) => (c(DANGER), "Offline", c(DANGER)),
            None => (ca(FG_TERTIARY), "Starting…", ca(FG_SECONDARY)),
        };

        let status_pill = row()
            .px(sp(12.))
            .py(sp(5.))
            .rounded_full()
            .bg(c(CARD_BG))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .gap(sp(8.))
            .whitespace_nowrap()
            .flex_shrink_0()
            .child(
                div()
                    .size(sp(8.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(dot_color),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(status_color)
                    .child(status_text),
            );

        let endpoint_label = if !eng.endpoint.is_empty() {
            eng.endpoint.clone()
        } else if self.server_online == Some(false) {
            "Local HTTP range server failed to start".to_owned()
        } else {
            "Starting local HTTP range server…".to_owned()
        };

        let cache_used_mb = eng.cache_bytes_used as f64 / (1024.0 * 1024.0);
        let cache_used_text = if cache_used_mb >= 1024.0 {
            format!("{:.2} GB", cache_used_mb / 1024.0)
        } else {
            format!("{cache_used_mb:.1} MB")
        };

        let can_clear_cache = self.engine.is_some() && self.playing.is_none();
        let clear_cache_btn = if can_clear_cache {
            surface_pill_btn(
                "streaming-clear-cache",
                Some(icons::CLOSE),
                "Clear Cache",
                cx,
                |s, _| s.clear_torrent_cache(),
            )
            .tip("Delete cached torrent files from disk")
        } else {
            disabled_surface_pill("streaming-clear-cache", Some(icons::CLOSE), "Clear Cache")
                .tip("Stop playback and wait for engine to clear cache")
        };

        let stat_col = |label: &'static str, value: String| {
            column()
                .gap(sp(2.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_TERTIARY))
                        .child(label),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child(value),
                )
        };

        let stats_strip = div()
            .w_full()
            .px(sp(18.))
            .py(sp(12.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(sp(12.))
            .child(
                row()
                    .flex_wrap()
                    .gap(sp(18.))
                    .child(stat_col("ACTIVE TORRENTS", eng.active_torrents.to_string()))
                    .child(stat_col(
                        "PEERS",
                        format!("{} live ({} seeds)", eng.peers_live, eng.peers_seeders),
                    ))
                    .child(stat_col(
                        "TRANSFER",
                        format!(
                            "↓ {:.2} MB/s · ↑ {:.2} MB/s",
                            eng.download_mbps, eng.upload_mbps
                        ),
                    ))
                    .child(stat_col("DISK CACHE", cache_used_text)),
            )
            .child(clear_cache_btn);

        let mut server_rows: Vec<AnyElement> = vec![
            settings_row(
                &endpoint_label,
                Some(
                    "Standalone Rust BitTorrent + HTTP range server (no Stremio Desktop required)",
                ),
                row().flex_wrap().gap(sp(10.)).child(status_pill).child(
                    surface_pill_btn(
                        "streaming-reload",
                        Some(icons::REFRESH),
                        "Reload",
                        cx,
                        |s, _| {
                            let was_starting = s.engine_starting;
                            let had_engine = s.engine.is_some();
                            s.check_server();
                            if was_starting {
                                s.show_toast("Built-in streaming engine is still starting…");
                            } else if had_engine {
                                s.show_toast("Checking streaming engine…");
                            } else {
                                s.show_toast("Restarting built-in streaming engine…");
                            }
                        },
                    )
                    .tip("Check or restart the built-in streaming engine"),
                ),
            )
            .into_any_element(),
        ];

        if let Some(err) = eng.error.as_deref().filter(|e| !e.trim().is_empty()) {
            server_rows.push(
                row()
                    .w_full()
                    .px(sp(18.))
                    .py(sp(12.))
                    .gap(sp(10.))
                    .bg(ca(DANGER_SOFT))
                    .child(icons::icon(icons::WARNING, 16., ch(DANGER)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(ca(FG_PRIMARY))
                            .child(err.to_owned()),
                    )
                    .into_any_element(),
            );
        }

        server_rows.push(stats_strip.into_any_element());

        let server_group = settings_group("Built-in Streaming Engine", server_rows);

        let cache_presets: [(Option<u32>, &str); 5] = [
            (Some(0), "No Caching"),
            (Some(2), "2 GB"),
            (Some(5), "5 GB"),
            (Some(10), "10 GB"),
            (None, "∞"),
        ];
        let mut cache_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, (val, label)) in cache_presets.into_iter().enumerate() {
            let tip = match val {
                Some(0) => "Disable local disk caching".to_owned(),
                Some(gb) => format!("Limit torrent disk cache to {gb} GB"),
                None => "Allow unlimited torrent disk cache".to_owned(),
            };
            cache_pills = cache_pills.child(
                settings_option_pill(
                    ("set-cache-size", idx),
                    label,
                    self.data.cache_size_gb == val,
                    false,
                    cx,
                    move |s, _| s.set_cache_size_gb(val),
                )
                .tip(tip),
            );
        }

        let mut profile_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, prof) in TorrentProfile::ALL.into_iter().enumerate() {
            profile_pills = profile_pills.child(
                settings_option_pill(
                    ("set-torrent-profile", idx),
                    prof.label(),
                    self.data.torrent_profile == prof,
                    false,
                    cx,
                    move |s, _| s.set_torrent_profile(prof),
                )
                .tip(format!("Use {} torrent peer profile", prof.label())),
            );
        }

        let options_group = settings_group(
            "Server Options",
            vec![
                settings_stacked_row(
                    "Caching Size",
                    Some("Maximum local disk cache reserved for built-in torrent streams"),
                    false,
                    None,
                    cache_pills,
                )
                .into_any_element(),
                settings_stacked_row(
                    "Torrent Profile",
                    Some("Max concurrent peer connections for built-in P2P streaming"),
                    false,
                    None,
                    profile_pills,
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(
                column()
                    .gap(sp(4.))
                    .child(heading("Streaming"))
                    .child(caption(
                        "Lumenfin runs its own built-in Rust BitTorrent + HTTP range server so P2P streams play independently without Stremio Desktop.",
                    )),
            )
            .child(server_group)
            .child(options_group)
    }

    fn render_settings_profiles(&self, cx: &Context<Self>) -> Div {
        let active_profile = self.data.active_profile().clone();
        let active_id = active_profile.id.clone();
        let profile_count = self.data.profiles.len();
        let can_delete = profile_count > 1;

        let mut profile_rows: Vec<AnyElement> = Vec::with_capacity(profile_count);
        for (idx, stored) in self.data.profiles.iter().enumerate() {
            let meta = &stored.meta;
            let is_active = meta.id == active_id;
            let (lib, hist, addons) = self.data.profile_counts(&meta.id);
            let email = if is_active {
                self.data.sync_account.as_ref().map(|a| a.email.as_str())
            } else {
                stored
                    .payload
                    .as_ref()
                    .and_then(|p| p.sync_account.as_ref())
                    .map(|a| a.email.as_str())
            };
            let mut subtitle = format!(
                "{lib} {} · {hist} history · {addons} {}",
                if lib == 1 { "title" } else { "titles" },
                if addons == 1 { "add-on" } else { "add-ons" },
            );
            if let Some(addr) = email {
                subtitle.push_str(" · ");
                subtitle.push_str(addr);
            }

            let mut title_row = row().flex_wrap().gap(sp(8.)).child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(meta.name.clone()),
            );
            if is_active {
                title_row = title_row.child(status_badge(
                    "Active",
                    ACTION_SOFT,
                    ACTION_BORDER,
                    ch(ACTION),
                ));
            }
            if meta.is_admin {
                title_row = title_row.child(status_badge(
                    "Admin",
                    ACCENT_SOFT,
                    ACCENT_BORDER,
                    ch(ACCENT),
                ));
            }
            if meta.has_pin() {
                title_row = title_row.child(status_badge(
                    "PIN",
                    SURFACE_HOVER,
                    BORDER_MEDIUM,
                    cha(FG_SECONDARY),
                ));
            }

            let mut actions = row().flex_wrap().gap(sp(8.));
            if !is_active {
                let switch_id = meta.id.clone();
                let switch_name = meta.name.clone();
                actions = actions.child(
                    surface_pill_btn(("profile-switch", idx), None, "Switch", cx, move |s, _| {
                        s.request_switch_profile(switch_id.clone(), true)
                    })
                    .h(sp(34.))
                    .tip(format!("Switch to {switch_name}")),
                );
            }
            let edit_id = meta.id.clone();
            let edit_name = meta.name.clone();
            actions = actions.child(
                surface_pill_btn(("profile-edit", idx), None, "Edit", cx, move |s, _| {
                    s.open_edit_profile_modal(edit_id.clone());
                })
                .h(sp(34.))
                .tip(format!("Edit {edit_name}")),
            );
            if can_delete {
                let delete_id = meta.id.clone();
                let delete_name = meta.name.clone();
                actions = actions.child(
                    danger_pill_btn(("profile-delete", idx), None, "Delete", cx, move |s, _| {
                        s.open_delete_profile_modal(delete_id.clone());
                    })
                    .h(sp(34.))
                    .tip(format!("Delete {delete_name}")),
                );
            }

            profile_rows.push(
                div()
                    .id(("settings-profile-row", idx))
                    .w_full()
                    .px(sp(18.))
                    .py(sp(14.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(sp(14.))
                    .child(
                        row()
                            .flex_1()
                            .min_w(sp(220.))
                            .gap(sp(14.))
                            .child(profile_avatar_circle(
                                meta.avatar_color,
                                46.,
                                22.,
                                meta.has_pin(),
                                is_active,
                            ))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(sp(3.))
                                    .child(title_row)
                                    .child(muted(subtitle)),
                            ),
                    )
                    .child(actions)
                    .into_any_element(),
            );
        }

        let profiles_group = settings_group("Profiles", profile_rows);

        let has_pin = active_profile.has_pin();
        let pin_badge = if has_pin {
            status_badge("Enabled", ACTION_SOFT, ACTION_BORDER, ch(ACTION))
        } else {
            status_badge("Off", SURFACE_HOVER, BORDER_SUBTLE, cha(FG_SECONDARY))
        };

        let pin_actions = if has_pin {
            let change_id = active_id.clone();
            let remove_id = active_id.clone();
            row()
                .flex_wrap()
                .gap(sp(8.))
                .child(pin_badge)
                .child(
                    surface_pill_btn(
                        "profile-pin-lock-now",
                        Some(icons::LOCK),
                        "Lock Now",
                        cx,
                        |s, _| s.lock_active_profile_now(),
                    )
                    .h(sp(36.))
                    .tip("Lock the active profile immediately"),
                )
                .child(
                    surface_pill_btn("profile-pin-change", None, "Change PIN", cx, move |s, _| {
                        s.open_pin_setup_modal(change_id.clone(), PinSetupMode::Change);
                    })
                    .h(sp(36.))
                    .tip("Change the active profile's 4-digit PIN"),
                )
                .child(
                    danger_pill_btn("profile-pin-remove", None, "Remove PIN", cx, move |s, _| {
                        s.open_pin_setup_modal(remove_id.clone(), PinSetupMode::Remove);
                    })
                    .h(sp(36.))
                    .tip("Remove PIN protection from the active profile"),
                )
        } else {
            let set_id = active_id.clone();
            row().flex_wrap().gap(sp(8.)).child(pin_badge).child(
                surface_pill_btn(
                    "profile-pin-set",
                    Some(icons::LOCK),
                    "Set PIN",
                    cx,
                    move |s, _| s.open_pin_setup_modal(set_id.clone(), PinSetupMode::Set),
                )
                .h(sp(36.))
                .tip("Require a 4-digit PIN to open this profile"),
            )
        };

        let mut timeout_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, timeout) in ProfileLockTimeout::ALL.into_iter().enumerate() {
            timeout_pills = timeout_pills.child(
                settings_option_pill(
                    ("profile-lock-timeout", idx),
                    timeout.label(),
                    active_profile.lock_timeout == timeout,
                    !has_pin,
                    cx,
                    move |s, _| s.set_active_profile_lock_timeout(timeout),
                )
                .tip(format!(
                    "Set inactivity lock timeout to {}",
                    timeout.label()
                )),
            );
        }
        let timeout_subtitle = if has_pin {
            "Automatically lock this profile after inactivity (paused during active playback)"
        } else {
            "Set a PIN to enable inactivity lock"
        };
        let timeout_row = settings_stacked_row(
            "Profile Lock Timeout",
            Some(timeout_subtitle),
            !has_pin,
            Some(
                settings_readout_pill(active_profile.lock_timeout.label(), has_pin)
                    .into_any_element(),
            ),
            timeout_pills,
        );

        let active_addon_count = self.data.addons.len();
        let clone_subtitle = format!(
            "Copy {active_addon_count} installed {} to another profile",
            if active_addon_count == 1 {
                "add-on"
            } else {
                "add-ons"
            }
        );
        let clone_btn: AnyElement = if profile_count >= 2 {
            surface_pill_btn(
                "profile-clone-addons",
                Some(icons::COPY),
                "Clone Add-ons",
                cx,
                |s, _| s.open_clone_addons_modal(),
            )
            .h(sp(36.))
            .tip("Copy installed add-ons to another profile")
            .into_any_element()
        } else {
            disabled_surface_pill("profile-clone-addons", None, "Add a profile first")
                .h(sp(36.))
                .tip("Create a second profile to clone add-ons")
                .into_any_element()
        };

        let controls_header = div()
            .w_full()
            .px(sp(18.))
            .py(sp(10.))
            .bg(ca(SURFACE_HOVER))
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ca(FG_SECONDARY))
            .child(format!("Controls for {}", active_profile.name));

        let controls_group = settings_group(
            "Profile Controls",
            vec![
                controls_header.into_any_element(),
                settings_row(
                    "PIN Lock",
                    Some("Require a 4-digit PIN before opening this profile"),
                    pin_actions,
                )
                .into_any_element(),
                timeout_row.into_any_element(),
                settings_row("Clone Add-ons", Some(&clone_subtitle), clone_btn).into_any_element(),
            ],
        );

        let header = row()
            .w_full()
            .flex_wrap()
            .justify_between()
            .gap(sp(12.))
            .child(
                column()
                    .flex_1()
                    .min_w(sp(220.))
                    .gap(sp(4.))
                    .child(heading("Manage Profiles"))
                    .child(caption(
                        "Create separate household profiles, set PIN locks, and share add-ons.",
                    )),
            )
            .child(
                accent_pill_btn(
                    "profiles-add-btn",
                    Some(icons::ADD),
                    "Add Profile",
                    cx,
                    |s, _| s.open_create_profile_modal(),
                )
                .h(sp(40.))
                .tip("Create a new household profile"),
            );

        column()
            .w_full()
            .gap(sp(22.))
            .child(header)
            .child(profiles_group)
            .child(controls_group)
    }

    fn render_lumenfin_sync_card(&self, cx: &Context<Self>) -> Div {
        let sync_account = self.data.sync_account.clone();
        let busy = self.sync_busy;
        let register_mode = self.sync_register_mode;

        let badge = if busy {
            status_badge("Syncing…", ACCENT_SOFT, ACCENT_BORDER, ch(ACCENT))
        } else if sync_account.is_some() {
            status_badge("Connected", ACTION_SOFT, ACTION_BORDER, ch(ACTION))
        } else {
            status_badge(
                "Signed out",
                SURFACE_HOVER,
                BORDER_SUBTLE,
                cha(FG_SECONDARY),
            )
        };

        let header = row()
            .w_full()
            .gap(sp(14.))
            .child(
                div()
                    .size(sp(46.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(ca(ACCENT_SOFT))
                    .border_2()
                    .border_color(c(ACCENT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::DOWNLOAD, 22., cha(FG_PRIMARY))),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(4.))
                    .child(
                        row()
                            .flex_wrap()
                            .gap(sp(10.))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(
                                        sync_account
                                            .as_ref()
                                            .map(|a| a.email.clone())
                                            .unwrap_or_else(|| "Lumenfin Cloud Sync".to_owned()),
                                    ),
                            )
                            .child(badge),
                    )
                    .child(muted(
                        self.sync_status_text
                            .clone()
                            .or_else(|| {
                                sync_account
                                    .as_ref()
                                    .map(|a| format!("Server: {}", a.server_url))
                            })
                            .unwrap_or_else(|| {
                                "Sync exact watch position and library between desktop and iPhone."
                                    .to_owned()
                            }),
                    )),
            );

        let body = if let Some(acc) = sync_account {
            let sync_btn = if busy {
                disabled_surface_pill("lumenfin-sync-now", Some(icons::REFRESH), "Syncing…")
            } else {
                surface_pill_btn(
                    "lumenfin-sync-now",
                    Some(icons::REFRESH),
                    "Sync now",
                    cx,
                    |s, _| s.sync_now(false),
                )
            };
            let sign_out_btn = danger_pill_btn(
                "lumenfin-sync-signout",
                Some(icons::CLOSE),
                "Sign out",
                cx,
                |s, _| s.sign_out_sync(),
            );
            column()
                .w_full()
                .gap(sp(12.))
                .child(caption(format!(
                    "Signed in on {} · Exact-position resume enabled (never auto-skips episodes).",
                    acc.server_url
                )))
                .child(
                    row()
                        .flex_wrap()
                        .gap(sp(10.))
                        .child(sync_btn)
                        .child(sign_out_btn),
                )
        } else {
            let mode_toggle = row()
                .gap(sp(8.))
                .child(settings_option_pill(
                    "sync-mode-signin",
                    "Sign in",
                    !register_mode,
                    false,
                    cx,
                    |s, _| {
                        s.sync_register_mode = false;
                        s.sync_status_text = None;
                    },
                ))
                .child(settings_option_pill(
                    "sync-mode-register",
                    "Create account",
                    register_mode,
                    false,
                    cx,
                    |s, _| {
                        s.sync_register_mode = true;
                        s.sync_status_text = None;
                    },
                ));

            let submit_label = if busy {
                if register_mode {
                    "Creating…"
                } else {
                    "Signing in…"
                }
            } else if register_mode {
                "Create account"
            } else {
                "Sign in"
            };
            let submit_btn = if busy {
                disabled_surface_pill("lumenfin-sync-submit", None, submit_label)
            } else {
                accent_pill_btn("lumenfin-sync-submit", None, submit_label, cx, |s, _| {
                    s.submit_sync_auth()
                })
            };

            let mut form = column()
                .w_full()
                .gap(sp(12.))
                .child(mode_toggle)
                .child(form_input_field(
                    InputFieldProps {
                        id: "sync-input-server",
                        label: "Sync server URL",
                        placeholder: "https://lumenfin-sync.juanix.workers.dev",
                        value: &self.sync_server_input,
                        masked: false,
                        target: ActiveInput::SyncServerUrl,
                    },
                    self.active_input == ActiveInput::SyncServerUrl,
                    cx,
                ))
                .child(form_input_field(
                    InputFieldProps {
                        id: "sync-input-email",
                        label: "Email",
                        placeholder: "you@example.com",
                        value: &self.sync_email_input,
                        masked: false,
                        target: ActiveInput::SyncEmail,
                    },
                    self.active_input == ActiveInput::SyncEmail,
                    cx,
                ))
                .child(form_input_field(
                    InputFieldProps {
                        id: "sync-input-password",
                        label: "Password",
                        placeholder: "At least 8 characters",
                        value: &self.sync_password_input,
                        masked: true,
                        target: ActiveInput::SyncPassword,
                    },
                    self.active_input == ActiveInput::SyncPassword,
                    cx,
                ));
            if register_mode {
                form = form.child(form_input_field(
                    InputFieldProps {
                        id: "sync-input-confirm",
                        label: "Confirm password",
                        placeholder: "Re-enter password",
                        value: &self.sync_confirm_password_input,
                        masked: true,
                        target: ActiveInput::SyncConfirmPassword,
                    },
                    self.active_input == ActiveInput::SyncConfirmPassword,
                    cx,
                ));
            }
            form.child(row().pt(sp(4.)).child(submit_btn))
        };

        div()
            .w_full()
            .p(sp(20.))
            .rounded(sp(16.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(sp(16.))
            .child(header)
            .child(body)
    }

    fn render_settings_account(&self, cx: &Context<Self>) -> Div {
        let signed_in = self.data.sync_account.is_some();
        let profile_count = self.data.profiles.len();
        let summary_line = format!(
            "{} · {profile_count} {}",
            format_account_summary(
                self.data.library.len(),
                self.data.history.len(),
                self.data.addons.len(),
            ),
            if profile_count == 1 {
                "profile"
            } else {
                "profiles"
            },
        );

        let change_pw_btn: AnyElement = if signed_in {
            surface_pill_btn(
                "account-change-password",
                Some(icons::LOCK),
                "Change Password",
                cx,
                |s, _| s.open_change_password_modal(),
            )
            .h(sp(36.))
            .tip("Update your Lumenfin Sync account password")
            .into_any_element()
        } else {
            disabled_surface_pill("account-change-password", None, "Sign in required")
                .h(sp(36.))
                .tip("Sign in to Lumenfin Sync to change your password")
                .into_any_element()
        };

        let sessions_right: AnyElement = if signed_in {
            let mut wrap = row().flex_wrap().gap(sp(8.));
            if self.account_security_form.sessions_loaded {
                let count = self.account_security_form.sessions.len();
                wrap = wrap.child(status_badge(
                    format!("{count} active"),
                    SURFACE_HOVER,
                    BORDER_SUBTLE,
                    cha(FG_SECONDARY),
                ));
            }
            wrap.child(
                surface_pill_btn(
                    "account-manage-sessions",
                    Some(icons::SERVER),
                    "Manage Sessions",
                    cx,
                    |s, _| s.open_active_sessions_modal(),
                )
                .h(sp(36.))
                .tip("View and revoke active sign-in sessions"),
            )
            .into_any_element()
        } else {
            disabled_surface_pill("account-manage-sessions", None, "Sign in required")
                .h(sp(36.))
                .tip("Sign in to Lumenfin Sync to manage active sessions")
                .into_any_element()
        };

        let security_group = settings_group(
            "Security",
            vec![
                settings_row(
                    "Password",
                    Some("Update your Lumenfin account password"),
                    change_pw_btn,
                )
                .into_any_element(),
                settings_row(
                    "Active Sessions",
                    Some("View and revoke active sign-in sessions across devices"),
                    sessions_right,
                )
                .into_any_element(),
            ],
        );

        let clear_history_btn: AnyElement = if signed_in {
            danger_pill_btn(
                "account-clear-cloud-history",
                None,
                "Clear History",
                cx,
                |s, _| s.open_clear_cloud_history_modal(),
            )
            .h(sp(36.))
            .tip("Reset synced watch progress on Lumenfin Cloud")
            .into_any_element()
        } else {
            disabled_surface_pill("account-clear-cloud-history", None, "Sign in required")
                .h(sp(36.))
                .tip("Sign in to Lumenfin Sync to clear cloud watch history")
                .into_any_element()
        };

        let data_group = settings_group(
            "Your Data",
            vec![
                settings_row(
                    "Account Summary",
                    Some(&summary_line),
                    div().into_any_element(),
                )
                .into_any_element(),
                settings_row(
                    "Export Account Data",
                    Some("Download a sanitized JSON copy of your library, history, add-ons, and profiles"),
                    surface_pill_btn(
                        "account-export-data",
                        Some(icons::DOWNLOAD),
                        "Export JSON",
                        cx,
                        |s, _| s.export_account_data(),
                    )
                    .h(sp(36.))
                    .tip("Export sanitized local and cloud account data as JSON"),
                )
                .into_any_element(),
                settings_row(
                    "Clear Cloud History",
                    Some("Reset synced watch progress on Lumenfin"),
                    clear_history_btn,
                )
                .into_any_element(),
            ],
        );

        let delete_account_btn: AnyElement = if signed_in {
            danger_pill_btn(
                "account-delete-account",
                None,
                "Delete Account",
                cx,
                |s, _| s.open_delete_account_modal(),
            )
            .h(sp(36.))
            .tip("Permanently remove your Lumenfin Sync cloud account")
            .into_any_element()
        } else {
            disabled_surface_pill("account-delete-account", None, "Sign in required")
                .h(sp(36.))
                .tip("Sign in to Lumenfin Sync to delete your cloud account")
                .into_any_element()
        };

        let deletion_group = settings_group(
            "Account Deletion",
            vec![
                settings_row(
                    "Delete Lumenfin Account",
                    Some("Permanently remove your Lumenfin account and cloud data"),
                    delete_account_btn,
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(
                column()
                    .gap(sp(4.))
                    .child(heading("Account"))
                    .child(caption(
                        "Sign in to Lumenfin Cloud Sync for instant exact-position sync across desktop and iPhone.",
                    )),
            )
            .child(self.render_lumenfin_sync_card(cx))
            .child(security_group)
            .child(data_group)
            .child(deletion_group)
    }

    fn render_settings_shortcuts(&self) -> Div {
        let general_group = settings_group(
            "General",
            SHORTCUTS_GENERAL
                .iter()
                .map(|(label, keys)| shortcut_row(label, keys))
                .collect(),
        );

        let player_group = settings_group(
            "Player",
            SHORTCUTS_PLAYER
                .iter()
                .map(|(label, keys)| shortcut_row(label, keys))
                .collect(),
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(
                column()
                    .gap(sp(4.))
                    .child(heading("Shortcuts"))
                    .child(caption(
                        "Keyboard controls for navigating Lumenfin and controlling video playback.",
                    )),
            )
            .child(general_group)
            .child(player_group)
    }

    fn render_settings_help(&self, cx: &Context<Self>) -> Div {
        let version = env!("CARGO_PKG_VERSION");
        let server_state = match self.server_online {
            Some(true) => "Online (Built-in Rust)",
            Some(false) => "Offline",
            None => "Starting",
        };
        let endpoint = if self.engine_stats.endpoint.is_empty() {
            "127.0.0.1 (unbound)"
        } else {
            self.engine_stats.endpoint.as_str()
        };
        let details_payload = format!(
            "App: Lumenfin {version}\nRenderer: GPUI 0.3 + lumenfin-video / mpv\nNavigation: {:?}\nAdd-ons Installed: {}\nLibrary Titles: {}\nStreaming Engine: {} ({})",
            self.data.nav_style,
            self.data.addons.len(),
            self.data.library.len(),
            endpoint,
            server_state,
        );

        let link_row =
            |id: &'static str, title: &'static str, subtitle: &'static str, url: &'static str| {
                div()
                    .id(id)
                    .w_full()
                    .min_h(sp(58.))
                    .px(sp(18.))
                    .py(sp(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(16.))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(2.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ca(FG_PRIMARY))
                                    .child(title),
                            )
                            .child(muted(subtitle)),
                    )
                    .child(icons::icon(icons::EXTERNAL_LINK, 16., cha(FG_SECONDARY)))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.open_url(url);
                    }))
                    .tip(format!("Open {title} in browser"))
                    .into_any_element()
            };

        let help_group = settings_group(
            "Help & Troubleshooting",
            vec![
                settings_row(
                    "Keyboard Shortcuts",
                    Some("View all navigation and video player hotkeys"),
                    surface_pill_btn(
                        "help-open-shortcuts",
                        Some(icons::KEYBOARD),
                        "View Shortcuts",
                        cx,
                        |s, _| {
                            s.screen.settings_section = SettingsSection::Shortcuts;
                            s.active_input = ActiveInput::None;
                        },
                    )
                    .tip("Open keyboard shortcuts reference"),
                )
                .into_any_element(),
                settings_row(
                    "Diagnostic Info",
                    Some("Copy app version, renderer, and streaming engine status to clipboard"),
                    surface_pill_btn(
                        "help-copy-details",
                        Some(icons::COPY),
                        "Copy Details",
                        cx,
                        move |s, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                details_payload.clone(),
                            ));
                            s.show_toast("App details copied to clipboard.");
                        },
                    )
                    .tip("Copy version and engine diagnostics to clipboard"),
                )
                .into_any_element(),
            ],
        );

        let about_group = settings_group(
            "About Lumenfin",
            vec![
                settings_row("App Version", None, caption(version)).into_any_element(),
                settings_row(
                    "Renderer",
                    None,
                    caption("GPUI 0.3 + lumenfin-video / mpv"),
                )
                .into_any_element(),
                settings_row(
                    "Add-on Compatibility",
                    Some("Lumenfin is an independent desktop client compatible with the Stremio Add-on Protocol v3"),
                    caption("Protocol v3"),
                )
                .into_any_element(),
            ],
        );

        let legal_group = settings_group(
            "Third-Party Legal (Optional Stremio Account)",
            vec![
                link_row(
                    "legal-tos",
                    "Stremio Terms of Service",
                    "Applies only if you link an optional Stremio account (stremio.com)",
                    "https://www.stremio.com/tos",
                ),
                link_row(
                    "legal-privacy",
                    "Stremio Privacy Policy",
                    "Applies only if you link an optional Stremio account (stremio.com)",
                    "https://www.stremio.com/privacy",
                ),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(
                column()
                    .gap(sp(4.))
                    .child(heading("Help & About"))
                    .child(caption(
                        "Diagnostics, application metadata, and third-party account legal notices.",
                    )),
            )
            .child(help_group)
            .child(about_group)
            .child(legal_group)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        SettingsSection, format_account_summary, format_addon_version, format_speed,
        matches_addon_type, settings_search_matches,
    };

    #[test]
    fn matches_addon_type_allows_empty_types() {
        assert!(matches_addon_type(&[], Some("movie")));
        assert!(matches_addon_type(&[], Some("other")));
        assert!(matches_addon_type(&["movie".to_owned()], Some("movie")));
        assert!(!matches_addon_type(&["series".to_owned()], Some("movie")));
        assert!(matches_addon_type(&["anime".to_owned()], Some("other")));
    }

    #[test]
    fn format_addon_version_strips_leading_v() {
        assert_eq!(format_addon_version("1.2.0").as_deref(), Some("v1.2.0"));
        assert_eq!(format_addon_version("v1.2.0").as_deref(), Some("v1.2.0"));
        assert_eq!(format_addon_version("V2.0.1").as_deref(), Some("v2.0.1"));
        assert_eq!(format_addon_version("   "), None);
    }

    #[test]
    fn format_speed_handles_presets() {
        assert_eq!(format_speed(0.5), "0.5x");
        assert_eq!(format_speed(0.75), "0.75x");
        assert_eq!(format_speed(1.0), "1x");
        assert_eq!(format_speed(1.25), "1.25x");
        assert_eq!(format_speed(1.5), "1.5x");
        assert_eq!(format_speed(1.75), "1.75x");
        assert_eq!(format_speed(2.0), "2x");
        assert_eq!(format_speed(2.5), "2.5x");
    }

    #[test]
    fn format_account_summary_singular_and_plural() {
        assert_eq!(
            format_account_summary(1, 1, 1),
            "1 library title · 1 history entry · 1 add-on"
        );
        assert_eq!(
            format_account_summary(0, 2, 3),
            "0 library titles · 2 history entries · 3 add-ons"
        );
    }

    #[test]
    fn settings_search_matches_multi_word_and_new_entries() {
        assert!(!settings_search_matches("subtitle size").is_empty());
        assert!(!settings_search_matches("next episode").is_empty());
        assert!(!settings_search_matches("external mpv").is_empty());
        assert!(!settings_search_matches("playback speed").is_empty());
        assert!(!settings_search_matches("up next").is_empty());
        assert!(
            settings_search_matches("skip intro")
                .iter()
                .any(|item| item.title == "Skip Intro & Recap"
                    && item.section == crate::SettingsSection::Player)
        );
        assert!(
            settings_search_matches("recap timeline")
                .iter()
                .any(|item| item.title == "Skip Intro & Recap")
        );
        assert!(!settings_search_matches("subtitle offset").is_empty());
        assert!(!settings_search_matches("background color").is_empty());
        assert!(!settings_search_matches("outline color").is_empty());
        assert!(!settings_search_matches("secondary subtitle").is_empty());
        assert!(!settings_search_matches("clear cache").is_empty());
        assert!(!settings_search_matches("bittorrent p2p").is_empty());
        assert!(settings_search_matches("trakt").is_empty());
        assert!(settings_search_matches("scrobble").is_empty());
        assert!(settings_search_matches("calendar").is_empty());
        assert!(settings_search_matches("integration").is_empty());
        let sync_matches = settings_search_matches("sync");
        assert_eq!(sync_matches.len(), 1);
        assert_eq!(sync_matches[0].section, crate::SettingsSection::Account);
        assert!(
            settings_search_matches("discord rich presence")
                .iter()
                .any(|item| item.title == "Discord Rich Presence")
        );
        assert!(
            settings_search_matches("application id")
                .iter()
                .any(|item| item.title == "Discord Rich Presence")
        );

        for query in [
            "password",
            "sessions",
            "delete account",
            "clear history",
            "export",
        ] {
            let hits = settings_search_matches(query);
            assert!(
                hits.iter()
                    .any(|item| item.section == crate::SettingsSection::Account),
                "expected Account match for {query}"
            );
        }
        for query in ["clone", "pin", "lock timeout", "household", "switch"] {
            let hits = settings_search_matches(query);
            assert!(
                hits.iter()
                    .any(|item| item.section == crate::SettingsSection::ManageProfiles),
                "expected ManageProfiles match for {query}"
            );
        }
    }

    #[test]
    fn settings_search_device_excludes_removed_entries_and_keeps_active_ones() {
        for removed in [
            "audio passthrough",
            "system tray",
            "gpu video processing",
            "esc key exits fullscreen",
        ] {
            assert!(
                !settings_search_matches(removed)
                    .iter()
                    .any(|item| item.section == SettingsSection::Device),
                "expected no Device match for removed setting query: {removed}"
            );
        }

        for kept in [
            "discord rich presence",
            "surround sound",
            "audio channels",
            "hardware-accelerated decoding",
            "pause on minimize",
            "custom mpv config",
        ] {
            assert!(
                settings_search_matches(kept)
                    .iter()
                    .any(|item| item.section == SettingsSection::Device),
                "expected Device match for kept setting query: {kept}"
            );
        }
    }
}
