//! Shared Tauri state: SQLite catalog handle, persisted settings, attachment
//! registry, sync progress and the trainer cache layout.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;
use unimod_core::db::Database;
use unimod_core::engine::memory::Process;
use unimod_core::models::*;
use unimod_core::providers::local::NativeOption;

pub const DEFAULT_OVERLAY_HOTKEY: &str = "Alt+M";
pub const DEFAULT_PANIC_HOTKEY: &str = "Ctrl+Alt+Q";

pub const KEY_OVERLAY_HOTKEY: &str = "overlay_hotkey";
pub const KEY_PANIC_HOTKEY: &str = "panic_hotkey";
pub const KEY_AUTO_ATTACH_DEFAULT: &str = "auto_attach_default";
pub const KEY_START_IN_TRAY: &str = "start_in_tray";
pub const KEY_MINIMIZE_TO_TRAY: &str = "minimize_to_tray";
pub const KEY_CHECK_UPDATES: &str = "check_updates";
pub const KEY_DEFENDER_EXCLUDED: &str = "defender_excluded";
pub const KEY_CHEAT_ENGINE_PATH: &str = "cheat_engine_path";
pub const KEY_OVERLAY_COLLAPSED: &str = "overlay_collapsed";

/// One option of the currently attached trainer.
#[derive(Clone)]
pub struct ActiveOption {
    pub ordinal: u32,
    /// Stable UI key: native TOML `id`, or the ordinal as a string for source trainers.
    pub id: String,
    pub label: String,
    pub hotkey: Option<String>,
    pub kind: OptionKind,
    pub active: bool,
    /// Desired value for native options (written when active).
    pub value: f64,
    pub native: Option<NativeOption>,
    pub addr: Option<usize>,
    /// Original bytes captured before the first write, restored on detach.
    pub original: Option<Vec<u8>>,
}

/// One live attachment: game pid + trainer process / memory handle + option state.
pub struct Attachment {
    pub game_id: GameId,
    pub build_id: BuildId,
    pub kind: BuildKind,
    pub pid: u32,
    pub trainer_pid: Option<u32>,
    pub trainer_path: Option<PathBuf>,
    /// Open handle for execution mode 2 (native memory engine).
    pub process: Option<Process>,
    /// Module name the native TOML expects AOB patterns in (`game_exe`).
    pub native_exe: Option<String>,
    pub options: Vec<ActiveOption>,
    pub notes: Vec<String>,
    pub attached_at: Instant,
}

impl Attachment {
    pub fn mode_label(&self) -> &'static str {
        match self.kind {
            BuildKind::Native => "Native engine",
            BuildKind::CheatTable => "Cheat Engine",
            BuildKind::AutoUpdating | BuildKind::Standalone | BuildKind::Local => "Hotkey driver",
        }
    }
}

/// Settings persisted in the app-level `settings` table (distinct from the core
/// catalog schema so the core stays UI-agnostic).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsView {
    pub overlay_hotkey: String,
    pub panic_hotkey: String,
    pub auto_attach_default: bool,
    pub start_in_tray: bool,
    pub minimize_to_tray: bool,
    pub check_updates: bool,
    pub defender_excluded: bool,
    pub cheat_engine_path: String,
    pub cheat_engine_detected: Option<String>,
    pub overlay_collapsed: bool,
    pub update_channel_ready: bool,
    pub app_version: String,
    pub data_dir: String,
    pub cache_dir: String,
}

pub struct Inner {
    pub db: Database,
    pub settings: HashMap<String, String>,
    /// Selection for games that have no binding yet (browse-before-bind preview).
    pub selections: HashMap<GameId, BuildId>,
    pub attachments: HashMap<GameId, Attachment>,
    /// Games with an attach attempt in flight (prevents watcher double-launch).
    pub attaching: HashSet<GameId>,
    /// Last blocking reason per game (anti-cheat guardrail, attach failure).
    pub blocked: HashMap<GameId, String>,
    pub sync: HashMap<String, SyncProgress>,
    pub hydrated: HashSet<GameId>,
    pub overlay_visible: bool,
    pub overlay_collapsed: bool,
    pub generation: u64,
}

impl Inner {
    pub fn setting(&self, key: &str) -> Option<&str> {
        self.settings.get(key).map(String::as_str)
    }

    pub fn bool_setting(&self, key: &str, default: bool) -> bool {
        match self.settings.get(key).map(String::as_str) {
            Some("true" | "1" | "yes" | "on") => true,
            Some("false" | "0" | "no" | "off") => false,
            _ => default,
        }
    }

    pub fn overlay_hotkey(&self) -> String {
        self.setting(KEY_OVERLAY_HOTKEY)
            .unwrap_or(DEFAULT_OVERLAY_HOTKEY)
            .to_string()
    }

