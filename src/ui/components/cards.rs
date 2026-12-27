use super::{TooltipExt, row};
use crate::{
    ArtBucket, CardContextMenuTarget, ContinueWatchingDismissScope, ContinueWatchingTarget,
    Session, WatchlistView,
    addon::Meta,
    store::{Entry, StarRating},
    ui::{discover_library::kind_label, icons, theme::*},
};
use gpui::{prelude::*, *};

pub const POSTER_FOOTER_HEIGHT: f32 = 38.0;

pub struct CardOptions {
    pub width: f32,
    pub selected: bool,
    pub progress: Option<f32>,
    pub watched: bool,
    pub rating: Option<StarRating>,
    pub caption: SharedString,
}

impl Default for CardOptions {
    fn default() -> Self {
        Self {
            width: 162.,
            selected: false,
            progress: None,
            watched: false,
            rating: None,
            caption: SharedString::default(),
        }
    }
}

pub fn contained_logo(
    image: std::sync::Arc<RenderImage>,
    max_width: Option<Rems>,
    height: Rems,
) -> Img {
    let node = img(image).h(height).object_fit(ObjectFit::Contain);
    match max_width {
        Some(width) => node.max_w(width),
        None => node.max_w_full(),
    }
}

pub fn art_cover_rounded_chain_loaded_in(
    session: &Session,
    candidates: &[Option<&String>],
    bucket: ArtBucket,
    radius: f32,
    fallback_icon: Option<(&'static [u8], f32)>,
) -> Div {
    let mut node = div()
        .size_full()
        .rounded(sp(radius))
        .bg(c(CARD_BG))
        .overflow_hidden();
    if let Some(image) = session.loaded_art_chain_in(candidates, bucket).cloned() {
        node = node.child(
            img(image)
                .size_full()
                .rounded(sp(radius))
                .object_fit(ObjectFit::Cover),
        );
    } else if let Some((icon, size)) = fallback_icon {
        node = node
            .flex()
            .items_center()
            .justify_center()
            .child(icons::icon(icon, size, cha(FG_MUTED)));
    }
    node
}

pub fn art_cover_rounded_chain_in(
    session: &mut Session,
    candidates: &[Option<&String>],
    bucket: ArtBucket,
    radius: f32,
    fallback_icon: Option<(&'static [u8], f32)>,
) -> Div {
    session.request_art_chain_in(candidates, bucket);
    art_cover_rounded_chain_loaded_in(session, candidates, bucket, radius, fallback_icon)
}

fn card_context_menu_item(
    id: &'static str,
    icon_bytes: &'static [u8],
    label: &'static str,
    danger: bool,
    cx: &Context<Session>,
    action: impl Fn(&mut Session, &mut Context<Session>) + 'static,
) -> Stateful<Div> {
    let icon_color = if danger { ch(DANGER) } else { cha(FG_PRIMARY) };
    let text_color = if danger { c(DANGER) } else { ca(FG_PRIMARY) };
    let hover_bg = if danger { DANGER_SOFT } else { SURFACE_HOVER };
    div()
        .id(id)
        .h(sp(38.))
        .px(sp(10.))
        .rounded(sp(7.))
        .flex()
        .items_center()
        .gap(sp(8.))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(text_color)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |s| s.bg(ca(hover_bg)))
        .child(icons::icon(icon_bytes, 15., icon_color))
        .child(label)
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            action(s, cx);
            cx.notify();
        }))
}

