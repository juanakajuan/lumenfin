mod client;
mod models;
#[cfg(test)]
mod tests;

pub use client::{Listing, directory, fetch_meta_from_addons, fetch_meta_matching};
pub(crate) use client::is_addon_in_failure_cooldown;
#[cfg(test)]
pub use models::Resource;
pub use models::{
    Addon, CastMember, Catalog, Meta, Stream, StreamSource, Subtitle, TrailerItem, Video,
};
