use super::open_discover_series;
use crate::{
    ArtBucket, Page, Session, WatchlistView,
    calendar::{self, CalendarEpisode},
    ui::{VirtualListSlice, components::*, icons, scroll_viewport_y, theme::*},
};
use chrono::{Datelike, Local, NaiveDate};
use gpui::{prelude::*, *};
use std::collections::BTreeMap;

const CALENDAR_ROW_MIN_H: f32 = 100.0;
const CALENDAR_GRID_GAP: f32 = 4.0;
const CALENDAR_RIGHT_PANEL_W: f32 = 380.0;
const CALENDAR_PAGE_PAD_X: f32 = 56.0;
const CALENDAR_COLUMN_GAP: f32 = 20.0;
const CALENDAR_VERTICAL_CHROME: f32 = 116.0;
pub(super) const CALENDAR_POSTER_MIN_H: f32 = 42.0;
pub(super) const CALENDAR_POSTER_MAX_H: f32 = 126.0;
const CALENDAR_OVERFLOW_PILL_W: f32 = 32.0;
const CALENDAR_SIDE_CARD_HEIGHT: f32 = 78.0;
const CALENDAR_SIDE_GAP: f32 = 10.0;
const CALENDAR_SIDE_HEADER_HEIGHT: f32 = 28.0;
const CALENDAR_SIDE_EMPTY_HEIGHT: f32 = 44.0;
const CALENDAR_SIDE_OVERSCAN_ITEMS: usize = 4;

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTH_SHORTS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CalendarPosterLayout {
    pub(super) shown: usize,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalendarCellMetrics {
    pub(super) cell_padding: f32,
    pub(super) cell_gap: f32,
    pub(super) cell_inner_width: f32,
    pub(super) max_poster_height: f32,
    pub(super) poster_gap: f32,
}

impl CalendarCellMetrics {
    pub(super) fn compute(content_width: f32, content_height: f32, week_rows: usize) -> Self {
        let rows = week_rows.max(1) as f32;
        let left_w =
            (content_width - CALENDAR_PAGE_PAD_X - CALENDAR_COLUMN_GAP - CALENDAR_RIGHT_PANEL_W)
                .max(0.0);
        let cell_w = ((left_w - 6.0 * CALENDAR_GRID_GAP) / 7.0).max(64.0);
        let grid_h = (content_height - CALENDAR_VERTICAL_CHROME).max(0.0);
        let row_h = ((grid_h - (rows - 1.0) * CALENDAR_GRID_GAP) / rows).max(CALENDAR_ROW_MIN_H);

        let spacious = row_h >= 120.0;
        let cell_padding = if spacious { 8.0 } else { 6.0 };
        let cell_gap = if spacious { 6.0 } else { 5.0 };
        let poster_gap = if spacious { 6.0 } else { 4.0 };
        let cell_inner_width = (cell_w - 2.0 * cell_padding - 4.0).max(32.0);
        let chrome_h = 2.0 * cell_padding + 4.0 + 24.0 + 6.0 + 2.0 * cell_gap + 4.0;
        let max_poster_height =
            (row_h - chrome_h).clamp(CALENDAR_POSTER_MIN_H, CALENDAR_POSTER_MAX_H);

        Self {
            cell_padding,
            cell_gap,
            cell_inner_width,
            max_poster_height,
            poster_gap,
        }
    }

    fn poster_dims(self, avail_w_each: f32) -> (f32, f32, f32) {
        let max_h = self.max_poster_height.floor().max(CALENDAR_POSTER_MIN_H);
        let width = (max_h * (2.0 / 3.0)).min(avail_w_each).floor().max(28.0);
        let height = (width * 1.5).round().clamp(CALENDAR_POSTER_MIN_H, max_h);
        let radius = if height >= 72.0 { 8.0 } else { 6.0 };
        (width, height, radius)
    }

    pub(super) fn multi_poster_layout(self, episode_count: usize) -> CalendarPosterLayout {
        if episode_count == 0 {
            return CalendarPosterLayout {
                shown: 0,
                width: 28.0,
                height: CALENDAR_POSTER_MIN_H,
                radius: 6.0,
            };
        }
        if episode_count <= 3 {
            let count_f = episode_count as f32;
            let avail_each = (self.cell_inner_width - (count_f - 1.0) * self.poster_gap) / count_f;
            if avail_each >= 28.0 {
                let (width, height, radius) = self.poster_dims(avail_each);
                return CalendarPosterLayout {
                    shown: episode_count,
                    width,
                    height,
                    radius,
                };
            }
        }
        for shown in (1..=episode_count.min(3)).rev() {
            let shown_f = shown as f32;
            let avail_each =
                (self.cell_inner_width - CALENDAR_OVERFLOW_PILL_W - shown_f * self.poster_gap)
                    / shown_f;
            if avail_each >= 28.0 {
                let (width, height, radius) = self.poster_dims(avail_each);
                return CalendarPosterLayout {
                    shown,
                    width,
                    height,
                    radius,
                };
            }
        }
        let (width, height, radius) = self.poster_dims(28.0);
        CalendarPosterLayout {
            shown: 1,
            width,
            height,
            radius,
        }
    }
}

fn month_name(month: u32) -> &'static str {
    MONTH_NAMES
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("")
}