pub fn meta_caption(meta: &Meta, show_kind: bool) -> SharedString {
    let kind = show_kind.then(|| kind_label(&meta.kind));
    let parts: Vec<&str> = [meta.year.as_deref(), kind.as_deref()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    parts.join(" · ").into()
}

fn poster_footer(name: String, caption: SharedString) -> Div {
    div()
        .w_full()
        .h(sp(POSTER_FOOTER_HEIGHT))
        .flex()
        .flex_col()
        .px(sp(2.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ca(FG_PRIMARY))
        .child(div().w_full().truncate().line_height(sp(20.)).child(name))
        .child(
            div()
                .w_full()
                .truncate()
                .text_xs()
                .line_height(sp(18.))
                .font_weight(FontWeight::NORMAL)
                .text_color(ca(FG_SECONDARY))
                .child(caption),
        )
}

impl Session {
    pub fn art_cover_chain_loaded(&self, candidates: &[Option<&String>]) -> Div {
        let mut node = div().size_full().bg(c(CARD_BG)).overflow_hidden();
        if let Some(image) = self.loaded_art_chain(candidates).cloned() {
            node = node.child(img(image).size_full().object_fit(ObjectFit::Cover));
        }
        node
    }

    pub fn art_cover_chain(&mut self, candidates: &[Option<&String>]) -> Div {
        self.request_art_chain(candidates);
        self.art_cover_chain_loaded(candidates)
    }

    pub fn poster_card(
        &self,
        id: impl Into<ElementId>,
        meta: &Meta,
        opts: CardOptions,
        cx: &Context<Self>,
        on_click: impl Fn(&mut Session, &mut Context<Self>) + 'static,
        context_menu: Option<CardContextMenuTarget>,
    ) -> Stateful<Div> {
        let card_id: ElementId = id.into();
        let poster_id = ElementId::Name(SharedString::from(format!("poster-art-{card_id:?}")));
        let group_name = SharedString::from(format!("poster-group-{card_id:?}"));
        let height = opts.width * 1.464;
        let art_candidates = [meta.poster.as_ref(), meta.background.as_ref()];
        let mut poster = div()
            .id(poster_id)
            .relative()
            .w_full()
            .h(sp(height))
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .border_2()
            .border_color(if opts.selected {
                ca(BORDER_ACTIVE)
            } else {
                ca(TRANSPARENT)
            })
            .group_hover(group_name.clone(), |s| s.border_color(ca(BORDER_ACTIVE)))
            .child(art_cover_rounded_chain_loaded_in(
                self,
                &art_candidates,
                ArtBucket::Poster,
                12.,
                None,
            ));

        if opts.watched {
            poster = poster.child(
                div()
                    .absolute()
                    .top(sp(8.))
                    .left(sp(8.))
                    .size(sp(24.))
                    .rounded_full()
                    .bg(c(ACTION))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::CHECK, 13., ch(ON_MEDIA_FG))),
            );
        }

        if let Some(stars) = opts.rating {
            poster = poster.child(
                div()
                    .absolute()
                    .top(sp(8.))
                    .right(sp(8.))
                    .h(sp(24.))
                    .px(sp(7.))
                    .rounded_full()
                    .bg(ca(ON_MEDIA_BADGE_BG))
                    .flex()
                    .items_center()
                    .gap(sp(4.))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(ON_MEDIA_FG))
                    .child(icons::icon(icons::STAR, 12., ch(IMDB_GOLD)))
                    .child(stars.get().to_string()),
            );
        }

        if let Some(progress) = opts.progress {
            let pct = progress.clamp(0.02, 1.0);
            poster = poster.child(
                div()
                    .absolute()
                    .left(sp(10.))
                    .right(sp(10.))
                    .bottom(sp(10.))
                    .h(sp(5.))
                    .rounded_full()
                    .bg(ca(PROGRESS_TRACK))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(pct))
                            .rounded_full()
                            .bg(ca(FG_PRIMARY)),
                    ),
            );
        }

        let footer = poster_footer(meta.name.clone(), opts.caption);

        div()
            .id(card_id)
            .group(group_name)
            .on_hover(Self::details_hover(meta, None, cx))
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(sp(8.))
            .cursor_pointer()
            .child(poster)
            .child(footer)
            .on_click(cx.listener(move |s, _, _, cx| {
                on_click(s, cx);
                cx.notify();
            }))
            .when_some(context_menu, |card, target| {
                card.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        s.open_card_context_menu(target.clone(), e.position);
                        cx.notify();
                    }),
                )
            })
            .when(self.card_context_menu.is_none(), |card| {
                card.tip(meta.name.clone())
            })
    }

    pub fn continue_watching_card(
        &self,
        id: impl Into<ElementId>,
        entry: &Entry,
        width: f32,
        dismiss_scope: ContinueWatchingDismissScope,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let card_id: ElementId = id.into();
        let dismiss_id = ElementId::Name(SharedString::from(format!("cw-dismiss-{card_id:?}")));
        let details_id = ElementId::Name(SharedString::from(format!("cw-details-{card_id:?}")));
        let group_name = SharedString::from(format!("cw-group-{card_id:?}"));
        let height = width * 0.5625;

        let target = ContinueWatchingTarget {
            kind: entry.meta.kind.clone(),
            id: entry.meta.id.clone(),
            video_id: entry.video_id.clone(),
        };
        let target_click = target.clone();
        let target_ctx = CardContextMenuTarget::ContinueWatching {
            target: target.clone(),
            dismiss_scope,
        };
        let target_dismiss = target.clone();
        let target_details = target;

        let resolved_meta = self.data.resolve_entry_meta(entry);
        let (ep_label, ep_title, ep_thumb) =
            continue_watching_episode_info(resolved_meta, &entry.video_id);
        let fallback_icon = if entry.meta.kind == "series"
            || entry.meta.kind == "anime"
            || !resolved_meta.videos.is_empty()
            || !entry.meta.videos.is_empty()
            || entry.video_id != entry.meta.id
        {
            icons::TV
        } else {
            icons::TRAILER
        };
        let time_left = remaining_time_label(entry.position, entry.duration);
        let progress = (entry.duration > 0.).then(|| (entry.position / entry.duration) as f32);

        let cw_tip = match (&ep_label, &ep_title) {
            (Some(code), Some(title)) => format!("Resume {} {code}: {title}", entry.meta.name),
            (Some(code), None) => format!("Resume {} {code}", entry.meta.name),
            _ => format!("Resume {}", entry.meta.name),
        };

        let mut text_stack = div().w_full().min_w_0().flex().flex_col().gap(sp(1.));
        if let Some(code) = ep_label {
            text_stack = text_stack.child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_size(sp(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(ON_MEDIA_FG_SOFT))
                    .child(code),
            );
        }
        text_stack = text_stack.child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_size(sp(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(c(ON_MEDIA_FG))
                .child(entry.meta.name.clone()),
        );
        if let Some(title) = ep_title {
            text_stack = text_stack.child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_size(sp(12.))
                    .text_color(ca(ON_MEDIA_FG_SOFT))
                    .child(title),
            );
        }

        let mut bottom = div()
            .absolute()
            .left(sp(12.))
            .right(sp(12.))
            .bottom(sp(10.))
            .flex()
            .flex_col()
            .gap(sp(8.))
            .child(text_stack);

        if let Some(progress) = progress {
            let pct = progress.clamp(0.02, 1.0);
            bottom = bottom.child(
                div()
                    .w_full()
                    .h(sp(3.))
                    .rounded_full()
                    .bg(ca(ON_MEDIA_PROGRESS_TRACK))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(pct))
                            .rounded_full()
                            .bg(c(ON_MEDIA_FG)),
                    ),
            );
        }

        let mut card = div()
            .id(card_id)
            .group(group_name.clone())
            .on_hover(Self::details_hover(&entry.meta, Some(&entry.video_id), cx))
            .relative()
            .w_full()
            .min_w_0()
            .h(sp(height))
            .rounded(sp(12.))
            .overflow_hidden()
            .bg(c(CARD_BG))
            .border_2()
            .border_color(ca(TRANSPARENT))
            .cursor_pointer()
            .hover(|s| s.border_color(ca(BORDER_ACTIVE)))
            .child(art_cover_rounded_chain_loaded_in(
                self,
                &[
                    ep_thumb,
                    resolved_meta
                        .background
                        .as_ref()
                        .or(entry.meta.background.as_ref()),
                    resolved_meta.poster.as_ref().or(entry.meta.poster.as_ref()),
                ],
                ArtBucket::LandscapeThumb,
                12.,
                Some((fallback_icon, 24.)),
            ))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(sp(12.))
                    .bg(cw_card_scrim()),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.0)
                    .group_hover(group_name.clone(), |s| s.opacity(1.0))
                    .child(
                        div()
                            .size(sp(38.))
                            .rounded_full()
                            .bg(ca(OVERLAY_BADGE))
                            .border_1()
                            .border_color(ca(BORDER_GLASS))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::PLAY, 16., ch(ON_MEDIA_FG))),
                    ),
            )
            .child(bottom);

        if let Some(label) = time_left {
            card = card.child(
                div()
                    .absolute()
                    .top(sp(10.))
                    .right(sp(10.))
                    .px(sp(8.))
                    .py(sp(3.))
                    .rounded(sp(6.))
                    .bg(ca(ON_MEDIA_PILL_BG))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(ON_MEDIA_FG))
                    .child(label),
            );
        }

        card = card.child(
            row()
                .gap(sp(6.))
                .absolute()
                .top(sp(10.))
                .left(sp(10.))
                .opacity(0.0)
                .group_hover(group_name, |s| s.opacity(1.0))
                .child(
                    div()
                        .id(dismiss_id)
                        .size(sp(24.))
                        .rounded_full()
                        .bg(ca(OVERLAY_BADGE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c(DANGER)))
                        .child(icons::icon(icons::CLOSE, 12., ch(ON_MEDIA_FG)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.dismiss_continue_watching(&target_dismiss, dismiss_scope);
                            cx.notify();
                        }))
                        .tip("Dismiss from Continue Watching"),
                )
                .child(
                    div()
                        .id(details_id)
                        .size(sp(24.))
                        .rounded_full()
                        .bg(ca(OVERLAY_BADGE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c(ACCENT)))
                        .child(icons::icon(icons::INFO, 13., ch(ON_MEDIA_FG)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.open_continue_watching_details(&target_details);
                            cx.notify();
                        }))
                        .tip("Open Details"),
                ),
        );

        card.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                s.open_card_context_menu(target_ctx.clone(), e.position);
                cx.notify();
            }),
        )
        .on_click(cx.listener(move |s, _, _, cx| {
            s.resume_continue_watching(target_click.clone());
            cx.notify();
        }))
        .when(self.card_context_menu.is_none(), |card| card.tip(cw_tip))
    }

    pub fn render_card_context_menu(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let menu = self.card_context_menu.as_ref()?;
        let scale = self.ui_scale_factor();
        let vp = window.viewport_size();
        let menu_w = 272.0 * scale;
        let menu_h = 92.0 * scale;
        let margin = 12.0 * scale;
        let max_x = (f32::from(vp.width) - menu_w - margin).max(margin);
        let max_y = (f32::from(vp.height) - menu_h - margin).max(margin);
        let left = f32::from(menu.position.x).clamp(margin, max_x);
        let top = f32::from(menu.position.y).clamp(margin, max_y);

        let target_details = menu.target.clone();
        let target_remove = menu.target.clone();
        let remove_label = match &menu.target {
            CardContextMenuTarget::ContinueWatching { .. } => "Remove from Continue Watching",
            CardContextMenuTarget::Watchlist { view, .. } => match view {
                WatchlistView::WatchLater => "Remove from Watch Later",
                WatchlistView::Following => "Unfollow",
                WatchlistView::Favorites => "Remove from Favorites",
                WatchlistView::LocalFiles => "Remove from Local Files",
                WatchlistView::Custom(_) | WatchlistView::Watched | WatchlistView::Rated => {
                    "Remove from List"
                }
            },
        };

        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("card-context-menu")
                        .w(sp(272.))
                        .p(sp(6.))
                        .rounded(sp(10.))
                        .bg(glass_modal_bg())
                        .border_1()
                        .border_color(ca(BORDER_GLASS))
                        .shadow(glass_shadow_lg())
                        .occlude()
                        .flex()
                        .flex_col()
                        .gap(sp(2.))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(card_context_menu_item(
                            "card-ctx-details",
                            icons::INFO,
                            "Details",
                            false,
                            cx,
                            move |s, _| match &target_details {
                                CardContextMenuTarget::ContinueWatching { target, .. } => {
                                    s.open_continue_watching_details(target);
                                }
                                CardContextMenuTarget::Watchlist { meta, .. } => {
                                    s.card_context_menu = None;
                                    s.details(meta.as_ref().clone());
                                }
                            },
                        ))
                        .child(card_context_menu_item(
                            "card-ctx-remove",
                            icons::CLOSE,
                            remove_label,
                            true,
                            cx,
                            move |s, _| match &target_remove {
                                CardContextMenuTarget::ContinueWatching {
                                    target,
                                    dismiss_scope,
                                } => s.dismiss_continue_watching(target, *dismiss_scope),
                                CardContextMenuTarget::Watchlist { meta, view } => {
                                    s.remove_from_watchlist_view(view, &meta.kind, &meta.id);
                                }
                            },
                        )),
                ),
        )
    }
}

