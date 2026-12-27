mod episodes;
mod hero;
mod media;
pub(crate) use media::{resolved_trailers, trailer_preview};
mod stream_rows;
mod streams;
mod streams_model;

use crate::{
    Dropdown, Session,
    addon::Meta,
    details_enrichment::DetailsEnrichment,
    store::EpisodeWatchState,
    ui::{
        components::{self, TooltipExt},
        icons,
        theme::*,
    },
};
use chrono::NaiveDate;
use gpui::{prelude::*, *};
use std::collections::{BTreeSet, HashMap};

pub(super) fn auto_scroll_target_index(selected: usize, len: usize) -> Option<usize> {
    if len <= 1 || selected == 0 || selected >= len {
        return None;
    }
    Some((selected + 1).min(len - 1))
}

pub(super) fn focus_episode_index(
    meta: &Meta,
    episode_indices: &[usize],
    resumable_video: Option<&str>,
    watch_states: &HashMap<String, EpisodeWatchState>,
    today: NaiveDate,
) -> usize {
    if let Some(resume_vid) = resumable_video
        && let Some(pos) = episode_indices
            .iter()
            .position(|&ep_idx| meta.videos[ep_idx].id == resume_vid)
    {
        return pos;
    }
    if let Some(pos) = episode_indices.iter().position(|&ep_idx| {
        let ep = &meta.videos[ep_idx];
        let watched = watch_states
            .get(&ep.id)
            .copied()
            .is_some_and(EpisodeWatchState::is_watched);
        let upcoming = ep
            .released
            .as_deref()
            .and_then(crate::calendar::parse_ymd)
            .is_some_and(|d| d > today);
        !watched && !upcoming
    }) {
        return pos;
    }
    0
}

