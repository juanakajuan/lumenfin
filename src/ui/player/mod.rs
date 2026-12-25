mod chrome;
mod debug;
mod drawer;
mod popups;

use crate::{
    ArtTier, PIP_CONTROL_BAR_HEIGHT_PX, PIP_MARGIN_PX, PIP_TOP_MARGIN_PX, PIP_VIDEO_HEIGHT_PX,
    PIP_VIDEO_WIDTH_PX, PendingEpisodeTransition, PipCorner, PlayerMenu, Session,
    addon::Meta,
    player::{Control, Track},
    store::Entry,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};
use std::{sync::Arc, time::Duration};

const PLAYER_LOADING_PULSE_DURATION: Duration = Duration::from_millis(1800);
const VOLUME_SCROLL_PIXEL_STEP: f32 = 24.0;
const VOLUME_SCROLL_MAX_STEPS: f32 = 26.0;

pub(super) fn volume_scroll_steps(delta: ScrollDelta, accum: &mut f32) -> i32 {
    match delta {
        ScrollDelta::Lines(p) => {
            *accum = 0.0;
            if p.y > 0.0 {
                1
            } else if p.y < 0.0 {
                -1
            } else {
                0
            }
        }
        ScrollDelta::Pixels(p) => {
            let y = f32::from(p.y);
            if !y.is_finite() || y == 0.0 {
                return 0;
            }
            if (*accum > 0.0 && y < 0.0) || (*accum < 0.0 && y > 0.0) {
                *accum = 0.0;
            }
            *accum += y;
            let raw_steps = (*accum / VOLUME_SCROLL_PIXEL_STEP).trunc();
            if raw_steps == 0.0 {
                return 0;
            }
            let clamped = raw_steps.clamp(-VOLUME_SCROLL_MAX_STEPS, VOLUME_SCROLL_MAX_STEPS) as i32;
            *accum = if raw_steps.abs() > VOLUME_SCROLL_MAX_STEPS {
                0.0
            } else {
                *accum - raw_steps * VOLUME_SCROLL_PIXEL_STEP
            };
            clamped
        }
    }
}

pub(super) fn control_icon_btn(
    id: impl Into<ElementId>,
    svg_bytes: &'static [u8],
    size_px: f32,
    active: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(sp(42.))
        .rounded(sp(10.))
        .bg(if active {
            ca(ACCENT_SOFT)
        } else {
            ca(TRANSPARENT)
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s.bg(ca(ACCENT_BORDER))
            } else {
                s.bg(ca(SURFACE_HOVER))
            }
        })
        .child(icons::icon(
            svg_bytes,
            size_px,
            if active { ch(ACCENT) } else { cha(FG_PRIMARY) },
        ))
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.wake_player_overlay();
            action(s);
            cx.notify();
        }))
}

fn language_name(code: &str) -> Option<&'static str> {
    match code {
        "en" | "eng" => Some("English"),
        "es" | "spa" => Some("Spanish"),
        "fr" | "fra" | "fre" => Some("French"),
        "de" | "deu" | "ger" => Some("German"),
        "ja" | "jpn" => Some("Japanese"),
        "pt" | "por" => Some("Portuguese"),
        "it" | "ita" => Some("Italian"),
        "ko" | "kor" => Some("Korean"),
        "zh" | "zho" | "chi" => Some("Chinese"),
        "ru" | "rus" => Some("Russian"),
        "ar" | "ara" => Some("Arabic"),
        "hi" | "hin" => Some("Hindi"),
        "nl" | "nld" | "dut" => Some("Dutch"),
        "pl" | "pol" => Some("Polish"),
        "tr" | "tur" => Some("Turkish"),
        "sv" | "swe" => Some("Swedish"),
        _ => None,
    }
}

fn format_language(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut parts = trimmed.split(['-', '_']);
    let base = parts.next().unwrap_or("").to_ascii_lowercase();
    let region = parts.next().map(str::trim).filter(|r| !r.is_empty());
    if let Some(name) = language_name(&base) {
        return match region {
            Some(r) => format!("{name} ({})", r.to_ascii_uppercase()),
            None => name.to_owned(),
        };
    }
    if trimmed.len() <= 3 && trimmed.chars().all(|c| c.is_ascii_alphabetic()) {
        trimmed.to_ascii_uppercase()
    } else {
        let mut chars = trimmed.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
            None => String::new(),
        }
    }
}

