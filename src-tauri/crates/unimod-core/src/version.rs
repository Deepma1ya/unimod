//! Game-version grammar and the matching engine.
//!
//! FLiNG publishes version *ranges* (`v1.0-v1.3.0`), *wildcards* (`v1.0x`) and
//! *lower bounds* (`v1.0+`). String equality therefore cannot work; this module is
//! the single place that turns those strings into an interval and scores a target
//! build against it. Pure functions only — no I/O, no clock, no platform calls.

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Eq, Serialize, Deserialize)]
pub struct Version {
    pub parts: Vec<u32>,
    /// `v1.0x` — the final numeric group is a prefix wildcard, not a value.
    pub wildcard: bool,
}

/// Zero-padded equality: `1.3.0.0` (PE FileVersion) equals `1.3.0` (catalog).
impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.wildcard == other.wildcard && self.cmp_padded(other) == std::cmp::Ordering::Equal
    }
}

impl Version {
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        if trimmed.is_empty() {
            return Err(CoreError::Version(format!("empty version in '{raw}'")));
        }
        let mut parts = Vec::new();
        let mut wildcard = false;
        for (i, seg) in trimmed.split('.').enumerate() {
            let seg = seg.trim();
            if let Some(stripped) = seg.strip_suffix(['x', 'X']) {
                // "0x" → value 0 with wildcard, "x" → wildcard with no value.
                wildcard = true;
                if stripped.is_empty() {
                    parts.push(0);
                } else {
                    parts.push(stripped.parse().map_err(|_| {
                        CoreError::Version(format!("bad wildcard segment '{seg}' in '{raw}'"))
                    })?);
                }
                if i + 1 < trimmed.split('.').count() {
                    return Err(CoreError::Version(format!(
                        "wildcard must be the last segment: '{raw}'"
                    )));
                }
                continue;
            }
            parts.push(seg.parse().map_err(|_| {
                CoreError::Version(format!("non-numeric segment '{seg}' in '{raw}'"))
            })?);
        }
        if parts.is_empty() {
            return Err(CoreError::Version(format!("no numeric parts in '{raw}'")));
        }
        Ok(Version { parts, wildcard })
    }

    /// Zero-padded comparison so `1.3.0.0` (PE FileVersion) equals `1.3.0` (catalog).
    pub(crate) fn cmp_padded(&self, other: &Version) -> std::cmp::Ordering {
        let len = self.parts.len().max(other.parts.len());
        for i in 0..len {
            let a = self.parts.get(i).copied().unwrap_or(0);
            let b = other.parts.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                std::cmp::Ordering::Equal => continue,
                ord => return ord,
            }
        }
        std::cmp::Ordering::Equal
    }

    /// Prefix match for wildcard versions, padded equality otherwise.
    pub fn matches(&self, target: &Version) -> bool {
        if self.wildcard {
            if target.parts.len() < self.parts.len() {
                return false;
            }
            self.parts
                .iter()
                .zip(target.parts.iter())
                .all(|(a, b)| a == b)
        } else {
            self.cmp_padded(target) == std::cmp::Ordering::Equal
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Tiebreak on the wildcard flag so `Ord` agrees with `PartialEq`:
        // `1.0x` and `1.0` are different values even though both pad to 1.0.0.
        self.cmp_padded(other)
            .then_with(|| self.wildcard.cmp(&other.wildcard))
    }
}

/// A parsed catalog version expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionRange {
    pub raw: String,
    pub lo: Option<Version>,
    pub hi: Option<Version>,
    /// Trailing `+` — no upper bound.
    pub open_upper: bool,
    /// `Early Access` — deliberately unmatchable; we cannot guess a build number.
    pub early_access: bool,
}

