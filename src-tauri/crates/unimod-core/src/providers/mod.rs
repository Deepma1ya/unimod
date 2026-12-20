//! Source adapters.
//!
//! Every provider is a **pure parser**: it receives already-fetched bytes and
//! returns typed models. Fetching, pacing, caching and persistence live in the app
//! layer, which is what makes each parser unit-testable against a fixture with no
//! network and no database.

pub mod ct;
pub mod fling;
pub mod gcm;
pub mod local;

use crate::error::Result;
use crate::models::{IndexCard, ParsedDetail};

/// Everything a source must be able to answer. Object-safe by design so the
/// registry can hold a heterogeneous `Vec<Box<dyn TrainerProvider>>`.
pub trait TrainerProvider: Send + Sync {
    /// Stable key persisted in `trainer_builds.source_id`.
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    /// Base URL shown in Settings.
    fn base_url(&self) -> &'static str;
    /// URL of catalog page `page` (1-based).
    fn index_url(&self, page: u32) -> String;
    /// Parse a catalog page into cards. Must tolerate missing optional fields.
    fn parse_index(&self, body: &str) -> Result<Vec<IndexCard>>;
    /// Parse a trainer detail page. `url` is used only to resolve relative links.
    fn parse_detail(&self, body: &str, url: &str) -> Result<ParsedDetail>;
    /// True when `parse_detail` can extract per-option hotkeys.
    fn exposes_options(&self) -> bool;
}

pub fn registry() -> Vec<Box<dyn TrainerProvider>> {
    vec![
        Box::new(fling::FlingProvider),
        Box::new(gcm::GcmProvider),
    ]
}

pub fn by_id(id: &str) -> Option<Box<dyn TrainerProvider>> {
    registry().into_iter().find(|p| p.id() == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_addressable_and_stable() {
        let reg = registry();
        assert!(reg.len() >= 2);
        for p in &reg {
            let again = by_id(p.id()).expect("id resolves");
            assert_eq!(again.display_name(), p.display_name());
        }
        assert!(by_id("nope").is_none());
    }

    #[test]
    fn fling_pagination_is_one_based() {
        let p = fling::FlingProvider;
        assert_eq!(p.index_url(1), "https://flingtrainer.com/trainer/");
        assert_eq!(p.index_url(4), "https://flingtrainer.com/category/trainer/page/4/");
        assert_eq!(
            fling::search_url("witcher 3"),
            "https://flingtrainer.com/?s=witcher+3"
        );
    }
}
