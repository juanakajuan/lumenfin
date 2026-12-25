mod client;
mod models;
#[cfg(test)]
mod tests;

pub use client::{Listing, directory};
#[cfg(test)]
pub use models::Resource;
pub use models::{
    Addon, CastMember, Catalog, Meta, Stream, StreamSource, Subtitle, TrailerItem, Video,
};