impl VersionRange {
    pub fn parse(raw: &str) -> Result<Self> {
        let raw_trim = raw.trim();
        if raw_trim.is_empty() {
            return Err(CoreError::Version("empty version range".into()));
        }
        let lower = raw_trim.to_ascii_lowercase();
        if lower.contains("early access") {
            return Ok(VersionRange {
                raw: raw_trim.to_string(),
                lo: None,
                hi: None,
                open_upper: true,
                early_access: true,
            });
        }

        let open_upper = raw_trim.ends_with('+');
        let body = raw_trim.trim_end_matches('+').trim();

        // A range separator is a hyphen that is NOT part of a build stamp such as
        // `v20261014`. FLiNG only ever emits `lo-hi`, so splitting on the last
        // hyphen that follows a version token is safe.
        let (lo_raw, hi_raw) = match split_range(body) {
            Some((a, b)) => (a, Some(b)),
            None => (body.to_string(), None),
        };
        let hi_is_some = hi_raw.is_some();

        let lo = Version::parse(&lo_raw)?;
        let hi = match &hi_raw {
            Some(h) => Some(Version::parse(h)?),
            None => None,
        };

        Ok(VersionRange {
            raw: raw_trim.to_string(),
            lo: Some(lo),
            hi,
            open_upper: open_upper && !hi_is_some,
            early_access: false,
        })
    }

    /// Interval membership, wildcard-aware.
    pub fn matches(&self, target: &Version) -> bool {
        if self.early_access {
            return false;
        }
        let Some(lo) = &self.lo else { return false };

        let lo_ok = if lo.wildcard {
            lo.matches(target)
        } else {
            target.cmp_padded(lo) != std::cmp::Ordering::Less
        };
        if !lo_ok {
            return false;
        }
        match &self.hi {
            Some(hi) if hi.wildcard => hi.matches(target),
            Some(hi) => target.cmp_padded(hi) != std::cmp::Ordering::Greater,
            None => true,
        }
    }

    /// Score per REA §5. `900` is exact, `0` means "no signal".
    pub fn score(&self, target: &Version) -> u16 {
        if self.early_access || !self.matches(target) {
            return 0;
        }
        let Some(lo) = &self.lo else { return 0 };
        let exact_lo = !lo.wildcard && lo.cmp_padded(target) == std::cmp::Ordering::Equal;
        let exact_hi = match &self.hi {
            Some(hi) => !hi.wildcard && hi.cmp_padded(target) == std::cmp::Ordering::Equal,
            None => false,
        };
        if exact_lo && self.hi.is_none() {
            return 900;
        }
        if lo.wildcard {
            return 700;
        }
        if self.open_upper && self.hi.is_none() {
            return 600;
        }
        if exact_hi {
            return 880;
        }
        800
    }

    /// Human label used by the version dropdown.
    pub fn label(&self) -> String {
        if self.early_access {
            return "Early Access".into();
        }
        match (&self.lo, &self.hi) {
            (Some(lo), Some(hi)) => format!("{} – {}", render(lo), render(hi)),
            (Some(lo), None) if self.open_upper => format!("{}+", render(lo)),
            (Some(lo), None) => render(lo),
            _ => self.raw.clone(),
        }
    }
}

pub fn render(v: &Version) -> String {
    let mut s = String::from("v");
    let parts: Vec<String> = v.parts.iter().map(|p| p.to_string()).collect();
    s.push_str(&parts.join("."));
    if v.wildcard {
        s.push('x');
    }
    s
}

