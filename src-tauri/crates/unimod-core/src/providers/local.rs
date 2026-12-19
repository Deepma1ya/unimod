//! UNIMOD native trainer format (TOML) — declarative AOB mods driven by the
//! in-process memory engine (REA §7). Import validates everything up front so a
//! bad file fails at import with the offending field, never at activation.

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NativeOption {
    pub id: String,
    pub label: String,
    /// `toggle` | `slider` | `number`
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub aob: String,
    #[serde(default)]
    pub offset: i64,
    /// `i32` | `f32` | `i64` | `u8`
    #[serde(rename = "type", default = "default_type")]
    pub value_type: String,
    #[serde(default)]
    pub on: f64,
    #[serde(default)]
    pub off: f64,
    #[serde(default)]
    pub hotkey: Option<String>,
}

fn default_kind() -> String {
    "toggle".into()
}
fn default_type() -> String {
    "f32".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NativeTrainer {
    pub schema: u32,
    pub game: String,
    pub game_exe: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub version_range: Option<String>,
    #[serde(default)]
    pub option: Vec<NativeOption>,
}

fn is_hex_aob(aob: &str) -> bool {
    let tokens: Vec<&str> = aob.split_whitespace().collect();
    if tokens.is_empty() {
        return false;
    }
    // Two hex characters, or `??` for a wildcard byte.
    tokens
        .iter()
        .all(|t| t.len() == 2 && t.chars().all(|c| c.is_ascii_hexdigit() || c == '?'))
}

/// Parse and validate. Any failure names the exact field.
pub fn parse(toml_text: &str) -> Result<NativeTrainer> {
    let t: NativeTrainer = toml::from_str(toml_text)?;
    validate(&t)?;
    Ok(t)
}

pub fn validate(t: &NativeTrainer) -> Result<()> {
    if t.schema != SCHEMA {
        return Err(CoreError::Invalid(format!(
            "schema {} is not supported (expected {SCHEMA})",
            t.schema
        )));
    }
    if t.game.trim().is_empty() {
        return Err(CoreError::Invalid("field `game` is empty".into()));
    }
    if t.game_exe.trim().is_empty() {
        return Err(CoreError::Invalid("field `game_exe` is empty".into()));
    }
    if t.option.is_empty() {
        return Err(CoreError::Invalid("trainer declares no [[option]]".into()));
    }
    let mut ids = std::collections::BTreeSet::new();
    for (i, o) in t.option.iter().enumerate() {
        if o.id.trim().is_empty() {
            return Err(CoreError::Invalid(format!("option #{i}: empty `id`")));
        }
        if !ids.insert(o.id.clone()) {
            return Err(CoreError::Invalid(format!("duplicate option id `{}`", o.id)));
        }
        if o.label.trim().is_empty() {
            return Err(CoreError::Invalid(format!("option `{}`: empty `label`", o.id)));
        }
        let kind = o.kind.to_ascii_lowercase();
        if !matches!(kind.as_str(), "toggle" | "slider" | "number") {
            return Err(CoreError::Invalid(format!(
                "option `{}`: unknown kind `{}`",
                o.id, o.kind
            )));
        }
        let ty = o.value_type.to_ascii_lowercase();
        if !matches!(ty.as_str(), "i32" | "f32" | "i64" | "u8") {
            return Err(CoreError::Invalid(format!(
                "option `{}`: unknown type `{}`",
                o.id, o.value_type
            )));
        }
        if !is_hex_aob(&o.aob) {
            return Err(CoreError::Invalid(format!(
                "option `{}`: `aob` is not a hex byte pattern: `{}`",
                o.id, o.aob
            )));
        }
        if o.kind == "toggle" && o.on == o.off {
            return Err(CoreError::Invalid(format!(
                "option `{}`: toggle has on == off ({})",
                o.id, o.on
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"
schema = 1
game = "Elden Ring"
game_exe = "eldenring.exe"
author = "community"
version_range = "v1.10"

[[option]]
id = "inf_hp"
label = "Infinite Health"
kind = "toggle"
aob = "48 8B 05 ?? ?? ?? ?? 48 85 C0"
offset = 3
type = "f32"
on = 100.0
off = -1.0
hotkey = "F1"
"#;

    #[test]
    fn parses_a_valid_native_trainer() {
        let t = parse(GOOD).expect("valid");
        assert_eq!(t.game, "Elden Ring");
        assert_eq!(t.option.len(), 1);
        assert_eq!(t.option[0].id, "inf_hp");
        assert_eq!(t.option[0].hotkey.as_deref(), Some("F1"));
    }

    #[test]
    fn rejects_missing_aob_toggle() {
        let bad = GOOD.replace("aob = \"48 8B 05 ?? ?? ?? ?? 48 85 C0\"", "aob = \"\"");
        let err = parse(&bad).unwrap_err().to_string();
        assert!(err.contains("inf_hp") && err.contains("aob"), "got: {err}");
    }

    #[test]
    fn rejects_unknown_kind_and_duplicate_ids() {
        let bad_kind = GOOD.replace("kind = \"toggle\"", "kind = \"teleport\"");
        assert!(parse(&bad_kind).is_err());

        let dup = format!("{GOOD}\n{}", GOOD.split("[[option]]").nth(1).map(|o| format!("[[option]]{o}")).unwrap_or_default());
        assert!(parse(&dup).is_err(), "duplicate id must fail");
    }

    #[test]
    fn rejects_wrong_schema_and_empty_game() {
        assert!(parse(&GOOD.replace("schema = 1", "schema = 9")).is_err());
        assert!(parse(&GOOD.replace("game = \"Elden Ring\"", "game = \"\"")).is_err());
    }

    #[test]
    fn hex_aob_validator_accepts_wildcards() {
        assert!(is_hex_aob("48 8B 05 ?? ?? ?? ?? 48 85 C0"));
        assert!(is_hex_aob("E8 ?? ?? ?? ??"));
        assert!(!is_hex_aob(""));
        assert!(!is_hex_aob("ZZ 11"));
        assert!(!is_hex_aob("4 8B"));
    }
}
