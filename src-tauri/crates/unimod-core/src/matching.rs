//! Candidate ranking: the score ladder from REA §5 as one pure function.
//!
//! Inputs are the bound executable's fingerprint (hash + version strings) and
//! every trainer build known for the game. Output is one [`MatchScore`] per
//! build, ordered best-first, with `recommended` set on the top scorer only if
//! it cleared the 600 floor. No I/O happens here.

use crate::models::{BuildKind, MatchScore, TrainerBuild};
use crate::version::{render, Version, VersionRange};
use std::cmp::Ordering;

/// What the bound `.exe` tells us. All fields are optional because a freshly
/// bound file may lack PE version resources or a known hash.
pub struct MatchTarget<'a> {
    pub sha256: Option<&'a str>,
    pub exe_version: Option<&'a str>,
    pub product_version: Option<&'a str>,
}

/// Score floor at which the top candidate earns the `Recommended` badge.
pub const RECOMMENDED_FLOOR: u16 = 600;

/// Source priority used only as the final tie-break. Lower number wins.
/// Mirrors the Settings page ordering: Local 0, FLiNG 1, GCM 2, CT 3.
pub fn source_priority(source_id: &str) -> u32 {
    match source_id {
        "local" => 0,
        "fling" => 1,
        "gcm" => 2,
        "ct" => 3,
        _ => 9,
    }
}

/// Deterministic beats convenient: standalone builds before auto-updating ones.
fn kind_rank(kind: BuildKind) -> u8 {
    match kind {
        BuildKind::Standalone => 0,
        BuildKind::Native => 1,
        BuildKind::Local => 2,
        BuildKind::CheatTable => 3,
        BuildKind::AutoUpdating => 4,
    }
}

fn score_one(
    build: &TrainerBuild,
    target_version: Option<&Version>,
    target_sha: Option<&str>,
) -> (u16, String) {
    // 1 — exact hash hit outranks every version signal.
    if let (Some(want), Some(have)) = (target_sha, build.sha256.as_deref()) {
        let have = have.trim();
        if !want.is_empty() && !have.is_empty() && want.eq_ignore_ascii_case(have) {
            return (1000, "Verified build".into());
        }
    }

    let (Some(tv), Some(range_raw)) = (target_version, build.version_range.as_deref()) else {
        return (0, "Unverified".into());
    };
    let Ok(range) = VersionRange::parse(range_raw) else {
        return (0, "Unverified".into());
    };
    let score = range.score(tv);
    match score {
        900 => (900, format!("Matches {}", render(tv))),
        880 | 800 | 700 => (score, format!("Covers {}", range.label())),
        600 => (600, format!("Requires {}", range.label())),
        _ => {
            // 6 — nearest-lower: the range's lower bound sits below the target
            // but the range does not cover it (the object is older).
            if let Some(lo) = &range.lo {
                if !range.early_access && lo.cmp_padded(tv) == Ordering::Less {
                    return (500, format!("Older build ({})", render(lo)));
                }
            }
            (0, "Unverified".into())
        }
    }
}

