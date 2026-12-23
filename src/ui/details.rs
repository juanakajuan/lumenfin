use crate::{
    ActiveInput, Dropdown, Modal, Page, SeasonDisplayMode, Session,
    addon::{CastMember, Meta, Stream, TrailerItem, Video},
    details_enrichment::DetailsEnrichment,
    i18n::{TextKey, tr},
    store::EpisodeWatchState,
    ui::{
        board::{art_cover_rounded_chain, open_genre_in_discover},
        components::{self, TooltipExt},
        icons,
        theme::*,
    },
};
use chrono::{Local, NaiveDate};
use gpui::{prelude::*, *};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
    time::Duration,
};

const SEASON_HOVER_ANIM: Duration = Duration::from_millis(180);
const DETAILS_CONTENT_TOP_PAD: f32 = 156.;
const DETAILS_CONTENT_SIDE_PAD: f32 = 44.;
const DETAILS_PRIMARY_CTA_MIN_W: f32 = 320.;

struct HorizontalRailSpec {
    prev_id: &'static str,
    next_id: &'static str,
    prev_tip: &'static str,
    next_tip: &'static str,
    arrow_top: f32,
    item_count: usize,
    estimated_content_width: f32,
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

fn auto_scroll_target_index(selected: usize, len: usize) -> Option<usize> {
    if len <= 1 || selected == 0 || selected >= len {
        return None;
    }
    Some((selected + 1).min(len - 1))
}

fn focus_episode_index(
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

fn wrap_horizontal_rail(
    track: Stateful<Div>,
    handle: ScrollHandle,
    spec: HorizontalRailSpec,
    cx: &Context<Session>,
) -> Div {
    let (show_left, show_right) =
        horizontal_rail_paging_visibility(&handle, spec.item_count, spec.estimated_content_width);
    let left_handle = handle.clone();
    let right_handle = handle;

    let left_arrow = show_left.then(|| {
        div()
            .id(spec.prev_id)
            .absolute()
            .left(sp(10.))
            .top(sp(spec.arrow_top))
            .size(sp(40.))
            .rounded_full()
            .bg(ca(0x0b0d12cc))
            .border_1()
            .border_color(ca(0xffffff26))
            .shadow(glass_shadow())
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(ca(0x1b1e28eb)).border_color(ca(0xffffff55)))
            .child(icons::icon(icons::CHEVRON_BACK, 18., cha(FG_PRIMARY)))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                scroll_horizontal_rail(&left_handle, 1.0, s.ui_scale_factor());
                cx.notify();
            }))
            .tip(spec.prev_tip)
    });

    let right_arrow = show_right.then(|| {
        div()
            .id(spec.next_id)
            .absolute()
            .right(sp(10.))
            .top(sp(spec.arrow_top))
            .size(sp(40.))
            .rounded_full()
            .bg(ca(0x0b0d12cc))
            .border_1()
            .border_color(ca(0xffffff26))
            .shadow(glass_shadow())
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(ca(0x1b1e28eb)).border_color(ca(0xffffff55)))
            .child(icons::icon(icons::CHEVRON_FORWARD, 18., cha(FG_PRIMARY)))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                scroll_horizontal_rail(&right_handle, -1.0, s.ui_scale_factor());
                cx.notify();
            }))
            .tip(spec.next_tip)
    });

    div()
        .relative()
        .w_full()
        .child(track)
        .children(left_arrow)
        .children(right_arrow)
}