fn title_mentions_language(title: &str, raw_lang: &str, display_lang: &str) -> bool {
    let title_lower = title.to_ascii_lowercase();
    let display_base = display_lang
        .split('(')
        .next()
        .unwrap_or(display_lang)
        .trim()
        .to_ascii_lowercase();
    if display_base.len() >= 4 && title_lower.contains(&display_base) {
        return true;
    }
    let raw_lower = raw_lang.trim().to_ascii_lowercase();
    let raw_base = raw_lower.split(['-', '_']).next().unwrap_or("");
    title_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| !tok.is_empty() && (tok == raw_lower || tok == raw_base))
}

pub(super) fn track_label(track: &Track) -> String {
    let title = track.title.trim();
    let lang = track.lang.trim();
    match (title, lang) {
        ("", "") => format!("Track {}", track.id),
        (title, "") => title.to_owned(),
        ("", lang) => format_language(lang),
        (title, lang) => {
            let lang_display = format_language(lang);
            if title.eq_ignore_ascii_case(lang) || title.eq_ignore_ascii_case(&lang_display) {
                lang_display
            } else if title_mentions_language(title, lang, &lang_display) {
                title.to_owned()
            } else {
                format!("{title} ({lang_display})")
            }
        }
    }
}

pub(super) fn format_speed_label(speed: f64) -> String {
    if (speed - speed.round()).abs() < 0.001 {
        format!("{speed:.0}x")
    } else if ((speed * 10.0) - (speed * 10.0).round()).abs() < 0.001 {
        format!("{speed:.1}x")
    } else {
        format!("{speed:.2}x")
    }
}