    pub fn panic_hotkey(&self) -> String {
        self.setting(KEY_PANIC_HOTKEY)
            .unwrap_or(DEFAULT_PANIC_HOTKEY)
            .to_string()
    }
}

pub struct AppState {
    pub inner: Mutex<Inner>,
    pub http: reqwest::Client,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub db_path: PathBuf,
    pub update_channel_ready: bool,
    /// Set before `app.exit` so the close-to-tray handler lets the window go.
    pub quitting: std::sync::atomic::AtomicBool,
}

impl AppState {
    /// A poisoned mutex only means one command panicked mid-lock; every
    /// mutation is a self-contained SQL statement, so the inner state is still
    /// consistent. Recover instead of cascading a panic into the UI.
    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poison| poison.into_inner())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncProgress {
    pub source: String,
    /// "idle" | "running" | "done" | "error"
    pub state: String,
    pub page: u32,
    pub total_pages: u32,
    pub cards: u32,
    pub details: u32,
    pub message: String,
}

impl SyncProgress {
    pub fn idle(source: &str, total_pages: u32) -> Self {
        SyncProgress {
            source: source.to_string(),
            state: "idle".into(),
            page: 0,
            total_pages,
            cards: 0,
            details: 0,
            message: String::new(),
        }
    }
}

/// Persist one setting value in SQLite.
pub fn write_setting(db: &Database, key: &str, value: &str) -> Result<(), String> {
    db.conn()
        .execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Read every persisted setting row.
pub fn read_settings(db: &Database) -> Result<HashMap<String, String>, String> {
    let mut stmt = db
        .conn()
        .prepare("SELECT key, value FROM settings")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut out = HashMap::new();
    for row in rows {
        let (k, v) = row.map_err(|e| e.to_string())?;
        out.insert(k, v);
    }
    Ok(out)
}

/// User-facing source label. Keeps every view consistent with `matching`.
pub fn source_display(source_id: &str) -> String {
    match source_id {
        "fling" => "FLiNG".into(),
        "gcm" => "GCM".into(),
        "local" => "Local".into(),
        "ct" => ".CT".into(),
        other => other.to_string(),
    }
}

/// Strip directory components and characters that are illegal in Windows names
/// while keeping the extension so the cache stays inspectable.
pub fn sanitize_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == '_');
    if trimmed.is_empty() {
        "trainer.bin".into()
    } else {
        trimmed.to_string()
    }
}

/// Deterministic cache location for a build's downloaded/imported file.
/// Keying on `(game_id, build_id)` prevents two GCM entries both named
/// "Game Trainer.exe" from overwriting each other.
pub fn cache_file_for(cache_dir: &Path, build: &TrainerBuild) -> PathBuf {
    let raw = build
        .filename
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("trainer-{}", build.id));
    cache_dir.join(format!(
        "{}-{}-{}",
        build.game_id,
        build.id,
        sanitize_filename(&raw)
    ))
}

/// Extraction directory for archive-based trainer downloads.
pub fn extract_dir_for(cache_dir: &Path, build: &TrainerBuild) -> PathBuf {
    cache_dir.join(format!("{}-{}-x", build.game_id, build.id))
}

/// Locate a usable Cheat Engine executable: explicit setting first, then the
/// conventional install locations.
pub fn detect_cheat_engine(explicit: &str) -> Option<PathBuf> {
    if !explicit.trim().is_empty() {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let candidates = [
        r"C:\Program Files\Cheat Engine 7.5\CheatEngine.exe",
        r"C:\Program Files\Cheat Engine 7.4\CheatEngine.exe",
        r"C:\Program Files\Cheat Engine 7.3\CheatEngine.exe",
        r"C:\Program Files (x86)\Cheat Engine 7.5\CheatEngine.exe",
        r"C:\Program Files (x86)\Cheat Engine 7.4\CheatEngine.exe",
    ];
    candidates
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

/// True for execution modes driven by synthesizing the trainer's own hotkeys.
pub fn is_hotkey_mode(kind: BuildKind) -> bool {
    matches!(
        kind,
        BuildKind::Standalone | BuildKind::AutoUpdating | BuildKind::Local
    )
}

/// Byte width written for a native TOML `type`.
pub fn native_width(value_type: &str) -> usize {
    match value_type.to_ascii_lowercase().as_str() {
        "i64" => 8,
        "u8" => 1,
        _ => 4,
    }
}

/// Map a native TOML `kind` string to the UI option kind.
pub fn native_option_kind(kind: &str) -> OptionKind {
    match kind.to_ascii_lowercase().as_str() {
        "slider" => OptionKind::Slider,
        "number" => OptionKind::Number,
        _ => OptionKind::Toggle,
    }
}

/// Directory size + file count used by the Settings storage card.
pub fn dir_stats(dir: &Path) -> (u64, u32) {
    let mut bytes = 0u64;
    let mut files = 0u32;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
                files = files.saturating_add(1);
            }
        }
    }
    (bytes, files)
}
