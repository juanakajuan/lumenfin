use super::{HorizontalRailSpec, actor_initials, details_info_rows, wrap_horizontal_rail};
use crate::{
    ArtBucket, Dropdown, Session,
    addon::{CastMember, Meta, TrailerItem},
    details_enrichment::DetailsEnrichment,
    ui::{
        components::{self, TooltipExt, art_cover_rounded_chain_in},
        icons,
        theme::*,
    },
};
use gpui::{prelude::*, *};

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

impl Session {
    pub(super) fn render_details_cast_section(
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
                self.request_art_in(url, ArtBucket::Poster);
                self.loaded_art_in(url, ArtBucket::Poster).cloned()
            });

            let avatar = if let Some(image) = loaded_photo {
                div()
                    .size(sp(88.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(c(ON_MEDIA_AVATAR_BG))
                    .border_1()
                    .border_color(ca(ON_MEDIA_BORDER))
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
                    .bg(c(ON_MEDIA_AVATAR_BG))
                    .border_1()
                    .border_color(ca(ON_MEDIA_BORDER))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ca(ON_MEDIA_FG_MUTED))
                    .child(actor_initials(&member.name))
            };

            let actor_query = member.name.clone();
            let tip = match &member.role {
                Some(role) => format!("{} as {role}", member.name),
                None => format!("Search {}", member.name),
            };

            let card = div()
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
                )
                .when_some(member.role, |d, role| {
                    d.child(
                        div()
                            .w_full()
                            .truncate()
                            .text_center()
                            .text_size(sp(12.))
                            .text_color(ca(FG_TERTIARY))
                            .child(role),
                    )
                });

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
            components::column()
                .w_full()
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

    pub(super) fn render_details_trailers_section(
        &mut self,
        meta: &Meta,
        cx: &Context<Self>,
    ) -> Option<Div> {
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
                    .bg(ca(ON_MEDIA_SURFACE))
                    .border_1()
                    .border_color(ca(ON_MEDIA_BORDER))
                    .flex()
                    .items_center()
                    .gap(sp(6.))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(FG_PRIMARY))
                    .when(has_multiple_categories, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(ca(ON_MEDIA_SURFACE_HOVER)))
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
            let thumb = art_cover_rounded_chain_in(
                self,
                &[
                    yt_hd_thumb.as_ref(),
                    item.thumbnail.as_ref(),
                    meta.background.as_ref(),
                    meta.poster.as_ref(),
                ],
                ArtBucket::LandscapeThumb,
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
                            .id(("details-trailer-thumb", idx))
                            .relative()
                            .w(sp(260.))
                            .h(sp(146.))
                            .rounded(sp(10.))
                            .overflow_hidden()
                            .bg(c(ON_MEDIA_CARD_BG))
                            .border_1()
                            .border_color(ca(ON_MEDIA_BORDER))
                            .group_hover(group_name.clone(), |s| {
                                s.border_color(ca(ON_MEDIA_BORDER_STRONG))
                            })
                            .child(thumb)
                            .child(
                                div()
                                    .id(("details-trailer-overlay", idx))
                                    .absolute()
                                    .inset_0()
                                    .bg(ca(ON_MEDIA_HOVER_SCRIM))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(group_name, |s| s.opacity(1.0))
                                    .child(
                                        div()
                                            .size(sp(44.))
                                            .rounded_full()
                                            .bg(ca(ON_MEDIA_PILL_BG))
                                            .border_1()
                                            .border_color(ca(ON_MEDIA_BORDER_MEDIUM))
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
            components::column()
                .w_full()
                .gap(sp(14.))
                .child(
                    components::row()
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

    pub(super) fn render_details_metadata_section(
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
                        d.border_b_1().border_color(ca(ON_MEDIA_DIVIDER))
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
                            .text_color(ca(ON_MEDIA_FG_SOFT))
                            .child(value),
                    ),
            );
        }

        Some(
            components::column()
                .w_full()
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
}

#[cfg(test)]
mod tests {
    use super::merged_cast;
    use crate::{
        addon::{CastMember, Meta, Video},
        details_enrichment::DetailsEnrichment,
        store::EpisodeWatchState,
        ui::details::{
            HeroCta, HeroCtaAction, actor_initials, auto_scroll_target_index, build_hero_cta,
            details_info_rows, focus_episode_index, format_release_date, normalize_status,
            resolved_certification,
        },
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
