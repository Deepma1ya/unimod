//! Game Cheats Manager (GCM) catalog adapter.
//!
//! GCM ships a static JSON index of 1,105 trainers (`gcm_trainers.json`, 343 KB,
//! verified 2026-12-19). Two facts shape this adapter (REA §3.1):
//!
//! * `version` is a **release date** (`2026.12.8`), not a game version. Mapping it
//!   to `game_version` would poison the version matcher, so it lands in `updated`
//!   only and the card carries no game-version claim.
//! * `origin` is not always `gcm` — mirrored `fling` rows exist. Rows dedupe on
//!   `(game_name, gcm_url)` rather than on `index`.

use crate::error::{CoreError, Result};
use crate::models::{IndexCard, ParsedDetail};
use crate::providers::TrainerProvider;
use crate::slugify;
use serde::Deserialize;
use std::collections::BTreeSet;

pub const SOURCE_ID: &str = "gcm";
/// Raw index in the upstream repository.
pub const BASE: &str =
    "https://raw.githubusercontent.com/dyang886/Game-Cheats-Manager/main/Game%20Trainers/data/gcm_trainers.json";

pub struct GcmProvider;

#[derive(Debug, Clone, Deserialize)]
struct RawEntry {
    /// Present in the upstream JSON (1-based row number); kept so the schema
    /// stays visible even though ordering comes from the array itself.
    #[allow(dead_code)]
    #[serde(default)]
    index: u32,
    game_name: String,
    #[serde(default)]
    origin: String,
    gcm_url: String,
    #[serde(default)]
    version: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Root {
    List(Vec<RawEntry>),
    Wrapped { trainers: Vec<RawEntry> },
}

fn entries(body: &str) -> Result<Vec<RawEntry>> {
    let root: Root = serde_json::from_str(body)?;
    Ok(match root {
        Root::List(v) => v,
        Root::Wrapped { trainers } => trainers,
    })
}

impl TrainerProvider for GcmProvider {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }

    fn display_name(&self) -> &'static str {
        "Game Cheats Manager"
    }

    fn base_url(&self) -> &'static str {
        BASE
    }

    fn index_url(&self, _page: u32) -> String {
        // Single static document — there is no pagination.
        BASE.to_string()
    }

    fn parse_index(&self, body: &str) -> Result<Vec<IndexCard>> {
        let rows = entries(body)?;
        if rows.is_empty() {
            return Err(CoreError::parse("gcm::index", "index contained zero entries"));
        }
        let mut seen = BTreeSet::new();
        let mut cards = Vec::with_capacity(rows.len());
        for row in rows {
            let title = row.game_name.trim().to_string();
            if title.is_empty() || row.gcm_url.trim().is_empty() {
                continue;
            }
            if !seen.insert((title.clone(), row.gcm_url.clone())) {
                continue;
            }
            cards.push(IndexCard {
                slug: slugify(&title),
                url: row.gcm_url.trim().to_string(),
                thumb_url: None,
                option_count: None,
                // Deliberately no game version: `version` is a release date.
                game_version: None,
                updated: if row.version.trim().is_empty() {
                    None
                } else {
                    Some(row.version.trim().to_string())
                },
                title,
            });
        }
        Ok(cards)
    }

    fn parse_detail(&self, body: &str, url: &str) -> Result<ParsedDetail> {
        // GCM has no per-trainer web page: the row itself is the whole record.
        let rows = entries(body)?;
        let row = rows
            .into_iter()
            .find(|r| r.gcm_url == url)
            .ok_or_else(|| CoreError::parse("gcm::detail", format!("no entry for {url}")))?;
        Ok(ParsedDetail {
            title: row.game_name,
            cover_url: None,
            game_version: None,
            updated: Some(row.version).filter(|v| !v.is_empty()),
            option_count: None,
            options: Vec::new(),
            downloads: Vec::new(),
            notes: format!("origin: {}", if row.origin.is_empty() { "gcm" } else { &row.origin }),
        })
    }

    fn exposes_options(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real rows copied from the upstream index (2026-12-19).
    const BODY: &str = r#"[
        {"index":1,"game_name":"A Dance of Fire and Ice","origin":"gcm","gcm_url":"GCM/GCM Trainers/A Dance of Fire and Ice Trainer.exe","version":"2026.12.8"},
        {"index":2,"game_name":"Angry Birds Space","origin":"gcm","gcm_url":"GCM/GCM Trainers/Angry Birds Space Trainer.exe","version":"2026.12.9"},
        {"index":3,"game_name":"A Dance of Fire and Ice","origin":"gcm","gcm_url":"GCM/GCM Trainers/A Dance of Fire and Ice Trainer.exe","version":"2026.12.8"},
        {"index":4,"game_name":"DREDGE","origin":"fling","gcm_url":"GCM/GCM Trainers/DREDGE Trainer.exe","version":"2025.11.28"}
    ]"#;

    #[test]
    fn parses_rows_and_maps_version_to_release_date() {
        let cards = GcmProvider.parse_index(BODY).expect("gcm parses");
        assert_eq!(cards.len(), 3, "duplicate row must collapse");
        let first = &cards[0];
        assert_eq!(first.title, "A Dance of Fire and Ice");
        assert_eq!(first.slug, "a-dance-of-fire-and-ice");
        assert_eq!(first.updated.as_deref(), Some("2026.12.8"));
        assert_eq!(first.game_version, None, "release date must never become a game version");
        assert_eq!(first.url, "GCM/GCM Trainers/A Dance of Fire and Ice Trainer.exe");
    }

    #[test]
    fn accepts_the_wrapped_variant() {
        let wrapped = r#"{"trainers":[{"index":1,"game_name":"X","origin":"gcm","gcm_url":"a/x.exe","version":"1"}]}"#;
        let cards = GcmProvider.parse_index(wrapped).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].title, "X");
    }

    #[test]
    fn rejects_empty_and_malformed_indices() {
        assert!(GcmProvider.parse_index("[]").is_err());
        assert!(GcmProvider.parse_index("not json").is_err());
        assert!(GcmProvider.parse_detail(BODY, "missing").is_err());
    }

    #[test]
    fn detail_resolves_by_url() {
        let d = GcmProvider
            .parse_detail(BODY, "GCM/GCM Trainers/DREDGE Trainer.exe")
            .unwrap();
        assert_eq!(d.title, "DREDGE");
        assert_eq!(d.updated.as_deref(), Some("2025.11.28"));
        assert!(d.options.is_empty());
    }
}