fn month_short(month: u32) -> &'static str {
    MONTH_SHORTS
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("")
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|d| d.pred_opt())
        .map_or(30, |d| d.day())
}

fn relative_date_label(date: NaiveDate, today: NaiveDate) -> String {
    match date.signed_duration_since(today).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ => format!("{} {}", month_short(date.month()), date.day()),
    }
}

fn empty_calendar_cell() -> AnyElement {
    div()
        .h_full()
        .rounded(sp(10.))
        .bg(ca(CELL_EMPTY_BG))
        .into_any_element()
}

fn surface_box(radius: f32) -> Div {
    div()
        .rounded(sp(radius))
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
}

fn legend_item(dot_color: Rgba, label: &'static str) -> Div {
    row()
        .gap(sp(5.))
        .child(div().size(sp(7.)).rounded_full().bg(dot_color))
        .child(muted(label))
}

fn episode_status_colors(watched: bool, is_future: bool) -> (Rgba, Rgba, Rgba) {
    if watched {
        (c(ACTION), ca(ACTION_SOFT), ca(CALENDAR_WATCHED_PILL_BG))
    } else if is_future {
        (c(NOTICE), ca(WARNING_SOFT), ca(CALENDAR_UPCOMING_PILL_BG))
    } else {
        (c(ACCENT), ca(ACCENT_SOFT), ca(CALENDAR_AIRED_PILL_BG))
    }
}

fn calendar_day_badge(day: u32, is_today: bool, is_selected: bool, on_art: bool) -> Div {
    let text = day.to_string();
    if is_today {
        div()
            .size(sp(24.))
            .rounded_full()
            .bg(c(ACCENT))
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .font_weight(FontWeight::BOLD)
            .text_color(c(ON_MEDIA_FG))
            .child(text)
    } else if on_art {
        div()
            .h(sp(24.))
            .px(sp(6.))
            .rounded_full()
            .bg(ca(ON_MEDIA_BADGE_BG))
            .flex()
            .items_center()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(ON_MEDIA_FG))
            .child(text)
    } else {
        div()
            .h(sp(24.))
            .px(sp(4.))
            .flex()
            .items_center()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ca(if is_selected {
                FG_PRIMARY
            } else {
                FG_SECONDARY
            }))
            .child(text)
    }
}

fn status_count_pill(bg: Rgba, fg: Rgba, label: String) -> Div {
    div()
        .px(sp(6.))
        .py(sp(1.))
        .rounded_full()
        .bg(bg)
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(fg)
        .child(label)
}

