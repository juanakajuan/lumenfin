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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualGridSlice {
    pub start_row: usize,
    pub end_row: usize,
    pub start_index: usize,
    pub end_index: usize,
    pub top_spacer: f32,
    pub bottom_spacer: f32,
}

impl VirtualGridSlice {
    pub fn compute(
        total_items: usize,
        cols: usize,
        row_card_height: f32,
        row_gap: f32,
        scroll_y_logical: f32,
        viewport_h_logical: f32,
        overscan_rows: usize,
    ) -> Self {
        if total_items == 0 || cols == 0 {
            return Self {
                start_row: 0,
                end_row: 0,
                start_index: 0,
                end_index: 0,
                top_spacer: 0.0,
                bottom_spacer: 0.0,
            };
        }
        let total_rows = total_items.div_ceil(cols);
        let stride = (row_card_height + row_gap).max(1.0);
        let total_h = (total_rows as f32) * row_card_height
            + (total_rows.saturating_sub(1) as f32) * row_gap;
        let vp_h = viewport_h_logical.max(stride);
        let max_scroll = (total_h - vp_h).max(0.0);
        let clamped_scroll = scroll_y_logical.clamp(0.0, max_scroll);
        let first_visible = (clamped_scroll / stride).floor().max(0.0) as usize;
        let last_visible_excl = ((clamped_scroll + vp_h) / stride).ceil().max(1.0) as usize;
        let start_row = first_visible.saturating_sub(overscan_rows).min(total_rows);
        let end_row = last_visible_excl
            .saturating_add(overscan_rows)
            .min(total_rows);
        let start_index = (start_row * cols).min(total_items);
        let end_index = (end_row * cols).min(total_items);
        let top_spacer = (start_row as f32) * stride;
        let bottom_spacer = (total_rows.saturating_sub(end_row) as f32) * stride;
        Self {
            start_row,
            end_row,
            start_index,
            end_index,
            top_spacer,
            bottom_spacer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualListSlice {
    pub start_index: usize,
    pub end_index: usize,
    pub top_spacer: f32,
    pub bottom_spacer: f32,
    pub total_height: f32,
}

impl VirtualListSlice {
    pub fn compute(
        total_items: usize,
        section_top: f32,
        item_height: f32,
        item_gap: f32,
        scroll_y_logical: f32,
        viewport_h_logical: f32,
        overscan_items: usize,
    ) -> Self {
        if total_items == 0 {
            return Self {
                start_index: 0,
                end_index: 0,
                top_spacer: 0.0,
                bottom_spacer: 0.0,
                total_height: 0.0,
            };
        }
        let stride = (item_height + item_gap).max(1.0);
        let total_height = (total_items as f32) * item_height
            + (total_items.saturating_sub(1) as f32) * item_gap;
        let overscan_px = (overscan_items as f32) * stride;
        let vis_top = scroll_y_logical - overscan_px - section_top;
        let vis_bot = scroll_y_logical + viewport_h_logical + overscan_px - section_top;
        if vis_bot <= 0.0 || vis_top >= total_height {
            return Self {
                start_index: 0,
                end_index: 0,
                top_spacer: total_height,
                bottom_spacer: 0.0,
                total_height,
            };
        }
        let start_index = (vis_top.max(0.0) / stride).floor() as usize;
        let start_index = start_index.min(total_items);
        let end_index = ((vis_bot.max(0.0) / stride).ceil() as usize).min(total_items);
        let top_spacer = (start_index as f32) * stride;
        let bottom_spacer = (total_items.saturating_sub(end_index) as f32) * stride;
        Self {
            start_index,
            end_index,
            top_spacer,
            bottom_spacer,
            total_height,
        }
    }
}

pub fn scroll_viewport_y(handle: &ScrollHandle, scale: f32, fallback_height: f32) -> (f32, f32) {
    let scale = scale.max(0.5);
    let scroll_y = (-f32::from(handle.offset().y)).max(0.0) / scale;
    let bounds_h = f32::from(handle.bounds().size.height);
    let viewport_h = if bounds_h > 1.0 {
        bounds_h / scale
    } else {
        fallback_height.max(320.0)
    };
    (scroll_y, viewport_h)
}

pub fn scroll_viewport_x(handle: &ScrollHandle, scale: f32, fallback_width: f32) -> (f32, f32) {
    let scale = scale.max(0.5);
    let scroll_x = (-f32::from(handle.offset().x)).max(0.0) / scale;
    let bounds_w = f32::from(handle.bounds().size.width);
    let viewport_w = if bounds_w > 1.0 {
        bounds_w / scale
    } else {
        fallback_width.max(320.0)
    };
    (scroll_x, viewport_w)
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
        self.flush_stale_frames(cx);
        self.arm_toast_timer(cx);
        self.sync_spotlight_autoplay(cx);
        if self.screen.page == Page::Settings
            && self.screen.settings_section == crate::app::SettingsSection::Streaming
        {
            self.ensure_engine_started();
        }
        self.sync_background_timers(cx);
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
    use super::{GridLayout, VirtualGridSlice, VirtualListSlice};

    #[test]
    fn virtual_grid_slice_bounds_items_and_preserves_total_height() {
        let empty = VirtualGridSlice::compute(0, 7, 280.0, 16.0, 0.0, 700.0, 2);
        assert_eq!(empty.start_index, 0);
        assert_eq!(empty.end_index, 0);

        let top = VirtualGridSlice::compute(601, 7, 280.0, 16.0, 0.0, 700.0, 2);
        assert_eq!(top.start_row, 0);
        assert_eq!(top.end_row, 5);
        assert_eq!(top.start_index, 0);
        assert_eq!(top.end_index, 35);
        assert_eq!(top.top_spacer, 0.0);
        let total_rows = 601usize.div_ceil(7);
        let expected_total_h =
            (total_rows as f32) * 280.0 + ((total_rows - 1) as f32) * 16.0;
        let vis_rows = top.end_row - top.start_row;
        let vis_h = (vis_rows as f32) * 280.0 + ((vis_rows - 1) as f32) * 16.0;
        assert!((top.top_spacer + vis_h + top.bottom_spacer - expected_total_h).abs() < 0.01);

        let mid = VirtualGridSlice::compute(601, 7, 280.0, 16.0, 6000.0, 700.0, 2);
        assert!(mid.start_row > 10);
        assert!(mid.end_row < total_rows);
        let mid_vis = mid.end_row - mid.start_row;
        let mid_vis_h = (mid_vis as f32) * 280.0 + ((mid_vis - 1) as f32) * 16.0;
        assert!((mid.top_spacer + mid_vis_h + mid.bottom_spacer - expected_total_h).abs() < 0.01);

        let clamped = VirtualGridSlice::compute(10, 7, 280.0, 16.0, 50000.0, 700.0, 2);
        assert_eq!(clamped.start_index, 0);
        assert_eq!(clamped.end_index, 10);
    }

    #[test]
    fn virtual_list_slice_skips_offscreen_sections_and_preserves_height() {
        let offscreen = VirtualListSlice::compute(300, 5000.0, 78.0, 10.0, 0.0, 600.0, 4);
        assert_eq!(offscreen.start_index, 0);
        assert_eq!(offscreen.end_index, 0);
        assert!((offscreen.top_spacer - offscreen.total_height).abs() < 0.01);

        let visible = VirtualListSlice::compute(300, 0.0, 78.0, 10.0, 0.0, 600.0, 4);
        assert_eq!(visible.start_index, 0);
        assert!(visible.end_index <= 15);
        assert!(visible.bottom_spacer > 0.0);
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
