pub mod addons_settings;
pub mod board;
pub mod components;
pub mod details;
pub mod discover_library;
pub mod icons;
pub(crate) mod input;
pub mod modals;
pub mod nav;
pub mod player;
pub(crate) mod search;
pub(crate) mod spotlight;
pub mod theme;
mod watch_stats;

use crate::{ActiveInput, Dropdown, Modal, Page, Session, player::Control, store::NavStyle};
use components::TooltipExt;
use gpui::{prelude::*, *};
use theme::*;

const TOP_NAV_INSET: f32 = 76.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLayout {
    pub cols: usize,
    pub card_width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtWindowOverscan {
    pub before: usize,
    pub after: usize,
    pub keep_extra: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtViewportWindow {
    pub visible_start: usize,
    pub visible_end: usize,
    pub preload_start: usize,
    pub preload_end: usize,
    pub keep_start: usize,
    pub keep_end: usize,
}

impl ArtViewportWindow {
    pub fn empty() -> Self {
        Self {
            visible_start: 0,
            visible_end: 0,
            preload_start: 0,
            preload_end: 0,
            keep_start: 0,
            keep_end: 0,
        }
    }

    pub fn for_grid(
        total_items: usize,
        cols: usize,
        row_pitch_px: f32,
        scroll_top_px: f32,
        viewport_h_px: f32,
        overscan: ArtWindowOverscan,
    ) -> Self {
        if total_items == 0 {
            return Self::empty();
        }
        let cols = cols.max(1);
        let total_rows = total_items.div_ceil(cols);
        let pitch = if row_pitch_px.is_finite() && row_pitch_px > 1.0 {
            row_pitch_px
        } else {
            240.0
        };
        let top = if scroll_top_px.is_finite() {
            scroll_top_px.max(0.0)
        } else {
            0.0
        };
        let vp_h = if viewport_h_px.is_finite() && viewport_h_px > 1.0 {
            viewport_h_px
        } else {
            900.0
        };
        let first_vis_row = ((top / pitch).floor() as usize).min(total_rows);
        let last_vis_row = (((top + vp_h) / pitch).ceil() as usize)
            .max(first_vis_row.saturating_add(1))
            .min(total_rows);
        let preload_start_row = first_vis_row.saturating_sub(overscan.before);
        let preload_end_row = last_vis_row.saturating_add(overscan.after).min(total_rows);
        let keep_start_row = preload_start_row.saturating_sub(overscan.keep_extra);
        let keep_end_row = preload_end_row
            .saturating_add(overscan.keep_extra)
            .min(total_rows);

        Self {
            visible_start: first_vis_row.saturating_mul(cols).min(total_items),
            visible_end: last_vis_row.saturating_mul(cols).min(total_items),
            preload_start: preload_start_row.saturating_mul(cols).min(total_items),
            preload_end: preload_end_row.saturating_mul(cols).min(total_items),
            keep_start: keep_start_row.saturating_mul(cols).min(total_items),
            keep_end: keep_end_row.saturating_mul(cols).min(total_items),
        }
    }

    pub fn for_linear(
        total_items: usize,
        item_pitch_px: f32,
        scroll_offset_px: f32,
        viewport_extent_px: f32,
        overscan: ArtWindowOverscan,
    ) -> Self {
        Self::for_grid(
            total_items,
            1,
            item_pitch_px,
            scroll_offset_px,
            viewport_extent_px,
            overscan,
        )
    }

    pub fn request_indices(self) -> impl Iterator<Item = usize> {
        (self.visible_start..self.visible_end)
            .chain(self.visible_end..self.preload_end)
            .chain(self.preload_start..self.visible_start)
    }

    pub fn should_paint(self, idx: usize) -> bool {
        idx >= self.keep_start && idx < self.keep_end
    }
}

impl GridLayout {
    pub fn compute(
        avail: f32,
        target_width: f32,
        gap: f32,
        min_cols: usize,
        max_cols: usize,
        min_card_width: f32,
    ) -> Self {
        let avail = avail.max(0.0);
        let cols =
            (((avail + gap) / (target_width + gap)).round() as usize).clamp(min_cols, max_cols);
        let card_width =
            ((avail - (cols.saturating_sub(1) as f32) * gap) / (cols as f32)).max(min_card_width);
        Self { cols, card_width }
    }
}

fn bleeds_under_top_nav(page: Page, show_spotlight: bool) -> bool {
    page == Page::Details || (page == Page::Board && show_spotlight)
}

fn with_navigation(mut root: Stateful<Div>, cx: &Context<Session>) -> Stateful<Div> {
    for direction in [NavigationDirection::Back, NavigationDirection::Forward] {
        root = root.on_mouse_down(
            MouseButton::Navigate(direction),
            cx.listener(move |s, _, _, cx| {
                if s.handle_nav_direction(direction) {
                    cx.notify();
                }
            }),
        );
    }
    root
}

impl Session {
    fn render_toast(&self, toast_bottom: f32, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let toast_text = self
            .toast
            .as_ref()
            .filter(|s| !s.is_empty())
            .or_else(|| (!self.status.is_empty()).then_some(&self.status))
            .cloned();
        toast_text.map(|msg| {
            div()
                .id("toast-banner")
                .absolute()
                .bottom(sp(toast_bottom))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(components::toast_banner_pill(
                    "toast-pill",
                    msg,
                    cx,
                    |s, _| s.dismiss_toast(),
                ))
        })
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.begin_art_frame();
        self.flush_stale_frames(cx);
        self.arm_toast_timer(cx);
        self.sync_spotlight_autoplay(cx);
        self.sync_window_background(window);
        self.sync_video_geometry(window);
        let scale = self.ui_scale_factor();
        window.set_rem_size(px(BASE_REM_PX * scale));

        if self.profile_lock.is_locked() {
            let toast = self.render_toast(22., cx);
            return div()
                .id("lock-gate-root")
                .relative()
                .size_full()
                .bg(page_bg())
                .text_color(ca(FG_PRIMARY))
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key))
                .child(self.render_profile_lock_gate(cx))
                .children(toast);
        }

        if self.is_in_player() {
            let root = div()
                .id("player-root")
                .size_full()
                .text_color(ca(FG_PRIMARY))
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key))
                .map(|root| with_navigation(root, cx));
            let root = if self.native_video_ready {
                root
            } else {
                root.bg(c(PURE_BLACK))
            };
            return root.child(self.render_player(window, cx));
        }

        let page = self.screen.page;
        let viewport = window.viewport_size();
        let vw = viewport.width;
        let vh = viewport.height;
        let standard = self.data.nav_style == NavStyle::Standard;
        let full_bleed = matches!(page, Page::Details | Page::UserProfiles);
        let side_offset = if standard && !full_bleed { 84.0 } else { 0.0 };
        let content_width = (f32::from(vw) / scale - side_offset).max(0.0);
        let content_height = (f32::from(vh) / scale - TOP_NAV_INSET).max(0.0);
        let hero_width = content_width.max(320.0);
        let board_grid = GridLayout::compute(content_width - 64.0, 162.0, 16.0, 2, 24, 110.0);
        let board_cw = GridLayout::compute(content_width - 64.0, 288.0, 14.0, 1, 16, 200.0);
        let library_grid = GridLayout::compute(content_width - 56.0, 162.0, 16.0, 2, 24, 110.0);
        let library_cw = GridLayout::compute(content_width - 56.0, 288.0, 14.0, 1, 16, 200.0);
        let discover_grid =
            GridLayout::compute(content_width - 380.0 - 48.0, 152.0, 16.0, 2, 24, 110.0);

        let body = match page {
            Page::Board => self.render_board(
                board_grid.cols,
                board_grid.card_width,
                board_cw.cols,
                board_cw.card_width,
                hero_width,
                content_height,
                cx,
            ),
            Page::Discover => self.render_discover(discover_grid, content_height, cx),
            Page::WatchStats => self.render_watch_stats(content_width, cx),
            Page::Library => self.render_library(false, library_grid, content_height, cx),
            Page::ContinueWatching => self.render_library(true, library_cw, content_height, cx),
            Page::Calendar => self.render_calendar(content_width, content_height, cx),
            Page::Addons => self.render_addons(cx),
            Page::Settings => self.render_settings(cx),
            Page::Search => self.render_search(board_grid, content_height, cx),
            Page::Details => self.render_details(cx),
            Page::Downloads => self.render_downloads(cx),
            Page::UserProfiles => self.render_user_profiles(cx),
        };

        let top_pad = if bleeds_under_top_nav(page, self.data.show_spotlight) {
            sp(0.)
        } else {
            sp(TOP_NAV_INSET)
        };

        let main_area = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .pt(top_pad)
            .child(body);

        let ext_bar = if self.data.external_player
            && let Some(e) = &self.playing
        {
            let paused = self.playback_state.paused;
            let left_inset = if standard && !full_bleed { 100. } else { 24. };
            Some(
                div()
                    .id("ext-mpv-bar")
                    .absolute()
                    .bottom(sp(16.))
                    .left(sp(left_inset))
                    .right(sp(24.))
                    .px(sp(18.))
                    .py(sp(12.))
                    .rounded(sp(14.))
                    .bg(glass_modal_bg())
                    .border_1()
                    .border_color(c(ACCENT))
                    .shadow(glass_shadow_lg())
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(sp(12.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        components::row()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(12.))
                            .child(icons::icon(
                                if paused { icons::PAUSE } else { icons::PLAY },
                                16.,
                                if paused { ch(WARNING) } else { ch(ACTION) },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!(
                                        "{}: {} · {} / {}",
                                        if paused {
                                            "Paused in external mpv"
                                        } else {
                                            "Playing in external mpv"
                                        },
                                        e.meta.name,
                                        components::clock(e.position),
                                        components::clock(e.duration)
                                    )),
                            ),
                    )
                    .child(
                        components::row()
                            .flex_shrink_0()
                            .gap(sp(8.))
                            .child(
                                components::surface_pill_btn(
                                    "ext-pause",
                                    None,
                                    if paused { "Resume" } else { "Pause" },
                                    cx,
                                    |s, _| s.send_control(Control::Pause),
                                )
                                .tip(if paused {
                                    "Resume playback in external mpv"
                                } else {
                                    "Pause playback in external mpv"
                                }),
                            )
                            .child(
                                components::surface_pill_btn(
                                    "ext-stop",
                                    None,
                                    "Stop",
                                    cx,
                                    |s, _| s.stop_playback(),
                                )
                                .tip("Stop external mpv playback"),
                            ),
                    ),
            )
        } else {
            None
        };

        let update_bottom = if ext_bar.is_some() { 92. } else { 22. };
        let update_banner = self.update_watch.banner_visible().then(|| {
            div()
                .id("update-banner-wrap")
                .absolute()
                .bottom(sp(update_bottom))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("update-banner")
                        .max_w(sp(560.))
                        .pl(sp(16.))
                        .pr(sp(10.))
                        .py(sp(9.))
                        .rounded_full()
                        .bg(glass_modal_bg())
                        .border_1()
                        .border_color(c(ACCENT))
                        .shadow(glass_shadow_lg())
                        .occlude()
                        .flex()
                        .items_center()
                        .gap(sp(12.))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(icons::icon(icons::REFRESH, 16., ch(ACCENT)))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child("New changes installed · Restart to apply"),
                        )
                        .child(
                            div()
                                .id("update-restart-btn")
                                .h(sp(32.))
                                .px(sp(14.))
                                .rounded_full()
                                .bg(c(ACCENT))
                                .hover(|s| s.bg(c(ACCENT_HOVER)))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cha(FG_PRIMARY))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(sp(6.))
                                .cursor_pointer()
                                .child(icons::icon(icons::REFRESH, 13., cha(FG_PRIMARY)))
                                .child("Restart")
                                .on_click(cx.listener(|s, _, window, cx| {
                                    cx.stop_propagation();
                                    s.restart_for_update(window, cx);
                                }))
                                .tip("Restart Lumenfin to apply the installed update"),
                        )
                        .child(
                            div()
                                .id("update-dismiss-btn")
                                .size(sp(28.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                                .child(icons::icon(icons::CLOSE, 14., cha(FG_SECONDARY)))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    cx.stop_propagation();
                                    if s.dismiss_update_banner() {
                                        cx.notify();
                                    }
                                }))
                                .tip("Dismiss until the next update"),
                        ),
                )
        });

        let toast_bottom = 22.
            + if ext_bar.is_some() { 70. } else { 0. }
            + if update_banner.is_some() { 64. } else { 0. };
        let toast = self.render_toast(toast_bottom, cx);
        let modal = self.render_modal(cx);

        div()
            .id("root")
            .relative()
            .size_full()
            .bg(page_bg())
            .text_color(ca(FG_PRIMARY))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, _, _, cx| {
                    if s.card_context_menu.is_some() {
                        s.card_context_menu = None;
                        cx.notify();
                    }
                }),
            )
            .map(|root| with_navigation(root, cx))
            .on_click(cx.listener(|s, _, _, cx| {
                s.record_profile_activity();
                let mut changed = false;
                if s.card_context_menu.is_some() {
                    s.card_context_menu = None;
                    changed = true;
                }
                if s.dropdown != Dropdown::None {
                    s.dropdown = Dropdown::None;
                    changed = true;
                }
                if s.modal == Modal::None
                    && s.active_input != ActiveInput::None
                    && s.screen.page != Page::Search
                {
                    s.active_input = ActiveInput::None;
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            }))
            .child(
                div()
                    .size_full()
                    .flex()
                    .when(standard && !full_bleed, |d| {
                        d.child(self.render_standard_side_rail(cx))
                    })
                    .child(main_area),
            )
            .child(self.render_nav_chrome(window, cx))
            .children(ext_bar)
            .children(self.render_pip_overlay(cx))
            .when(self.dev_launch, |root| {
                root.child(
                    div()
                        .absolute()
                        .bottom(sp(8.))
                        .right(sp(12.))
                        .px(sp(8.))
                        .py(sp(3.))
                        .rounded(sp(6.))
                        .bg(c(NOTICE))
                        .text_color(c(NOTICE_FG))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .child("DEV"),
                )
            })
            .children(update_banner)
            .children(toast)
            .children(self.render_card_context_menu(window, cx))
            .children(modal)
    }
}