impl Session {
    fn update_video_surface(&mut self, window: &Window, cx: &Context<Self>) {
        use num_traits::ToPrimitive;
        let size = window.viewport_size();
        let physical = |v: Pixels| {
            (f32::from(v) * window.scale_factor())
                .round()
                .to_u32()
                .filter(|n| *n > 0)
        };
        if let (Some(w), Some(h)) = (physical(size.width), physical(size.height))
            && self.video_viewport != Some((w, h))
        {
            self.send_control(Control::VideoViewport(w, h));
            self.video_viewport = Some((w, h));
        }
        self.frame_metrics.draw_pending_with_speed(
            &self.player_stats,
            self.playback_state.paused,
            self.playback_state.speed,
        );
        if self.is_native_video_active() {
            return;
        }
        let Some(frames) = self.video_rx.take() else {
            return;
        };
        let generation = self.playback_generation;
        cx.spawn(async move |this, cx| {
            while let Ok(buffer) = frames.recv().await {
                let active = this.update(cx, |s, cx| {
                    if s.playing.is_none() || s.playback_generation != generation {
                        return false;
                    }
                    let frame = Arc::new(RenderImage::new([image::Frame::new(buffer)]));
                    if let Some(old) = s.frame.replace(frame) {
                        cx.drop_image(old, None);
                    }
                    s.frame_metrics.queue_frame();
                    cx.notify();
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn render_player(&mut self, window: &mut Window, cx: &Context<Self>) -> Stateful<Div> {
        if self.playing.is_none() {
            if let Some(pending) = self.pending_episode.clone() {
                return self.render_pending_episode_stage(&pending, cx);
            }
            return div().id("player-empty").size_full().bg(c(PURE_BLACK));
        }

        self.update_video_surface(window, cx);
        let mouse = window.mouse_position();
        self.player_overlay
            .seed_mouse_pos((f32::from(mouse.x), f32::from(mouse.y)));
        self.arm_player_overlay_timer(cx);

        self.prefetch_player_artwork();

        let Some(entry) = self.playing.as_ref() else {
            return div().id("player-empty").size_full().bg(c(PURE_BLACK));
        };
        let overlay_hidden = self.player_overlay.is_hidden();
        let overlay_visible = !overlay_hidden || self.player_menu != PlayerMenu::None;

        let video_layer = self.render_player_video_surface(entry, cx);
        let top_bar = overlay_visible.then(|| self.render_player_top_bar(entry, window, cx));
        let debug_overlay = self
            .player_stats_open
            .then(|| self.render_player_debug_overlay(cx));

        let has_videos = !entry.meta.videos.is_empty();
        let side_tab = (!overlay_hidden && has_videos && self.player_menu == PlayerMenu::None)
            .then(|| self.render_player_side_tab(cx));
        let side_drawer = (self.player_menu == PlayerMenu::SideDrawer)
            .then(|| self.render_player_side_drawer(entry, cx));

        let bottom_bar = overlay_visible.then(|| self.render_player_bottom_bar(entry, cx));
        let popup_menu = self.render_player_popup_menu(cx);
        let next_episode_card = (self.player_menu == PlayerMenu::None)
            .then(|| self.render_next_episode_overlay(entry, cx))
            .flatten();
        let skip_segment_pill = (self.player_menu == PlayerMenu::None
            && next_episode_card.is_none())
        .then(|| self.render_skip_segment_overlay(entry, overlay_visible, cx))
        .flatten();

        let toast = self
            .toast
            .as_ref()
            .filter(|t| !t.is_empty())
            .cloned()
            .map(|msg| {
                div()
                    .id("player-toast-wrap")
                    .absolute()
                    .bottom(sp(116.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(toast_banner_pill("player-toast", msg, cx, |s, _| {
                        s.dismiss_toast();
                    }))
            });

        let mouse_exit_entity = cx.entity().downgrade();
        let mouse_exit_watcher = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let entity = mouse_exit_entity;
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = entity.update(cx, |s, cx| {
                            s.hide_player_overlay_on_focus_loss(cx);
                        });
                    }
                });
            },
        )
        .size_0();

        let stage = div()
            .id("player-stage")
            .size_full()
            .relative()
            .overflow_hidden()
            .on_mouse_move(cx.listener(|s, ev: &MouseMoveEvent, _, cx| {
                s.on_player_mouse_move(ev.position, cx);
            }))
            .child(mouse_exit_watcher)
            .child(video_layer)
            .children(top_bar)
            .children(side_tab)
            .children(bottom_bar)
            .children(debug_overlay)
            .children(side_drawer)
            .children(skip_segment_pill)
            .children(next_episode_card)
            .children(popup_menu)
            .children(toast);
        if self.native_video_ready {
            stage
        } else {
            stage.bg(c(PURE_BLACK))
        }
    }

    fn prefetch_player_artwork(&mut self) {
        let mut missing_art: Vec<(String, ArtTier)> = Vec::new();
        if let Some(entry) = self.playing.as_ref() {
            if !self.native_video_ready && self.frame.is_none() {
                if let Some(url) = self.next_art_to_request(
                    &[entry.meta.background.as_ref(), entry.meta.poster.as_ref()],
                    ArtTier::Backdrop,
                ) {
                    missing_art.push((url.to_owned(), ArtTier::Backdrop));
                }
                if let Some(url) = entry.meta.logo.as_ref()
                    && self
                        .next_art_to_request(&[Some(url)], ArtTier::Logo)
                        .is_some()
                {
                    missing_art.push((url.clone(), ArtTier::Logo));
                }
            }
            if self.player_menu == PlayerMenu::SideDrawer {
                let current_season = entry
                    .meta
                    .videos
                    .iter()
                    .find(|v| v.id == entry.video_id)
                    .map(|v| v.season)
                    .unwrap_or(self.screen.season);
                let selected_season = if entry
                    .meta
                    .videos
                    .iter()
                    .any(|v| v.season == self.screen.season)
                {
                    self.screen.season
                } else {
                    current_season
                };
                let season_videos: Vec<_> = entry
                    .meta
                    .videos
                    .iter()
                    .filter(|v| v.season == selected_season)
                    .collect();
                let focus_idx = season_videos
                    .iter()
                    .position(|v| v.id == entry.video_id)
                    .unwrap_or(0);
                let start = focus_idx.saturating_sub(24);
                let end = (focus_idx + 24).min(season_videos.len());
                for v in &season_videos[start..end] {
                    if let Some(url) = self.next_art_to_request(
                        &[
                            v.thumbnail.as_ref(),
                            entry.meta.background.as_ref(),
                            entry.meta.poster.as_ref(),
                        ],
                        ArtTier::Thumb,
                    ) {
                        missing_art.push((url.to_owned(), ArtTier::Thumb));
                    }
                }
            }
        }
        for (url, tier) in missing_art {
            self.request_art(&url, tier);
        }
    }

    pub(crate) fn format_player_title(meta: &Meta, video_id: &str) -> String {
        meta.videos
            .iter()
            .find(|v| v.id == video_id)
            .map(|v| {
                let ep_title = v.title.trim();
                if ep_title.is_empty() {
                    format!("{} · S{:02}E{:02}", meta.name, v.season, v.episode)
                } else {
                    format!(
                        "{} · S{:02}E{:02} · {ep_title}",
                        meta.name, v.season, v.episode
                    )
                }
            })
            .unwrap_or_else(|| meta.name.clone())
    }

    fn render_player_loading_backdrop_loaded(&self, meta: &Meta) -> Div {
        let backdrop = self.art_cover_chain_loaded(
            &[meta.background.as_ref(), meta.poster.as_ref()],
            ArtTier::Backdrop,
        );
        let logo_image = meta
            .logo
            .as_deref()
            .and_then(|url| self.loaded_art(url, ArtTier::Logo).cloned());
        let logo_view = if let Some(image) = logo_image {
            div()
                .w(sp(340.))
                .h(sp(120.))
                .flex()
                .items_center()
                .justify_center()
                .child(contained_logo(image, Some(sp(340.)), sp(120.)))
        } else {
            div()
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icons::BRAND, 72., ch(ACCENT)))
        };
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(div().absolute().inset_0().opacity(0.35).child(backdrop))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .max_w(sp(560.))
                    .px(sp(24.))
                    .child(logo_view)
                    .with_animation(
                        "player-loading-logo-pulse",
                        Animation::new(PLAYER_LOADING_PULSE_DURATION)
                            .repeat()
                            .with_easing(bounce(ease_in_out)),
                        |el, delta| el.opacity(1.0 - 0.62 * delta),
                    ),
            )
    }

