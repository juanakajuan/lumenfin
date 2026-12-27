use super::{
    HeroCta, HeroCtaAction, build_hero_cta, details_dropdown_item, nuvio_imdb_badge,
    resolved_certification, season_count_label, season_label,
};
use crate::{
    ActiveInput, Dropdown, Modal, Session,
    addon::Meta,
    i18n::{TextKey, tr},
    store::{EpisodeWatchState, SeasonWatchSummary},
    ui::{
        board::open_genre_in_discover,
        components::{self, TooltipExt},
        icons,
        theme::*,
    },
};
use chrono::{Local, NaiveDate};
use gpui::{prelude::*, *};
use std::{collections::HashMap, sync::Arc};

const DETAILS_PRIMARY_CTA_MIN_W: f32 = 320.;

#[derive(Clone, Copy)]
enum HeroButtonTone {
    Default,
    Open,
    Active,
}

struct HeroActionCtx<'a> {
    meta: Arc<Meta>,
    seasons: &'a [u32],
    current_season: u32,
    utc_today: NaiveDate,
    watch_states: &'a HashMap<String, EpisodeWatchState>,
    season_summaries: &'a HashMap<u32, SeasonWatchSummary>,
    is_series: bool,
    active_vid: String,
}

fn hero_circle_icon_btn(
    id: &'static str,
    icon_bytes: &'static [u8],
    tone: HeroButtonTone,
    tip: impl Into<SharedString>,
    cx: &Context<Session>,
    action: impl Fn(&mut Session) + 'static,
) -> Stateful<Div> {
    let (bg, border, hover_bg, icon_color) = match tone {
        HeroButtonTone::Active => (
            ca(ACTION_SOFT),
            ca(ACTION_BORDER),
            ca(ACTION_BORDER),
            ch(ACTION),
        ),
        HeroButtonTone::Open => (
            ca(ON_MEDIA_SURFACE_STRONG),
            ca(ON_MEDIA_BORDER_STRONG),
            ca(ON_MEDIA_SURFACE_HOVER),
            cha(FG_PRIMARY),
        ),
        HeroButtonTone::Default => (
            ca(ON_MEDIA_SURFACE),
            ca(ON_MEDIA_BORDER),
            ca(ON_MEDIA_SURFACE_HOVER),
            cha(FG_PRIMARY),
        ),
    };
    div()
        .id(id)
        .size(sp(48.))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(icons::icon(icon_bytes, 20., icon_color))
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            action(s);
            cx.notify();
        }))
        .tip(tip)
}