#[cfg(test)]
mod tests {
    use super::{ArtViewportWindow, ArtWindowOverscan, GridLayout};

    #[test]
    fn art_viewport_window_prioritizes_visible_items_and_bounds_overscan() {
        let overscan = ArtWindowOverscan {
            before: 2,
            after: 4,
            keep_extra: 2,
        };
        let top = ArtViewportWindow::for_grid(600, 7, 300.0, 0.0, 620.0, overscan);
        assert_eq!((top.visible_start, top.visible_end), (0, 21));
        assert_eq!((top.preload_start, top.preload_end), (0, 49));
        assert_eq!((top.keep_start, top.keep_end), (0, 63));
        let top_order: Vec<usize> = top.request_indices().collect();
        assert_eq!(&top_order[..21], &(0..21).collect::<Vec<_>>()[..]);
        assert_eq!(&top_order[21..], &(21..49).collect::<Vec<_>>()[..]);

        let mid = ArtViewportWindow::for_grid(600, 7, 300.0, 6000.0, 600.0, overscan);
        assert_eq!((mid.visible_start, mid.visible_end), (140, 154));
        assert_eq!((mid.preload_start, mid.preload_end), (126, 182));
        assert!(mid.should_paint(112));
        assert!(!mid.should_paint(0));
        assert!(!mid.should_paint(599));
        let mid_order: Vec<usize> = mid.request_indices().collect();
        assert_eq!(mid_order[0], 140);
        assert_eq!(mid_order[13], 153);
        assert_eq!(mid_order[14], 154);
        assert_eq!(*mid_order.last().unwrap(), 139);
    }