    fn render_player_loading_backdrop(&mut self, meta: &Meta) -> Div {
        self.request_art_chain(
            &[meta.background.as_ref(), meta.poster.as_ref()],
            ArtTier::Backdrop,
        );
        if let Some(url) = meta.logo.as_ref() {
            self.request_art(url, ArtTier::Logo);
        }
        self.render_player_loading_backdrop_loaded(meta)
    }

    fn render_pending_episode_stage(
        &mut self,
        pending: &PendingEpisodeTransition,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let title_text = Self::format_player_title(&pending.meta, &pending.video_id);
        let loading_surface = self.render_player_loading_backdrop(&pending.meta);

        let top_bar = div()
            .id("player-top-bar")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .px(sp(24.))
            .py(sp(18.))
            .bg(scrim_top())
            .flex()
            .items_center()
            .child(
                div()
                    .id("player-back")
                    .size(sp(42.))
                    .rounded(sp(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(icons::CHEVRON_BACK, 22., cha(FG_PRIMARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.cancel_pending_episode();
                        cx.notify();
                    }))
                    .tip_with_shortcut("Cancel", "Esc"),
            )
            .child(
                div().flex_1().min_w_0().px(sp(14.)).child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(FG_PRIMARY))
                        .truncate()
                        .child(title_text),
                ),
            );