fn remaining_time_label(position: f64, duration: f64) -> Option<String> {
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let pos = if position.is_finite() {
        position.max(0.0)
    } else {
        0.0
    };
    let rem_secs = (duration - pos).max(0.0);
    if rem_secs <= 0.0 {
        return None;
    }
    let total_mins = ((rem_secs / 60.0).ceil() as u64).max(1);
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours > 0 && mins > 0 {
        Some(format!("{hours}h {mins}m left"))
    } else if hours > 0 {
        Some(format!("{hours}h left"))
    } else {
        Some(format!("{mins}m left"))
    }
}

pub(crate) fn continue_watching_episode_info<'a>(
    meta: &'a Meta,
    video_id: &str,
) -> (Option<String>, Option<String>, Option<&'a String>) {
    if let Some(v) = meta.videos.iter().find(|v| v.id == video_id) {
        let label =
            (v.season > 0 || v.episode > 0).then(|| format!("S{} E{}", v.season, v.episode));
        let title = v.title.trim();
        let ep_title = (!title.is_empty() && title != meta.name.trim()).then(|| title.to_owned());
        return (label, ep_title, v.thumbnail.as_ref());
    }
    if video_id == meta.id {
        return (None, None, None);
    }
    if let Some(rest) = video_id
        .strip_prefix(meta.id.as_str())
        .and_then(|s| s.strip_prefix(':'))
        && let Some((season_s, ep_s)) = rest.split_once(':')
        && let (Ok(season), Ok(ep)) = (season_s.parse::<u32>(), ep_s.parse::<u32>())
    {
        return (Some(format!("S{season} E{ep}")), None, None);
    }
    if meta.kind == "series" {
        let mut parts = video_id.split(':');
        if let (Some(prefix), Some(season_s), Some(ep_s), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
            && !prefix.is_empty()
            && let (Ok(season), Ok(ep)) = (season_s.parse::<u32>(), ep_s.parse::<u32>())
        {
            return (Some(format!("S{season} E{ep}")), None, None);
        }
    }
    (None, None, None)
}

#[cfg(test)]
mod cw_tests {
    use super::{continue_watching_episode_info, remaining_time_label};
    use crate::addon::{Meta, Video};

    #[test]
    fn remaining_time_formats_minutes_and_hours() {
        assert_eq!(remaining_time_label(0.0, 0.0), None);
        assert_eq!(remaining_time_label(100.0, 100.0), None);
        assert_eq!(remaining_time_label(2.0, 8.0).as_deref(), Some("1m left"));
        assert_eq!(
            remaining_time_label(1800.0, 2460.0).as_deref(),
            Some("11m left")
        );
        assert_eq!(
            remaining_time_label(0.0, 3600.0).as_deref(),
            Some("1h left")
        );
        assert_eq!(
            remaining_time_label(600.0, 6240.0).as_deref(),
            Some("1h 34m left")
        );
    }

    #[test]
    fn episode_info_extracts_label_title_and_thumbnail() {
        let meta = Meta {
            id: "tt0460681".into(),
            kind: "series".into(),
            name: "Supernatural".into(),
            videos: vec![Video {
                id: "tt0460681:15:5".into(),
                title: "Proverbs 17:3".into(),
                season: 15,
                episode: 5,
                thumbnail: Some("https://example.test/ep.jpg".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let (label, title, thumb) = continue_watching_episode_info(&meta, "tt0460681:15:5");
        assert_eq!(label.as_deref(), Some("S15 E5"));
        assert_eq!(title.as_deref(), Some("Proverbs 17:3"));
        assert_eq!(
            thumb.map(String::as_str),
            Some("https://example.test/ep.jpg")
        );

        let movie = Meta {
            id: "tt0133093".into(),
            kind: "movie".into(),
            name: "The Matrix".into(),
            ..Default::default()
        };
        assert_eq!(
            continue_watching_episode_info(&movie, "tt0133093"),
            (None, None, None)
        );
    }
}
