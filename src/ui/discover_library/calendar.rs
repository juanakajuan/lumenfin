use super::open_discover_series;
use crate::{
    ArtBucket, Session,
    calendar::CalendarEpisode,
    ui::{VirtualListSlice, components::*, icons, scroll_viewport_y, theme::*},
};
use chrono::{Datelike, Local, NaiveDate};
use gpui::{prelude::*, *};
use std::collections::BTreeMap;

const CALENDAR_ROW_MIN_H: f32 = 100.0;
const CALENDAR_GRID_GAP: f32 = 4.0;
const CALENDAR_HEADER_HEIGHT: f32 = 40.0;
const CALENDAR_VERTICAL_CHROME: f32 = 116.0;
const CALENDAR_HORIZONTAL_CHROME: f32 = 76.0;
const CALENDAR_NAMES_MIN_CELL_WIDTH: f32 = 92.0;
const CALENDAR_MAX_MARKS: usize = 3;
const CALENDAR_CELL_PAD: f32 = 8.0;
const CALENDAR_CELL_BORDER: f32 = 2.0;
const CALENDAR_DAY_BADGE: f32 = 24.0;
const CALENDAR_LINE_HEIGHT: f32 = 17.0;
const STATUS_MARK_SIZE: f32 = 12.0;
const STATUS_MARK_GAP: f32 = 5.0;
const CALENDAR_SIDE_WIDTH: f32 = 372.0;
const CALENDAR_SIDE_ROW_HEIGHT: f32 = 66.0;
const CALENDAR_SIDE_GAP: f32 = 4.0;
const CALENDAR_SIDE_HEADER_HEIGHT: f32 = 44.0;
const CALENDAR_SIDE_EMPTY_HEIGHT: f32 = 24.0;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EpisodeStatus {
    Aired,
    Upcoming,
    Watched,
}

impl EpisodeStatus {
    fn of(ep: &CalendarEpisode, today: NaiveDate) -> Self {
        if ep.watched {
            Self::Watched
        } else if ep.released > today {
            Self::Upcoming
        } else {
            Self::Aired
        }
    }
}

struct DayShow<'a> {
    lead: &'a CalendarEpisode,
    count: usize,
    status: EpisodeStatus,
}

impl DayShow<'_> {
    fn detail(&self) -> String {
        if self.count == 1 {
            episode_code(self.lead)
        } else {
            format!("{} episodes", self.count)
        }
    }
}

fn shows_on_day(eps: &[CalendarEpisode], today: NaiveDate) -> Vec<DayShow<'_>> {
    let mut shows: Vec<DayShow<'_>> = Vec::new();
    for ep in eps {
        let status = EpisodeStatus::of(ep, today);
        match shows
            .iter_mut()
            .find(|show| show.lead.meta.id == ep.meta.id)
        {
            Some(show) => {
                show.count += 1;
                if show.status == EpisodeStatus::Watched && status != EpisodeStatus::Watched {
                    show.lead = ep;
                    show.status = status;
                }
            }
            None => shows.push(DayShow {
                lead: ep,
                count: 1,
                status,
            }),
        }
    }
    shows.sort_by_key(|show| show.status == EpisodeStatus::Watched);
    shows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DayCellDetail {
    Names { max_lines: usize },
    MarksOnly,
}

impl DayCellDetail {
    fn compute(content_width: f32, content_height: f32, week_rows: usize) -> Self {
        let grid_w = content_width - CALENDAR_HORIZONTAL_CHROME - CALENDAR_SIDE_WIDTH;
        if (grid_w - 6.0 * CALENDAR_GRID_GAP) / 7.0 < CALENDAR_NAMES_MIN_CELL_WIDTH {
            return Self::MarksOnly;
        }
        let rows = week_rows.max(1) as f32;
        let grid_h = content_height - CALENDAR_VERTICAL_CHROME;
        let row_h = ((grid_h - (rows - 1.0) * CALENDAR_GRID_GAP) / rows).max(CALENDAR_ROW_MIN_H);
        let text_h = row_h - 2.0 * (CALENDAR_CELL_PAD + CALENDAR_CELL_BORDER) - CALENDAR_DAY_BADGE;
        Self::Names {
            max_lines: (text_h / CALENDAR_LINE_HEIGHT).floor() as usize,
        }
    }
}