    #[test]
    fn grid_layout_fills_available_width_without_right_gap_or_overflow() {
        let presets = [
            (162.0, 16.0, 2, 24, 110.0),
            (288.0, 14.0, 1, 16, 200.0),
            (152.0, 16.0, 2, 24, 110.0),
        ];
        for (target, gap, min_cols, max_cols, min_card) in presets {
            for vw in (640..=3840).step_by(17) {
                let avail = vw as f32;
                let layout = GridLayout::compute(avail, target, gap, min_cols, max_cols, min_card);
                assert!(layout.cols >= min_cols && layout.cols <= max_cols);
                assert!(layout.card_width >= min_card);
                let row_span =
                    layout.cols as f32 * layout.card_width + (layout.cols - 1) as f32 * gap;
                assert!(
                    (avail - row_span).abs() <= 0.05,
                    "row mismatch for avail={avail}: span={row_span} cols={} w={}",
                    layout.cols,
                    layout.card_width
                );
            }
        }
    }

    #[test]
    fn grid_layout_library_1280_and_2560_scaled_130_compute_exact_tracks() {
        let g1280 = GridLayout::compute(1280.0 - 56.0, 162.0, 16.0, 2, 24, 110.0);
        assert_eq!(g1280.cols, 7);
        let span1280 = g1280.cols as f32 * g1280.card_width + (g1280.cols - 1) as f32 * 16.0;
        assert!(((1280.0 - 56.0) - span1280).abs() < 0.01);

        let avail_2560_130 = 2560.0 / 1.3 - 56.0;
        let g2560 = GridLayout::compute(avail_2560_130, 162.0, 16.0, 2, 24, 110.0);
        assert_eq!(g2560.cols, 11);
        let span2560 = g2560.cols as f32 * g2560.card_width + (g2560.cols - 1) as f32 * 16.0;
        assert!((avail_2560_130 - span2560).abs() < 0.01);
    }
}
