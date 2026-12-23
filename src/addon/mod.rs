mod client;
mod models;
#[cfg(test)]
mod tests;

pub use client::{Listing, directory};
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "Preserves crate::addon::Resource public export."
    )
)]
pub use models::Resource;
pub use models::{
    Addon, CastMember, Catalog, Meta, Stream, StreamSource, Subtitle, TrailerItem, Video,
};
