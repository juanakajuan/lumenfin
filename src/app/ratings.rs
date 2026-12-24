use super::{AutoWatchState, Modal, Session};
use crate::{
    addon::Meta,
    store::{Data, StarRating},
};

pub(super) fn should_prompt_rating(
    data: &Data,
    meta: &Meta,
    video_id: &str,
    auto_watch: AutoWatchState,
) -> bool {
    auto_watch == AutoWatchState::Marked
        && data.rating(&meta.kind, &meta.id).is_none()
        && meta.is_finished_by(video_id)
}

impl Session {
    pub fn open_rating_modal(&mut self, meta: Meta, finished: bool) {
        self.open_modal(Modal::RateTitle {
            meta: Box::new(meta),
            finished,
        });
    }

    pub(super) fn prompt_finished_rating(&mut self, finished: Option<Meta>) {
        if let Some(meta) = finished
            && self.modal == Modal::None
        {
            self.open_rating_modal(meta, true);
        }
    }

    pub fn submit_rating(&mut self, stars: StarRating) {
        let Modal::RateTitle { meta, .. } = self.modal.clone() else {
            return;
        };
        let name = meta.name.clone();
        let now = chrono::Utc::now().timestamp_millis();
        let rated = self.data.rate_title(*meta, stars, now);
        self.close_modal();
        if rated {
            self.save();
            self.sync_ratings_now();
            self.show_toast(format!("Rated {name} {}/5.", stars.get()));
        }
    }

    pub fn remove_rating(&mut self) {
        let Modal::RateTitle { meta, .. } = self.modal.clone() else {
            return;
        };
        let cleared =
            self.data
                .clear_rating(&meta.kind, &meta.id, chrono::Utc::now().timestamp_millis());
        self.close_modal();
        if cleared {
            self.save();
            self.sync_ratings_now();
            self.show_toast("Rating removed.");
        }
    }
}