fn season_label(season: u32) -> String {
    if season == 0 {
        "Specials".into()
    } else {
        format!("Season {season}")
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

fn nuvio_imdb_badge(rating: &str, compact: bool) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .gap(sp(if compact { 5. } else { 7. }));
    let pill = div()
        .px(sp(if compact { 4.5 } else { 6. }))
        .py(sp(if compact { 1. } else { 2. }))
        .rounded(sp(3.5))
        .bg(c(IMDB_GOLD))
        .text_size(sp(if compact { 10. } else { 11. }))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(c(PURE_BLACK))
        .child("IMDb");
    let score = div()
        .text_size(sp(if compact { 12. } else { 14. }))
        .font_weight(FontWeight::BOLD)
        .text_color(c(IMDB_GOLD))
        .child(rating.to_owned());
    row = row.child(pill).child(score);
    row
}

fn merged_cast(meta: &Meta, enrichment: Option<&DetailsEnrichment>) -> Vec<CastMember> {
    let mut result: Vec<CastMember> = Vec::new();
    let mut push = |member: CastMember| {
        if let Some(existing) = result
            .iter_mut()
            .find(|m| m.name.eq_ignore_ascii_case(&member.name))
        {
            if existing.role.is_none() {
                existing.role = member.role;
            }
            if existing.photo.is_none() {
                existing.photo = member.photo;
            }
        } else {
            result.push(member);
        }
    };
    for member in &meta.cast_members {
        push(member.clone());
    }
    if let Some(enriched) = enrichment {
        for member in &enriched.cast {
            push(member.clone());
        }
    }
    for name in &meta.cast {
        push(CastMember {
            name: name.clone(),
            role: None,
            photo: None,
        });
    }
    result
}

fn resolved_trailers(meta: &Meta) -> Vec<TrailerItem> {
    if !meta.trailers.is_empty() {
        return meta.trailers.clone();
    }
    if let Some(url) = &meta.trailer {
        let thumb = url
            .query_pairs()
            .find(|(k, _)| k == "v")
            .map(|(_, id)| format!("https://img.youtube.com/vi/{id}/mqdefault.jpg"));
        return vec![TrailerItem {
            title: "Trailer".into(),
            kind: "Trailer".into(),
            url: url.clone(),
            thumbnail: thumb,
        }];
    }
    vec![]
}

fn ordered_seasons(meta: &Meta) -> Vec<u32> {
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

fn season_count_label(seasons: &[u32]) -> Option<String> {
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

fn details_dropdown_item(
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
        let watch_states: HashMap<String, EpisodeWatchState> = self
            .data
            .episode_watch_states(&meta.kind)
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();

        let backdrop = self.art_cover_chain(&[meta.background.as_ref(), meta.poster.as_ref()]);

        let hero_section =
            self.render_details_hero(meta.clone(), &seasons, current_season, &watch_states, cx);

        let seasons_and_episodes = if is_series {
            Some(self.render_details_series_section(
                meta.clone(),
                &seasons,
                current_season,
                enrichment.as_ref(),
                &watch_states,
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
                    .child(div().absolute().inset_0().bg(ca(0x090b106e)))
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

    fn render_details_hero(
        &mut self,
        meta: Arc<Meta>,
        seasons: &[u32],
        current_season: u32,
        watch_states: &HashMap<String, EpisodeWatchState>,
        cx: &Context<Self>,
    ) -> Div {
        let is_series = meta.kind == "series" || !meta.videos.is_empty();
        let active_vid = if self.screen.video.is_empty() {
            meta.video_id().to_owned()
        } else {
            self.screen.video.clone()
        };
        let is_watched = if is_series {
            self.is_meta_watched(&meta)
        } else {
            self.is_video_watched(&meta.kind, &active_vid)
        };
        let expanded = self.screen.description_expanded;
        let today = Local::now().format("%Y-%m-%d").to_string();

        let resumable_video: Option<String> = self
            .data
            .history
            .iter()
            .find(|e| {
                e.meta.id == meta.id
                    && e.meta.kind == meta.kind
                    && !e.watched
                    && (e.position > 0.0 || e.last_stream.is_some())
            })
            .map(|e| e.video_id.clone());

        let cta = build_hero_cta(
            &meta,
            resumable_video.as_deref(),
            watch_states,
            today.as_str(),
        );

        let logo_img = meta.logo.as_ref().and_then(|url| {
            self.request_art(url);
            self.loaded_art(url).cloned()
        });
        let logo_node = if let Some(image) = logo_img {
            div()
                .w_full()
                .max_w(sp(400.))
                .flex()
                .items_center()
                .child(components::contained_logo(image, Some(sp(400.)), sp(104.)))
        } else {
            div()
                .max_w(sp(580.))
                .text_size(sp(42.))
                .line_height(relative(1.1))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(ca(FG_PRIMARY))
                .child(meta.name.clone())
        };

        let mut facts_row = div().flex().flex_wrap().items_center().gap(sp(14.));
        if let Some(year) = meta.year.as_ref() {
            facts_row = facts_row.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(year.clone()),
            );
        }
        if is_series {
            if let Some(count_text) = season_count_label(seasons) {
                facts_row = facts_row.child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child(count_text),
                );
            }
        } else if let Some(runtime) = meta.runtime.as_ref() {
            facts_row = facts_row.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(runtime.clone()),
            );
        }
        if let Some(cert) = resolved_certification(&meta, self.screen.details_enrichment.as_ref()) {
            facts_row = facts_row.child(
                div()
                    .px(sp(7.))
                    .py(sp(2.))
                    .rounded(sp(4.))
                    .border_1()
                    .border_color(ca(0xffffff42))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(0xffffffcc))
                    .child(cert.to_owned()),
            );
        }
        if let Some(rating) = meta.rating.as_deref() {
            facts_row = facts_row.child(nuvio_imdb_badge(rating, false));
        }

        let genres_node = (!meta.genres.is_empty()).then(|| {
            let mut row = div().flex().flex_wrap().items_center().gap(sp(6.));
            let kind = meta.kind.clone();
            for (idx, genre) in meta.genres.iter().take(6).enumerate() {
                if idx > 0 {
                    row = row.child(div().text_sm().text_color(ca(0xffffff66)).child("•"));
                }
                let g_owned = genre.clone();
                let kind_owned = kind.clone();
                row = row.child(
                    div()
                        .id(("details-genre", idx))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(0xffffffba))
                        .cursor_pointer()
                        .hover(|s| s.text_color(ca(FG_PRIMARY)))
                        .child(genre.clone())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            open_genre_in_discover(s, &kind_owned, g_owned.clone());
                            cx.notify();
                        }))
                        .tip(format!("Browse {genre}")),
                );
            }
            row
        });

        let synopsis_node = meta.description.as_ref().map(|desc| {
            div()
                .id("details-description")
                .max_w(sp(520.))
                .text_sm()
                .line_height(relative(1.5))
                .text_color(ca(0xffffffd8))
                .cursor_pointer()
                .when(!expanded, |d| d.line_clamp(4))
                .child(desc.clone())
                .on_click(cx.listener(|s, _, _, cx| {
                    s.screen.description_expanded = !s.screen.description_expanded;
                    cx.notify();
                }))
                .tip(if expanded {
                    "Collapse description"
                } else {
                    "Expand description"
                })
        });

        let meta_cta = meta.clone();
        let cta_action = cta.action.clone();
        let primary_cta = div()
            .id("details-primary-cta")
            .h(sp(50.))
            .min_w(sp(DETAILS_PRIMARY_CTA_MIN_W))
            .px(sp(28.))
            .rounded_full()
            .bg(c(0xffffff))
            .shadow(glass_shadow())
            .flex()
            .items_center()
            .justify_center()
            .gap(sp(10.))
            .text_base()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(0x0b0c10))
            .whitespace_nowrap()
            .flex_shrink_0()
            .cursor_pointer()
            .hover(|s| s.bg(c(0xe6e8ee)))
            .child(icons::icon(icons::PLAY, 15., ch(0x0b0c10)))
            .child(cta.label.clone())
            .on_click(cx.listener(move |s, _, _, cx| {
                match &cta_action {
                    HeroCtaAction::Resume { video_id } => {
                        if meta_cta.local.is_some() {
                            s.fetch_streams(meta_cta.clone(), video_id.clone());
                        } else {
                            s.resume(meta_cta.clone(), video_id.clone());
                        }
                    }
                    HeroCtaAction::OpenEpisode { video_id, season } => {
                        s.screen.season = *season;
                        s.fetch_streams(meta_cta.clone(), video_id.clone());
                    }
                    HeroCtaAction::PlayMovie { video_id } => {
                        if meta_cta.local.is_none()
                            && s.screen.video == *video_id
                            && let Some((prov, stream)) = s
                                .screen
                                .sources
                                .iter()
                                .find(|(_, st)| !st.is_external())
                                .cloned()
                        {
                            s.select_stream(prov, stream);
                        } else {
                            s.fetch_streams(meta_cta.clone(), video_id.clone());
                        }
                    }
                }
                cx.notify();
            }))
            .tip(cta.label);

        let actions_open = self.dropdown == Dropdown::DetailsActions;
        let utc_today = chrono::Utc::now().date_naive();
        let season_summary = if is_series && !seasons.is_empty() {
            Some(
                self.data
                    .season_watch_summary(&meta, current_season, utc_today),
            )
        } else {
            None
        };

        let actions_menu = actions_open.then(|| {
            let meta_watch = meta.clone();
            let active_vid_watch = active_vid.clone();
            let mut list = div()
                .id("details-actions-menu")
                .w(sp(248.))
                .p(sp(6.))
                .rounded(sp(12.))
                .bg(glass_modal_bg())
                .border_1()
                .border_color(ca(BORDER_GLASS))
                .shadow(glass_shadow_lg())
                .occlude()
                .flex()
                .flex_col()
                .gap(sp(2.))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(details_dropdown_item(
                    "details-act-watched",
                    icons::EYE,
                    if is_series {
                        if is_watched {
                            "Mark Series Unwatched"
                        } else {
                            "Mark Series Watched"
                        }
                    } else if is_watched {
                        "Mark as Unwatched"
                    } else {
                        "Mark as Watched"
                    },
                    is_watched,
                    cx,
                    move |s, _| {
                        if is_series {
                            if !meta_watch.videos.is_empty() {
                                s.toggle_series_watched((*meta_watch).clone());
                            }
                        } else {
                            s.toggle_watched((*meta_watch).clone(), active_vid_watch.clone());
                        }
                    },
                ));

            if let Some(summary) = season_summary
                && summary.total > 0
            {
                let meta_season = meta.clone();
                let all_watched = summary.all_watched();
                let s_label = season_label(current_season);
                list = list.child(details_dropdown_item(
                    "details-act-season-watched",
                    icons::CHECK,
                    if all_watched {
                        format!("Mark {s_label} Unwatched")
                    } else {
                        format!("Mark {s_label} Watched")
                    },
                    all_watched,
                    cx,
                    move |s, _| s.toggle_season_watched((*meta_season).clone(), current_season),
                ));
            }

            if is_series {
                let notif_enabled = self
                    .data
                    .episode_notifications_enabled(&meta.kind, &meta.id);
                let notif_meta = meta.clone();
                list = list
                    .child(details_dropdown_item(
                        "details-act-episode-notifs",
                        icons::CALENDAR,
                        if notif_enabled {
                            format!("{}: On", tr(TextKey::DetailsEpisodeNotifications))
                        } else {
                            format!("{}: Off", tr(TextKey::DetailsEpisodeNotifications))
                        },
                        notif_enabled,
                        cx,
                        move |s, _| s.toggle_episode_notifications((*notif_meta).clone()),
                    ))
                    .child(details_dropdown_item(
                        "details-act-search-episodes",
                        icons::SEARCH,
                        "Search Episodes",
                        false,
                        cx,
                        |s, _| {
                            s.screen.details_episode_search_open = true;
                            s.active_input = ActiveInput::EpisodeSearch;
                        },
                    ));
            } else if meta.local.is_none() {
                let release_notif_enabled = self
                    .data
                    .release_notifications_enabled(&meta.kind, &meta.id);
                let notif_meta = meta.clone();
                let meta_streams = meta.clone();
                let vid_streams = meta.video_id().to_owned();
                list = list
                    .child(details_dropdown_item(
                        "details-act-release-notifs",
                        if release_notif_enabled {
                            icons::BELL_FILLED
                        } else {
                            icons::BELL
                        },
                        if release_notif_enabled {
                            format!("{}: On", tr(TextKey::DetailsDigitalReleaseNotifications))
                        } else {
                            format!("{}: Off", tr(TextKey::DetailsDigitalReleaseNotifications))
                        },
                        release_notif_enabled,
                        cx,
                        move |s, _| s.toggle_release_notifications((*notif_meta).clone()),
                    ))
                    .child(details_dropdown_item(
                        "details-act-choose-stream",
                        icons::PLAY,
                        "Choose Stream",
                        false,
                        cx,
                        move |s, _| {
                            s.fetch_streams(meta_streams.clone(), vid_streams.clone());
                        },
                    ));
            }

            if meta.local.is_none() && meta.id.starts_with("tt") {
                let share_title = meta.name.clone();
                let share_url = format!("https://www.imdb.com/title/{}/", meta.id);
                list = list.child(details_dropdown_item(
                    "details-act-share",
                    icons::SHARE,
                    "Share Link",
                    false,
                    cx,
                    move |s, _| {
                        s.open_modal(Modal::Share {
                            title: share_title.clone(),
                            url: share_url.clone(),
                        });
                    },
                ));
            }

            deferred(div().absolute().top(sp(56.)).left_0().child(list)).with_priority(2)
        });

        let more_btn = div()
            .relative()
            .child(
                div()
                    .id("details-more-btn")
                    .size(sp(48.))
                    .rounded_full()
                    .bg(if actions_open {
                        ca(0xffffff30)
                    } else {
                        ca(0xffffff1a)
                    })
                    .border_1()
                    .border_color(if actions_open {
                        ca(0xffffff55)
                    } else {
                        ca(0xffffff24)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(0xffffff2e)))
                    .child(icons::icon(icons::MORE_HORIZONTAL, 20., cha(FG_PRIMARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.dropdown = if s.dropdown == Dropdown::DetailsActions {
                            Dropdown::None
                        } else {
                            Dropdown::DetailsActions
                        };
                        cx.notify();
                    }))
                    .tip("More actions"),
            )
            .children(actions_menu);

        let release_notify_btn = (!is_series && meta.local.is_none()).then(|| {
            let enabled = self
                .data
                .release_notifications_enabled(&meta.kind, &meta.id);
            let notif_meta = meta.clone();
            div()
                .id("details-release-notify-btn")
                .size(sp(48.))
                .rounded_full()
                .bg(if enabled {
                    ca(ACTION_SOFT)
                } else {
                    ca(0xffffff1a)
                })
                .border_1()
                .border_color(if enabled {
                    ca(ACTION_BORDER)
                } else {
                    ca(0xffffff24)
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| {
                    s.bg(if enabled {
                        ca(ACTION_BORDER)
                    } else {
                        ca(0xffffff2e)
                    })
                })
                .child(icons::icon(
                    if enabled {
                        icons::BELL_FILLED
                    } else {
                        icons::BELL
                    },
                    20.,
                    if enabled {
                        ch(ACTION)
                    } else {
                        cha(FG_PRIMARY)
                    },
                ))
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_release_notifications((*notif_meta).clone());
                    cx.notify();
                }))
                .tip(if enabled {
                    format!("{}: On", tr(TextKey::DetailsDigitalReleaseNotifications))
                } else {
                    "Notify when digital release is available".to_owned()
                })
        });

        let watch_later_btn = meta.local.is_none().then(|| {
            let active = self.is_in_watch_later(&meta);
            let wl_meta = meta.clone();
            div()
                .id("details-watch-later-btn")
                .size(sp(48.))
                .rounded_full()
                .bg(if active {
                    ca(ACTION_SOFT)
                } else {
                    ca(0xffffff1a)
                })
                .border_1()
                .border_color(if active {
                    ca(ACTION_BORDER)
                } else {
                    ca(0xffffff24)
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if active {
                        ca(ACTION_BORDER)
                    } else {
                        ca(0xffffff2e)
                    })
                })
                .child(icons::icon(
                    if active {
                        icons::BOOKMARK
                    } else {
                        icons::BOOKMARK_OUTLINE
                    },
                    20.,
                    if active {
                        ch(ACTION)
                    } else {
                        cha(FG_PRIMARY)
                    },
                ))
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_watch_later((*wl_meta).clone());
                    cx.notify();
                }))
                .tip(if active {
                    "In Watch Later · Click to remove"
                } else {
                    "Add to Watch Later"
                })
        });

        let follow_btn = (is_series && meta.local.is_none()).then(|| {
            let active = self.is_following(&meta);
            let follow_meta = meta.clone();
            div()
                .id("details-follow-btn")
                .size(sp(48.))
                .rounded_full()
                .bg(if active {
                    ca(ACTION_SOFT)
                } else {
                    ca(0xffffff1a)
                })
                .border_1()
                .border_color(if active {
                    ca(ACTION_BORDER)
                } else {
                    ca(0xffffff24)
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if active {
                        ca(ACTION_BORDER)
                    } else {
                        ca(0xffffff2e)
                    })
                })
                .child(icons::icon(
                    if active {
                        icons::CALENDAR
                    } else {
                        icons::CALENDAR_OUTLINE
                    },
                    20.,
                    if active {
                        ch(ACTION)
                    } else {
                        cha(FG_PRIMARY)
                    },
                ))
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_following((*follow_meta).clone());
                    cx.notify();
                }))
                .tip(if active {
                    "Following · Shown on Calendar"
                } else {
                    "Follow series for Calendar & new episodes"
                })
        });

        let save_to_list_btn = meta.local.is_none().then(|| {
            let lists_open = self.dropdown == Dropdown::DetailsLists;
            let in_favorites = self.is_in_favorites(&meta);
            let custom_lists: Vec<(String, String, bool)> = self
                .data
                .active_custom_lists()
                .into_iter()
                .map(|list| {
                    (
                        list.id.clone(),
                        list.name.clone(),
                        self.is_in_list(&list.id, &meta),
                    )
                })
                .collect();
            let saved_in_lists = in_favorites || custom_lists.iter().any(|(_, _, active)| *active);

            let lists_popover = lists_open.then(|| {
                let fav_meta = meta.clone();
                let new_list_meta = meta.clone();
                let mut custom_scroll = div()
                    .id("details-lists-custom-scroll")
                    .max_h(sp(220.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(sp(2.));

                for (idx, (list_id, list_name, active)) in custom_lists.into_iter().enumerate() {
                    let toggle_meta = meta.clone();
                    custom_scroll = custom_scroll.child(
                        div()
                            .id(("details-list-row", idx))
                            .w_full()
                            .h(sp(36.))
                            .px(sp(10.))
                            .rounded(sp(8.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(sp(8.))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if active { c(ACTION) } else { ca(FG_PRIMARY) })
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(div().flex_1().min_w_0().truncate().child(list_name))
                            .when(active, |d| {
                                d.child(icons::icon(icons::CHECK, 15., ch(ACTION)))
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                s.toggle_list_item(&list_id, (*toggle_meta).clone());
                                cx.notify();
                            })),
                    );
                }

                let panel = div()
                    .id("details-lists-popover")
                    .w(sp(256.))
                    .p(sp(8.))
                    .rounded(sp(12.))
                    .bg(glass_modal_bg())
                    .border_1()
                    .border_color(ca(BORDER_GLASS))
                    .shadow(glass_shadow_lg())
                    .occlude()
                    .flex()
                    .flex_col()
                    .gap(sp(4.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px(sp(10.))
                            .py(sp(4.))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child("Save to list"),
                    )
                    .child(
                        div()
                            .id("details-list-favorites")
                            .w_full()
                            .h(sp(38.))
                            .px(sp(10.))
                            .rounded(sp(8.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(sp(8.))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if in_favorites {
                                c(ACTION)
                            } else {
                                ca(FG_PRIMARY)
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(sp(8.))
                                    .child(icons::icon(
                                        if in_favorites {
                                            icons::HEART
                                        } else {
                                            icons::HEART_OUTLINE
                                        },
                                        16.,
                                        if in_favorites {
                                            ch(ACTION)
                                        } else {
                                            cha(FG_SECONDARY)
                                        },
                                    ))
                                    .child("Favorites"),
                            )
                            .when(in_favorites, |d| {
                                d.child(icons::icon(icons::CHECK, 15., ch(ACTION)))
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                s.toggle_favorites((*fav_meta).clone());
                                cx.notify();
                            })),
                    )
                    .child(custom_scroll)
                    .child(div().w_full().h(sp(1.)).my(sp(2.)).bg(ca(BORDER_SUBTLE)))
                    .child(
                        div()
                            .id("details-list-new")
                            .w_full()
                            .h(sp(36.))
                            .px(sp(10.))
                            .rounded(sp(8.))
                            .flex()
                            .items_center()
                            .gap(sp(8.))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(FG_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::ADD, 15., cha(FG_SECONDARY)))
                            .child("New list")
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                s.dropdown = Dropdown::None;
                                s.open_create_list_modal(Some((*new_list_meta).clone()));
                                cx.notify();
                            })),
                    );

                deferred(div().absolute().top(sp(56.)).left_0().child(panel)).with_priority(2)
            });

            div()
                .relative()
                .child(
                    div()
                        .id("details-save-to-list-btn")
                        .size(sp(48.))
                        .rounded_full()
                        .bg(if saved_in_lists {
                            ca(ACTION_SOFT)
                        } else if lists_open {
                            ca(0xffffff30)
                        } else {
                            ca(0xffffff1a)
                        })
                        .border_1()
                        .border_color(if saved_in_lists {
                            ca(ACTION_BORDER)
                        } else if lists_open {
                            ca(0xffffff55)
                        } else {
                            ca(0xffffff24)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(if saved_in_lists {
                                ca(ACTION_BORDER)
                            } else {
                                ca(0xffffff2e)
                            })
                        })
                        .child(icons::icon(
                            icons::LIST_PLUS,
                            20.,
                            if saved_in_lists {
                                ch(ACTION)
                            } else {
                                cha(FG_PRIMARY)
                            },
                        ))
                        .on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.dropdown = if s.dropdown == Dropdown::DetailsLists {
                                Dropdown::None
                            } else {
                                Dropdown::DetailsLists
                            };
                            cx.notify();
                        }))
                        .tip("Save to Favorites or custom lists"),
                )
                .children(lists_popover)
        });

        let cta_row = div()
            .pt(sp(8.))
            .flex()
            .items_center()
            .gap(sp(12.))
            .child(primary_cta)
            .children(watch_later_btn)
            .children(follow_btn)
            .children(save_to_list_btn)
            .child(more_btn)
            .children(release_notify_btn);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(sp(12.))
            .child(logo_node)
            .child(facts_row)
            .children(genres_node)
            .children(synopsis_node)
            .child(cta_row)
    }

    fn render_details_series_section(
        &mut self,
        meta: Arc<Meta>,
        seasons: &[u32],
        current_season: u32,
        enrichment: Option<&DetailsEnrichment>,
        watch_states: &HashMap<String, EpisodeWatchState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mode = self.screen.details_season_mode;
        let utc_today = chrono::Utc::now().date_naive();

        let mut section = div().w_full().flex().flex_col().gap(sp(16.));

        if !seasons.is_empty() {
            let mode_label = match mode {
                SeasonDisplayMode::Posters => "Posters",
                SeasonDisplayMode::Chips => "List",
            };
            let seasons_header = div()
                .flex()
                .items_center()
                .gap(sp(12.))
                .child(
                    div()
                        .text_size(sp(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child("Seasons"),
                )
                .child(
                    div()
                        .id("details-season-mode-toggle")
                        .h(sp(28.))
                        .px(sp(11.))
                        .rounded(sp(8.))
                        .bg(ca(0xffffff14))
                        .border_1()
                        .border_color(ca(0xffffff22))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(0xffffffcc))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(0xffffff24)).text_color(ca(FG_PRIMARY)))
                        .child(mode_label)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.screen.details_season_mode = match s.screen.details_season_mode {
                                SeasonDisplayMode::Posters => SeasonDisplayMode::Chips,
                                SeasonDisplayMode::Chips => {
                                    s.screen.details_seasons_auto_scrolled = false;
                                    SeasonDisplayMode::Posters
                                }
                            };
                            cx.notify();
                        }))
                        .tip("Toggle between season posters and compact list"),
                );

            section = section.child(seasons_header);

            match mode {
                SeasonDisplayMode::Posters => {
                    if !self.screen.details_seasons_auto_scrolled {
                        self.screen.details_seasons_auto_scrolled = true;
                        if let Some(selected_idx) =
                            seasons.iter().position(|&s| s == current_season)
                            && let Some(target_idx) =
                                auto_scroll_target_index(selected_idx, seasons.len())
                        {
                            self.screen
                                .details_seasons_scroll
                                .scroll_to_item(target_idx);
                            cx.notify();
                        }
                    }
                    let hovered_season = self.screen.details_hovered_season;
                    let mut posters_row = div()
                        .id("details-seasons-scroll")
                        .w_full()
                        .overflow_x_scroll()
                        .restrict_scroll_to_axis()
                        .track_scroll(&self.screen.details_seasons_scroll)
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(sp(14.))
                        .pt(sp(6.))
                        .pb(sp(4.));

                    for &sec in seasons {
                        let is_selected = sec == current_season;
                        let is_hovered = hovered_season == Some(sec);
                        let summary = self.data.season_watch_summary(&meta, sec, utc_today);
                        let all_watched = summary.all_watched();

                        let poster_art = art_cover_rounded_chain(
                            self,
                            &[
                                meta.season_posters.get(&sec),
                                enrichment.and_then(|e| e.season_posters.get(&sec)),
                                meta.poster.as_ref(),
                                meta.background.as_ref(),
                            ],
                            9.,
                            Some((icons::TV, 26.)),
                        );

                        let card_inner = div()
                            .relative()
                            .size_full()
                            .rounded(sp(10.))
                            .overflow_hidden()
                            .bg(c(CARD_BG))
                            .child(poster_art)
                            .when(all_watched, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(sp(6.))
                                        .right(sp(6.))
                                        .size(sp(20.))
                                        .rounded_full()
                                        .bg(c(ACTION))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icons::icon(icons::CHECK, 11., cha(FG_PRIMARY))),
                                )
                            });

                        let poster_frame: AnyElement = if is_hovered {
                            div()
                                .w(sp(118.))
                                .h(sp(176.))
                                .mt(sp(6.))
                                .rounded(sp(10.))
                                .p(sp(if is_selected { 2. } else { 0. }))
                                .border_2()
                                .border_color(if is_selected {
                                    c(0xffffff)
                                } else {
                                    ca(0xffffffaa)
                                })
                                .shadow(glass_shadow())
                                .child(card_inner)
                                .with_animation(
                                    ("season-poster-hover", sec),
                                    Animation::new(SEASON_HOVER_ANIM).with_easing(ease_out_quint()),
                                    move |el, delta| {
                                        let w = 118.0 + 4.0 * delta;
                                        let h = 176.0 + 6.0 * delta;
                                        let top = 6.0 - 5.0 * delta;
                                        el.w(sp(w)).h(sp(h)).mt(sp(top))
                                    },
                                )
                                .into_any_element()
                        } else {
                            div()
                                .w(sp(118.))
                                .h(sp(176.))
                                .mt(sp(6.))
                                .rounded(sp(10.))
                                .when(is_selected, |d| {
                                    d.p(sp(2.)).border_2().border_color(c(0xffffff))
                                })
                                .when(!is_selected, |d| d.border_1().border_color(ca(0xffffff24)))
                                .child(card_inner)
                                .into_any_element()
                        };

                        let meta_right = meta.clone();
                        posters_row = posters_row.child(
                            div()
                                .id(("details-season-poster", sec))
                                .w(sp(124.))
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(sp(8.))
                                .cursor_pointer()
                                .child(
                                    div()
                                        .w(sp(124.))
                                        .h(sp(188.))
                                        .flex()
                                        .justify_center()
                                        .items_start()
                                        .child(poster_frame),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_center()
                                        .text_xs()
                                        .font_weight(if is_selected {
                                            FontWeight::BOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if is_selected {
                                            ca(FG_PRIMARY)
                                        } else {
                                            ca(FG_TERTIARY)
                                        })
                                        .child(season_label(sec)),
                                )
                                .on_hover(cx.listener(move |s, hovered: &bool, _, cx| {
                                    if *hovered {
                                        if s.screen.details_hovered_season != Some(sec) {
                                            s.screen.details_hovered_season = Some(sec);
                                            cx.notify();
                                        }
                                    } else if s.screen.details_hovered_season == Some(sec) {
                                        s.screen.details_hovered_season = None;
                                        cx.notify();
                                    }
                                }))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.toggle_season_watched((*meta_right).clone(), sec);
                                        cx.notify();
                                    }),
                                )
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.screen.season = sec;
                                    s.screen
                                        .details_episodes_scroll
                                        .set_offset(point(px(0.), px(0.)));
                                    s.screen.details_episodes_auto_scrolled_season = None;
                                    cx.notify();
                                }))
                                .tip(format!(
                                    "{} · Right-click to toggle season watched",
                                    season_label(sec)
                                )),
                        );
                    }

                    let seasons_rail = wrap_horizontal_rail(
                        posters_row,
                        self.screen.details_seasons_scroll.clone(),
                        HorizontalRailSpec {
                            prev_id: "details-seasons-prev",
                            next_id: "details-seasons-next",
                            prev_tip: "Scroll seasons left",
                            next_tip: "Scroll seasons right",
                            arrow_top: 80.,
                            item_count: seasons.len(),
                            estimated_content_width: (seasons.len() as f32) * 138.0,
                        },
                        cx,
                    );
                    section = section.child(seasons_rail);
                }
                SeasonDisplayMode::Chips => {
                    let mut chips_row = div().flex().flex_wrap().items_center().gap(sp(8.));
                    for &sec in seasons {
                        let is_selected = sec == current_season;
                        let summary = self.data.season_watch_summary(&meta, sec, utc_today);
                        let all_watched = summary.all_watched();
                        let meta_right = meta.clone();
                        chips_row = chips_row.child(
                            div()
                                .id(("details-season-chip", sec))
                                .h(sp(34.))
                                .px(sp(14.))
                                .rounded_full()
                                .border_1()
                                .when(is_selected, |d| {
                                    d.bg(c(0xffffff))
                                        .border_color(c(0xffffff))
                                        .text_color(c(0x0b0c10))
                                })
                                .when(!is_selected, |d| {
                                    d.bg(ca(0xffffff14))
                                        .border_color(ca(0xffffff22))
                                        .text_color(ca(FG_PRIMARY))
                                        .hover(|s| s.bg(ca(0xffffff26)))
                                })
                                .flex()
                                .items_center()
                                .gap(sp(6.))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .whitespace_nowrap()
                                .cursor_pointer()
                                .child(season_label(sec))
                                .when(all_watched, |d| {
                                    d.child(icons::icon(
                                        icons::CHECK,
                                        11.,
                                        if is_selected {
                                            ch(0x0b0c10)
                                        } else {
                                            ch(ACTION)
                                        },
                                    ))
                                })
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.toggle_season_watched((*meta_right).clone(), sec);
                                        cx.notify();
                                    }),
                                )
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.screen.season = sec;
                                    s.screen
                                        .details_episodes_scroll
                                        .set_offset(point(px(0.), px(0.)));
                                    s.screen.details_episodes_auto_scrolled_season = None;
                                    cx.notify();
                                }))
                                .tip(format!(
                                    "{} · Right-click to toggle season watched",
                                    season_label(sec)
                                )),
                        );
                    }
                    section = section.child(chips_row);
                }
            }
        }

        let show_ep_search = self.screen.details_episode_search_open
            || !self.screen.episode_search.is_empty()
            || self.active_input == ActiveInput::EpisodeSearch;
        if show_ep_search {
            let search_active = self.active_input == ActiveInput::EpisodeSearch;
            let search_text = self.screen.episode_search.clone();
            let has_search = !search_text.is_empty();
            let search_pill = div()
                .id("ep-search-box")
                .w(sp(320.))
                .max_w_full()
                .h(sp(36.))
                .px(sp(14.))
                .rounded_full()
                .bg(ca(0x0d0f16cc))
                .border_1()
                .border_color(if search_active {
                    ca(BORDER_ACTIVE)
                } else {
                    ca(BORDER_MEDIUM)
                })
                .flex()
                .items_center()
                .gap(sp(8.))
                .cursor_text()
                .child(icons::icon(icons::SEARCH, 14., cha(FG_SECONDARY)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(if has_search || search_active {
                            ca(FG_PRIMARY)
                        } else {
                            ca(FG_TERTIARY)
                        })
                        .child(if !has_search {
                            if search_active {
                                "│".to_owned()
                            } else {
                                "Search episodes…".to_owned()
                            }
                        } else if search_active {
                            format!("{search_text}│")
                        } else {
                            search_text
                        }),
                )
                .child(
                    div()
                        .id("ep-search-clear")
                        .size(sp(20.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(SURFACE_STRONG)))
                        .child(icons::icon(icons::CLOSE, 11., cha(FG_SECONDARY)))
                        .on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.screen.episode_search.clear();
                            s.screen.details_episode_search_open = false;
                            if s.active_input == ActiveInput::EpisodeSearch {
                                s.active_input = ActiveInput::None;
                            }
                            cx.notify();
                        }))
                        .tip("Close episode search"),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.dropdown = Dropdown::None;
                    s.active_input = ActiveInput::EpisodeSearch;
                    cx.notify();
                }));
            section = section.child(search_pill);
        }

        let episodes_carousel = self.render_details_episodes_carousel(
            meta,
            current_season,
            enrichment,
            watch_states,
            cx,
        );
        section.child(episodes_carousel)
    }

    fn render_details_episodes_carousel(
        &mut self,
        meta: Arc<Meta>,
        current_season: u32,
        enrichment: Option<&DetailsEnrichment>,
        watch_states: &HashMap<String, EpisodeWatchState>,
        cx: &mut Context<Self>,
    ) -> Div {
        if self.screen.pending > 0 && meta.videos.is_empty() {
            let mut skeletons = div().flex().flex_row().gap(sp(16.));
            for _ in 0..3 {
                skeletons = skeletons.child(
                    div()
                        .w(sp(384.))
                        .h(sp(236.))
                        .flex_shrink_0()
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE)),
                );
            }
            return div().w_full().overflow_hidden().child(skeletons);
        }

        let today = Local::now().date_naive();
        let query = self.screen.episode_search.trim().to_lowercase();
        let searching_all = !query.is_empty();
        let blur_unwatched = self.data.blur_unwatched;

        let episode_indices: Vec<usize> = meta
            .videos
            .iter()
            .enumerate()
            .filter(|(_, v)| {
                if searching_all {
                    let code = format!("s{:02}e{:02}", v.season, v.episode);
                    let short_code = format!("s{} e{}", v.season, v.episode);
                    v.title.to_lowercase().contains(&query)
                        || code.contains(&query)
                        || short_code.contains(&query)
                        || v.released
                            .as_deref()
                            .is_some_and(|r| r.to_lowercase().contains(&query))
                } else {
                    v.season == current_season
                }
            })
            .map(|(i, _)| i)
            .collect();

        if episode_indices.is_empty() {
            if searching_all {
                return div()
                    .py(sp(28.))
                    .flex()
                    .items_center()
                    .gap(sp(12.))
                    .child(components::caption("No matching episodes found."))
                    .child(components::surface_pill_btn(
                        "ep-search-empty-clear",
                        Some(icons::CLOSE),
                        "Clear search",
                        cx,
                        |s, _| {
                            s.screen.episode_search.clear();
                            s.screen.details_episode_search_open = false;
                        },
                    ));
            }
            if !self.screen.errors.is_empty() {
                let meta_retry = meta.clone();
                return div()
                    .py(sp(20.))
                    .flex()
                    .items_center()
                    .gap(sp(12.))
                    .child(components::caption(
                        self.screen.errors.first().cloned().unwrap_or_default(),
                    ))
                    .child(components::surface_pill_btn(
                        "details-episodes-err-retry",
                        Some(icons::REFRESH),
                        "Retry",
                        cx,
                        move |s, _| {
                            s.screen.errors.clear();
                            s.fetch_details_meta((*meta_retry).clone());
                        },
                    ));
            }
            return div()
                .py(sp(24.))
                .child(components::caption("No episodes available."));
        }

        let episode_count = episode_indices.len();
        if !searching_all
            && self.screen.details_episodes_auto_scrolled_season != Some(current_season)
        {
            self.screen.details_episodes_auto_scrolled_season = Some(current_season);
            let resumable_video = self
                .data
                .history
                .iter()
                .find(|e| {
                    e.meta.id == meta.id
                        && e.meta.kind == meta.kind
                        && !e.watched
                        && (e.position > 0.0 || e.last_stream.is_some())
                })
                .map(|e| e.video_id.as_str());
            let focus_idx = focus_episode_index(
                &meta,
                &episode_indices,
                resumable_video,
                watch_states,
                today,
            );
            if let Some(target_idx) = auto_scroll_target_index(focus_idx, episode_count) {
                self.screen
                    .details_episodes_scroll
                    .scroll_to_item(target_idx);
                cx.notify();
            }
        }
        let active_video_id = self.screen.video.clone();
        let mut scroll_track = div()
            .id(("details-ep-carousel", current_season))
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.screen.details_episodes_scroll)
            .flex()
            .flex_row()
            .gap(sp(16.))
            .py(sp(2.));

        for (idx, ep_idx) in episode_indices.into_iter().enumerate() {
            let ep = &meta.videos[ep_idx];
            let watch_state = watch_states
                .get(&ep.id)
                .copied()
                .unwrap_or(EpisodeWatchState::Unwatched);
            let watched = watch_state.is_watched();
            let progress = watch_state.progress();
            let is_active = !active_video_id.is_empty() && active_video_id == ep.id;

            let upcoming = ep
            .released
            .as_deref()
            .and_then(crate::calendar::parse_ymd)
            .is_some_and(|d| d > today);
            let date_label = format_release_date(ep.released.as_deref());

            let runtime = ep.runtime.as_deref().or_else(|| {
                enrichment
                    .and_then(|e| e.episode_runtimes.get(&(ep.season, ep.episode)))
                    .map(String::as_str)
            });
            let ep_rating = ep.rating.as_deref().or_else(|| {
                enrichment
                    .and_then(|e| e.episode_ratings.get(&(ep.season, ep.episode)))
                    .map(String::as_str)
            });

            let thumb = art_cover_rounded_chain(
                self,
                &[
                    ep.thumbnail.as_ref(),
                    meta.background.as_ref(),
                    meta.poster.as_ref(),
                ],
                12.,
                Some((icons::TV, 28.)),
            );

            let blur_spoiler = blur_unwatched && !watched;

            let top_right_badge: Option<Div> = if upcoming {
                Some(
                    div()
                        .absolute()
                        .top(sp(10.))
                        .right(sp(10.))
                        .px(sp(8.))
                        .py(sp(3.))
                        .rounded(sp(6.))
                        .bg(ca(0x0b0d12cc))
                        .border_1()
                        .border_color(ca(0xffffff1a))
                        .text_size(sp(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child("UNAVAILABLE"),
                )
            } else if watched {
                Some(
                    div()
                        .absolute()
                        .top(sp(10.))
                        .right(sp(10.))
                        .size(sp(24.))
                        .rounded_full()
                        .bg(c(ACTION))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icons::CHECK, 13., cha(FG_PRIMARY))),
                )
            } else {
                None
            };

            let code_pill = div().flex().child(
                div()
                    .px(sp(7.))
                    .py(sp(2.))
                    .rounded(sp(5.))
                    .bg(ca(0x0a0c12a8))
                    .border_1()
                    .border_color(ca(0xffffff1a))
                    .text_size(sp(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(0xffffffe6))
                    .child(format!("S{} E{}", ep.season, ep.episode)),
            );

            let mut footer_left = div().flex().items_center().gap(sp(10.));
            if let Some(rt) = runtime {
                footer_left = footer_left.child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(0xffffffbf))
                        .child(rt.to_owned()),
                );
            }
            if let Some(rating) = ep_rating {
                footer_left = footer_left.child(nuvio_imdb_badge(rating, true));
            }

            let footer_row = div()
                .w_full()
                .pt(sp(3.))
                .flex()
                .items_center()
                .justify_between()
                .gap(sp(8.))
                .child(footer_left)
                .when_some(date_label, |d, label| {
                    d.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(0xffffffb8))
                            .whitespace_nowrap()
                            .child(label),
                    )
                });

            let mut overlay_content = div()
                .absolute()
                .left(sp(14.))
                .right(sp(14.))
                .bottom(sp(if progress.is_some() { 13. } else { 11. }))
                .flex()
                .flex_col()
                .gap(sp(4.))
                .child(code_pill)
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(sp(15.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child(ep.title.clone()),
                );

            if let Some(desc) = ep.description.as_ref().filter(|s| !s.trim().is_empty()) {
                overlay_content = overlay_content.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(sp(12.5))
                        .line_height(relative(1.35))
                        .line_clamp(2)
                        .text_color(ca(0xffffffbd))
                        .child(desc.clone()),
                );
            }
            overlay_content = overlay_content.child(footer_row);

            let meta_click = meta.clone();
            let ep_id_click = ep.id.clone();
            let ep_season = ep.season;
            let meta_right = meta.clone();
            let ep_id_right = ep.id.clone();

            let card = div()
                .id(("details-ep-card", idx))
                .relative()
                .w(sp(360.))
                .h(sp(228.))
                .flex_shrink_0()
                .rounded(sp(12.))
                .overflow_hidden()
                .bg(c(0x14151a))
                .border_1()
                .border_color(if is_active {
                    c(0xffffff)
                } else {
                    ca(0xffffff1a)
                })
                .cursor_pointer()
                .hover(|s| s.border_color(ca(0xffffff75)))
                .child(thumb)
                .when(blur_spoiler, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(ca(OVERLAY_SCRIM))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ca(FG_TERTIARY))
                                    .child("Spoiler hidden"),
                            ),
                    )
                })
                .child(div().absolute().inset_0().bg(details_episode_scrim()))
                .children(top_right_badge)
                .child(overlay_content)
                .when_some(progress, |d, pct| {
                    d.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(sp(3.))
                            .bg(ca(0xffffff33))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(pct.clamp(0.03, 1.0)))
                                    .bg(c(0xffffff)),
                            ),
                    )
                })
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.toggle_watched((*meta_right).clone(), ep_id_right.clone());
                        cx.notify();
                    }),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.screen.season = ep_season;
                    s.fetch_streams(meta_click.clone(), ep_id_click.clone());
                    cx.notify();
                }))
                .tip(format!(
                    "S{} E{} · {} (Right-click to toggle watched)",
                    ep.season, ep.episode, ep.title
                ));

            scroll_track = scroll_track.child(card);
        }

        wrap_horizontal_rail(
            scroll_track,
            self.screen.details_episodes_scroll.clone(),
            HorizontalRailSpec {
                prev_id: "details-ep-prev",
                next_id: "details-ep-next",
                prev_tip: "Scroll episodes left",
                next_tip: "Scroll episodes right",
                arrow_top: 94.,
                item_count: episode_count,
                estimated_content_width: (episode_count as f32) * 376.0,
            },
            cx,
        )
    }

    fn render_details_cast_section(
        &mut self,
        meta: &Meta,
        enrichment: Option<&DetailsEnrichment>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let cast = merged_cast(meta, enrichment);
        if cast.is_empty() {
            return None;
        }

        let cast_count = cast.len().min(24);
        let mut row = div()
            .id("details-cast-scroll")
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.screen.details_cast_scroll)
            .flex()
            .flex_row()
            .items_start()
            .gap(sp(20.))
            .py(sp(4.));

        for (idx, member) in cast.into_iter().take(24).enumerate() {
            let loaded_photo = member.photo.as_ref().and_then(|url| {
                self.request_art(url);
                self.loaded_art(url).cloned()
            });

            let avatar = if let Some(image) = loaded_photo {
                div()
                    .size(sp(88.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(c(0x1b1d26))
                    .border_1()
                    .border_color(ca(0xffffff1a))
                    .child(
                        img(image)
                            .size_full()
                            .aspect_square()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover),
                    )
            } else {
                div()
                    .size(sp(88.))
                    .rounded_full()
                    .bg(c(0x1d202a))
                    .border_1()
                    .border_color(ca(0xffffff20))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(0xffffffa0))
                    .child(actor_initials(&member.name))
            };

            let actor_query = member.name.clone();
            let tip = match &member.role {
                Some(role) => format!("{} as {role}", member.name),
                None => format!("Search {}", member.name),
            };

            let mut card = div()
                .id(("details-cast-member", idx))
                .w(sp(102.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(sp(6.))
                .cursor_pointer()
                .child(avatar)
                .child(
                    div()
                        .w_full()
                        .pt(sp(2.))
                        .truncate()
                        .text_center()
                        .text_size(sp(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(FG_PRIMARY))
                        .child(member.name),
                );

            if let Some(role) = member.role {
                card = card.child(
                    div()
                        .w_full()
                        .truncate()
                        .text_center()
                        .text_size(sp(12.))
                        .text_color(ca(FG_TERTIARY))
                        .child(role),
                );
            }

            row = row.child(
                card.on_click(cx.listener(move |s, _, _, cx| {
                    s.input = actor_query.clone();
                    s.search();
                    cx.notify();
                }))
                .tip(tip),
            );
        }

        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(sp(14.))
                .child(
                    div()
                        .text_size(sp(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child("Cast"),
                )
                .child(wrap_horizontal_rail(
                    row,
                    self.screen.details_cast_scroll.clone(),
                    HorizontalRailSpec {
                        prev_id: "details-cast-prev",
                        next_id: "details-cast-next",
                        prev_tip: "Scroll cast left",
                        next_tip: "Scroll cast right",
                        arrow_top: 28.,
                        item_count: cast_count,
                        estimated_content_width: (cast_count as f32) * 122.0,
                    },
                    cx,
                )),
        )
    }

    fn render_details_trailers_section(&mut self, meta: &Meta, cx: &Context<Self>) -> Option<Div> {
        let all_trailers = resolved_trailers(meta);
        if all_trailers.is_empty() {
            return None;
        }

        let mut categories: Vec<String> = Vec::new();
        for item in &all_trailers {
            if !categories
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&item.kind))
            {
                categories.push(item.kind.clone());
            }
        }

        let active_category = self
            .screen
            .details_trailer_category
            .as_ref()
            .filter(|cat| {
                categories
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(cat.as_str()))
            })
            .cloned();

        let pill_label = active_category.clone().unwrap_or_else(|| {
            if categories.len() == 1 {
                categories[0].clone()
            } else {
                "All".into()
            }
        });

        let filtered: Vec<TrailerItem> = if let Some(ref wanted) = active_category {
            all_trailers
                .into_iter()
                .filter(|t| t.kind.eq_ignore_ascii_case(wanted))
                .collect()
        } else {
            all_trailers
        };

        let dd_open = self.dropdown == Dropdown::DetailsTrailerCategory;
        let has_multiple_categories = categories.len() > 1;
        let dd_menu = (dd_open && has_multiple_categories).then(|| {
            let mut list = div()
                .id("details-trailer-cat-menu")
                .w(sp(180.))
                .p(sp(6.))
                .rounded(sp(12.))
                .bg(glass_modal_bg())
                .border_1()
                .border_color(ca(BORDER_GLASS))
                .shadow(glass_shadow_lg())
                .occlude()
                .flex()
                .flex_col()
                .gap(sp(2.))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(components::dropdown_option(
                    "trailer-cat-all",
                    "All",
                    active_category.is_none(),
                    cx,
                    |s, _| {
                        s.screen.details_trailer_category = None;
                    },
                ));

            for (idx, cat) in categories.iter().enumerate() {
                let selected = active_category
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(cat));
                let cat_owned = cat.clone();
                list = list.child(components::dropdown_option(
                    ("trailer-cat-opt", idx),
                    cat.clone(),
                    selected,
                    cx,
                    move |s, _| {
                        s.screen.details_trailer_category = Some(cat_owned.clone());
                    },
                ));
            }
            deferred(div().absolute().top(sp(38.)).left_0().child(list)).with_priority(2)
        });

        let category_pill = div()
            .relative()
            .child(
                div()
                    .id("details-trailer-cat-btn")
                    .h(sp(30.))
                    .px(sp(12.))
                    .rounded_full()
                    .bg(ca(0xffffff1a))
                    .border_1()
                    .border_color(ca(0xffffff24))
                    .flex()
                    .items_center()
                    .gap(sp(6.))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .when(has_multiple_categories, |d| {
                        d.cursor_pointer().hover(|s| s.bg(ca(0xffffff2b)))
                    })
                    .child(pill_label)
                    .child(icons::icon(icons::CARET_DOWN, 14., cha(FG_SECONDARY)))
                    .when(has_multiple_categories, |d| {
                        d.on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.dropdown = if s.dropdown == Dropdown::DetailsTrailerCategory {
                                Dropdown::None
                            } else {
                                Dropdown::DetailsTrailerCategory
                            };
                            cx.notify();
                        }))
                        .tip("Filter videos by category")
                    }),
            )
            .children(dd_menu);

        let trailer_count = filtered.len();
        let mut row = div()
            .id("details-trailers-scroll")
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.screen.details_trailers_scroll)
            .flex()
            .flex_row()
            .items_start()
            .gap(sp(16.))
            .py(sp(2.));
        for (idx, item) in filtered.into_iter().enumerate() {
            let group_name = SharedString::from(format!("details-trailer-group-{idx}"));
            let yt_hd_thumb = item
                .url
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, id)| format!("https://img.youtube.com/vi/{id}/maxresdefault.jpg"));
            let thumb = art_cover_rounded_chain(
                self,
                &[
                    yt_hd_thumb.as_ref(),
                    item.thumbnail.as_ref(),
                    meta.background.as_ref(),
                    meta.poster.as_ref(),
                ],
                10.,
                Some((icons::TRAILER, 26.)),
            );
            let url = item.url;
            let title = item.title;

            row = row.child(
                div()
                    .id(("details-trailer-card", idx))
                    .group(group_name.clone())
                    .w(sp(260.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(sp(8.))
                    .cursor_pointer()
                    .child(
                        div()
                            .relative()
                            .w(sp(260.))
                            .h(sp(146.))
                            .rounded(sp(10.))
                            .overflow_hidden()
                            .bg(c(0x161820))
                            .border_1()
                            .border_color(ca(0xffffff1a))
                            .group_hover(group_name.clone(), |s| s.border_color(ca(0xffffff66)))
                            .child(thumb)
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .bg(ca(0x00000038))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(group_name, |s| s.opacity(1.0))
                                    .child(
                                        div()
                                            .size(sp(44.))
                                            .rounded_full()
                                            .bg(ca(0x0b0d12cc))
                                            .border_1()
                                            .border_color(ca(0xffffff44))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icons::icon(icons::PLAY, 18., cha(FG_PRIMARY))),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(title.clone()),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.open_url(url.as_str());
                    }))
                    .tip(format!("Watch {title}")),
            );
        }

        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(sp(14.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(sp(12.))
                        .child(
                            div()
                                .text_size(sp(22.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child("Trailers"),
                        )
                        .child(category_pill),
                )
                .child(wrap_horizontal_rail(
                    row,
                    self.screen.details_trailers_scroll.clone(),
                    HorizontalRailSpec {
                        prev_id: "details-trailers-prev",
                        next_id: "details-trailers-next",
                        prev_tip: "Scroll trailers left",
                        next_tip: "Scroll trailers right",
                        arrow_top: 54.,
                        item_count: trailer_count,
                        estimated_content_width: (trailer_count as f32) * 276.0,
                    },
                    cx,
                )),
        )
    }

    fn render_details_metadata_section(
        &self,
        meta: &Meta,
        enrichment: Option<&DetailsEnrichment>,
        is_series: bool,
    ) -> Option<Div> {
        let rows = details_info_rows(meta, enrichment);

        if rows.is_empty() {
            return None;
        }

        let heading = if is_series {
            "Show Details"
        } else {
            "Movie Details"
        };

        let mut table = div().w_full().max_w(sp(720.)).flex().flex_col();
        let last_idx = rows.len().saturating_sub(1);
        for (idx, (label, value)) in rows.into_iter().enumerate() {
            table = table.child(
                div()
                    .w_full()
                    .py(sp(12.))
                    .when(idx < last_idx, |d| {
                        d.border_b_1().border_color(ca(0xffffff14))
                    })
                    .flex()
                    .items_start()
                    .gap(sp(16.))
                    .child(
                        div()
                            .w(sp(176.))
                            .flex_shrink_0()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(ca(0xffffffcc))
                            .child(value),
                    ),
            );
        }

        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(sp(10.))
                .child(
                    div()
                        .text_size(sp(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child(heading),
                )
                .child(table),
        )
    }

    fn render_details_streams_panel(
        &self,
        meta: Arc<Meta>,
        active_episode: Option<&Video>,
        cx: &Context<Self>,
    ) -> Div {
        let is_series = meta.kind == "series" || !meta.videos.is_empty();
        let active_vid = if self.screen.video.is_empty() {
            meta.video_id().to_owned()
        } else {
            self.screen.video.clone()
        };

        let addon_filtered_sources: Vec<&Stream> = self
            .screen
            .sources
            .iter()
            .filter(|(provider, _)| {
                self.screen
                    .details_addon_filter
                    .is_none_or(|wanted| *provider == wanted)
            })
            .map(|(_, s)| s)
            .collect();
        let total_sources = addon_filtered_sources.len();
        let torbox_count = addon_filtered_sources
            .iter()
            .filter(|s| s.is_torbox())
            .count();

        let mut providers: Vec<usize> = Vec::new();
        for (provider, _) in &self.screen.sources {
            if !providers.contains(provider) {
                providers.push(*provider);
            }
        }

        let watch_state = self.data.episode_watch_state(&meta.kind, &active_vid);
        let is_watched = watch_state.is_watched();
        let meta_watch = meta.clone();
        let active_vid_watch = active_vid.clone();
        let mut watched_btn = Some(
            div()
                .id("details-streams-watched-btn")
                .h(sp(30.))
                .px(sp(10.))
                .rounded_full()
                .border_1()
                .when(is_watched, |d| {
                    d.bg(ca(ACTION_SOFT))
                        .border_color(ca(ACTION_BORDER))
                        .hover(|s| s.bg(ca(SURFACE_HOVER)))
                })
                .when(!is_watched, |d| {
                    d.bg(ca(SURFACE))
                        .border_color(ca(BORDER_MEDIUM))
                        .hover(|s| s.bg(ca(ACTION_SOFT)).border_color(c(ACTION)))
                })
                .flex()
                .items_center()
                .gap(sp(5.))
                .whitespace_nowrap()
                .flex_shrink_0()
                .cursor_pointer()
                .child(icons::icon(
                    icons::CHECK,
                    12.,
                    if is_watched {
                        ch(ACTION)
                    } else {
                        cha(FG_SECONDARY)
                    },
                ))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if is_watched {
                            c(ACTION)
                        } else {
                            ca(FG_SECONDARY)
                        })
                        .child(if is_watched {
                            "Watched"
                        } else {
                            "Mark watched"
                        }),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_watched((*meta_watch).clone(), active_vid_watch.clone());
                    cx.notify();
                }))
                .tip(if is_watched {
                    "Mark as unwatched"
                } else {
                    "Mark as watched"
                }),
        );

        let mut header = div().p(sp(18.)).pb(sp(10.)).flex().flex_col().gap(sp(10.));

        let panel_heading = if is_series {
            active_episode
                .map(|ep| format!("S{:02}E{:02} · {}", ep.season, ep.episode, ep.title))
                .unwrap_or_else(|| meta.name.clone())
        } else {
            "Streams".into()
        };
        header = header.child(
            components::row()
                .w_full()
                .justify_between()
                .gap(sp(10.))
                .child(
                    components::row()
                        .flex_1()
                        .min_w_0()
                        .gap(sp(10.))
                        .child(components::circle_icon_btn(
                            "details-back-episodes",
                            components::CircleIconButton {
                                diameter: 34.,
                                icon: icons::CHEVRON_BACK,
                                icon_size: 16.,
                                active: false,
                                tooltip: "Close streams".into(),
                            },
                            cx,
                            |s, _| {
                                s.clear_episode_streams();
                            },
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(ca(FG_PRIMARY))
                                .child(panel_heading),
                        ),
                )
                .children(watched_btn.take()),
        );

        if providers.len() > 1 {
            let addon_dd_open = self.dropdown == Dropdown::DetailsAddon;
            let current_label = self
                .screen
                .details_addon_filter
                .and_then(|p| self.data.addons.get(p).map(|a| a.name.clone()))
                .unwrap_or_else(|| "All Addons".into());

            let provider_names: Vec<(usize, String)> = providers
                .iter()
                .map(|&p| {
                    let name = self
                        .data
                        .addons
                        .get(p)
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|| format!("Add-on {}", p + 1));
                    (p, name)
                })
                .collect();

            let selected_filter = self.screen.details_addon_filter;
            let dd_menu = addon_dd_open.then(|| {
                let mut list = div().w_full().flex().flex_col().gap(sp(2.)).child(
                    components::dropdown_option(
                        "addon-opt-all",
                        "All Addons",
                        selected_filter.is_none(),
                        cx,
                        |s, _| {
                            s.screen.details_addon_filter = None;
                        },
                    ),
                );
                for (i, (provider_idx, name)) in provider_names.into_iter().enumerate() {
                    list = list.child(components::dropdown_option(
                        ("addon-opt", i),
                        name,
                        selected_filter == Some(provider_idx),
                        cx,
                        move |s, _| {
                            s.screen.details_addon_filter = Some(provider_idx);
                        },
                    ));
                }
                deferred(
                    components::dropdown_scroll_panel("details-addon-dd-list", 380.)
                        .top(sp(46.))
                        .w_full()
                        .right_0()
                        .child(list),
                )
                .with_priority(1)
            });

            header = header.child(
                div()
                    .relative()
                    .w_full()
                    .child(
                        components::dropdown_trigger(
                            "details-addon-dd",
                            current_label,
                            380.,
                            addon_dd_open,
                            Dropdown::DetailsAddon,
                            cx,
                        )
                        .w_full()
                        .h(sp(40.))
                        .tip("Filter streams by add-on"),
                    )
                    .children(dd_menu),
            );
        }

        if (torbox_count > 0 && total_sources > 1) || self.screen.torbox_only {
            let tb_only = self.screen.torbox_only;
            let filter_pills = components::row()
                .gap(sp(8.))
                .child(
                    div()
                        .id("details-filter-all")
                        .h(sp(30.))
                        .px(sp(14.))
                        .rounded_full()
                        .bg(if !tb_only { c(ACCENT) } else { ca(SURFACE) })
                        .flex()
                        .items_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if !tb_only {
                            ca(FG_PRIMARY)
                        } else {
                            ca(FG_SECONDARY)
                        })
                        .cursor_pointer()
                        .hover(move |s| {
                            if !tb_only {
                                s.bg(c(ACCENT_HOVER))
                            } else {
                                s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                            }
                        })
                        .child(format!("All ({total_sources})"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.screen.torbox_only = false;
                            cx.notify();
                        }))
                        .tip("Show streams from all providers"),
                )
                .child(
                    div()
                        .id("details-filter-torbox")
                        .h(sp(30.))
                        .px(sp(14.))
                        .rounded_full()
                        .bg(if tb_only { c(ACCENT) } else { ca(SURFACE) })
                        .flex()
                        .items_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if tb_only {
                            ca(FG_PRIMARY)
                        } else {
                            ca(FG_SECONDARY)
                        })
                        .cursor_pointer()
                        .hover(move |s| {
                            if tb_only {
                                s.bg(c(ACCENT_HOVER))
                            } else {
                                s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                            }
                        })
                        .child(format!("TorBox ({torbox_count})"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.screen.torbox_only = true;
                            cx.notify();
                        }))
                        .tip("Show only TorBox cached streams"),
                );
            header = header.child(
                components::row()
                    .w_full()
                    .justify_between()
                    .gap(sp(8.))
                    .child(filter_pills),
            );
        }

        if self.screen.streams_pending > 0
            || self.screen.pending > 0
            || self.screen.waiting_subs > 0
        {
            header = header.child(
                div()
                    .w_full()
                    .h(sp(2.))
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .overflow_hidden()
                    .child(div().h_full().w(relative(0.45)).bg(c(ACCENT))),
            );
        }

        if self.screen.waiting_subs > 0 && self.screen.selected.is_some() {
            header = header.child(
                components::surface_pill_btn(
                    "details-skip-subs",
                    Some(icons::PLAY),
                    "Play without waiting for subtitles",
                    cx,
                    |s, _| {
                        s.screen.waiting_subs = 0;
                        s.start_selected();
                    },
                )
                .tip("Start playback immediately without waiting for subtitles"),
            );
        }

        let mut body = div()
            .id(("details-streams", self.streams_generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(sp(12.))
            .pb(sp(20.))
            .flex()
            .flex_col()
            .gap(sp(6.));

        if (self.screen.streams_pending > 0 || self.screen.pending > 0)
            && self.screen.sources.is_empty()
        {
            for _ in 0..5 {
                body = body.child(
                    div()
                        .w_full()
                        .p(sp(14.))
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(sp(14.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(sp(8.))
                                .child(
                                    div()
                                        .w(sp(150.))
                                        .h(sp(13.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_STRONG)),
                                )
                                .child(
                                    div()
                                        .w(sp(230.))
                                        .h(sp(10.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER)),
                                )
                                .child(
                                    div()
                                        .w(sp(180.))
                                        .h(sp(10.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER)),
                                ),
                        )
                        .child(
                            div()
                                .size(sp(38.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(ca(SURFACE_HOVER)),
                        ),
                );
            }
        } else if self.screen.sources.is_empty() {
            let is_local = meta.local.is_some();
            let has_errors = !self.screen.errors.is_empty();
            let has_stream_addon = self
                .data
                .addons
                .iter()
                .any(|a| a.supports("stream", &meta.kind, &active_vid));

            let (empty_title, empty_detail) = if is_local {
                (
                    "Local media file",
                    "Use Play or Resume on the left to watch directly from disk.",
                )
            } else if has_errors {
                (
                    "Could not load streams",
                    "One or more stream add-ons returned an error. Try again or inspect your add-ons.",
                )
            } else if !has_stream_addon {
                (
                    "No stream add-ons installed",
                    "Install a stream add-on to play this title.",
                )
            } else {
                (
                    "No streams found",
                    "Your installed add-ons returned no streams for this title.",
                )
            };

            let mut empty = div()
                .flex_1()
                .py(sp(48.))
                .px(sp(20.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(sp(12.))
                .child(icons::icon(
                    if is_local {
                        icons::PLAY
                    } else if has_errors {
                        icons::WARNING
                    } else {
                        icons::ADDONS
                    },
                    36.,
                    if has_errors && !is_local {
                        ch(WARNING)
                    } else {
                        cha(FG_TERTIARY)
                    },
                ))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .text_center()
                        .child(empty_title),
                )
                .child(div().text_center().child(components::caption(empty_detail)));

            if !is_local {
                let meta_retry = meta.clone();
                let vid_retry = active_vid.clone();
                empty = empty.child(
                    components::row()
                        .pt(sp(4.))
                        .flex_wrap()
                        .justify_center()
                        .gap(sp(10.))
                        .child(
                            components::surface_pill_btn(
                                "details-retry-streams",
                                Some(icons::REFRESH),
                                "Retry",
                                cx,
                                move |s, _| s.fetch_streams(meta_retry.clone(), vid_retry.clone()),
                            )
                            .tip("Retry loading streams"),
                        )
                        .child(
                            components::surface_pill_btn(
                                "details-install-addons",
                                Some(icons::ADDONS),
                                if has_stream_addon {
                                    "Manage Addons"
                                } else {
                                    "Install Addons"
                                },
                                cx,
                                |s, _| s.navigate(Page::Addons),
                            )
                            .tip(if has_stream_addon {
                                "Open Add-ons manager"
                            } else {
                                "Browse and install stream add-ons"
                            }),
                        ),
                );
            }

            body = body.child(empty);
        } else {
            let filtered: Vec<(usize, usize, &Stream)> = self
                .screen
                .sources
                .iter()
                .enumerate()
                .filter(|(_, (provider, stream))| {
                    self.screen
                        .details_addon_filter
                        .is_none_or(|wanted| *provider == wanted)
                        && (!self.screen.torbox_only || stream.is_torbox())
                })
                .map(|(source_idx, (p, s))| (source_idx, *p, s))
                .collect();

            if filtered.is_empty() {
                body = body.child(
                    div()
                        .py(sp(36.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(sp(12.))
                        .child(components::caption("No streams match the active filter."))
                        .child(
                            components::surface_pill_btn(
                                "details-clear-stream-filters",
                                None,
                                "Show all streams",
                                cx,
                                |s, _| {
                                    s.screen.details_addon_filter = None;
                                    s.screen.torbox_only = false;
                                },
                            )
                            .tip("Clear active stream filters"),
                        ),
                );
            } else {
                let total_filtered = filtered.len();
                let shown = &filtered[..total_filtered.min(self.screen.limit)];
                let shown_pairs: Vec<(usize, &Stream)> =
                    shown.iter().map(|&(_, p, s)| (p, s)).collect();
                let last_used_idx = self
                    .data
                    .history
                    .iter()
                    .find(|e| {
                        e.meta.kind == meta.kind
                            && e.video_id == active_vid
                            && e.last_stream.is_some()
                    })
                    .and_then(|e| e.last_stream.as_ref())
                    .and_then(|saved| saved.find_match_index(&shown_pairs, &self.data.addons));
                let top_direct: Option<(crate::addon::StreamSource, String)> = filtered
                    .iter()
                    .find(|(_, _, s)| !s.is_external())
                    .map(|(_, _, s)| {
                        let label = if !s.name.trim().is_empty() {
                            s.name.clone()
                        } else if !s.label.trim().is_empty() {
                            s.label.clone()
                        } else {
                            "Top stream".into()
                        };
                        (s.source.clone(), label)
                    });

                let mut group_order: Vec<usize> = Vec::new();
                for &(_, provider, _) in shown {
                    if !group_order.contains(&provider) {
                        group_order.push(provider);
                    }
                }

                let mut row_idx: usize = 0;
                for provider in group_order {
                    let provider_title = self
                        .data
                        .addons
                        .get(provider)
                        .map(|a| a.name.to_uppercase())
                        .unwrap_or_else(|| "STREAMS".into());

                    body = body.child(
                        div()
                            .px(sp(12.))
                            .pt(sp(8.))
                            .pb(sp(4.))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_TERTIARY))
                            .child(provider_title),
                    );

                    for (shown_idx, &(source_idx, _, stream)) in shown
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, p, _))| *p == provider)
                    {
                        let idx = row_idx;
                        row_idx += 1;

                        let is_last_used = last_used_idx == Some(shown_idx);
                        let is_torbox = stream.is_torbox();
                        let is_external = stream.is_external();
                        let desc_lines: Vec<String> = stream
                            .description
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(str::to_owned)
                            .collect();

                        body = body.child(
                            div()
                                .id(("stream-row", idx))
                                .w_full()
                                .p(sp(14.))
                                .rounded(sp(12.))
                                .when(is_last_used, |d| {
                                    d.bg(ca(ACTION_SOFT)).border_1().border_color(c(ACTION))
                                })
                                .when(!is_last_used, |d| {
                                    d.bg(ca(SURFACE)).border_1().border_color(ca(BORDER_SUBTLE))
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(sp(14.))
                                .cursor_pointer()
                                .hover(|s| s.bg(ca(SURFACE_HOVER)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .flex_col()
                                        .gap(sp(4.))
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(sp(6.))
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(ca(FG_PRIMARY))
                                                        .child(stream.name.clone()),
                                                )
                                                .when(is_last_used && is_watched, |d| {
                                                    d.child(
                                                        div()
                                                            .px(sp(7.))
                                                            .py(sp(2.))
                                                            .rounded_full()
                                                            .bg(c(ACTION))
                                                            .flex()
                                                            .items_center()
                                                            .gap(sp(4.))
                                                            .whitespace_nowrap()
                                                            .flex_shrink_0()
                                                            .child(icons::icon(
                                                                icons::CHECK,
                                                                10.,
                                                                ch(PURE_BLACK),
                                                            ))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(c(PURE_BLACK))
                                                                    .child("Watched"),
                                                            ),
                                                    )
                                                })
                                                .when(is_last_used && !is_watched, |d| {
                                                    d.child(
                                                        div()
                                                            .px(sp(7.))
                                                            .py(sp(2.))
                                                            .rounded_full()
                                                            .bg(c(ACTION))
                                                            .text_xs()
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(c(PURE_BLACK))
                                                            .child("Last used"),
                                                    )
                                                })
                                                .when(is_torbox, |d| {
                                                    d.child(
                                                        div()
                                                            .px(sp(6.))
                                                            .py(sp(2.))
                                                            .rounded_full()
                                                            .bg(ca(ACCENT_SOFT))
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(c(ACCENT))
                                                            .child("TorBox"),
                                                    )
                                                })
                                                .when(is_external, |d| {
                                                    d.child(
                                                        div()
                                                            .px(sp(6.))
                                                            .py(sp(2.))
                                                            .rounded_full()
                                                            .bg(ca(SURFACE_HOVER))
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(ca(FG_TERTIARY))
                                                            .child("External"),
                                                    )
                                                }),
                                        )
                                        .children(desc_lines.into_iter().map(|line| {
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .text_xs()
                                                .text_color(ca(FG_SECONDARY))
                                                .child(line)
                                        })),
                                )
                                .child(
                                    div()
                                        .size(sp(38.))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .bg(ca(SURFACE_STRONG))
                                        .border_1()
                                        .border_color(ca(BORDER_SUBTLE))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(c(ACTION)).border_color(c(ACTION)))
                                        .child(icons::icon(
                                            if is_external {
                                                icons::EXTERNAL_LINK
                                            } else {
                                                icons::PLAY
                                            },
                                            15.,
                                            cha(FG_PRIMARY),
                                        )),
                                )
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if let Some((prov, stream)) =
                                        s.screen.sources.get(source_idx).cloned()
                                    {
                                        if let Some(ext_url) = stream.external_url() {
                                            cx.open_url(ext_url.as_str());
                                        } else {
                                            s.select_stream(prov, stream);
                                            cx.notify();
                                        }
                                    }
                                }))
                                .tip(if is_external {
                                    "Open external stream in browser"
                                } else {
                                    "Play this stream"
                                }),
                        );
                    }
                }

                if total_filtered > self.screen.limit {
                    let left = total_filtered - self.screen.limit;
                    body = body.child(
                        div().pt(sp(8.)).flex().justify_center().child(
                            components::surface_pill_btn(
                                "details-show-more-streams",
                                None,
                                format!("Show more streams ({left} left)"),
                                cx,
                                |s, _| {
                                    s.screen.limit += 40;
                                },
                            )
                            .tip("Show more available streams"),
                        ),
                    );
                }

                if let Some((cast_url, cast_stream_name)) = top_direct {
                    let mut cast_footer = div()
                        .mt(sp(12.))
                        .p(sp(12.))
                        .rounded(sp(12.))
                        .bg(ca(SURFACE))
                        .border_1()
                        .border_color(ca(BORDER_SUBTLE))
                        .flex()
                        .flex_col()
                        .gap(sp(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(sp(8.))
                                .child(
                                    components::row()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(sp(8.))
                                        .child(icons::icon(icons::CAST, 15., cha(FG_SECONDARY)))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(ca(FG_SECONDARY))
                                                .child("Cast to Device (DLNA)"),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("details-find-cast")
                                        .h(sp(28.))
                                        .px(sp(12.))
                                        .rounded_full()
                                        .bg(ca(SURFACE_HOVER))
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ca(FG_PRIMARY))
                                        .whitespace_nowrap()
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(ca(SURFACE_STRONG)))
                                        .child("Find Cast Devices")
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.discover_cast_devices();
                                            cx.notify();
                                        }))
                                        .tip("Scan local network for DLNA cast devices"),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(ca(FG_TERTIARY))
                                .child(format!("Stream: {cast_stream_name}")),
                        );

                    if !self.screen.devices.is_empty() {
                        let mut device_pills = div().flex().flex_wrap().gap(sp(6.));
                        for (d_idx, device) in self.screen.devices.iter().enumerate() {
                            let dev_owned = device.clone();
                            let source_owned = cast_url.clone();
                            device_pills = device_pills.child(
                                div()
                                    .id(("cast-device", d_idx))
                                    .h(sp(30.))
                                    .px(sp(12.))
                                    .rounded_full()
                                    .bg(ca(SURFACE_HOVER))
                                    .border_1()
                                    .border_color(ca(BORDER_SUBTLE))
                                    .flex()
                                    .items_center()
                                    .gap(sp(6.))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ca(FG_PRIMARY))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(ACTION)))
                                    .child(icons::icon(icons::CAST, 13., cha(FG_PRIMARY)))
                                    .child(device.name.clone())
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        let resolved = match &source_owned {
                                            crate::addon::StreamSource::Direct(url) => url.clone(),
                                            crate::addon::StreamSource::Torrent {
                                                info_hash,
                                                file_idx,
                                                trackers,
                                                file_filters,
                                            } => {
                                                if let Some(eng) = s.engine.as_ref() {
                                                    eng.url_for_torrent(
                                                        info_hash,
                                                        *file_idx,
                                                        trackers,
                                                        file_filters,
                                                    )
                                                } else {
                                                    let reason = s
                                                        .engine_stats
                                                        .error
                                                        .clone()
                                                        .unwrap_or_else(|| {
                                                            "Built-in streaming engine is still starting."
                                                                .into()
                                                        });
                                                    s.show_toast(reason);
                                                    cx.notify();
                                                    return;
                                                }
                                            }
                                            crate::addon::StreamSource::External(_) => return,
                                        };
                                        s.cast_to_device(dev_owned.clone(), resolved);
                                        cx.notify();
                                    }))
                                    .tip(format!("Cast top stream to {}", device.name)),
                            );
                        }
                        cast_footer = cast_footer.child(device_pills);
                    }

                    body = body.child(cast_footer);
                }
            }
        }

        if !self.screen.errors.is_empty() {
            let meta_retry = meta.clone();
            let vid_retry = active_vid;
            let show_retry = meta.local.is_none()
                && self.screen.streams_pending == 0
                && !self.screen.sources.is_empty();
            body = body.child(
                div()
                    .mt(sp(8.))
                    .px(sp(12.))
                    .py(sp(10.))
                    .rounded(sp(10.))
                    .bg(ca(WARNING_SOFT))
                    .border_1()
                    .border_color(ca(WARNING_BORDER))
                    .flex()
                    .flex_col()
                    .gap(sp(8.))
                    .child(div().flex().flex_col().gap(sp(4.)).children(
                        self.screen.errors.iter().map(|err| {
                            components::row()
                                .gap(sp(6.))
                                .child(icons::icon(icons::WARNING, 13., ch(WARNING)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(c(WARNING))
                                        .child(err.clone()),
                                )
                        }),
                    ))
                    .when(show_retry, |d| {
                        d.child(
                            div().flex().justify_end().child(
                                components::surface_pill_btn(
                                    "details-streams-err-retry",
                                    Some(icons::REFRESH),
                                    "Retry",
                                    cx,
                                    move |s, _| {
                                        s.fetch_streams(meta_retry.clone(), vid_retry.clone());
                                    },
                                )
                                .h(sp(32.))
                                .tip("Retry loading streams"),
                            ),
                        )
                    }),
            );
        }

        div()
            .w(sp(420.))
            .flex_shrink_0()
            .h_full()
            .rounded(sp(24.))
            .bg(glass_panel_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HeroCta, HeroCtaAction, actor_initials, auto_scroll_target_index, build_hero_cta,
        details_info_rows, focus_episode_index, format_release_date, merged_cast, normalize_status,
        resolved_certification,
    };
    use crate::{
        addon::{CastMember, Meta, Video},
        details_enrichment::DetailsEnrichment,
        store::EpisodeWatchState,
    };
    use chrono::NaiveDate;
    use std::collections::HashMap;

    #[test]
    fn format_release_date_formats_iso_timestamps_and_rejects_invalid() {
        assert_eq!(
            format_release_date(Some("2026-12-12T00:00:00.000Z")).as_deref(),
            Some("12 Dec 2026")
        );
        assert_eq!(
            format_release_date(Some("2027-01-02")).as_deref(),
            Some("2 Jan 2027")
        );
        assert_eq!(format_release_date(Some("TBA")), None);
        assert_eq!(format_release_date(None), None);
    }

    #[test]
    fn normalize_status_maps_continuing_and_running_to_ongoing() {
        assert_eq!(normalize_status("Continuing"), "Ongoing");
        assert_eq!(normalize_status("running"), "Ongoing");
        assert_eq!(normalize_status("  Running  "), "Ongoing");
        assert_eq!(normalize_status("Ended"), "Ended");
        assert_eq!(normalize_status("In Development"), "In Development");
    }

    #[test]
    fn actor_initials_extracts_first_and_last_letters() {
        assert_eq!(actor_initials("Michael C. Hall"), "MH");
        assert_eq!(actor_initials("Uma Thurman"), "UT");
        assert_eq!(actor_initials("Zendaya"), "Z");
        assert_eq!(actor_initials("   "), "?");
    }

    #[test]
    fn merged_cast_applies_movie_cast_photos_in_billing_order() {
        let meta = Meta {
            id: "tt0372784".into(),
            kind: "movie".into(),
            name: "Batman Begins".into(),
            cast: vec![
                "Christian Bale".into(),
                "Michael Caine".into(),
                "Ken Watanabe".into(),
            ],
            ..Default::default()
        };
        let enrichment = DetailsEnrichment {
            cast: vec![
                CastMember {
                    name: "Christian Bale".into(),
                    role: None,
                    photo: Some("https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg".into()),
                },
                CastMember {
                    name: "Michael Caine".into(),
                    role: None,
                    photo: None,
                },
                CastMember {
                    name: "Ken Watanabe".into(),
                    role: None,
                    photo: Some("https://m.media-amazon.com/images/M/kw._V1_UX300_.jpg".into()),
                },
            ],
            ..Default::default()
        };

        let merged = merged_cast(&meta, Some(&enrichment));
        let names: Vec<&str> = merged.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Christian Bale", "Michael Caine", "Ken Watanabe"]
        );
        assert_eq!(
            merged[0].photo.as_deref(),
            Some("https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg")
        );
        assert_eq!(merged[1].photo, None);
        assert_eq!(
            merged[2].photo.as_deref(),
            Some("https://m.media-amazon.com/images/M/kw._V1_UX300_.jpg")
        );
    }

    #[test]
    fn build_hero_cta_selects_resume_next_unwatched_or_movie_play() {
        let series = Meta {
            id: "tt100".into(),
            kind: "series".into(),
            name: "Demo Series".into(),
            videos: vec![
                Video {
                    id: "tt100:1:1".into(),
                    title: "Pilot".into(),
                    season: 1,
                    episode: 1,
                    released: Some("2025-01-01".into()),
                    ..Default::default()
                },
                Video {
                    id: "tt100:2:7".into(),
                    title: "Game On".into(),
                    season: 2,
                    episode: 7,
                    released: Some("2025-06-01".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let mut watched = HashMap::new();
        let resumed = build_hero_cta(&series, Some("tt100:2:7"), &watched, "2026-12-21");
        assert_eq!(resumed.label, "Resume S2 E7");
        assert_eq!(
            resumed.action,
            HeroCtaAction::Resume {
                video_id: "tt100:2:7".into()
            }
        );

        let first_play = build_hero_cta(&series, None, &watched, "2026-12-21");
        assert_eq!(first_play.label, "Play S1 E1");
        assert_eq!(
            first_play.action,
            HeroCtaAction::OpenEpisode {
                video_id: "tt100:1:1".into(),
                season: 1
            }
        );

        watched.insert("tt100:1:1".into(), EpisodeWatchState::Watched);
        let next_unwatched = build_hero_cta(&series, None, &watched, "2026-12-21");
        assert_eq!(next_unwatched.label, "Play S2 E7");
        assert_eq!(
            next_unwatched.action,
            HeroCtaAction::OpenEpisode {
                video_id: "tt100:2:7".into(),
                season: 2
            }
        );

        let movie = Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Default::default()
        };
        assert_eq!(
            build_hero_cta(&movie, None, &HashMap::new(), "2026-12-21"),
            HeroCta {
                label: "Play".into(),
                action: HeroCtaAction::PlayMovie {
                    video_id: "tt0133093".into()
                }
            }
        );
        assert_eq!(
            build_hero_cta(&movie, Some("tt0133093"), &HashMap::new(), "2026-12-21"),
            HeroCta {
                label: "Resume".into(),
                action: HeroCtaAction::Resume {
                    video_id: "tt0133093".into()
                }
            }
        );
    }

    #[test]
    fn auto_scroll_target_index_brings_selected_item_and_next_neighbor_into_view() {
        assert_eq!(auto_scroll_target_index(0, 16), None);
        assert_eq!(auto_scroll_target_index(14, 16), Some(15));
        assert_eq!(auto_scroll_target_index(15, 16), Some(15));
        assert_eq!(auto_scroll_target_index(5, 16), Some(6));
        assert_eq!(auto_scroll_target_index(0, 0), None);
    }

    #[test]
    fn focus_episode_index_prefers_resumable_then_first_unwatched_released() {
        let series = Meta {
            id: "tt0460681".into(),
            kind: "series".into(),
            name: "Supernatural".into(),
            videos: vec![
                Video {
                    id: "tt0460681:15:1".into(),
                    title: "Back and to the Future".into(),
                    season: 15,
                    episode: 1,
                    released: Some("2019-10-11".into()),
                    ..Default::default()
                },
                Video {
                    id: "tt0460681:15:14".into(),
                    title: "Last Holiday".into(),
                    season: 15,
                    episode: 14,
                    released: Some("2020-10-08".into()),
                    ..Default::default()
                },
                Video {
                    id: "tt0460681:15:15".into(),
                    title: "Gimme Shelter".into(),
                    season: 15,
                    episode: 15,
                    released: Some("2020-10-15".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let indices = vec![0, 1, 2];
        let today = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let mut watched = HashMap::new();
        watched.insert("tt0460681:15:1".into(), EpisodeWatchState::Watched);
        watched.insert("tt0460681:15:14".into(), EpisodeWatchState::Watched);

        assert_eq!(
            focus_episode_index(&series, &indices, Some("tt0460681:15:15"), &watched, today),
            2
        );
        assert_eq!(
            focus_episode_index(&series, &indices, None, &watched, today),
            2
        );
        watched.insert("tt0460681:15:15".into(), EpisodeWatchState::Watched);
        assert_eq!(
            focus_episode_index(&series, &indices, None, &watched, today),
            0
        );
    }

    #[test]
    fn resolved_certification_prefers_meta_then_enrichment_and_ignores_blank() {
        let mut meta = Meta {
            id: "tt2800001".into(),
            kind: "movie".into(),
            name: "Sense and Sensibility".into(),
            ..Default::default()
        };
        let enriched = DetailsEnrichment {
            certification: Some(" PG ".into()),
            ..Default::default()
        };

        assert_eq!(resolved_certification(&meta, None), None);
        assert_eq!(resolved_certification(&meta, Some(&enriched)), Some("PG"));

        meta.certification = Some("   ".into());
        assert_eq!(resolved_certification(&meta, Some(&enriched)), Some("PG"));
        assert_eq!(
            resolved_certification(
                &meta,
                Some(&DetailsEnrichment {
                    certification: Some("  ".into()),
                    ..Default::default()
                })
            ),
            None
        );

        meta.certification = Some(" PG-13 ".into());
        assert_eq!(
            resolved_certification(&meta, Some(&enriched)),
            Some("PG-13")
        );
    }

    #[test]
    fn details_info_rows_includes_certification_for_movies_and_series_with_meta_precedence() {
        let movie = Meta {
            id: "tt2800001".into(),
            kind: "movie".into(),
            name: "Sense and Sensibility".into(),
            year: Some("2026".into()),
            ..Default::default()
        };
        let movie_enrichment = DetailsEnrichment {
            certification: Some("PG".into()),
            ..Default::default()
        };
        let movie_rows = details_info_rows(&movie, Some(&movie_enrichment));
        assert!(movie_rows.contains(&("Certification", "PG".into())));

        let series = Meta {
            id: "tt0903747".into(),
            kind: "series".into(),
            name: "Breaking Bad".into(),
            year: Some("2008–2013".into()),
            ..Default::default()
        };
        let series_enrichment = DetailsEnrichment {
            certification: Some("TV-MA".into()),
            ..Default::default()
        };
        let series_rows = details_info_rows(&series, Some(&series_enrichment));
        assert!(series_rows.contains(&("Certification", "TV-MA".into())));

        let explicit_meta = Meta {
            certification: Some("R".into()),
            ..movie
        };
        let explicit_rows = details_info_rows(&explicit_meta, Some(&movie_enrichment));
        assert!(explicit_rows.contains(&("Certification", "R".into())));
        assert!(!explicit_rows.contains(&("Certification", "PG".into())));
    }
}
