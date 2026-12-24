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
    pub stars: StarRating,
    #[serde(default)]
    pub rated_at_ms: i64,
}

impl Data {
    pub fn rating(&self, kind: &str, id: &str) -> Option<StarRating> {
        self.ratings
            .get(&library_key(kind, id))
            .map(|rating| rating.stars)
    }

    pub fn rate_title(&mut self, meta: Meta, stars: StarRating, now_ms: i64) -> bool {
        if !stores_meta(&meta) {
            return false;
        }
        let rating = TitleRating {
            kind: meta.kind.clone(),
            meta_id: meta.id.clone(),
            stars,
            rated_at_ms: resolved_timestamp(now_ms),
        };
        self.upsert_saved_meta(meta);
        self.ratings
            .insert(library_key(&rating.kind, &rating.meta_id), rating);
        true
    }

    pub fn clear_rating(&mut self, kind: &str, id: &str) -> bool {
        if self.ratings.remove(&library_key(kind, id)).is_none() {
            return false;
        }
        self.prune_saved_meta_if_orphaned(kind, id);
        true
    }

    pub fn rated_metas(&self) -> Vec<(Meta, TitleRating)> {
        let mut rated: Vec<(Meta, TitleRating)> = self
            .ratings
            .values()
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
