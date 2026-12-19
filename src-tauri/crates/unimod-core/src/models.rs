use serde::{Deserialize, Serialize};

pub type GameId = i64;
pub type BuildId = i64;

/// Where a build came from. `Local` is the only kind that never hits the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildKind {
    /// Dated, pinned build — e.g. `v1.0-v1.3.0`.
    Standalone,
    /// "Always latest" build that the source replaces in place.
    AutoUpdating,
    /// Cheat Engine `.CT` table.
    CheatTable,
    /// UNIMOD native TOML/AOB trainer.
    Native,
    /// User-imported `.exe` with no upstream metadata.
    Local,
}

impl BuildKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BuildKind::Standalone => "standalone",
            BuildKind::AutoUpdating => "autoupdating",
            BuildKind::CheatTable => "cheat_table",
            BuildKind::Native => "native",
            BuildKind::Local => "local",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "standalone" => BuildKind::Standalone,
            "autoupdating" => BuildKind::AutoUpdating,
            "cheat_table" => BuildKind::CheatTable,
            "native" => BuildKind::Native,
            _ => BuildKind::Local,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BuildKind::Standalone => "Standalone",
            BuildKind::AutoUpdating => "Auto-updating",
            BuildKind::CheatTable => "Cheat table",
            BuildKind::Native => "Native",
            BuildKind::Local => "Local",
        }
    }
}

/// How a single trainer option is driven from the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionKind {
    Toggle,
    Slider,
    Number,
    Submenu,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionDef {
    pub ordinal: u32,
    pub label: String,
    /// The trainer's own chord, normalised: `Num 1`, `Ctrl+Num 3`, `Alt+Num –`.
    pub hotkey: Option<String>,
    /// Modifier family used for visual grouping (`Num`, `Ctrl + Num`, …).
    pub group: String,
    /// True when the source marks the option as opening a value prompt.
    pub has_submenu: bool,
    pub kind: OptionKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexCard {
    pub title: String,
    pub slug: String,
    pub url: String,
    pub thumb_url: Option<String>,
    pub option_count: Option<u32>,
    pub game_version: Option<String>,
    pub updated: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrainerDownload {
    pub url: String,
    pub filename: String,
    pub date: Option<String>,
    pub size: Option<String>,
    pub kind: BuildKind,
    pub version_range: Option<String>,
    pub option_claim: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedDetail {
    pub title: String,
    pub cover_url: Option<String>,
    pub game_version: Option<String>,
    pub updated: Option<String>,
    pub option_count: Option<u32>,
    pub options: Vec<OptionDef>,
    pub downloads: Vec<TrainerDownload>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub id: GameId,
    pub title: String,
    pub slug: String,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    pub aliases: Option<String>,
    pub source_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrainerBuild {
    pub id: BuildId,
    pub game_id: GameId,
    pub source_id: String,
    pub kind: BuildKind,
    pub version_range: Option<String>,
    pub option_count: Option<u32>,
    pub release_date: Option<String>,
    pub download_url: Option<String>,
    pub filename: Option<String>,
    pub file_size: Option<String>,
    pub sha256: Option<String>,
    pub options: Vec<OptionDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Binding {
    pub game_id: GameId,
    pub exe_path: String,
    pub exe_version: Option<String>,
    pub product_version: Option<String>,
    pub pe_timestamp: Option<u32>,
    pub file_size: Option<u64>,
    pub sha256: Option<String>,
    pub steam_buildid: Option<String>,
    pub selected_build_id: Option<BuildId>,
    pub auto_attach: bool,
}

/// A named snapshot of option values for one game (persisted in SQLite).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: i64,
    pub game_id: GameId,
    pub name: String,
    /// JSON object: `{ "<option label or hotkey>": value }`.
    pub payload: String,
    pub updated_at: String,
}

/// The five states the UI renders. Derived in Rust, never optimistically in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachState {
    Idle,
    Resolving,
    Ready,
    Waiting,
    Attached,
    Mismatch,
    Blocked,
    Detaching,
}

impl AttachState {
    pub fn label(self) -> &'static str {
        match self {
            AttachState::Idle => "Ready",
            AttachState::Resolving => "Resolving",
            AttachState::Ready => "Ready",
            AttachState::Waiting => "Waiting for Game",
            AttachState::Attached => "Injected / Active",
            AttachState::Mismatch => "Version Mismatch",
            AttachState::Blocked => "Blocked",
            AttachState::Detaching => "Detaching",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchScore {
    pub build_id: BuildId,
    pub score: u16,
    pub label: String,
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedGame {
    pub title: String,
    pub exe_path: String,
    pub launcher: String,
    pub build_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExeFingerprint {
    pub path: String,
    pub file_version: Option<String>,
    pub product_version: Option<String>,
    pub pe_timestamp: Option<u32>,
    pub file_size: u64,
    pub sha256: String,
}
