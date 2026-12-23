use crate::{
    PlayerMenu, Session,
    addon::Video,
    store::{Entry, EpisodeWatchState},
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};
use std::{collections::BTreeSet, sync::Arc};

impl Session {
    pub(super) fn render_player_side_tab(&self, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("player-side-tab")
            .absolute()
            .right(sp(0.))
            .top(relative(0.44))
            .w(sp(34.))
            .h(sp(84.))
            .rounded_l(sp(42.))
            .bg(ca(OVERLAY_PANEL))
            .border_1()
            .border_r_0()
            .border_color(ca(BORDER_MEDIUM))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_STRONG)))
            .on_hover(cx.listener(|s, hovered, _, cx| {
                s.player_hud_hovered = *hovered;
                if *hovered {
                    s.wake_player_overlay();
                } else {
                    s.arm_player_overlay_timer(cx);
                }
            }))
            .child(icons::icon(icons::CHEVRON_BACK, 18., cha(FG_PRIMARY)))
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.player_hud_hovered = false;
                s.wake_player_overlay();
                s.player_menu = PlayerMenu::SideDrawer;
                cx.notify();
            }))
            .tip_with_shortcut("Open Episode Drawer", "I")
    }

    pub(super) fn render_player_side_drawer(
        &self,
        entry: &Entry,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let seasons: Vec<u32> = entry
            .meta
            .videos
            .iter()
            .map(|v| v.season)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let current_ep_season = entry
            .meta
            .videos
            .iter()
            .find(|v| v.id == entry.video_id)
            .map(|v| v.season);

        let selected_season = if seasons.contains(&self.screen.season) {
            self.screen.season
        } else {
            current_ep_season
                .or_else(|| seasons.first().copied())
                .unwrap_or(1)
        };

        let season_summary = self.data.season_watch_summary(
            &entry.meta,
            selected_season,
            chrono::Utc::now().date_naive(),
        );

        let mut meta_parts = Vec::new();
        if let Some(year) = &entry.meta.year {
            meta_parts.push(year.clone());
        }
        if let Some(runtime) = &entry.meta.runtime {
            meta_parts.push(runtime.clone());
        }
        if let Some(rating) = &entry.meta.rating {
            meta_parts.push(format!("★ {rating}"));
        }
        if season_summary.total > 0 {
            meta_parts.push(format!(
                "{}/{} watched",
                season_summary.watched, season_summary.total
            ));
        }
        let release_info = meta_parts.join("  ·  ");

        let season_pills = render_drawer_season_pills(&seasons, selected_season, cx);
        let ep_list = self.render_drawer_episode_list(entry, selected_season, cx);

        div()
            .id("player-side-drawer")
            .absolute()
            .w(sp(390.))
            .max_w(relative(0.92))
            .top(sp(76.))
            .bottom(sp(116.))
            .right(sp(20.))
            .rounded(sp(20.))
            .bg(ca(OVERLAY_PANEL))
            .border_1()
            .border_color(ca(BORDER_MEDIUM))
            .shadow_lg()
            .occlude()
            .p(sp(18.))
            .flex()
            .flex_col()
            .gap(sp(12.))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .justify_between()
                    .items_start()
                    .gap(sp(10.))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(4.))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .truncate()
                                    .child(entry.meta.name.clone()),
                            )
                            .when(!release_info.is_empty(), |d| d.child(muted(release_info))),
                    )
                    .child(
                        div()
                            .id("side-drawer-close")
                            .size(sp(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(ca(SURFACE_HOVER)))
                            .child(icons::icon(icons::CLOSE, 15., cha(FG_SECONDARY)))
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.wake_player_overlay();
                                s.player_menu = PlayerMenu::None;
                                cx.notify();
                            }))
                            .tip_with_shortcut("Close Episode Drawer", "Esc"),
                    ),
            )
            .when(!seasons.is_empty(), |d| d.child(season_pills))
            .child(ep_list)
    }

    fn render_drawer_episode_list(
        &self,
        entry: &Entry,
        selected_season: u32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let mut ep_list = div()
            .id("drawer-episodes")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(sp(6.));

        let watch_states = self.data.episode_watch_states(&entry.meta.kind);

        for (idx, video) in entry
            .meta
            .videos
            .iter()
            .filter(|v| v.season == selected_season)
            .enumerate()
        {
            let watch_state = watch_states
                .get(video.id.as_str())
                .copied()
                .unwrap_or(EpisodeWatchState::Unwatched);
            ep_list =
                ep_list.child(self.render_drawer_episode_row(idx, entry, video, watch_state, cx));
        }

        ep_list
    }

    fn render_drawer_episode_row(
        &self,
        idx: usize,
        entry: &Entry,
        video: &Video,
        watch_state: EpisodeWatchState,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let is_current = video.id == entry.video_id;
        let watched = watch_state.is_watched();
        let progress = watch_state.progress();
        let thumb = crate::ui::components::art_cover_rounded_chain_loaded(
            self,
            &[
                video.thumbnail.as_ref(),
                entry.meta.background.as_ref(),
                entry.meta.poster.as_ref(),
            ],
            8.,
            Some((icons::TV, 18.)),
        );
        let ep_id = video.id.clone();
        let ep_id_watch = video.id.clone();
        let ep_season = video.season;
        let ep_tip = if is_current {
            format!("Currently playing E{:02}", video.episode)
        } else if video.title.trim().is_empty() {
            format!("Switch to E{:02}", video.episode)
        } else {
            format!("Switch to E{:02} — {}", video.episode, video.title.trim())
        };

        let watch_btn = div()
            .id(("drawer-ep-watch", idx))
            .size(sp(26.))
            .flex_shrink_0()
            .rounded_full()
            .border_1()
            .when(watched, |d| {
                d.bg(c(ACTION))
                    .border_color(c(ACTION))
                    .hover(|s| s.bg(c(ACTION_HOVER)).border_color(c(ACTION_HOVER)))
            })
            .when(!watched, |d| {
                d.bg(ca(SURFACE))
                    .border_color(ca(BORDER_MEDIUM))
                    .hover(|s| s.bg(ca(ACTION_SOFT)).border_color(c(ACTION)))
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icons::icon(
                icons::CHECK,
                12.,
                if watched {
                    cha(FG_PRIMARY)
                } else {
                    cha(FG_SECONDARY)
                },
            ))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.wake_player_overlay();
                if let Some(meta) = s.playing.as_ref().map(|e| e.meta.clone()) {
                    s.toggle_watched(meta, ep_id_watch.clone());
                }
                cx.notify();
            }))
            .tip(if watched {
                "Mark episode as unwatched"
            } else {
                "Mark episode as watched"
            });

        div()
            .id(("drawer-ep", idx))
            .p(sp(8.))
            .rounded(sp(10.))
            .bg(if is_current {
                ca(ACCENT_SOFT)
            } else {
                ca(SURFACE)
            })
            .border_1()
            .border_color(if is_current {
                c(ACCENT)
            } else if watched {
                ca(ACTION_BORDER)
            } else {
                ca(BORDER_SUBTLE)
            })
            .flex()
            .items_center()
            .gap(sp(10.))
            .cursor_pointer()
            .hover(move |s| {
                if is_current {
                    s.bg(ca(ACCENT_SOFT)).border_color(c(ACCENT_HOVER))
                } else {
                    s.bg(ca(SURFACE_HOVER))
                }
            })
            .child(
                div()
                    .relative()
                    .w(sp(88.))
                    .h(sp(50.))
                    .flex_shrink_0()
                    .rounded(sp(8.))
                    .overflow_hidden()
                    .bg(c(CARD_BG))
                    .child(thumb)
                    .when(is_current, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(sp(8.))
                                .bg(ca(THUMB_SCRIM))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icons::icon(icons::PLAY, 16., ch(ACCENT_HOVER))),
                        )
                    })
                    .when(watched && !is_current, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(sp(4.))
                                .right(sp(4.))
                                .size(sp(18.))
                                .rounded_full()
                                .bg(c(ACTION))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icons::icon(icons::CHECK, 10., cha(FG_PRIMARY))),
                        )
                    })
                    .when_some(progress, |d, pct| {
                        d.child(
                            div()
                                .absolute()
                                .left(sp(4.))
                                .right(sp(4.))
                                .bottom(sp(4.))
                                .h(sp(3.))
                                .rounded_full()
                                .bg(ca(PROGRESS_TRACK))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(pct.clamp(0.03, 1.0)))
                                        .bg(c(ACCENT)),
                                ),
                        )
                    }),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(2.))
                    .child(
                        row()
                            .gap(sp(6.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_current {
                                        ch(ACCENT_HOVER)
                                    } else {
                                        cha(FG_TERTIARY)
                                    })
                                    .child(format!("E{:02}", video.episode)),
                            )
                            .when(watched, |d| d.child(watched_badge()))
                            .when_some(watch_state.percent(), |d, pct| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(ca(FG_SECONDARY))
                                        .child(format!("{pct}%")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if watched && !is_current {
                                ca(FG_SECONDARY)
                            } else {
                                ca(FG_PRIMARY)
                            })
                            .truncate()
                            .child(video.title.clone()),
                    )
                    .when_some(video.released.as_deref(), |d, rel| {
                        let short = rel.split('T').next().unwrap_or(rel).to_owned();
                        d.child(muted(short))
                    }),
            )
            .child(watch_btn)
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                if is_current {
                    s.player_menu = PlayerMenu::None;
                } else if let Some(meta) = s.playing.as_ref().map(|e| Arc::new(e.meta.clone())) {
                    s.switch_to_episode(meta, ep_id.clone(), ep_season);
                }
                cx.notify();
            }))
            .tip(ep_tip)
    }
}

fn render_drawer_season_pills(
    seasons: &[u32],
    selected_season: u32,
    cx: &Context<Session>,
) -> Stateful<Div> {
    let mut season_pills = div()
        .id("drawer-seasons")
        .max_h(sp(104.))
        .overflow_y_scroll()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(sp(6.));
    for (idx, season) in seasons.iter().copied().enumerate() {
        let active = season == selected_season;
        let label = if season == 0 {
            "Specials".to_owned()
        } else {
            format!("Season {season}")
        };
        season_pills = season_pills.child(
            div()
                .id(("drawer-season", idx))
                .h(sp(32.))
                .px(sp(12.))
                .rounded_full()
                .bg(if active { c(ACCENT) } else { ca(SURFACE) })
                .border_1()
                .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                .flex()
                .items_center()
                .justify_center()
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
                .hover(move |s| {
                    if active {
                        s.bg(c(ACCENT_HOVER)).border_color(c(ACCENT_HOVER))
                    } else {
                        s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                    }
                })
                .child(label.clone())
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.screen.season = season;
                    cx.notify();
                }))
                .tip(format!("Switch to {label}")),
        );
    }
    season_pills
}