        div()
            .id("player-stage")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(c(PURE_BLACK))
            .child(loading_surface)
            .child(top_bar)
    }

    fn render_player_video_surface(&self, entry: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let content = if self.native_video_ready {
            div().size_full()
        } else if let Some(frame) = self.frame.clone() {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(img(frame).size_full().object_fit(ObjectFit::Contain))
        } else {
            self.render_player_loading_backdrop_loaded(&entry.meta)
        };

        div()
            .id("picture")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(content)
            .on_click(cx.listener(|s, ev: &ClickEvent, window, cx| {
                if s.player_menu != PlayerMenu::None {
                    s.player_menu = PlayerMenu::None;
                    s.wake_player_overlay();
                    s.arm_player_overlay_timer(cx);
                } else if s.player_overlay.is_hidden() {
                    s.wake_player_overlay();
                    s.arm_player_overlay_timer(cx);
                } else {
                    s.wake_player_overlay();
                    s.send_control(Control::Pause);
                    if ev.click_count() == 2 {
                        window.toggle_fullscreen();
                    }
                    s.arm_player_overlay_timer(cx);
                }
                cx.notify();
            }))
    }

    pub fn render_pip_overlay(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if !self.is_in_pip() {
            return None;
        }
        let entry = self.playing.as_ref()?;
        let title = Self::format_player_title(&entry.meta, &entry.video_id);
        let paused = self.playback_state.paused;
        let muted = self.playback_state.muted || self.playback_state.volume <= 0.01;
        let pct = if entry.duration > 0.0 {
            (entry.position / entry.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        let video_area = div()
            .id("pip-video-surface")
            .w(sp(PIP_VIDEO_WIDTH_PX))
            .h(sp(PIP_VIDEO_HEIGHT_PX))
            .relative()
            .overflow_hidden()
            .bg(if self.native_video_ready {
                ca(TRANSPARENT)
            } else {
                c(PURE_BLACK)
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.send_control(Control::Pause);
                cx.notify();
            }))
            .tip("Click to play/pause")
            .child(if self.native_video_ready {
                div().size_full().into_any_element()
            } else if let Some(frame) = &self.frame {
                img(frame.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(ca(FG_SECONDARY))
                    .child("Loading video…")
                    .into_any_element()
            });

        let progress_bar = div()
            .w_full()
            .h(sp(3.))
            .bg(ca(PROGRESS_TRACK))
            .child(div().h_full().w(relative(pct)).bg(c(ACCENT)));

        let pip_btn =
            |id: &'static str, ic: &'static [u8], tip: &'static str, action: fn(&mut Session)| {
                div()
                    .id(id)
                    .size(sp(28.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_HOVER)))
                    .child(icons::icon(ic, 15., cha(FG_PRIMARY)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        action(s);
                        cx.notify();
                    }))
                    .tip(tip)
            };

        let controls = div()
            .w_full()
            .h(sp(PIP_CONTROL_BAR_HEIGHT_PX))
            .px(sp(10.))
            .bg(glass_modal_bg())
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .truncate()
                            .child(title),
                    )
                    .child(div().text_xs().text_color(ca(FG_TERTIARY)).child(format!(
                        "{} / {}",
                        clock(entry.position),
                        clock(entry.duration)
                    ))),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap(sp(2.))
                    .child(pip_btn(
                        "pip-play-pause",
                        if paused { icons::PLAY } else { icons::PAUSE },
                        if paused { "Resume" } else { "Pause" },
                        |s| s.send_control(Control::Pause),
                    ))
                    .child(pip_btn(
                        "pip-mute",
                        if muted {
                            icons::VOLUME_MUTE
                        } else {
                            icons::VOLUME_HIGH
                        },
                        if muted { "Unmute" } else { "Mute" },
                        |s| s.send_control(Control::ToggleMute),
                    ))
                    .child(pip_btn("pip-corner", icons::PIP, "Move PiP corner", |s| {
                        s.cycle_pip_corner()
                    }))
                    .child(pip_btn(
                        "pip-expand",
                        icons::MAXIMIZE,
                        "Return to full player (P)",
                        |s| s.toggle_pip(),
                    ))
                    .child(pip_btn("pip-close", icons::CLOSE, "Stop playback", |s| {
                        s.stop_playback()
                    })),
            );

        let mut card = div()
            .id("pip-mini-player")
            .absolute()
            .w(sp(PIP_VIDEO_WIDTH_PX))
            .rounded(sp(14.))
            .overflow_hidden()
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .flex()
            .flex_col()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(video_area)
            .child(progress_bar)
            .child(controls);

        card = match self.player_pip_corner {
            PipCorner::BottomRight => card.bottom(sp(PIP_MARGIN_PX)).right(sp(PIP_MARGIN_PX)),
            PipCorner::BottomLeft => card.bottom(sp(PIP_MARGIN_PX)).left(sp(PIP_MARGIN_PX)),
            PipCorner::TopRight => card.top(sp(PIP_TOP_MARGIN_PX)).right(sp(PIP_MARGIN_PX)),
            PipCorner::TopLeft => card.top(sp(PIP_TOP_MARGIN_PX)).left(sp(PIP_MARGIN_PX)),
        };

        Some(card)
    }
}
