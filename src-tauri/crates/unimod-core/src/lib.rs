//! UNIMOD domain core.
//!
//! Deliberately free of Tauri, HTTP and UI concerns: every module here is a pure
//! function or a thin OS binding, so the whole crate compiles and tests under both
//! the MSVC and GNU toolchains. The Tauri shell is a consumer, never a dependency.

pub mod db;
pub mod engine;
pub mod error;
pub mod exec;
pub mod matching;
pub mod models;
pub mod providers;
pub mod scanners;
pub mod security;
pub mod version;

pub use error::{CoreError, Result};
pub use models::*;
pub use version::{Version, VersionRange};

/// Normalise a display title into a stable, URL-safe slug.
///
/// Kept in the crate root because four modules need exactly this behaviour and a
/// second implementation would drift.
pub fn slugify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_dash = true;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::slugify;

    #[test]
    fn slug_handles_punctuation_and_repeats() {
        assert_eq!(slugify("Attack on Titan 3"), "attack-on-titan-3");
        assert_eq!(slugify("SILENT HILL: Townfall"), "silent-hill-townfall");
        assert_eq!(slugify("  --A  B--  "), "a-b");
        assert_eq!(slugify("DRAGON QUEST MONSTERS: The Withered World"),
                   "dragon-quest-monsters-the-withered-world");
    }
}
