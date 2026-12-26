mod history;
mod lists;
mod model;
mod persistence;
mod prefs;
mod profiles;
mod ratings;
mod watch_stats;

#[cfg(test)]
mod tests_history;
#[cfg(test)]
mod tests_lists;
#[cfg(test)]
mod tests_prefs;
#[cfg(test)]
mod tests_profiles;
#[cfg(test)]
mod tests_ratings;

pub use history::*;
pub use lists::*;
pub use model::*;
pub(crate) use model::{merge_meta_preserve_richer, stores_meta};
pub use persistence::*;
pub(crate) use prefs::normalize_css_hex;
pub use prefs::*;
pub use ratings::*;
pub use watch_stats::*;