const DETAILS_CONTENT_TOP_PAD: f32 = 156.;
const DETAILS_CONTENT_SIDE_PAD: f32 = 44.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HeroCtaAction {
    Resume { video_id: String },
    OpenEpisode { video_id: String, season: u32 },
    PlayMovie { video_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeroCta {
    pub label: String,
    pub action: HeroCtaAction,
}

fn short_episode_code(meta: &Meta, video_id: &str) -> Option<String> {
    if let Some(v) = meta.videos.iter().find(|v| v.id == video_id)
        && (v.season > 0 || v.episode > 0)
    {
        return Some(format!("S{} E{}", v.season, v.episode));
    }
    if video_id == meta.id {
        return None;
    }
    let tail = video_id
        .strip_prefix(meta.id.as_str())
        .and_then(|s| s.strip_prefix(':'))
        .or_else(|| {
            let mut parts = video_id.splitn(2, ':');
            let _ = parts.next()?;
            parts.next()
        })?;
    let (s, e) = tail.split_once(':')?;
    let (season, episode) = (s.parse::<u32>().ok()?, e.parse::<u32>().ok()?);
    Some(format!("S{season} E{episode}"))
}

pub(crate) fn build_hero_cta(
    meta: &Meta,
    resumable_video: Option<&str>,
    watched_videos: &HashMap<String, EpisodeWatchState>,
    today: &str,
) -> HeroCta {
    if let Some(resume_vid) = resumable_video {
        let label = match short_episode_code(meta, resume_vid) {
            Some(code) => format!("Resume {code}"),
            None => "Resume".into(),
        };
        return HeroCta {
            label,
            action: HeroCtaAction::Resume {
                video_id: resume_vid.to_owned(),
            },
        };
    }

    if !meta.videos.is_empty() {
        let regular_unwatched = meta.videos.iter().find(|v| {
            v.season > 0
                && !watched_videos
                    .get(&v.id)
                    .copied()
                    .is_some_and(EpisodeWatchState::is_watched)
                && v.released
                    .as_deref()
                    .and_then(|r| r.get(..10))
                    .is_none_or(|d| d <= today)
        });
        let target = regular_unwatched
            .or_else(|| meta.videos.iter().find(|v| v.season > 0))
            .or_else(|| meta.videos.first());
        if let Some(ep) = target {
            let label = if ep.season > 0 || ep.episode > 0 {
                format!("Play S{} E{}", ep.season, ep.episode)
            } else {
                "Play".into()
            };
            return HeroCta {
                label,
                action: HeroCtaAction::OpenEpisode {
                    video_id: ep.id.clone(),
                    season: ep.season,
                },
            };
        }
    }

    HeroCta {
        label: "Play".into(),
        action: HeroCtaAction::PlayMovie {
            video_id: meta.video_id().to_owned(),
        },
    }
}

pub(crate) fn format_release_date(raw: Option<&str>) -> Option<String> {
    let parsed = raw.and_then(crate::calendar::parse_ymd)?;
    Some(parsed.format("%-d %b %Y").to_string())
}

pub(crate) fn normalize_status(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("continuing") || trimmed.eq_ignore_ascii_case("running") {
        "Ongoing".into()
    } else {
        trimmed.to_owned()
    }
}

pub(crate) fn resolved_certification<'a>(
    meta: &'a Meta,
    enrichment: Option<&'a DetailsEnrichment>,
) -> Option<&'a str> {
    meta.certification
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            enrichment
                .and_then(|e| e.certification.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
}

pub(crate) fn details_info_rows(
    meta: &Meta,
    enrichment: Option<&DetailsEnrichment>,
) -> Vec<(&'static str, String)> {
    let mut rows: Vec<(&'static str, String)> = Vec::new();

    if let Some(status) = meta
        .status
        .as_deref()
        .or_else(|| enrichment.and_then(|e| e.status.as_deref()))
        .filter(|s| !s.trim().is_empty())
    {
        rows.push(("Status", normalize_status(status)));
    }
    if let Some(year) = meta.year.as_deref().filter(|s| !s.trim().is_empty()) {
        rows.push(("Release Info", year.to_owned()));
    }
    if let Some(runtime) = meta.runtime.as_deref().filter(|s| !s.trim().is_empty()) {
        rows.push(("Runtime", runtime.to_owned()));
    }
    if let Some(cert) = resolved_certification(meta, enrichment) {
        rows.push(("Certification", cert.to_owned()));
    }
    if let Some(country) = meta
        .country
        .as_deref()
        .or_else(|| enrichment.and_then(|e| e.country.as_deref()))
        .filter(|s| !s.trim().is_empty())
    {
        rows.push(("Origin Country", country.to_owned()));
    }
    if let Some(language) = meta
        .language
        .as_deref()
        .or_else(|| enrichment.and_then(|e| e.language.as_deref()))
        .filter(|s| !s.trim().is_empty())
    {
        rows.push(("Original Language", language.to_owned()));
    }
    if !meta.directors.is_empty() {
        rows.push(("Directors", meta.directors.join(", ")));
    }
    if let Some(awards) = meta.awards.as_deref().filter(|s| !s.trim().is_empty()) {
        rows.push(("Awards", awards.to_owned()));
    }

    rows
}

pub(crate) fn actor_initials(name: &str) -> String {
    let mut parts = name
        .split_whitespace()
        .filter(|part| part.chars().any(char::is_alphanumeric));
    let Some(first) = parts.next() else {
        return "?".into();
    };
    let first_char = first.chars().find(|c| c.is_alphanumeric()).unwrap_or('?');
    let last_char = parts
        .next_back()
        .and_then(|part| part.chars().find(|c| c.is_alphanumeric()));
    match last_char {
        Some(second) => format!("{}{}", first_char.to_uppercase(), second.to_uppercase()),
        None => first_char.to_uppercase().to_string(),
    }
}

pub(super) struct HorizontalRailSpec {
    pub prev_id: &'static str,
    pub next_id: &'static str,
    pub prev_tip: &'static str,
    pub next_tip: &'static str,
    pub arrow_top: f32,
    pub item_count: usize,
    pub estimated_content_width: f32,
}

fn horizontal_rail_paging_visibility(
    handle: &ScrollHandle,
    item_count: usize,
    estimated_content_width: f32,
) -> (bool, bool) {
    if item_count <= 1 {
        return (false, false);
    }
    let offset = handle.offset();
    let max_offset = handle.max_offset();
    let bounds_w = handle.bounds().size.width;
    let show_left = offset.x < px(-2.0);
    let show_right = if bounds_w > px(0.0) {
        max_offset.x > px(2.0) && offset.x > -max_offset.x + px(2.0)
    } else {
        estimated_content_width > 1100.0
    };
    (show_left, show_right)
}

fn scroll_horizontal_rail(handle: &ScrollHandle, direction: f32, scale: f32) {
    let cur = handle.offset();
    let max = handle.max_offset();
    let viewport_w = f32::from(handle.bounds().size.width);
    let step_px = if viewport_w > 1.0 {
        (viewport_w * 0.82).max(320.0 * scale)
    } else {
        720.0 * scale
    };
    let next_x = (cur.x + px(direction * step_px)).clamp(-max.x, px(0.0));
    handle.set_offset(point(next_x, cur.y));
}

fn rail_arrow_button(
    id: &'static str,
    is_left: bool,
    arrow_top: f32,
    tip: &'static str,
    handle: ScrollHandle,
    cx: &Context<Session>,
) -> Stateful<Div> {
    let direction = if is_left { 1.0 } else { -1.0 };
    let icon_bytes = if is_left {
        icons::CHEVRON_BACK
    } else {
        icons::CHEVRON_FORWARD
    };
    div()
        .id(id)
        .absolute()
        .when(is_left, |d| d.left(sp(10.)))
        .when(!is_left, |d| d.right(sp(10.)))
        .top(sp(arrow_top))
        .size(sp(40.))
        .rounded_full()
        .bg(ca(ON_MEDIA_PILL_BG))
        .border_1()
        .border_color(ca(ON_MEDIA_BORDER))
        .shadow(glass_shadow())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| {
            s.bg(ca(ON_MEDIA_PILL_HOVER))
                .border_color(ca(ON_MEDIA_BORDER_STRONG))
        })
        .child(icons::icon(icon_bytes, 18., cha(FG_PRIMARY)))
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            scroll_horizontal_rail(&handle, direction, s.ui_scale_factor());
            cx.notify();
        }))
        .tip(tip)
}