/// Split `v1.0-v1.3.0` on the single range hyphen. Build stamps like
/// `v1.0-v20261014` are still a range, so the rule is: split at the last hyphen
/// that is followed by `v?<digit>` and preceded by a digit.
fn split_range(body: &str) -> Option<(String, String)> {
    let chars: Vec<char> = body.chars().collect();
    for i in (1..chars.len()).rev() {
        if chars[i] != '-' {
            continue;
        }
        let prev = chars[i - 1];
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        let next_digit = next.is_ascii_digit()
            || (next == 'v' && chars.get(i + 2).is_some_and(|c| c.is_ascii_digit()));
        if prev.is_ascii_digit() && next_digit {
            let a: String = chars[..i].iter().collect();
            let b: String = chars[i + 1..].iter().collect();
            return Some((a.trim().to_string(), b.trim().to_string()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).expect("version parses")
    }

    #[test]
    fn parses_pe_style_four_part_versions() {
        assert_eq!(v("1.3.0.0").parts, vec![1, 3, 0, 0]);
        assert_eq!(v("v1.3.0").parts, vec![1, 3, 0]);
        assert_eq!(v("1.3.0.0"), v("1.3.0"), "zero padding must not break equality");
    }

    #[test]
    fn wildcard_is_prefix_only() {
        let w = v("1.0x");
        assert!(w.wildcard);
        assert!(w.matches(&v("1.0.7")));
        assert!(w.matches(&v("1.0")));
        assert!(!w.matches(&v("1.1.0")));
        assert!(!w.matches(&v("1")));
    }

    #[test]
    fn closed_range_matches_inside_and_rejects_outside() {
        let r = VersionRange::parse("v1.0-v1.3.0").unwrap();
        assert!(r.matches(&v("1.0")));
        assert!(r.matches(&v("1.2.5")));
        assert!(r.matches(&v("1.3.0.0")));
        assert!(!r.matches(&v("1.4.0")));
        assert!(!r.matches(&v("0.9.9")));
        assert_eq!(r.score(&v("1.3.0")), 880);
        assert_eq!(r.score(&v("1.2.0")), 800);
    }

    #[test]
    fn open_upper_bound_accepts_anything_above() {
        let r = VersionRange::parse("v1.0+").unwrap();
        assert!(r.matches(&v("1.9.9")));
        assert!(!r.matches(&v("0.9")));
        assert_eq!(r.score(&v("1.0")), 900);
        assert_eq!(r.score(&v("1.4")), 600);
    }

    #[test]
    fn wildcard_range_scores_700() {
        let r = VersionRange::parse("v1.0x+").unwrap();
        assert!(r.matches(&v("1.0.12")));
        assert!(!r.matches(&v("1.1.0")));
        assert_eq!(r.score(&v("1.0.3")), 700);
    }

    #[test]
    fn build_stamp_upper_bound_is_a_range_not_a_version() {
        // Real FLiNG meta string: "v1.0-v20261014". A build stamp is a *date*, so it
        // only ever acts as a generous upper bound — every semantic version below it
        // is covered. That is the correct reading of the source, not a bug.
        let r = VersionRange::parse("v1.0-v20261014").unwrap();
        assert!(r.matches(&v("1.5.0")));
        assert_eq!(r.hi.as_ref().map(|h| h.parts.clone()), Some(vec![20261014]));
        assert!(!r.matches(&v("0.9")));
    }

    #[test]
    fn early_access_never_matches() {
        let r = VersionRange::parse("Early Access+").unwrap();
        assert!(r.early_access);
        assert!(!r.matches(&v("1.0")));
        assert_eq!(r.score(&v("1.0")), 0);
        assert_eq!(r.label(), "Early Access");
    }

    #[test]
    fn labels_render_for_the_dropdown() {
        assert_eq!(VersionRange::parse("v1.0-v1.3.0").unwrap().label(), "v1.0 – v1.3.0");
        assert_eq!(VersionRange::parse("v1.0+").unwrap().label(), "v1.0+");
        assert_eq!(VersionRange::parse("v1.0x").unwrap().label(), "v1.0x");
    }

    #[test]
    fn rejects_garbage() {
        assert!(VersionRange::parse("").is_err());
        assert!(Version::parse("v").is_err());
        assert!(Version::parse("abc").is_err());
        assert!(Version::parse("1.x.3").is_err());
    }

    #[test]
    fn ordering_is_numeric_not_lexical() {
        assert!(v("1.10.0") > v("1.9.9"));
        assert!(v("2") > v("1.99.99"));
    }
}
