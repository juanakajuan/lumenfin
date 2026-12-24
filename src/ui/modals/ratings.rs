use crate::{
    Session,
    addon::Meta,
    store::StarRating,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

impl Session {
    pub(super) fn render_rate_title_modal(
        &self,
        meta: &Meta,
        finished: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let current = self.data.rating(&meta.kind, &meta.id);
        let filled_up_to = self.rating_hover.or(current);
        let prompt = if finished {
            format!("You finished {}. How was it?", meta.name)
        } else {
            format!("Your rating for {}", meta.name)
        };
        let dismiss_label = if finished { "Not now" } else { "Cancel" };

        let mut stars_row = row().w_full().justify_center().gap(sp(6.));
        for stars in StarRating::ALL {
            stars_row = stars_row.child(self.render_rating_star(
                stars,
                filled_up_to.is_some_and(|limit| stars <= limit),
                cx,
            ));
        }

        let footer = row()
            .w_full()
            .mt(sp(6.))
            .gap(sp(12.))
            .child(
                surface_pill_btn("rating-dismiss", None, dismiss_label, cx, |s, _| {
                    s.close_modal()
                })
                .flex_1()
                .h(sp(42.))
                .tip_with_shortcut(dismiss_label, "Esc"),
            )
            .when(current.is_some(), |d| {
                d.child(
                    surface_pill_btn(
                        "rating-remove",
                        Some(icons::TRASH),
                        "Remove rating",
                        cx,
                        |s, _| s.remove_rating(),
                    )
                    .flex_1()
                    .h(sp(42.))
                    .tip("Remove your rating"),
                )
            });

        let body = column()
            .gap(sp(16.))
            .child(
                div()
                    .text_center()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .child(prompt),
            )
            .child(stars_row)
            .child(
                div()
                    .text_center()
                    .text_xs()
                    .text_color(ca(FG_TERTIARY))
                    .child("Press 1–5 to rate"),
            )
            .child(footer);

        self.modal_shell("Rate", 420., body, cx)
    }

    fn render_rating_star(
        &self,
        stars: StarRating,
        filled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(("rating-star", usize::from(stars.get())))
            .size(sp(56.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .child(if filled {
                icons::icon(icons::STAR, 40., ch(IMDB_GOLD))
            } else {
                icons::icon(icons::STAR_OUTLINE, 40., cha(FG_SECONDARY))
            })
            .on_hover(cx.listener(move |s, hovered: &bool, _, cx| {
                if *hovered {
                    s.rating_hover = Some(stars);
                } else if s.rating_hover == Some(stars) {
                    s.rating_hover = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.submit_rating(stars);
                cx.notify();
            }))
            .tip(format!("Rate {} out of 5", stars.get()))
    }
}