pub(super) fn wrap_horizontal_rail(
    track: Stateful<Div>,
    handle: ScrollHandle,
    spec: HorizontalRailSpec,
    cx: &Context<Session>,
) -> Div {
    let (show_left, show_right) =
        horizontal_rail_paging_visibility(&handle, spec.item_count, spec.estimated_content_width);
    let left_arrow = show_left.then(|| {
        rail_arrow_button(
            spec.prev_id,
            true,
            spec.arrow_top,
            spec.prev_tip,
            handle.clone(),
            cx,
        )
    });
    let right_arrow = show_right.then(|| {
        rail_arrow_button(
            spec.next_id,
            false,
            spec.arrow_top,
            spec.next_tip,
            handle,
            cx,
        )
    });

    div()
        .relative()
        .w_full()
        .child(track)
        .children(left_arrow)
        .children(right_arrow)
}

pub(super) fn details_dropdown_item(
    id: impl Into<ElementId>,
    icon_bytes: &'static [u8],
    label: impl Into<SharedString>,
    active: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .h(sp(38.))
        .px(sp(12.))
        .rounded(sp(8.))
        .flex()
        .items_center()
        .gap(sp(10.))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { c(ACTION) } else { ca(FG_PRIMARY) })
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.bg(ca(SURFACE_HOVER)))
        .child(icons::icon(
            icon_bytes,
            16.,
            if active {
                ch(ACTION)
            } else {
                cha(FG_SECONDARY)
            },
        ))
        .child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.dropdown = Dropdown::None;
            action(s, cx);
            cx.notify();
        }))
}

pub(super) fn season_label(season: u32) -> String {
    if season == 0 {
        "Specials".into()
    } else {
        format!("Season {season}")
    }
}

pub(super) fn nuvio_imdb_badge(rating: &str, compact: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(sp(if compact { 5. } else { 7. }))
        .child(
            div()
                .px(sp(if compact { 4.5 } else { 6. }))
                .py(sp(if compact { 1. } else { 2. }))
                .rounded(sp(3.5))
                .bg(c(IMDB_GOLD))
                .text_size(sp(if compact { 10. } else { 11. }))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(c(PURE_BLACK))
                .child("IMDb"),
        )
        .child(
            div()
                .text_size(sp(if compact { 12. } else { 14. }))
                .font_weight(FontWeight::BOLD)
                .text_color(c(IMDB_GOLD))
                .child(rating.to_owned()),
        )
}