impl Session {
    #[expect(
        clippy::too_many_arguments,
        reason = "Internal details hero render helper"
    )]
    pub(super) fn render_details_hero(
        &mut self,
        meta: Arc<Meta>,
        seasons: &[u32],
        current_season: u32,
        utc_today: NaiveDate,
        watch_states: &HashMap<String, EpisodeWatchState>,
        season_summaries: &HashMap<u32, SeasonWatchSummary>,
        cx: &Context<Self>,
    ) -> Div {
        let is_series = meta.kind == "series" || !meta.videos.is_empty();
        let active_vid = if self.screen.video.is_empty() {
            meta.video_id().to_owned()
        } else {
            self.screen.video.clone()
        };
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

        let logo_node = self.render_details_hero_logo(&meta);
        let facts_row = self.render_details_hero_facts(&meta, seasons, is_series);
        let stats =
            crate::store::TitleStats::for_meta(&self.data, &meta, Local::now().date_naive()).map(
                |stats| {
                    components::row()
                        .gap(sp(7.))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ca(ON_MEDIA_FG_STRONG))
                        .child(icons::icon(
                            icons::NETWORK_STATS,
                            15.,
                            cha(ON_MEDIA_FG_STRONG),
                        ))
                        .child(crate::ui::watch_stats::detail_summary(&stats))
                },
            );
        let genres_node = render_details_hero_genres(&meta, cx);
        let synopsis_node = self.render_details_hero_synopsis(&meta, cx);
        let cta_row = self.render_details_hero_actions(
            HeroActionCtx {
                meta,
                seasons,
                current_season,
                utc_today,
                watch_states,
                season_summaries,
                is_series,
                active_vid,
            },
            cta,
            cx,
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(sp(12.))
            .child(logo_node)
            .child(facts_row)
            .children(genres_node)
            .children(stats)
            .children(synopsis_node)
            .child(cta_row)
    }

    fn render_details_hero_logo(&mut self, meta: &Meta) -> Div {
        let logo_img = meta.logo.as_ref().and_then(|url| {
            self.request_art(url);
            self.loaded_art(url).cloned()
        });
        let title = div()
            .max_w(sp(580.))
            .text_size(sp(42.))
            .line_height(relative(1.1))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_color(ca(FG_PRIMARY))
            .child(meta.name.clone());
        if meta.logo.is_some() {
            let content = match logo_img {
                Some(image) => div()
                    .w_full()
                    .max_w(sp(400.))
                    .flex()
                    .items_center()
                    .child(components::contained_logo(image, Some(sp(400.)), sp(104.))),
                None => title,
            };
            div()
                .w_full()
                .h(sp(104.))
                .flex()
                .items_center()
                .child(content)
        } else {
            title
        }
    }

    fn render_details_hero_facts(&self, meta: &Meta, seasons: &[u32], is_series: bool) -> Div {
        let mut facts_row = div()
            .h(sp(24.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(sp(14.));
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
        if let Some(rating) = meta.rating.as_deref() {
            facts_row = facts_row.child(nuvio_imdb_badge(rating, false));
        }
        if let Some(stars) = self.data.rating(&meta.kind, &meta.id) {
            facts_row = facts_row.child(
                div()
                    .id("details-user-rating")
                    .flex()
                    .items_center()
                    .gap(sp(5.))
                    .child(icons::icon(icons::STAR, 14., ch(IMDB_GOLD)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(IMDB_GOLD))
                            .child(format!("{}/5", stars.get())),
                    )
                    .tip("Your rating"),
            );
        }
        if let Some(cert) = resolved_certification(meta, self.screen.details_enrichment.as_ref()) {
            facts_row = facts_row.child(
                div()
                    .px(sp(7.))
                    .py(sp(2.))
                    .rounded(sp(4.))
                    .border_1()
                    .border_color(ca(ON_MEDIA_BORDER_MEDIUM))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(ON_MEDIA_FG_SOFT))
                    .child(cert.to_owned()),
            );
        }
        facts_row
    }

    fn render_details_hero_synopsis(
        &self,
        meta: &Meta,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let expanded = self.screen.description_expanded;
        meta.description.as_ref().map(|desc| {
            div()
                .id("details-description")
                .max_w(sp(520.))
                .text_sm()
                .line_height(relative(1.5))
                .text_color(ca(ON_MEDIA_FG_STRONG))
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
        })
    }

    fn render_details_hero_actions(
        &self,
        ctx: HeroActionCtx<'_>,
        cta: HeroCta,
        cx: &Context<Self>,
    ) -> Div {
        let is_watched = if ctx.is_series {
            self.is_meta_watched_with_states(&ctx.meta, ctx.utc_today, ctx.watch_states)
        } else {
            ctx.watch_states
                .get(&ctx.active_vid)
                .copied()
                .is_some_and(EpisodeWatchState::is_watched)
        };

        let primary_cta = render_details_primary_cta(ctx.meta.clone(), cta, cx);
        let actions_open = self.dropdown == Dropdown::DetailsActions;
        let actions_menu =
            actions_open.then(|| self.render_details_actions_menu(&ctx, is_watched, cx));

        let more_btn = div()
            .relative()
            .child(hero_circle_icon_btn(
                "details-more-btn",
                icons::MORE_HORIZONTAL,
                if actions_open {
                    HeroButtonTone::Open
                } else {
                    HeroButtonTone::Default
                },
                "More actions",
                cx,
                |s| {
                    s.dropdown = if s.dropdown == Dropdown::DetailsActions {
                        Dropdown::None
                    } else {
                        Dropdown::DetailsActions
                    };
                },
            ))
            .children(actions_menu);

        let release_notify_btn = (!ctx.is_series && ctx.meta.local.is_none()).then(|| {
            let enabled = self
                .data
                .release_notifications_enabled(&ctx.meta.kind, &ctx.meta.id);
            let notif_meta = ctx.meta.clone();
            hero_circle_icon_btn(
                "details-release-notify-btn",
                if enabled {
                    icons::BELL_FILLED
                } else {
                    icons::BELL
                },
                if enabled {
                    HeroButtonTone::Active
                } else {
                    HeroButtonTone::Default
                },
                if enabled {
                    format!("{}: On", tr(TextKey::DetailsDigitalReleaseNotifications))
                } else {
                    "Notify when digital release is available".to_owned()
                },
                cx,
                move |s| s.toggle_release_notifications((*notif_meta).clone()),
            )
        });

        let watch_later_btn = ctx.meta.local.is_none().then(|| {
            let active = self.is_in_watch_later(&ctx.meta);
            let wl_meta = ctx.meta.clone();
            hero_circle_icon_btn(
                "details-watch-later-btn",
                if active {
                    icons::BOOKMARK
                } else {
                    icons::BOOKMARK_OUTLINE
                },
                if active {
                    HeroButtonTone::Active
                } else {
                    HeroButtonTone::Default
                },
                if active {
                    "Remove from Watch Later"
                } else {
                    "Add to Watch Later"
                },
                cx,
                move |s| s.toggle_watch_later((*wl_meta).clone()),
            )
        });

        let follow_btn = (ctx.is_series && ctx.meta.local.is_none()).then(|| {
            let active = self.is_following(&ctx.meta);
            let follow_meta = ctx.meta.clone();
            hero_circle_icon_btn(
                "details-follow-btn",
                if active {
                    icons::CALENDAR
                } else {
                    icons::CALENDAR_OUTLINE
                },
                if active {
                    HeroButtonTone::Active
                } else {
                    HeroButtonTone::Default
                },
                if active {
                    "Unfollow series"
                } else {
                    "Follow series on Calendar"
                },
                cx,
                move |s| s.toggle_following((*follow_meta).clone()),
            )
        });

        let rate_btn = ctx.meta.local.is_none().then(|| {
            let current = self.data.rating(&ctx.meta.kind, &ctx.meta.id);
            let rate_meta = ctx.meta.clone();
            hero_circle_icon_btn(
                "details-rate-btn",
                if current.is_some() {
                    icons::STAR
                } else {
                    icons::STAR_OUTLINE
                },
                if current.is_some() {
                    HeroButtonTone::Active
                } else {
                    HeroButtonTone::Default
                },
                current.map_or_else(
                    || "Rate this title".to_owned(),
                    |stars| format!("Change your rating ({}/5)", stars.get()),
                ),
                cx,
                move |s| s.open_rating_modal((*rate_meta).clone(), false),
            )
        });

        let save_to_list_btn = ctx
            .meta
            .local
            .is_none()
            .then(|| self.render_details_lists_button(ctx.meta, cx));

        div()
            .pt(sp(8.))
            .flex()
            .items_center()
            .gap(sp(12.))
            .child(primary_cta)
            .children(watch_later_btn)
            .children(follow_btn)
            .children(save_to_list_btn)
            .children(rate_btn)
            .child(more_btn)
            .children(release_notify_btn)
    }

    fn render_details_actions_menu(
        &self,
        ctx: &HeroActionCtx<'_>,
        is_watched: bool,
        cx: &Context<Self>,
    ) -> Deferred {
        let meta = &ctx.meta;
        let season_summary = if ctx.is_series && !ctx.seasons.is_empty() {
            Some(
                ctx.season_summaries
                    .get(&ctx.current_season)
                    .copied()
                    .unwrap_or_default(),
            )
        } else {
            None
        };

        let meta_watch = meta.clone();
        let active_vid = ctx.active_vid.clone();
        let is_series = ctx.is_series;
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
                        s.toggle_watched((*meta_watch).clone(), active_vid.clone());
                    }
                },
            ));

        if let Some(summary) = season_summary
            && summary.total > 0
        {
            let meta_season = meta.clone();
            let all_watched = summary.all_watched();
            let current_season = ctx.current_season;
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
            list = list.child(details_dropdown_item(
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
            ));
            if self.screen.video.is_empty() {
                let meta_streams = meta.clone();
                let vid_streams = meta.video_id().to_owned();
                list = list.child(details_dropdown_item(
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
    }

    fn render_details_lists_button(&self, meta: Arc<Meta>, cx: &Context<Self>) -> Div {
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

        let lists_scroll_handle = self.smooth_scroll.area("details-lists-custom-scroll");
        let lists_popover = lists_open.then(|| {
            let fav_meta = meta.clone();
            let new_list_meta = meta.clone();
            let mut custom_scroll = div()
                .id("details-lists-custom-scroll")
                .max_h(sp(220.))
                .overflow_y_scroll()
                .track_scroll(&lists_scroll_handle)
                .flex()
                .flex_col()
                .gap(sp(2.));

            for (idx, (list_id, list_name, active)) in custom_lists.into_iter().enumerate() {
                let toggle_meta = meta.clone();
                custom_scroll = custom_scroll.child(list_toggle_row(
                    ("details-list-row", idx),
                    None,
                    list_name,
                    active,
                    cx,
                    move |s| s.toggle_list_item(&list_id, (*toggle_meta).clone()),
                ));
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
                .child(list_toggle_row(
                    "details-list-favorites",
                    Some(if in_favorites {
                        icons::HEART
                    } else {
                        icons::HEART_OUTLINE
                    }),
                    "Favorites",
                    in_favorites,
                    cx,
                    move |s| s.toggle_favorites((*fav_meta).clone()),
                ))
                .child(custom_scroll)
                .child(div().w_full().h(sp(1.)).my(sp(2.)).bg(ca(BORDER_SUBTLE)))
                .child(details_dropdown_item(
                    "details-list-new",
                    icons::ADD,
                    "New list",
                    false,
                    cx,
                    move |s, _| s.open_create_list_modal(Some((*new_list_meta).clone())),
                ));

            deferred(div().absolute().top(sp(56.)).left_0().child(panel)).with_priority(2)
        });

        let tone = if saved_in_lists {
            HeroButtonTone::Active
        } else if lists_open {
            HeroButtonTone::Open
        } else {
            HeroButtonTone::Default
        };

        div()
            .relative()
            .child(hero_circle_icon_btn(
                "details-save-to-list-btn",
                icons::LIST_PLUS,
                tone,
                "Save to Favorites or custom lists",
                cx,
                |s| {
                    s.dropdown = if s.dropdown == Dropdown::DetailsLists {
                        Dropdown::None
                    } else {
                        Dropdown::DetailsLists
                    };
                },
            ))
            .children(lists_popover)
    }
}

fn list_toggle_row(
    id: impl Into<ElementId>,
    leading_icon: Option<&'static [u8]>,
    label: impl Into<SharedString>,
    active: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session) + 'static,
) -> Stateful<Div> {
    let icon_color = if active {
        ch(ACTION)
    } else {
        cha(FG_SECONDARY)
    };
    div()
        .id(id)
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
        .child(
            components::row()
                .flex_1()
                .min_w_0()
                .gap(sp(8.))
                .when_some(leading_icon, |d, ic| {
                    d.child(icons::icon(ic, 16., icon_color))
                })
                .child(div().flex_1().min_w_0().truncate().child(label.into())),
        )
        .when(active, |d| {
            d.child(icons::icon(icons::CHECK, 15., ch(ACTION)))
        })
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            action(s);
            cx.notify();
        }))
}