fn episode_code(ep: &CalendarEpisode) -> String {
    format!("S{:02}E{:02}", ep.season, ep.episode)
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

pub(super) fn relative_date_label(date: NaiveDate, today: NaiveDate) -> String {
    match date.signed_duration_since(today).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ => format!("{} {}", month_short(date.month()), date.day()),
    }
}

fn selected_date_label(date: NaiveDate, today: NaiveDate) -> String {
    let day_name = match date.signed_duration_since(today).num_days() {
        -1..=1 => relative_date_label(date, today),
        _ => date.format("%A").to_string(),
    };
    format!("{day_name}, {} {}", month_name(date.month()), date.day())
}

fn status_mark(status: EpisodeStatus, ring: RgbaToken) -> Div {
    let mark = div()
        .size(sp(STATUS_MARK_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center();
    match status {
        EpisodeStatus::Watched => mark.child(icons::icon(icons::CHECK, 12., ch(ACTION))),
        EpisodeStatus::Aired => mark.child(div().size(sp(8.)).rounded_full().bg(c(ACCENT))),
        EpisodeStatus::Upcoming => mark.child(
            div()
                .size(sp(8.))
                .rounded_full()
                .border_1()
                .border_color(ca(ring)),
        ),
    }
}

fn day_show_line(status: EpisodeStatus, label: String) -> Div {
    row()
        .w_full()
        .h(sp(CALENDAR_LINE_HEIGHT))
        .gap(sp(STATUS_MARK_GAP))
        .child(status_mark(status, ON_MEDIA_FG_SOFT))
        .child(div().flex_1().min_w_0().truncate().child(label))
}

fn day_note_line(label: String) -> Div {
    div()
        .w_full()
        .h(sp(CALENDAR_LINE_HEIGHT))
        .pl(sp(STATUS_MARK_SIZE + STATUS_MARK_GAP))
        .truncate()
        .font_weight(FontWeight::MEDIUM)
        .text_color(ca(ON_MEDIA_FG_SOFT))
        .child(label)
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

fn day_show_lines(shows: &[DayShow<'_>], detail: DayCellDetail) -> Div {
    let max_lines = match detail {
        DayCellDetail::MarksOnly => {
            return row().gap(sp(3.)).children(
                shows
                    .iter()
                    .take(CALENDAR_MAX_MARKS)
                    .map(|show| status_mark(show.status, ON_MEDIA_FG_SOFT)),
            );
        }
        DayCellDetail::Names { max_lines } => max_lines,
    };
    let lines = div()
        .w_full()
        .flex()
        .flex_col()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(ON_MEDIA_FG));
    if let [show] = shows {
        return lines
            .child(day_show_line(show.status, show.lead.meta.name.clone()))
            .child(day_note_line(show.detail()));
    }
    let shown = if shows.len() > max_lines {
        max_lines.saturating_sub(1)
    } else {
        shows.len()
    };
    lines
        .children(
            shows[..shown]
                .iter()
                .map(|show| day_show_line(show.status, show.lead.meta.name.clone())),
        )
        .when(shows.len() > shown, |d| {
            d.child(day_note_line(format!("+{} more", shows.len() - shown)))
        })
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
    detail: DayCellDetail,
    episodes_by_day: &'a BTreeMap<u32, Vec<CalendarEpisode>>,
}

struct CalendarSidePanelParams<'a> {
    selected_date: NaiveDate,
    today: NaiveDate,
    content_height: f32,
    has_library_series: bool,
    episodes_by_day: &'a BTreeMap<u32, Vec<CalendarEpisode>>,
    upcoming_eps: &'a [&'a CalendarEpisode],
    recent_eps: &'a [&'a CalendarEpisode],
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
        let selected_date = NaiveDate::from_ymd_opt(year, month, selected_day).unwrap_or(today);

        let view = self.cached_calendar_view(year, month, today);
        let has_library_series = view.has_library_series;
        let upcoming_eps: Vec<&CalendarEpisode> = view
            .upcoming
            .iter()
            .filter(|ep| ep.released != selected_date)
            .collect();
        let recent_eps: Vec<&CalendarEpisode> = view
            .recent
            .iter()
            .filter(|ep| ep.released != selected_date)
            .collect();

        let used_cells = leading_blanks + total_days as usize;
        let trailing_blanks = (7 - (used_cells % 7)) % 7;
        let week_rows = ((used_cells + trailing_blanks) / 7).max(1);
        let month_statuses: Vec<EpisodeStatus> = view
            .episodes_by_day
            .values()
            .flatten()
            .map(|ep| EpisodeStatus::of(ep, today))
            .collect();

        let left_col = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(sp(14.))
            .child(self.render_calendar_header(year, month, &month_statuses, cx))
            .child(self.render_calendar_grid(
                &CalendarGridParams {
                    year,
                    month,
                    total_days,
                    selected_day,
                    leading_blanks,
                    today,
                    detail: DayCellDetail::compute(content_width, content_height, week_rows),
                    episodes_by_day: &view.episodes_by_day,
                },
                cx,
            ));

        let right_panel = self.render_calendar_side_panel(
            &CalendarSidePanelParams {
                selected_date,
                today,
                content_height,
                has_library_series,
                episodes_by_day: &view.episodes_by_day,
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

    fn render_calendar_header(
        &self,
        year: i32,
        month: u32,
        month_statuses: &[EpisodeStatus],
        cx: &Context<Self>,
    ) -> Div {
        let month_btn = |id: &'static str, icon: &'static [u8], tip: &'static str, delta: i32| {
            circle_icon_btn(
                id,
                CircleIconButton {
                    diameter: CALENDAR_HEADER_HEIGHT,
                    icon,
                    icon_size: 18.,
                    active: false,
                    tooltip: tip.into(),
                },
                cx,
                move |s, _| shift_calendar_month(s, delta),
            )
        };

        let title = row()
            .gap(sp(8.))
            .pl(sp(8.))
            .text_2xl()
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .child(div().text_color(ca(FG_PRIMARY)).child(month_name(month)))
            .child(
                div()
                    .text_color(ca(FG_SECONDARY))
                    .font_weight(FontWeight::NORMAL)
                    .child(year.to_string()),
            );

        let to_watch = month_statuses
            .iter()
            .filter(|status| **status == EpisodeStatus::Aired)
            .count();
        let progress = if to_watch > 0 {
            Some((EpisodeStatus::Aired, format!("{to_watch} to watch")))
        } else if month_statuses.contains(&EpisodeStatus::Watched) {
            Some((EpisodeStatus::Watched, "All caught up".to_owned()))
        } else {
            None
        }
        .map(|(status, label)| {
            row()
                .gap(sp(6.))
                .pr(sp(8.))
                .child(status_mark(status, FG_SECONDARY))
                .child(caption(label))
        });

        let refresh_btn = circle_icon_btn(
            "cal-refresh-series",
            CircleIconButton {
                diameter: 40.,
                icon: icons::REFRESH,
                icon_size: 18.,
                active: self.calendar_loading,
                tooltip: "Refresh release schedules".into(),
            },
            cx,
            |s, _| {
                if !s.calendar_loading {
                    s.refresh_calendar();
                }
            },
        );

        div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(sp(8.))
            .child(month_btn(
                "cal-prev-month",
                icons::CHEVRON_BACK,
                "Previous month",
                -1,
            ))
            .child(month_btn(
                "cal-next-month",
                icons::CHEVRON_FORWARD,
                "Next month",
                1,
            ))
            .child(title)
            .child(div().flex_1())
            .children(progress)
            .child(
                surface_pill_btn("cal-jump-today", None, "Today", cx, |s, _| {
                    let now = Local::now().date_naive();
                    s.screen.calendar_year = now.year();
                    s.screen.calendar_month = now.month();
                    s.screen.calendar_selected_day = now.day();
                })
                .tip("Jump to today's date"),
            )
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
                    .px(sp(CALENDAR_CELL_PAD + CALENDAR_CELL_BORDER))
                    .py(sp(4.))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_SECONDARY))
                    .child(label),
            );
        }

        let used_cells = params.leading_blanks + params.total_days as usize;
        let trailing_blanks = (7 - (used_cells % 7)) % 7;
        let total_cells = used_cells + trailing_blanks;
        let week_rows = (total_cells / 7).max(1);

        let mut cells: Vec<AnyElement> = Vec::with_capacity(total_cells);
        for _ in 0..params.leading_blanks {
            cells.push(div().into_any_element());
        }
        for day in 1..=params.total_days {
            cells.push(self.render_calendar_day_cell(day, params, cx));
        }
        for _ in 0..trailing_blanks {
            cells.push(div().into_any_element());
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
                    .track_scroll(self.smooth_scroll.tracked(&self.screen.page_scroll))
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
        let shows = params
            .episodes_by_day
            .get(&day)
            .map_or_else(Vec::new, |eps| shows_on_day(eps, params.today));
        let episode_count: usize = shows.iter().map(|show| show.count).sum();
        let day_tip = format!(
            "{} {day}, {}: {}",
            month_name(params.month),
            params.year,
            match episode_count {
                0 => "no episodes".to_owned(),
                1 => "1 episode".to_owned(),
                n => format!("{n} episodes"),
            }
        );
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

        let badge = calendar_day_badge(day, is_today, is_selected, !shows.is_empty());
        let Some(lead) = shows.first() else {
            return cell
                .p(sp(CALENDAR_CELL_PAD))
                .bg(ca(if is_selected { SURFACE } else { CELL_EMPTY_BG }))
                .hover(|s| s.bg(ca(SURFACE)))
                .child(div().flex().child(badge))
                .into_any_element();
        };

        let ep = lead.lead;
        let blur_spoiler = self.data.blur_unwatched && !ep.watched;
        let art = if blur_spoiler {
            [ep.meta.background.as_ref(), ep.meta.poster.as_ref(), None]
        } else {
            [
                ep.meta.background.as_ref(),
                ep.thumbnail.as_ref(),
                ep.meta.poster.as_ref(),
            ]
        };

        let lines = day_show_lines(&shows, params.detail);

        cell.relative()
            .hover(move |s| {
                s.border_color(ca(if is_selected {
                    BORDER_ACTIVE
                } else {
                    BORDER_MEDIUM
                }))
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(sp(8.))
                    .bg(c(PURE_BLACK))
                    .child(
                        div()
                            .size_full()
                            .when(lead.status == EpisodeStatus::Watched, |d| d.opacity(0.4))
                            .child(art_cover_rounded_chain_in(
                                self,
                                &art,
                                ArtBucket::LandscapeThumb,
                                8.,
                                None,
                            )),
                    ),
            )
            .when(shows.len() > 1, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(sp(8.))
                        .bg(ca(THUMB_SCRIM)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(sp(8.))
                        .bg(player_scrim_bottom()),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(sp(8.))
                    .bg(cw_card_scrim()),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .p(sp(CALENDAR_CELL_PAD))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .child(div().flex().child(badge))
                    .child(lines),
            )
            .into_any_element()
    }

    fn render_calendar_side_panel(
        &mut self,
        params: &CalendarSidePanelParams<'_>,
        cx: &Context<Self>,
    ) -> Div {
        let mut side_list = div()
            .id(SharedString::from(format!(
                "cal-side-{}",
                params.selected_date
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(self.smooth_scroll.tracked(&self.screen.calendar_side_scroll))
            .flex()
            .flex_col()
            .gap(sp(CALENDAR_SIDE_GAP));

        if !params.has_library_series {
            side_list = side_list.child(
                column()
                    .w_full()
                    .py(sp(20.))
                    .items_center()
                    .gap(sp(12.))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .text_center()
                            .child("No series yet"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .text_center()
                            .child("Follow a series to see when new episodes air."),
                    )
                    .child(
                        accent_pill_btn(
                            "cal-discover-series",
                            Some(icons::DISCOVER_OUTLINE),
                            "Discover Series",
                            cx,
                            |s, _| open_discover_series(s),
                        )
                        .tip("Browse TV series in Discover"),
                    ),
            );
        } else {
            let (scroll_y, viewport_h) = scroll_viewport_y(
                &self.screen.calendar_side_scroll,
                self.ui_scale_factor(),
                (params.content_height - 150.0).max(240.0),
            );
            let mut y_cursor = 0.0f32;

            if let Some(selected_eps) = params.episodes_by_day.get(&params.selected_date.day())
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
                    muted(if self.calendar_loading {
                        "Loading episodes…"
                    } else {
                        "No episodes on this date"
                    })
                    .px(sp(8.))
                    .h(sp(CALENDAR_SIDE_EMPTY_HEIGHT))
                    .flex_shrink_0(),
                );
                y_cursor += CALENDAR_SIDE_EMPTY_HEIGHT + CALENDAR_SIDE_GAP;
            }

            for (title, id_prefix, eps) in [
                ("Next 14 days", "cal-up-ep", params.upcoming_eps),
                ("Recently aired", "cal-rec-ep", params.recent_eps),
            ] {
                if eps.is_empty() {
                    continue;
                }
                side_list = side_list.child(
                    div()
                        .h(sp(CALENDAR_SIDE_HEADER_HEIGHT))
                        .flex_shrink_0()
                        .pt(sp(18.))
                        .px(sp(8.))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                );
                y_cursor += CALENDAR_SIDE_HEADER_HEIGHT + CALENDAR_SIDE_GAP;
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

        div()
            .w(sp(CALENDAR_SIDE_WIDTH))
            .flex_shrink_0()
            .h_full()
            .pl(sp(12.))
            .border_l_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(sp(10.))
            .child(
                row()
                    .h(sp(CALENDAR_HEADER_HEIGHT))
                    .flex_shrink_0()
                    .px(sp(8.))
                    .justify_between()
                    .child(heading(selected_date_label(
                        params.selected_date,
                        params.today,
                    )))
                    .when(self.calendar_loading, |d| d.child(caption("Syncing…"))),
            )
            .child(side_list)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Internal virtualized calendar episode section helper"
    )]
    fn render_virtual_calendar_episode_section<E: std::borrow::Borrow<CalendarEpisode>>(
        &mut self,
        id_prefix: &'static str,
        eps: &[E],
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
            CALENDAR_SIDE_ROW_HEIGHT,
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
                list = list.child(self.render_calendar_episode_row(
                    (id_prefix, idx),
                    ep.borrow(),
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

    fn render_calendar_episode_row(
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
        let status = EpisodeStatus::of(ep, today);
        let blur_spoiler = self.data.blur_unwatched && !ep.watched;
        let thumb_box = div()
            .relative()
            .w(sp(88.))
            .h(sp(50.))
            .flex_shrink_0()
            .rounded(sp(8.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .when(ep.watched, |d| d.opacity(0.5))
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

        let ep_tip = format!("Open {} {}", ep.meta.name, episode_code(ep));
        let detail = if ep.title.is_empty() {
            episode_code(ep)
        } else {
            format!("{} · {}", episode_code(ep), ep.title)
        };

        div()
            .id(id)
            .w_full()
            .h(sp(CALENDAR_SIDE_ROW_HEIGHT))
            .flex_shrink_0()
            .px(sp(8.))
            .rounded(sp(10.))
            .flex()
            .items_center()
            .gap(sp(12.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE)))
            .child(thumb_box)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        row()
                            .w_full()
                            .gap(sp(STATUS_MARK_GAP))
                            .child(status_mark(status, FG_SECONDARY))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(if ep.watched {
                                        FG_SECONDARY
                                    } else {
                                        FG_PRIMARY
                                    }))
                                    .truncate()
                                    .child(ep.meta.name.clone()),
                            )
                            .when(show_date, |d| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_xs()
                                        .text_color(ca(FG_SECONDARY))
                                        .child(relative_date_label(ep.released, today)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .pl(sp(STATUS_MARK_SIZE + STATUS_MARK_GAP))
                            .text_xs()
                            .text_color(ca(FG_SECONDARY))
                            .truncate()
                            .child(detail),
                    ),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.open_calendar_episode((*click_meta).clone(), click_vid.clone(), click_season, cx);
            }))
            .tip(ep_tip)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CALENDAR_CELL_BORDER, CALENDAR_CELL_PAD, CALENDAR_DAY_BADGE, CALENDAR_LINE_HEIGHT,
        CALENDAR_ROW_MIN_H, DayCellDetail,
    };

    #[test]
    fn show_names_fit_the_shortest_cell_and_hide_in_narrow_cells() {
        let DayCellDetail::Names { max_lines } = DayCellDetail::compute(1280.0, 400.0, 6) else {
            panic!("a 1280px wide calendar should name its shows");
        };
        let used = max_lines as f32 * CALENDAR_LINE_HEIGHT
            + CALENDAR_DAY_BADGE
            + 2.0 * (CALENDAR_CELL_PAD + CALENDAR_CELL_BORDER);
        assert!(max_lines >= 2);
        assert!(used <= CALENDAR_ROW_MIN_H);
        assert_eq!(
            DayCellDetail::compute(853.0, 470.0, 5),
            DayCellDetail::MarksOnly
        );
    }
}