fn shift_calendar_month(s: &mut Session, delta: i32) {
    if delta < 0 {
        if s.screen.calendar_month <= 1 {
            s.screen.calendar_month = 12;
            s.screen.calendar_year -= 1;
        } else {
            s.screen.calendar_month -= 1;
        }
    } else if s.screen.calendar_month >= 12 {
        s.screen.calendar_month = 1;
        s.screen.calendar_year += 1;
    } else {
        s.screen.calendar_month += 1;
    }
    let max_d = days_in_month(s.screen.calendar_year, s.screen.calendar_month);
    s.screen.calendar_selected_day = s.screen.calendar_selected_day.clamp(1, max_d);
}

struct CalendarGridParams<'a> {
    year: i32,
    month: u32,
    total_days: u32,
    selected_day: u32,
    leading_blanks: usize,
    today: NaiveDate,
    metrics: CalendarCellMetrics,
    episodes_by_day: &'a BTreeMap<u32, Vec<CalendarEpisode>>,
}

struct CalendarSidePanelParams<'a> {
    year: i32,
    month: u32,
    selected_day: u32,
    today: NaiveDate,
    content_height: f32,
    has_library_series: bool,
    episodes_by_day: &'a BTreeMap<u32, Vec<CalendarEpisode>>,
    upcoming_eps: &'a [CalendarEpisode],
    recent_eps: &'a [CalendarEpisode],
}

impl Session {
    pub fn render_calendar(
        &mut self,
        content_width: f32,
        content_height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let year = self.screen.calendar_year;
        let month = self.screen.calendar_month.clamp(1, 12);
        let total_days = days_in_month(year, month);
        let selected_day = self.screen.calendar_selected_day.clamp(1, total_days);
        let today = Local::now().date_naive();
        let first_date = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(today);
        let leading_blanks = first_date.weekday().num_days_from_monday() as usize;
        let selected_date = NaiveDate::from_ymd_opt(year, month, selected_day);

        let calendar_series = self.data.calendar_series();
        let has_library_series = !calendar_series.is_empty();
        let episodes_by_day =
            calendar::collect_month_episodes(&calendar_series, &self.data.history, year, month);
        let (upcoming_all, recent_all) =
            calendar::collect_upcoming_and_recent(&calendar_series, &self.data.history, today, 14);
        let upcoming_eps: Vec<CalendarEpisode> = upcoming_all
            .into_iter()
            .filter(|ep| Some(ep.released) != selected_date)
            .collect();
        let recent_eps: Vec<CalendarEpisode> = recent_all
            .into_iter()
            .filter(|ep| Some(ep.released) != selected_date)
            .collect();

        let used_cells = leading_blanks + total_days as usize;
        let trailing_blanks = (7 - (used_cells % 7)) % 7;
        let week_rows = ((used_cells + trailing_blanks) / 7).max(1);
        let metrics = CalendarCellMetrics::compute(content_width, content_height, week_rows);

        let left_col = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(sp(14.))
            .child(self.render_calendar_header(year, month, cx))
            .child(self.render_calendar_grid(
                &CalendarGridParams {
                    year,
                    month,
                    total_days,
                    selected_day,
                    leading_blanks,
                    today,
                    metrics,
                    episodes_by_day: &episodes_by_day,
                },
                cx,
            ));

        let right_panel = self.render_calendar_side_panel(
            &CalendarSidePanelParams {
                year,
                month,
                selected_day,
                today,
                content_height,
                has_library_series,
                episodes_by_day: &episodes_by_day,
                upcoming_eps: &upcoming_eps,
                recent_eps: &recent_eps,
            },
            cx,
        );

        div()
            .size_full()
            .px(sp(28.))
            .pb(sp(24.))
            .flex()
            .gap(sp(20.))
            .child(left_col)
            .child(right_panel)
    }