/// Rank every build for one game against a target fingerprint.
///
/// Ordering: score desc, then kind (Standalone first), then newest release
/// date, then source priority, then id. `recommended` is set on the first row
/// only when its score is at least [`RECOMMENDED_FLOOR`].
pub fn rank_builds(builds: &[TrainerBuild], target: &MatchTarget<'_>) -> Vec<MatchScore> {
    let target_version = target
        .exe_version
        .and_then(|s| Version::parse(s).ok())
        .or_else(|| target.product_version.and_then(|s| Version::parse(s).ok()));

    let mut scored: Vec<(usize, u16, String)> = builds
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let (score, label) = score_one(b, target_version.as_ref(), target.sha256);
            (i, score, label)
        })
        .collect();

    scored.sort_by(|a, b| {
        let ba = &builds[a.0];
        let bb = &builds[b.0];
        b.1.cmp(&a.1)
            .then_with(|| kind_rank(ba.kind).cmp(&kind_rank(bb.kind)))
            .then_with(|| bb.release_date.cmp(&ba.release_date))
            .then_with(|| source_priority(&ba.source_id).cmp(&source_priority(&bb.source_id)))
            .then_with(|| ba.id.cmp(&bb.id))
    });

    scored
        .iter()
        .enumerate()
        .map(|(rank, (i, score, label))| MatchScore {
            build_id: builds[*i].id,
            score: *score,
            label: label.clone(),
            recommended: rank == 0 && *score >= RECOMMENDED_FLOOR,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::BuildKind;

    fn build(id: i64, kind: BuildKind, source: &str, range: Option<&str>, sha: Option<&str>, date: Option<&str>) -> TrainerBuild {
        TrainerBuild {
            id,
            game_id: 1,
            source_id: source.into(),
            kind,
            version_range: range.map(|s| s.to_string()),
            option_count: None,
            release_date: date.map(|s| s.to_string()),
            download_url: None,
            filename: Some(format!("b{id}.exe")),
            file_size: None,
            sha256: sha.map(|s| s.to_string()),
            options: Vec::new(),
        }
    }

    fn target<'a>(sha: Option<&'a str>, ver: Option<&'a str>) -> MatchTarget<'a> {
        MatchTarget { sha256: sha, exe_version: ver, product_version: None }
    }

    #[test]
    fn hash_hit_is_verified_and_wins() {
        let builds = vec![
            build(1, BuildKind::Standalone, "fling", Some("v1.3.0"), None, None),
            build(2, BuildKind::Standalone, "local", None, Some("abc123"), None),
        ];
        let ranked = rank_builds(&builds, &target(Some("ABC123"), Some("1.3.0")));
        assert_eq!(ranked[0].build_id, 2);
        assert_eq!(ranked[0].score, 1000);
        assert_eq!(ranked[0].label, "Verified build");
        assert!(ranked[0].recommended);
        assert_eq!(ranked[1].score, 900);
        assert!(!ranked[1].recommended);
    }

    #[test]
    fn exact_range_and_in_range_scores() {
        let builds = vec![
            build(1, BuildKind::Standalone, "fling", Some("v1.3.0"), None, None),
            build(2, BuildKind::Standalone, "fling", Some("v1.0-v1.3.0"), None, None),
            build(3, BuildKind::Standalone, "fling", Some("v1.0-v1.5.0"), None, None),
            build(4, BuildKind::Standalone, "fling", Some("v1.0+"), None, None),
            build(5, BuildKind::Standalone, "fling", Some("v1.0-v1.2.0"), None, None),
        ];
        let ranked = rank_builds(&builds, &target(None, Some("1.3.0")));
        let row = |id| ranked.iter().find(|m| m.build_id == id).unwrap();
        assert_eq!(row(1).score, 900);
        assert_eq!(row(1).label, "Matches v1.3.0");
        assert_eq!(row(2).score, 880, "upper-bound exact is still inside the range band");
        assert_eq!(row(2).label, "Covers v1.0 – v1.3.0");
        assert_eq!(row(3).score, 800);
        assert_eq!(row(4).score, 600);
        assert_eq!(row(4).label, "Requires v1.0+");
        assert_eq!(row(5).score, 500);
        assert_eq!(row(5).label, "Older build (v1.0)");
        assert_eq!(ranked[0].build_id, 1);
        assert!(ranked[0].recommended);
        assert!(ranked[1..].iter().all(|m| !m.recommended), "only the top scorer is recommended");
    }

    #[test]
    fn wildcard_prefix_is_700_but_does_not_cover_other_minor_versions() {
        let builds = vec![build(1, BuildKind::Standalone, "fling", Some("v1.0x"), None, None)];
        let ranked = rank_builds(&builds, &target(None, Some("1.0.5")));
        assert_eq!(ranked[0].score, 700);
        assert_eq!(ranked[0].label, "Covers v1.0x");
        assert!(ranked[0].recommended);
        // v1.0x says nothing about 1.3.0, so it falls to the older-build band there.
        let other = rank_builds(&builds, &target(None, Some("1.3.0")));
        assert_eq!(other[0].score, 500);
        assert_eq!(other[0].label, "Older build (v1.0x)");
        assert!(!other[0].recommended);
    }

    #[test]
    fn older_build_scores_500_and_never_recommends_below_floor() {
        let builds = vec![
            build(1, BuildKind::Standalone, "fling", Some("v1.0-v1.2.0"), None, None),
            build(2, BuildKind::Standalone, "fling", Some("Early Access"), None, None),
        ];
        let ranked = rank_builds(&builds, &target(None, Some("1.3.0")));
        assert_eq!(ranked[0].build_id, 1);
        assert_eq!(ranked[0].score, 500);
        assert_eq!(ranked[0].label, "Older build (v1.0)");
        assert!(ranked.iter().all(|m| !m.recommended), "nothing ≥ 600 → no recommendation");
        assert_eq!(ranked[1].score, 0);
        assert_eq!(ranked[1].label, "Unverified");
    }

    #[test]
    fn missing_version_signal_scores_zero() {
        let builds = vec![build(1, BuildKind::Standalone, "fling", Some("v1.0-v1.3.0"), None, None)];
        let ranked = rank_builds(&builds, &target(None, None));
        assert_eq!(ranked[0].score, 0);
        assert!(!ranked[0].recommended);
        // ProductVersion is consulted when FileVersion is absent.
        let t2 = MatchTarget { sha256: None, exe_version: None, product_version: Some("1.2.0") };
        let ranked2 = rank_builds(&builds, &t2);
        assert_eq!(ranked2[0].score, 800);
        assert_eq!(ranked2[0].label, "Covers v1.0 – v1.3.0");
    }

    #[test]
    fn tie_breaks_standalone_then_newest_then_source_priority() {
        let same = "v1.3.0";
        let builds = vec![
            build(1, BuildKind::AutoUpdating, "fling", Some(same), None, Some("2026.12.18")),
            build(2, BuildKind::Standalone, "gcm", Some(same), None, Some("2026.12.01")),
            build(3, BuildKind::Standalone, "fling", Some(same), None, Some("2026.12.10")),
            build(4, BuildKind::Standalone, "fling", Some(same), None, Some("2026.12.10")),
        ];
        let ranked = rank_builds(&builds, &target(None, Some("1.3.0")));
        let ids: Vec<i64> = ranked.iter().map(|m| m.build_id).collect();
        // Standalone beats AutoUpdating; among standalones newest wins; equal
        // date → source priority equal → lower id; AutoUpdating last.
        assert_eq!(ids, vec![3, 4, 2, 1]);
        assert!(ranked[0].recommended);
        assert!(ranked[1..].iter().all(|m| !m.recommended));
    }

    #[test]
    fn source_priority_matches_settings_order() {
        assert!(source_priority("local") < source_priority("fling"));
        assert!(source_priority("fling") < source_priority("gcm"));
        assert!(source_priority("gcm") < source_priority("ct"));
        assert!(source_priority("unknown") == 9);
    }
}