fn render_details_hero_genres(meta: &Meta, cx: &Context<Session>) -> Option<Div> {
    (!meta.genres.is_empty()).then(|| {
        let mut row = div().flex().flex_wrap().items_center().gap(sp(6.));
        let kind = meta.kind.clone();
        for (idx, genre) in meta.genres.iter().take(6).enumerate() {
            if idx > 0 {
                row = row.child(
                    div()
                        .text_sm()
                        .text_color(ca(ON_MEDIA_FG_SUBTLE))
                        .child("•"),
                );
            }
            let g_owned = genre.clone();
            let kind_owned = kind.clone();
            row = row.child(
                div()
                    .id(("details-genre", idx))
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ca(ON_MEDIA_FG_SOFT))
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
    })
}

fn render_details_primary_cta(
    meta: Arc<Meta>,
    cta: HeroCta,
    cx: &Context<Session>,
) -> Stateful<Div> {
    let cta_action = cta.action;
    div()
        .id("details-primary-cta")
        .when_some(
            match &cta_action {
                HeroCtaAction::OpenEpisode { video_id, .. }
                | HeroCtaAction::Resume { video_id } => Some(video_id),
                _ => None,
            },
            |button, id| button.on_hover(Session::details_hover(&meta, Some(id), cx)),
        )
        .h(sp(50.))
        .min_w(sp(DETAILS_PRIMARY_CTA_MIN_W))
        .px(sp(28.))
        .rounded_full()
        .bg(c(ON_MEDIA_CTA_BG))
        .shadow(glass_shadow())
        .flex()
        .items_center()
        .justify_center()
        .gap(sp(10.))
        .text_base()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(ON_MEDIA_CTA_FG))
        .whitespace_nowrap()
        .flex_shrink_0()
        .cursor_pointer()
        .hover(|s| s.bg(c(ON_MEDIA_CTA_HOVER)))
        .child(icons::icon(icons::PLAY, 15., ch(ON_MEDIA_CTA_FG)))
        .child(cta.label.clone())
        .on_click(cx.listener(move |s, _, _, cx| {
            match &cta_action {
                HeroCtaAction::Resume { video_id } => {
                    if meta.local.is_some() {
                        s.fetch_streams(meta.clone(), video_id.clone());
                    } else {
                        s.resume(meta.clone(), video_id.clone());
                    }
                }
                HeroCtaAction::OpenEpisode { video_id, season } => {
                    s.screen.season = *season;
                    s.open_streams(meta.clone(), video_id.clone());
                }
                HeroCtaAction::PlayMovie { video_id } => {
                    if meta.local.is_none()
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
                        s.fetch_streams(meta.clone(), video_id.clone());
                    }
                }
            }
            cx.notify();
        }))
        .tip(cta.label)
}
