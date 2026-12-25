use super::model::{Data, library_key, resolved_timestamp, stores_meta};
use crate::addon::Meta;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct StarRating(u8);

impl StarRating {
    pub const ALL: [Self; 5] = [Self(1), Self(2), Self(3), Self(4), Self(5)];

    pub fn get(self) -> u8 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidStarRating(u8);

impl fmt::Display for InvalidStarRating {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "star rating must be between 1 and 5, got {}", self.0)
    }
}

impl TryFrom<u8> for StarRating {
    type Error = InvalidStarRating;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|stars| stars.0 == value)
            .ok_or(InvalidStarRating(value))
    }
}

impl From<StarRating> for u8 {
    fn from(stars: StarRating) -> Self {
        stars.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleRating {
    pub kind: String,
    pub meta_id: String,
    pub stars: Option<StarRating>,
    #[serde(default)]
    pub rated_at_ms: i64,
}

impl Data {
    pub fn rating(&self, kind: &str, id: &str) -> Option<StarRating> {
        self.ratings
            .get(&library_key(kind, id))
            .and_then(|rating| rating.stars)
    }

    pub fn rate_title(&mut self, meta: Meta, stars: StarRating, now_ms: i64) -> bool {
        if !stores_meta(&meta) {
            return false;
        }
        self.set_rating(&meta.kind, &meta.id, Some(stars), now_ms);
        self.upsert_saved_meta(meta);
        true
    }

    fn set_rating(&mut self, kind: &str, id: &str, stars: Option<StarRating>, now_ms: i64) {
        let key = library_key(kind, id);
        let previous = self.ratings.get(&key).map_or(0, |r| r.rated_at_ms);
        if self.sync_account.is_some() && !kind.is_empty() && kind != "local" && !id.is_empty() {
            self.pending_sync.mark_rating(key.clone());
        }
        self.ratings.insert(
            key,
            TitleRating {
                kind: kind.to_owned(),
                meta_id: id.to_owned(),
                stars,
                rated_at_ms: resolved_timestamp(now_ms).max(previous.saturating_add(1)),
            },
        );
    }

    pub fn rated_count(&self) -> usize {
        self.ratings.values().filter(|r| r.stars.is_some()).count()
    }

    pub fn clear_rating(&mut self, kind: &str, id: &str, now_ms: i64) -> bool {
        if self.rating(kind, id).is_none() {
            return false;
        }
        self.set_rating(kind, id, None, now_ms);
        self.prune_saved_meta_if_orphaned(kind, id);
        true
    }

    pub fn rated_metas(&self) -> Vec<(Meta, TitleRating)> {
        let mut rated: Vec<(Meta, TitleRating)> = self
            .ratings
            .values()
            .filter(|rating| rating.stars.is_some())
            .map(|rating| {
                (
                    self.stored_or_stub_meta(&rating.kind, &rating.meta_id),
                    rating.clone(),
                )
            })
            .collect();
        rated.sort_by(|(_, a), (_, b)| {
            b.rated_at_ms
                .cmp(&a.rated_at_ms)
                .then_with(|| a.meta_id.cmp(&b.meta_id))
                .then_with(|| a.kind.cmp(&b.kind))
        });
        rated
    }
}