pub(super) fn ordered_seasons(meta: &Meta) -> Vec<u32> {
    let mut seasons: Vec<u32> = meta
        .videos
        .iter()
        .map(|v| v.season)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if seasons.first() == Some(&0) && seasons.len() > 1 {
        seasons.remove(0);
        seasons.push(0);
    }
    seasons
}

pub(super) fn season_count_label(seasons: &[u32]) -> Option<String> {
    if seasons.is_empty() {
        return None;
    }
    let regular = seasons.iter().filter(|&&s| s > 0).count();
    let count = if regular > 0 { regular } else { seasons.len() };
    Some(if count == 1 {
        "1 Season".into()
    } else {
        format!("{count} Seasons")
    })
}

impl Session {
    pub fn render_details(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(meta) = self.screen.title.clone() else {
            return div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(components::caption("No title selected."));
        };

        let is_series = meta.kind == "series" || !meta.videos.is_empty();
        let show_streams = !self.screen.video.is_empty();
        let active_episode = if !meta.videos.is_empty() && !self.screen.video.is_empty() {
            meta.videos
                .iter()
                .find(|v| v.id == self.screen.video)
                .cloned()
        } else {
            None
        };

        let seasons = ordered_seasons(&meta);
        let current_season = if seasons.contains(&self.screen.season) {
            self.screen.season
        } else {
            seasons.first().copied().unwrap_or(self.screen.season)
        };
        let enrichment = self.screen.details_enrichment.clone();
        let utc_today = chrono::Utc::now().date_naive();
        let watch_states = self.data.episode_watch_states_for_meta(&meta);
        let season_summaries = if is_series {
            crate::store::season_watch_summaries(&meta.videos, utc_today, &watch_states)
        } else {
            HashMap::new()
        };

        let backdrop = self.art_cover_chain(&[meta.background.as_ref(), meta.poster.as_ref()]);

        let hero_section = self.render_details_hero(
            meta.clone(),
            &seasons,
            current_season,
            utc_today,
            &watch_states,
            &season_summaries,
            cx,
        );

        let seasons_and_episodes = if is_series {
            Some(self.render_details_series_section(
                meta.clone(),
                &seasons,
                current_season,
                enrichment.as_ref(),
                &watch_states,
                &season_summaries,
                cx,
            ))
        } else {
            None
        };

        let cast_section = self.render_details_cast_section(&meta, enrichment.as_ref(), cx);
        let trailers_section = self.render_details_trailers_section(&meta, cx);
        let metadata_section =
            self.render_details_metadata_section(&meta, enrichment.as_ref(), is_series);

        let content_scroll = div()
            .id(("details-page-scroll", self.generation))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.screen.page_scroll)
            .child(
                div()
                    .w_full()
                    .pt(sp(DETAILS_CONTENT_TOP_PAD))
                    .px(sp(DETAILS_CONTENT_SIDE_PAD))
                    .pb(sp(64.))
                    .flex()
                    .flex_col()
                    .gap(sp(32.))
                    .child(hero_section)
                    .children(seasons_and_episodes)
                    .children(cast_section)
                    .children(trailers_section)
                    .children(metadata_section),
            );

        let streams_dock = show_streams.then(|| {
            div()
                .h_full()
                .flex_shrink_0()
                .pt(sp(76.))
                .pr(sp(36.))
                .pb(sp(28.))
                .pl(sp(12.))
                .child(self.render_details_streams_panel(meta, active_episode.as_ref(), cx))
        });

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(backdrop)
                    .child(div().absolute().inset_0().bg(ca(ON_MEDIA_SCRIM)))
                    .child(div().absolute().inset_0().bg(details_scrim_left()))
                    .child(div().absolute().inset_0().bg(details_scrim_bottom()))
                    .child(div().absolute().inset_0().bg(scrim_top())),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .min_w_0()
                    .child(div().flex_1().min_w_0().h_full().child(content_scroll))
                    .children(streams_dock),
            )
    }
}