    fn render_calendar_header(&self, year: i32, month: u32, cx: &Context<Self>) -> Div {
        let month_btn = |id: &'static str, icon: &'static [u8], tip: &'static str, delta: i32| {
            circle_icon_btn(
                id,
                CircleIconButton {
                    diameter: 40.,
                    icon,
                    icon_size: 18.,
                    active: false,
                    tooltip: tip.into(),
                },
                cx,
                move |s, _| shift_calendar_month(s, delta),
            )
        };

        let month_selector = row()
            .flex_shrink_0()
            .gap(sp(10.))
            .child(month_btn(
                "cal-prev-month",
                icons::CHEVRON_BACK,
                "Previous month",
                -1,
            ))
            .child(
                column()
                    .min_w(sp(128.))
                    .px(sp(4.))
                    .items_center()
                    .child(muted(year.to_string()))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .whitespace_nowrap()
                            .child(month_name(month)),
                    ),
            )
            .child(month_btn(
                "cal-next-month",
                icons::CHEVRON_FORWARD,
                "Next month",
                1,
            ));

        let refresh_btn: AnyElement = if self.calendar_loading {
            surface_box(999.)
                .id("cal-refresh-series")
                .h(sp(40.))
                .px(sp(16.))
                .flex()
                .items_center()
                .justify_center()
                .gap(sp(8.))
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ca(FG_TERTIARY))
                .whitespace_nowrap()
                .flex_shrink_0()
                .cursor_default()
                .child(icons::icon(icons::REFRESH, 16., cha(FG_TERTIARY)))
                .child("Syncing…")
                .into_any_element()
        } else {
            surface_pill_btn(
                "cal-refresh-series",
                Some(icons::REFRESH),
                "Refresh",
                cx,
                |s, _| {
                    s.refresh_calendar();
                },
            )
            .tip("Refresh release schedules for followed and in-progress series")
            .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(sp(8.))
            .child(
                surface_pill_btn(
                    "cal-jump-today",
                    Some(icons::CALENDAR_OUTLINE),
                    "Today",
                    cx,
                    |s, _| {
                        let now = Local::now().date_naive();
                        s.screen.calendar_year = now.year();
                        s.screen.calendar_month = now.month();
                        s.screen.calendar_selected_day = now.day();
                    },
                )
                .tip("Jump to today's date"),
            )
            .child(month_selector)
            .child(refresh_btn)
    }

    fn render_calendar_grid(&mut self, params: &CalendarGridParams<'_>, cx: &Context<Self>) -> Div {
        let mut weekday_header = div()
            .w_full()
            .grid()
            .grid_cols(7)
            .gap(sp(CALENDAR_GRID_GAP));
        for label in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
            weekday_header = weekday_header.child(
                div()
                    .py(sp(6.))
                    .flex()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_TERTIARY))
                    .child(label),
            );
        }

        let used_cells = params.leading_blanks + params.total_days as usize;
        let trailing_blanks = (7 - (used_cells % 7)) % 7;
        let total_cells = used_cells + trailing_blanks;
        let week_rows = (total_cells / 7).max(1);

        let mut cells: Vec<AnyElement> = Vec::with_capacity(total_cells);
        for _ in 0..params.leading_blanks {
            cells.push(empty_calendar_cell());
        }
        for day in 1..=params.total_days {
            cells.push(self.render_calendar_day_cell(day, params, cx));
        }
        for _ in 0..trailing_blanks {
            cells.push(empty_calendar_cell());
        }

        let mut day_grid = div()
            .w_full()
            .min_h_full()
            .flex()
            .flex_col()
            .gap(sp(CALENDAR_GRID_GAP));
        let mut cell_iter = cells.into_iter();
        for _ in 0..week_rows {
            let mut week_row = div()
                .w_full()
                .flex_1()
                .min_h(sp(CALENDAR_ROW_MIN_H))
                .grid()
                .grid_cols(7)
                .gap(sp(CALENDAR_GRID_GAP));
            for cell in cell_iter.by_ref().take(7) {
                week_row = week_row.child(cell);
            }
            day_grid = day_grid.child(week_row);
        }

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(sp(6.))
            .child(weekday_header)
            .child(
                div()
                    .id(("cal-grid-scroll", self.generation))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.screen.page_scroll)
                    .child(day_grid),
            )
    }

    fn render_calendar_day_cell(
        &mut self,
        day: u32,
        params: &CalendarGridParams<'_>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_selected = day == params.selected_day;
        let is_today = params.year == params.today.year()
            && params.month == params.today.month()
            && day == params.today.day();
        let cell_date =
            NaiveDate::from_ymd_opt(params.year, params.month, day).unwrap_or(params.today);
        let day_eps = params.episodes_by_day.get(&day);
        let ep_count = day_eps.map_or(0, Vec::len);
        let day_tip = match ep_count {
            0 => format!(
                "{} {}, {} — No episodes",
                month_name(params.month),
                day,
                params.year
            ),
            1 => format!(
                "{} {}, {} — 1 episode",
                month_name(params.month),
                day,
                params.year
            ),
            n => format!(
                "{} {}, {} — {n} episodes",
                month_name(params.month),
                day,
                params.year
            ),
        };
        let border_col = ca(if is_selected {
            BORDER_ACTIVE
        } else {
            TRANSPARENT
        });

        let cell = div()
            .id(("cal-day", day))
            .h_full()
            .rounded(sp(10.))
            .overflow_hidden()
            .border_2()
            .border_color(border_col)
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, _, cx| {
                s.screen.calendar_selected_day = day;
                cx.notify();
            }))
            .tip(day_tip);

        if let Some(ep) = day_eps.and_then(|eps| (eps.len() == 1).then(|| &eps[0])) {
            let (fg, _, dark_pill_bg) =
                episode_status_colors(ep.watched, ep.released > params.today);
            let blur_spoiler = self.data.blur_unwatched && !ep.watched;
            let art: [&Option<String>; 3] = if blur_spoiler {
                [&ep.meta.background, &ep.meta.poster, &None]
            } else {
                [&ep.meta.background, &ep.thumbnail, &ep.meta.poster]
            };

            let top_row = row()
                .w_full()
                .justify_between()
                .child(calendar_day_badge(day, is_today, is_selected, true))
                .child(status_count_pill(
                    dark_pill_bg,
                    fg,
                    format!("S{:02}E{:02}", ep.season, ep.episode),
                ));

            let bottom_info = row()
                .w_full()
                .gap(sp(5.))
                .child(div().size(sp(6.)).flex_shrink_0().rounded_full().bg(fg))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(ON_MEDIA_FG))
                        .truncate()
                        .child(ep.meta.name.clone()),
                );

            return cell
                .relative()
                .bg(c(CARD_BG))
                .hover(move |s| {
                    s.border_color(ca(if is_selected {
                        BORDER_ACTIVE
                    } else {
                        BORDER_MEDIUM
                    }))
                })
                .child(div().absolute().inset_0().child(art_cover_rounded_chain_in(
                    self,
                    &[art[0].as_ref(), art[1].as_ref(), art[2].as_ref()],
                    ArtBucket::LandscapeThumb,
                    8.,
                    None,
                )))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(sp(42.))
                        .bg(player_scrim_top()),
                )
                .child(div().absolute().inset_0().bg(cw_card_scrim()))
                .child(
                    div()
                        .relative()
                        .size_full()
                        .p(sp(params.metrics.cell_padding))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(top_row)
                        .child(bottom_info),
                )
                .into_any_element();
        }

        let mut day_header = row().w_full().justify_between().child(calendar_day_badge(
            day,
            is_today,
            is_selected,
            false,
        ));
        let mut posters_row = row().gap(sp(params.metrics.poster_gap));
        let mut dots_row = row().gap(sp(4.));

        if let Some(eps) = day_eps {
            let (fg, soft_bg, _) =
                episode_status_colors(eps.iter().all(|ep| ep.watched), cell_date > params.today);
            day_header = day_header.child(status_count_pill(soft_bg, fg, eps.len().to_string()));

            let layout = params.metrics.multi_poster_layout(eps.len());
            for ep in eps.iter().take(layout.shown) {
                posters_row = posters_row.child(
                    div()
                        .w(sp(layout.width))
                        .h(sp(layout.height))
                        .flex_shrink_0()
                        .rounded(sp(layout.radius))
                        .overflow_hidden()
                        .bg(c(CARD_BG))
                        .child(art_cover_rounded_chain_in(
                            self,
                            &[ep.meta.poster.as_ref(), ep.meta.background.as_ref()],
                            ArtBucket::Poster,
                            layout.radius,
                            None,
                        )),
                );
            }
            if eps.len() > layout.shown {
                posters_row = posters_row.child(
                    div()
                        .px(sp(5.))
                        .py(sp(2.))
                        .rounded(sp(4.))
                        .bg(ca(ACCENT_SOFT))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(ACCENT))
                        .whitespace_nowrap()
                        .child(format!("+{}", eps.len() - layout.shown)),
                );
            }
            for ep in eps.iter().take(4) {
                let (dot_color, _, _) =
                    episode_status_colors(ep.watched, ep.released > params.today);
                dots_row = dots_row.child(div().size(sp(6.)).rounded_full().bg(dot_color));
            }
        }

        cell.p(sp(params.metrics.cell_padding))
            .bg(ca(if is_selected { SURFACE_HOVER } else { SURFACE }))
            .flex()
            .flex_col()
            .justify_between()
            .gap(sp(params.metrics.cell_gap))
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(day_header)
            .child(posters_row)
            .child(dots_row)
            .into_any_element()
    }

    fn render_calendar_side_panel(
        &mut self,
        params: &CalendarSidePanelParams<'_>,
        cx: &Context<Self>,
    ) -> Div {
        let mut side_list = div()
            .id(SharedString::from(format!(
                "cal-side-{}-{}-{}",
                params.year, params.month, params.selected_day
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.screen.calendar_side_scroll)
            .flex()
            .flex_col()
            .gap(sp(CALENDAR_SIDE_GAP));

        if !params.has_library_series {
            side_list = side_list.child(
                surface_box(14.)
                    .w_full()
                    .p(sp(20.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(sp(12.))
                    .child(
                        div()
                            .size(sp(52.))
                            .rounded_full()
                            .bg(ca(SURFACE_HOVER))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::CALENDAR_OUTLINE, 26., cha(FG_SECONDARY))),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .text_center()
                            .child("No followed or active series"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .text_center()
                            .child("Follow TV series or start watching one in Continue Watching to populate your release calendar."),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .justify_center()
                            .gap(sp(8.))
                            .child(
                                accent_pill_btn(
                                    "cal-discover-series",
                                    Some(icons::DISCOVER_OUTLINE),
                                    "Discover Series",
                                    cx,
                                    |s, _| open_discover_series(s),
                                )
                                .tip("Browse TV series in Discover"),
                            )
                            .child(
                                surface_pill_btn(
                                    "cal-open-watchlist",
                                    Some(icons::BOOKMARK_OUTLINE),
                                    "Open Watchlist",
                                    cx,
                                    |s, _| {
                                        s.navigate(Page::Library);
                                        s.screen.watchlist_view = WatchlistView::Following;
                                    },
                                )
                                .h(sp(44.))
                                .tip("Open your Watchlist and followed series"),
                            ),
                    ),
            );
        } else {
            let (scroll_y, viewport_h) = scroll_viewport_y(
                &self.screen.calendar_side_scroll,
                self.ui_scale_factor(),
                (params.content_height - 150.0).max(240.0),
            );
            let mut y_cursor = 0.0f32;

            if let Some(selected_eps) = params.episodes_by_day.get(&params.selected_day)
                && !selected_eps.is_empty()
            {
                let (section_node, section_h) = self.render_virtual_calendar_episode_section(
                    "cal-sel-ep",
                    selected_eps,
                    params.today,
                    false,
                    y_cursor,
                    scroll_y,
                    viewport_h,
                    cx,
                );
                side_list = side_list.child(section_node);
                y_cursor += section_h + CALENDAR_SIDE_GAP;
            } else {
                side_list = side_list.child(
                    surface_box(12.)
                        .p(sp(14.))
                        .flex()
                        .flex_col()
                        .gap(sp(4.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child("No episodes on this date"),
                        )
                        .child(muted(if self.calendar_loading {
                            "Syncing series release schedules…"
                        } else {
                            "Check Upcoming or Recently Aired below."
                        })),
                );
                y_cursor += 66.0 + CALENDAR_SIDE_GAP;
            }

            for (title, badge_bg, badge_fg, id_prefix, empty_msg, eps) in [
                (
                    "UPCOMING (NEXT 14 DAYS)",
                    WARNING_SOFT,
                    NOTICE,
                    "cal-up-ep",
                    "No episodes scheduled in the next 14 days.",
                    params.upcoming_eps,
                ),
                (
                    "RECENTLY AIRED",
                    ACCENT_SOFT,
                    ACCENT,
                    "cal-rec-ep",
                    "No episodes aired in the last 14 days.",
                    params.recent_eps,
                ),
            ] {
                side_list = side_list.child(
                    row()
                        .pt(sp(8.))
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(ca(FG_TERTIARY))
                                .child(title),
                        )
                        .child(status_count_pill(
                            ca(badge_bg),
                            c(badge_fg),
                            eps.len().to_string(),
                        )),
                );
                y_cursor += CALENDAR_SIDE_HEADER_HEIGHT + CALENDAR_SIDE_GAP;
                if eps.is_empty() {
                    side_list = side_list.child(
                        div()
                            .px(sp(12.))
                            .py(sp(10.))
                            .rounded(sp(10.))
                            .bg(ca(SURFACE))
                            .child(muted(empty_msg)),
                    );
                    y_cursor += CALENDAR_SIDE_EMPTY_HEIGHT + CALENDAR_SIDE_GAP;
                } else {
                    let (section_node, section_h) = self.render_virtual_calendar_episode_section(
                        id_prefix,
                        eps,
                        params.today,
                        true,
                        y_cursor,
                        scroll_y,
                        viewport_h,
                        cx,
                    );
                    side_list = side_list.child(section_node);
                    y_cursor += section_h + CALENDAR_SIDE_GAP;
                }
            }
        }

        let legend_footer = surface_box(12.)
            .p(sp(10.))
            .flex()
            .items_center()
            .justify_center()
            .gap(sp(14.))
            .child(legend_item(c(ACTION), "Watched"))
            .child(legend_item(c(ACCENT), "Unwatched"))
            .child(legend_item(c(NOTICE), "Upcoming"));

        let month_total: usize = params.episodes_by_day.values().map(Vec::len).sum();

        div()
            .w(sp(380.))
            .flex_shrink_0()
            .h_full()
            .rounded(sp(24.))
            .bg(glass_panel_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .p(sp(16.))
            .flex()
            .flex_col()
            .gap(sp(12.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(sp(8.))
                    .child(
                        column()
                            .gap(sp(2.))
                            .child(heading(format!(
                                "{} {}, {}",
                                month_name(params.month),
                                params.selected_day,
                                params.year
                            )))
                            .child(muted(format!(
                                "{month_total} episode{} this month",
                                if month_total == 1 { "" } else { "s" }
                            ))),
                    )
                    .when(self.calendar_loading, |d| {
                        d.child(status_count_pill(
                            ca(ACCENT_SOFT),
                            c(ACCENT),
                            "Syncing…".into(),
                        ))
                    }),
            )
            .child(side_list)
            .child(legend_footer)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Internal virtualized calendar episode section helper"
    )]
    fn render_virtual_calendar_episode_section(
        &mut self,
        id_prefix: &'static str,
        eps: &[CalendarEpisode],
        today: NaiveDate,
        show_date: bool,
        section_top: f32,
        scroll_y: f32,
        viewport_h: f32,
        cx: &Context<Self>,
    ) -> (Div, f32) {
        let slice = VirtualListSlice::compute(
            eps.len(),
            section_top,
            CALENDAR_SIDE_CARD_HEIGHT,
            CALENDAR_SIDE_GAP,
            scroll_y,
            viewport_h,
            CALENDAR_SIDE_OVERSCAN_ITEMS,
        );
        let mut container = div().w_full().flex().flex_col();
        if slice.top_spacer > 0.0 {
            container = container.child(div().w_full().h(sp(slice.top_spacer)));
        }
        if slice.start_index < slice.end_index {
            let mut list = div().w_full().flex().flex_col().gap(sp(CALENDAR_SIDE_GAP));
            for (offset, ep) in eps[slice.start_index..slice.end_index].iter().enumerate() {
                let idx = slice.start_index + offset;
                list = list.child(self.render_calendar_episode_card(
                    (id_prefix, idx),
                    ep,
                    today,
                    show_date,
                    cx,
                ));
            }
            container = container.child(list);
        }
        if slice.bottom_spacer > 0.0 {
            container = container.child(div().w_full().h(sp(slice.bottom_spacer)));
        }
        (container, slice.total_height)
    }

    fn render_calendar_episode_card(
        &mut self,
        id: impl Into<ElementId>,
        ep: &CalendarEpisode,
        today: NaiveDate,
        show_date: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let click_meta = ep.meta.clone();
        let click_vid = ep.video_id.clone();
        let click_season = ep.season;
        let is_upcoming = ep.released > today;

        let mut meta_row = row().w_full().justify_between().gap(sp(6.)).child(
            row()
                .gap(sp(6.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(ACCENT))
                        .child(format!("S{:02}E{:02}", ep.season, ep.episode)),
                )
                .when(show_date, |r| {
                    r.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_TERTIARY))
                            .child(relative_date_label(ep.released, today)),
                    )
                }),
        );

        if ep.watched {
            meta_row = meta_row.child(
                row()
                    .px(sp(6.))
                    .py(sp(1.))
                    .rounded_full()
                    .bg(ca(ACTION_SOFT))
                    .gap(sp(3.))
                    .child(icons::icon(icons::CHECK, 10., ch(ACTION)))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(ACTION))
                            .child("Watched"),
                    ),
            );
        } else if is_upcoming {
            meta_row = meta_row.child(status_count_pill(
                ca(WARNING_SOFT),
                c(NOTICE),
                "Upcoming".into(),
            ));
        }

        let blur_spoiler = self.data.blur_unwatched && !ep.watched;
        let thumb_box = div()
            .relative()
            .w(sp(96.))
            .h(sp(56.))
            .flex_shrink_0()
            .rounded(sp(8.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .child(art_cover_rounded_chain_in(
                self,
                &[
                    ep.thumbnail.as_ref(),
                    ep.meta.background.as_ref(),
                    ep.meta.poster.as_ref(),
                ],
                ArtBucket::LandscapeThumb,
                8.,
                Some((icons::TV, 18.)),
            ))
            .when(blur_spoiler, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(sp(8.))
                        .bg(ca(OVERLAY_SCRIM))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ca(FG_TERTIARY))
                                .child("Spoiler"),
                        ),
                )
            });

        let ep_tip = format!("Open {} S{:02}E{:02}", ep.meta.name, ep.season, ep.episode);

        surface_box(12.)
            .id(id)
            .w_full()
            .p(sp(10.))
            .flex()
            .items_center()
            .gap(sp(10.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(thumb_box)
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(3.))
                    .child(meta_row)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .truncate()
                            .child(ep.meta.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .truncate()
                            .child(ep.title.clone()),
                    ),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.open_calendar_episode((*click_meta).clone(), click_vid.clone(), click_season, cx);
            }))
            .tip(ep_tip)
    }
}
