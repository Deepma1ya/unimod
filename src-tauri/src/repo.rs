//! Persistence, catalog ingestion, download cache and ranking helpers.
//!
//! Everything here is sink-side plumbing: the core crate owns parsing and
//! scoring, this module owns SQLite rows, HTTP ingestion, the trainer cache
//! and the typed views the commands hand back to the UI.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use unimod_core::db::Database;
use unimod_core::engine::{pe, process};
use unimod_core::matching::{self, MatchTarget};
use unimod_core::models::*;
use unimod_core::providers::{self, local as local_provider};
use unimod_core::security;

use crate::state::*;

pub const USER_AGENT: &str = "UNIMOD/0.1 (+https://github.com/Deepma1ya/unimod)";
const FLING_INDEX_PACE_MS: u64 = 1200;
const FLING_MAX_PAGES: u32 = 600;
const GCM_RAW_BASE: &str =
    "https://raw.githubusercontent.com/dyang886/Game-Cheats-Manager/main/";

/// App-level tables the core schema does not know about. The core catalog
/// stays UI-agnostic; these belong to the desktop shell.
pub const SHELL_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS catalog_meta (
    game_id      INTEGER PRIMARY KEY,
    source_url   TEXT,
    option_count INTEGER,
    updated      TEXT,
    game_version TEXT,
    hydrated     INTEGER NOT NULL DEFAULT 0
);
";

pub fn init_db(path: &Path) -> Result<Database, String> {
    let db = Database::open(path).map_err(|e| e.to_string())?;
    db.conn()
        .execute_batch(SHELL_SCHEMA)
        .map_err(|e| format!("shell schema: {e}"))?;
    Ok(db)
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// --- settings -------------------------------------------------------------

pub fn load_settings(db: &Database) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(mut stmt) = db.conn().prepare("SELECT key, value FROM settings") else {
        return out;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    }) else {
        return out;
    };
    for (k, v) in rows.flatten() {
        out.insert(k, v);
    }
    out
}

pub fn persist_setting(db: &Database, key: &str, value: &str) -> Result<(), String> {
    db.conn()
        .execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn last_played(inner: &Inner, game_id: GameId) -> Option<i64> {
    inner
        .setting(&format!("last_played:{game_id}"))
        .and_then(|v| v.parse::<i64>().ok())
}

// --- catalog meta ---------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CatalogMeta {
    pub source_url: Option<String>,
    pub option_count: Option<u32>,
    pub updated: Option<String>,
    pub game_version: Option<String>,
    pub hydrated: bool,
}

impl CatalogMeta {
    /// True when this game's detail page lives on FLiNG and has not been
    /// parsed yet.
    pub fn needs_fling_detail(&self) -> bool {
        if self.hydrated {
            return false;
        }
        match &self.source_url {
            Some(u) => u.to_ascii_lowercase().contains("flingtrainer.com"),
            // No source URL yet (local duplicate, GCM-only row): the caller
            // tries the slug-derived FLiNG URL once and records the attempt,
            // so a 404 costs one request per day, not one per open.
            None => true,
        }
    }
}

pub fn meta_for(db: &Database, game_id: GameId) -> CatalogMeta {
    db.conn()
        .query_row(
            "SELECT source_url, option_count, updated, game_version, hydrated
             FROM catalog_meta WHERE game_id = ?1",
            params![game_id],
            |r| {
                Ok(CatalogMeta {
                    source_url: r.get(0)?,
                    option_count: r.get::<_, Option<i64>>(1)?.map(|v| v.max(0) as u32),
                    updated: r.get(2)?,
                    game_version: r.get(3)?,
                    hydrated: r.get::<_, i64>(4)? != 0,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub fn all_meta(db: &Database) -> HashMap<GameId, CatalogMeta> {
    let mut out = HashMap::new();
    let Ok(mut stmt) = db.conn().prepare(
        "SELECT game_id, source_url, option_count, updated, game_version, hydrated
         FROM catalog_meta",
    ) else {
        return out;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            CatalogMeta {
                source_url: r.get(1)?,
                option_count: r.get::<_, Option<i64>>(2)?.map(|v| v.max(0) as u32),
                updated: r.get(3)?,
                game_version: r.get(4)?,
                hydrated: r.get::<_, i64>(5)? != 0,
            },
        ))
    }) else {
        return out;
    };
    for (id, meta) in rows.flatten() {
        out.insert(id, meta);
    }
    out
}

pub fn upsert_meta(
    db: &Database,
    game_id: GameId,
    source_url: Option<&str>,
    option_count: Option<u32>,
    updated: Option<&str>,
    game_version: Option<&str>,
) -> Result<(), String> {
    db.conn()
        .execute(
            "INSERT INTO catalog_meta (game_id, source_url, option_count, updated, game_version, hydrated)
             VALUES (?1, ?2, ?3, ?4, ?5, 0)
             ON CONFLICT(game_id) DO UPDATE SET
               source_url   = coalesce(excluded.source_url, catalog_meta.source_url),
               option_count = coalesce(excluded.option_count, catalog_meta.option_count),
               updated      = coalesce(excluded.updated, catalog_meta.updated),
               game_version = coalesce(excluded.game_version, catalog_meta.game_version)",
            params![
                game_id,
                source_url,
                option_count.map(|v| v as i64),
                updated,
                game_version
            ],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Mark a FLiNG detail page as parsed and merge the detail metadata in.
pub fn mark_hydrated(
    db: &Database,
    game_id: GameId,
    option_count: Option<u32>,
    updated: Option<&str>,
    game_version: Option<&str>,
) -> Result<(), String> {
    let exists: bool = db
        .conn()
        .query_row(
            "SELECT 1 FROM catalog_meta WHERE game_id = ?1",
            params![game_id],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    if !exists {
        upsert_meta(db, game_id, None, option_count, updated, game_version)?;
    }
    db.conn()
        .execute(
            "UPDATE catalog_meta SET
               hydrated = 1,
               option_count = coalesce(?2, option_count),
               updated = coalesce(?3, updated),
               game_version = coalesce(?4, game_version)
             WHERE game_id = ?1",
            params![
                game_id,
                option_count.map(|v| v as i64),
                updated,
                game_version
            ],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

// --- lookup helpers -------------------------------------------------------

pub fn find_game_by_slug(db: &Database, slug: &str) -> Option<GameId> {
    db.conn()
        .query_row(
            "SELECT id FROM games WHERE slug = ?1 ORDER BY id LIMIT 1",
            params![slug],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
}

/// Normalised title comparison key: lowercase ASCII alphanumerics separated
/// by single spaces, with a boundary inserted between letters and digits so
/// executable stems like `witcher3` compare equal to `witcher 3`.
pub fn normalize_title(input: &str) -> String {
    let mut cleaned = String::new();
    let mut prev_digit: Option<bool> = None;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            let lower = ch.to_ascii_lowercase();
            let is_digit = lower.is_ascii_digit();
            if let Some(prev) = prev_digit {
                if prev != is_digit {
                    cleaned.push(' ');
                }
            }
            cleaned.push(lower);
            prev_digit = Some(is_digit);
        } else {
            prev_digit = None;
            cleaned.push(' ');
        }
    }
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Strip a trailing "trainer" word so "Elden Ring Trainer" matches "Elden Ring".
fn title_key(input: &str) -> String {
    let norm = normalize_title(input);
    let trimmed = norm.strip_suffix(" trainer").unwrap_or(&norm);
    trimmed.trim().to_string()
}

/// Title tokens with articles removed — the comparison vocabulary for fuzzy
/// matching ("The Witcher 3" → [witcher, 3], "Control Ultimate Edition" keeps
/// all three so a bare "Control" is a token subset of it).
fn title_tokens(input: &str) -> Vec<String> {
    title_key(input)
        .split_whitespace()
        .filter(|t| !matches!(*t, "the" | "a" | "an"))
        .map(str::to_string)
        .collect()
}

/// 0–100 match score between a wanted title and a candidate title.
/// Exact normalised equality wins; token containment next ("witcher 3" ⊆
/// "the witcher 3 wild hunt remastered", "control" ⊆ "control ultimate
/// edition"); high token overlap last. Whole tokens only — "war" never
/// matches "warhammer".
pub fn title_match_score(want: &str, candidate: &str) -> u32 {
    if title_key(want) == title_key(candidate) {
        return 100;
    }
    let want_tokens = title_tokens(want);
    let cand_tokens = title_tokens(candidate);
    let a: std::collections::HashSet<&str> = want_tokens.iter().map(String::as_str).collect();
    let b: std::collections::HashSet<&str> = cand_tokens.iter().map(String::as_str).collect();
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let inter = a.intersection(&b).count() as u32;
    if inter == 0 {
        return 0;
    }
    if a.is_subset(&b) || b.is_subset(&a) {
        return 80 + inter * 2;
    }
    let union = (a.len() + b.len()) as u32 - inter;
    let jaccard = inter as f64 / union.max(1) as f64;
    if jaccard >= 0.5 {
        40 + (jaccard * 40.0) as u32
    } else {
        0
    }
}

fn best_title_match(
    db: &Database,
    title: &str,
    accept: &dyn Fn(&Game) -> bool,
) -> Option<Game> {
    if title.trim().is_empty() {
        return None;
    }
    let games = db.all_games().ok()?;
    let mut best: Option<(u32, Game)> = None;
    for g in games {
        if !accept(&g) {
            continue;
        }
        let score = title_match_score(title, &g.title);
        if score >= 80 && best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, g));
        }
    }
    best.map(|(_, g)| g)
}

pub fn find_game_by_title(db: &Database, title: &str) -> Option<Game> {
    best_title_match(db, title, &|_| true)
}

/// Best catalog (non-local) match for a title — the merge target when a
/// locally-created game row turns out to duplicate a synced catalog entry.
pub fn find_catalog_game_by_title(db: &Database, title: &str, exclude_id: GameId) -> Option<Game> {
    best_title_match(db, title, &|g| g.id != exclude_id && g.source_id != "local")
}

/// Find an existing catalog game for a slug, tolerating the FLiNG `-trainer`
/// suffix so GCM and FLiNG rows converge on one game row.
pub fn find_catalog_game_for_slug(db: &Database, slug: &str) -> Option<GameId> {
    if let Some(id) = find_game_by_slug(db, slug) {
        return Some(id);
    }
    if let Some(base) = slug.strip_suffix("-trainer") {
        if let Some(id) = find_game_by_slug(db, base) {
            return Some(id);
        }
    }
    let with_suffix = format!("{slug}-trainer");
    find_game_by_slug(db, &with_suffix)
}

/// Look up one build row by id (same column layout as `builds_for_game`).
pub fn build_by_id(db: &Database, build_id: BuildId) -> Option<TrainerBuild> {
    db.conn()
        .query_row(
            "SELECT id, game_id, source_id, kind, version_range, option_count, release_date,
                    download_url, filename, file_size, sha256, options_json
             FROM trainer_builds WHERE id = ?1",
            params![build_id],
            |r| {
                let kind: String = r.get(3)?;
                let options_json: String = r.get(11)?;
                Ok(TrainerBuild {
                    id: r.get(0)?,
                    game_id: r.get(1)?,
                    source_id: r.get(2)?,
                    kind: BuildKind::from_str_lossy(&kind),
                    version_range: r.get(4)?,
                    option_count: r.get(5)?,
                    release_date: r.get(6)?,
                    download_url: r.get(7)?,
                    filename: r.get(8)?,
                    file_size: r.get(9)?,
                    sha256: r.get(10)?,
                    options: serde_json::from_str(&options_json).unwrap_or_default(),
                })
            },
        )
        .optional()
        .ok()
        .flatten()
}

/// Find a catalog game by slug or fuzzy title, or create a local row for it.
pub fn ensure_local_game(db: &Database, title: &str, hint: &str) -> Result<GameId, String> {
    if let Some(id) = find_catalog_game_for_slug(db, &unimod_core::slugify(title)) {
        return Ok(id);
    }
    if let Some(existing) = find_game_by_title(db, title) {
        return Ok(existing.id);
    }
    let card = IndexCard {
        title: title.to_string(),
        slug: unimod_core::slugify(title),
        url: hint.to_string(),
        thumb_url: None,
        option_count: None,
        game_version: None,
        updated: None,
    };
    db.upsert_game("local", &card).map_err(|e| e.to_string())
}

/// Merge one build-less local game into its catalog twin: move the binding,
/// drop the local row. Returns the catalog game id when a merge happened.
/// Local games with their own imported builds are never merged — destroying
/// user-imported trainers to fix a duplicate row would be worse than the row.
pub fn merge_one_local_game(db: &Database, local_id: GameId) -> Option<GameId> {
    let local = db.get_game(local_id).ok().flatten()?;
    if local.source_id != "local" {
        return None;
    }
    let binding = db.binding_for(local_id).ok().flatten()?;
    let own_builds = db.builds_for_game(local_id).map(|b| b.len()).unwrap_or(usize::MAX);
    if own_builds > 0 {
        return None;
    }
    let target = find_catalog_game_by_title(db, &local.title, local_id)?;
    let mut moved = binding.clone();
    moved.game_id = target.id;
    moved.selected_build_id = None;
    db.save_binding(&moved).ok()?;
    let _ = db.conn().execute("DELETE FROM trainer_builds WHERE game_id = ?1", params![local_id]);
    let _ = db.conn().execute("DELETE FROM presets WHERE game_id = ?1", params![local_id]);
    let _ = db.conn().execute("DELETE FROM catalog_meta WHERE game_id = ?1", params![local_id]);
    let _ = db.conn().execute("DELETE FROM games WHERE id = ?1", params![local_id]);
    // A stale attempt marker must not follow the catalog row.
    let _ = db.conn().execute(
        "DELETE FROM settings WHERE key IN (?1, ?2)",
        params![
            format!("hydrate_attempt:{local_id}"),
            format!("last_played:{local_id}")
        ],
    );
    Some(target.id)
}

/// Merge every build-less local duplicate into its catalog twin. Runs after
/// each completed sync so scan-bound games converge on the synced catalog.
pub fn merge_duplicate_games(db: &Database) -> usize {
    let Ok(games) = db.all_games() else { return 0 };
    let mut merged = 0;
    for g in games.iter().filter(|g| g.source_id == "local") {
        if merge_one_local_game(db, g.id).is_some() {
            merged += 1;
        }
    }
    merged
}

const HYDRATE_ATTEMPT_KEY: &str = "hydrate_attempt:";
const HYDRATE_ATTEMPT_TTL_SECS: i64 = 24 * 60 * 60;

fn hydrate_attempt_recent(inner: &Inner, game_id: GameId) -> bool {
    inner
        .setting(&format!("{HYDRATE_ATTEMPT_KEY}{game_id}"))
        .and_then(|v| v.parse::<i64>().ok())
        .map(|ts| now_unix() - ts < HYDRATE_ATTEMPT_TTL_SECS)
        .unwrap_or(false)
}

fn mark_hydrate_attempt(state: &AppState, game_id: GameId) {
    let g = state.lock();
    let _ = persist_setting(
        &g.db,
        &format!("{HYDRATE_ATTEMPT_KEY}{game_id}"),
        &now_unix().to_string(),
    );
}

/// Clear the attempt marker so the next ensure retries the network fetch
/// (the manual "Fetch full option list" retry path).
pub fn clear_hydrate_attempt(state: &AppState, game_id: GameId) {
    let g = state.lock();
    let _ = g.db.conn().execute(
        "DELETE FROM settings WHERE key = ?1",
        params![format!("{HYDRATE_ATTEMPT_KEY}{game_id}")],
    );
}

/// Guarantee a game has trainer builds if any source can provide them:
/// direct FLiNG detail fetch first, then a fuzzy catalog merge for local
/// duplicates (e.g. a scan-bound "witcher3" row vs the synced Witcher 3
/// catalog entry), hydrating the merged row. Returns the id that now owns
/// the game (different after a merge). Failures are recorded as attempts
/// (24 h TTL) so opening a trainer-less game stays instant.
pub async fn ensure_hydrated(
    app: &tauri::AppHandle,
    state: &AppState,
    game_id: GameId,
) -> Result<Option<GameId>, String> {
    let (build_count, attempted_recent) = {
        let g = state.lock();
        let count = g.db.builds_for_game(game_id).map(|b| b.len()).unwrap_or(0);
        (count, hydrate_attempt_recent(&g, game_id))
    };
    if build_count > 0 {
        return Ok(Some(game_id));
    }

    if !attempted_recent {
        match hydrate_game_inner(state, game_id).await {
            Ok(_) => {}
            Err(_) => mark_hydrate_attempt(state, game_id),
        }
        let count = {
            let g = state.lock();
            g.db.builds_for_game(game_id).map(|b| b.len()).unwrap_or(0)
        };
        if count > 0 {
            crate::attach::emit_state_now(app, game_id);
            return Ok(Some(game_id));
        }
        mark_hydrate_attempt(state, game_id);
    }

    // Fuzzy merge fallback: a build-less local duplicate of a catalog game
    // takes the catalog row (and its source URL) instead of staying empty.
    let merged_to = {
        let g = state.lock();
        merge_one_local_game(&g.db, game_id)
    };
    if let Some(catalog_id) = merged_to {
        let count = {
            let g = state.lock();
            g.db.builds_for_game(catalog_id).map(|b| b.len()).unwrap_or(0)
        };
        if count == 0 && !hydrate_attempt_recent(&state.lock(), catalog_id) {
            if hydrate_game_inner(state, catalog_id).await.is_err() {
                mark_hydrate_attempt(state, catalog_id);
            }
        }
        crate::attach::emit_state_now(app, catalog_id);
        crate::attach::emit_state_now(app, game_id);
        return Ok(Some(catalog_id));
    }

    crate::attach::emit_state_now(app, game_id);
    Ok(Some(game_id))
}

/// Search FLiNG for a game title and index the best-matching trainer card as
/// a FLiNG game, then hydrate its detail page into downloadable builds.
/// Returns the FLiNG game id when a usable trainer was found.
/// This is the "every game gets a trainer" path: GCM-only index rows are
/// catalog metadata, not binaries — FLiNG is the actual downloadable source.
pub async fn find_fling_trainer_for(
    app: &tauri::AppHandle,
    state: &AppState,
    title: &str,
) -> Option<GameId> {
    if title.trim().is_empty() {
        return None;
    }
    let Some(provider) = providers::by_id("fling") else {
        return None;
    };
    let url = providers::fling::search_url(title);
    let body = fetch_text(&state.http, &url).await.ok()?;
    let cards = provider.parse_index(&body).ok()?;
    if cards.is_empty() {
        return None;
    }
    // Rank by token overlap with the wanted title so "Control" doesn't pick
    // "Control Ultimate Edition" over "Control" when both are listed.
    let mut best: Option<(u32, usize)> = None;
    for (i, card) in cards.iter().enumerate() {
        let score = title_match_score(title, &card.title);
        if score >= 80 && best.map(|(s, _)| score > s).unwrap_or(true) {
            best = Some((score, i));
        }
    }
    let idx = best.map(|(_, i)| i).unwrap_or(0);
    let card = &cards[idx];
    let game_id = {
        let g = state.lock();
        match find_catalog_game_for_slug(&g.db, &card.slug) {
            Some(id) => id,
            None => g.db.upsert_game("fling", card).ok()?,
        }
    };
    let _ = hydrate_game_inner(state, game_id).await;
    let count = {
        let g = state.lock();
        g.db.builds_for_game(game_id).map(|b| b.len()).unwrap_or(0)
    };
    if count == 0 {
        return None;
    }
    let _ = app;
    Some(game_id)
}

/// True when a game has at least one build that can actually be downloaded
/// (i.e. not a GCM-only metadata row whose binary lives behind a private API).
pub fn has_usable_build(state: &AppState, game_id: GameId) -> bool {
    let g = state.lock();
    g.db.builds_for_game(game_id)
        .map(|bs| bs.iter().any(|b| b.source_id != "gcm" || b.sha256.is_some()))
        .unwrap_or(false)
}

/// Hydrate every bound game that has no builds yet (post-sync sweep). Runs
/// sequentially — FLiNG is rate-limit sensitive — and relies on the attempt
/// TTL to stay cheap on repeat runs.
pub async fn ensure_hydrated_for_bound(app: &tauri::AppHandle, state: &AppState) {
    let ids: Vec<GameId> = {
        let g = state.lock();
        g.db
            .all_bindings()
            .map(|bs| bs.iter().map(|b| b.game_id).collect())
            .unwrap_or_default()
    };
    for id in ids {
        let _ = ensure_hydrated(app, state, id).await;
    }
}

// --- catalog views --------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceCount {
    pub source_id: String,
    pub label: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogCard {
    pub game: Game,
    pub build_count: u32,
    pub sources: Vec<String>,
    pub option_count: Option<u32>,
    pub updated: Option<String>,
    pub game_version: Option<String>,
    pub bound: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogPage {
    pub items: Vec<CatalogCard>,
    pub total_games: u32,
    pub counts: Vec<SourceCount>,
}

pub const KNOWN_SOURCES: [&str; 4] = ["fling", "gcm", "local", "ct"];

fn source_order(source: &str) -> u32 {
    match source {
        "fling" => 0,
        "gcm" => 1,
        "local" => 2,
        "ct" => 3,
        _ => 9,
    }
}

/// game_id → every source that contributed to it.
pub fn game_sources(db: &Database) -> HashMap<GameId, Vec<String>> {
    let mut map: HashMap<GameId, BTreeSet<String>> = HashMap::new();
    for g in db.all_games().unwrap_or_default() {
        if !g.source_id.is_empty() {
            map.entry(g.id).or_default().insert(g.source_id.clone());
        }
    }
    if let Ok(mut stmt) = db.conn().prepare("SELECT game_id, source_id FROM trainer_builds") {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        }) {
            for (gid, sid) in rows.flatten() {
                if !sid.is_empty() {
                    map.entry(gid).or_default().insert(sid);
                }
            }
        }
    }
    if let Ok(mut stmt) = db
        .conn()
        .prepare("SELECT game_id FROM catalog_meta WHERE source_url LIKE '%flingtrainer.com%'")
    {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, i64>(0)) {
            for gid in rows.flatten() {
                map.entry(gid).or_default().insert("fling".into());
            }
        }
    }
    map.into_iter()
        .map(|(id, set)| {
            let mut v: Vec<String> = set.into_iter().collect();
            v.sort_by_key(|s| source_order(s));
            (id, v)
        })
        .collect()
}

pub fn catalog_counts(db: &Database) -> Vec<SourceCount> {
    let scalar = |sql: &str| -> u32 {
        db.conn()
            .query_row(sql, [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as u32
    };
    vec![
        SourceCount {
            source_id: "fling".into(),
            label: source_display("fling"),
            count: scalar(
                "SELECT COUNT(*) FROM catalog_meta WHERE source_url LIKE '%flingtrainer.com%'",
            ),
        },
        SourceCount {
            source_id: "gcm".into(),
            label: source_display("gcm"),
            count: scalar(
                "SELECT COUNT(DISTINCT game_id) FROM trainer_builds WHERE source_id = 'gcm'",
            ),
        },
        SourceCount {
            source_id: "local".into(),
            label: source_display("local"),
            count: scalar(
                "SELECT COUNT(*) FROM games g WHERE g.source_id = 'local'
                 OR EXISTS (SELECT 1 FROM trainer_builds b WHERE b.game_id = g.id AND b.source_id = 'local')",
            ),
        },
        SourceCount {
            source_id: "ct".into(),
            label: source_display("ct"),
            count: scalar(
                "SELECT COUNT(*) FROM games g WHERE g.source_id = 'ct'
                 OR EXISTS (SELECT 1 FROM trainer_builds b WHERE b.game_id = g.id AND b.source_id = 'ct')",
            ),
        },
    ]
}

/// FTS5 search executed inside SQLite, then decorated with build metadata.
/// Source chips refine the SQL result set here (never in the frontend).
pub fn catalog_search(
    inner: &Inner,
    query: &str,
    sources: &[String],
    limit: u32,
) -> CatalogPage {
    let db = &inner.db;
    let limit = limit.clamp(1, 500);
    let games = db.search(query, 500).unwrap_or_default();
    let memberships = game_sources(db);
    let metas = all_meta(db);
    let bound: BTreeSet<GameId> = db
        .all_bindings()
        .map(|v| v.into_iter().map(|b| b.game_id).collect())
        .unwrap_or_default();

    // build_count per game
    let mut build_counts: HashMap<GameId, u32> = HashMap::new();
    if let Ok(mut stmt) = db
        .conn()
        .prepare("SELECT game_id, COUNT(*) FROM trainer_builds GROUP BY game_id")
    {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
            for (gid, n) in rows.flatten() {
                build_counts.insert(gid, n.max(0) as u32);
            }
        }
    }

    let mut items = Vec::new();
    for game in games {
        let game_src = memberships.get(&game.id).cloned().unwrap_or_else(|| {
            if game.source_id.is_empty() {
                Vec::new()
            } else {
                vec![game.source_id.clone()]
            }
        });
        if !sources.is_empty() && !game_src.iter().any(|s| sources.iter().any(|w| w == s)) {
            continue;
        }
        let meta = metas.get(&game.id).cloned().unwrap_or_default();
        items.push(CatalogCard {
            bound: bound.contains(&game.id),
            build_count: build_counts.get(&game.id).copied().unwrap_or(0),
            sources: game_src,
            option_count: meta.option_count,
            updated: meta.updated,
            game_version: meta.game_version,
            game,
        });
        if items.len() >= limit as usize {
            break;
        }
    }

    CatalogPage {
        items,
        total_games: db.count_rows("games").unwrap_or(0),
        counts: catalog_counts(db),
    }
}

// --- ranking --------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankedBuild {
    pub build: TrainerBuild,
    pub score: u16,
    pub label: String,
    pub recommended: bool,
}

/// Run the core matcher and keep its exact ordering, re-attaching the full
/// build records.
pub fn rank_for(builds: &[TrainerBuild], binding: Option<&Binding>) -> Vec<RankedBuild> {
    let target = MatchTarget {
        sha256: binding.and_then(|b| b.sha256.as_deref()),
        exe_version: binding.and_then(|b| b.exe_version.as_deref()),
        product_version: binding.and_then(|b| b.product_version.as_deref()),
    };
    let scores = matching::rank_builds(builds, &target);
    let by_id: HashMap<BuildId, &TrainerBuild> = builds.iter().map(|b| (b.id, b)).collect();
    let mut out = Vec::with_capacity(scores.len());
    for m in scores {
        if let Some(b) = by_id.get(&m.build_id) {
            out.push(RankedBuild {
                build: (*b).clone(),
                score: m.score,
                label: m.label,
                recommended: m.recommended,
            });
        }
    }
    out
}

// --- processes / state derivation -----------------------------------------

pub fn exe_display_name(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .trim()
        .to_string()
}

/// First running process whose image name matches the bound executable.
pub fn find_running_pid(processes: &[ProcessInfo], exe_path: &str) -> Option<u32> {
    let want = exe_display_name(exe_path);
    if want.is_empty() {
        return None;
    }
    let want_with_exe = if want.to_ascii_lowercase().ends_with(".exe") {
        want.clone()
    } else {
        format!("{want}.exe")
    };
    processes
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(&want_with_exe) || p.name.eq_ignore_ascii_case(&want))
        .map(|p| p.pid)
}

/// State chip for one game. Derived in Rust, never optimistically in the UI.
pub fn derive_state(
    inner: &Inner,
    game_id: GameId,
    binding: Option<&Binding>,
    ranked: &[RankedBuild],
    processes: &[ProcessInfo],
) -> AttachState {
    if inner.blocked.contains_key(&game_id) {
        return AttachState::Blocked;
    }
    if inner.attachments.contains_key(&game_id) {
        return AttachState::Attached;
    }
    let Some(b) = binding else {
        return AttachState::Idle;
    };
    if ranked.is_empty() {
        // Nothing to compare against yet — "Mismatch" would blame the user's
        // executable for a catalog that simply has no builds for this game.
        return AttachState::Idle;
    }
    let selected = b
        .selected_build_id
        .or_else(|| inner.selections.get(&game_id).copied());
    let mismatch = match selected.and_then(|id| ranked.iter().find(|r| r.build.id == id)) {
        Some(r) => r.score < matching::RECOMMENDED_FLOOR,
        None => ranked
            .first()
            .map(|r| r.score < matching::RECOMMENDED_FLOOR)
            .unwrap_or(true),
    };
    if mismatch {
        return AttachState::Mismatch;
    }
    if find_running_pid(processes, &b.exe_path).is_some() {
        AttachState::Ready
    } else {
        AttachState::Waiting
    }
}

/// Recompute the persisted state chip for one game from live processes.
pub fn state_for_game(inner: &Inner, game_id: GameId, processes: &[ProcessInfo]) -> AttachState {
    let binding = inner.db.binding_for(game_id).ok().flatten();
    let builds = inner.db.builds_for_game(game_id).unwrap_or_default();
    let ranked = rank_for(&builds, binding.as_ref());
    derive_state(inner, game_id, binding.as_ref(), &ranked, processes)
}

// --- library --------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub game: Game,
    pub binding: Binding,
    pub build_count: u32,
    pub selected_build: Option<TrainerBuild>,
    pub top_label: Option<String>,
    pub recommended: bool,
    pub state: AttachState,
    pub state_label: String,
    pub mode_label: Option<String>,
    pub last_played: Option<i64>,
    /// True when a higher-ranked build exists than the one currently selected.
    pub update_available: bool,
}

pub fn library_entries(state: &AppState) -> Vec<LibraryEntry> {
    let inner = state.lock();
    let bindings = inner.db.all_bindings().unwrap_or_default();
    let processes = process::list_processes();
    let mut out = Vec::new();
    for b in bindings {
        let Some(game) = inner.db.get_game(b.game_id).ok().flatten() else {
            continue;
        };
        let builds = inner.db.builds_for_game(b.game_id).unwrap_or_default();
        let ranked = rank_for(&builds, Some(&b));
        let st = derive_state(&inner, b.game_id, Some(&b), &ranked, &processes);
        let selected_id = b
            .selected_build_id
            .or_else(|| inner.selections.get(&b.game_id).copied());
        let selected_build = selected_id
            .and_then(|id| builds.iter().find(|x| x.id == id).cloned())
            .or_else(|| ranked.first().map(|r| r.build.clone()));
        let (top_label, recommended) = match &selected_build {
            Some(sb) => match ranked.iter().find(|r| r.build.id == sb.id) {
                Some(r) => (Some(r.label.clone()), r.recommended),
                None => (None, false),
            },
            None => (None, false),
        };
        let mode_label = inner
            .attachments
            .get(&b.game_id)
            .map(|a| a.mode_label().to_string());
        let update_available = match (&selected_build, ranked.first()) {
            (Some(sel), Some(top)) => top.build.id != sel.id,
            _ => false,
        };
        out.push(LibraryEntry {
            last_played: last_played(&inner, b.game_id),
            game,
            binding: b,
            build_count: builds.len() as u32,
            selected_build,
            top_label,
            recommended,
            state: st,
            state_label: st.label().to_string(),
            mode_label,
            update_available,
        });
    }
    out.sort_by(|a, b| {
        b.last_played
            .unwrap_or(-1)
            .cmp(&a.last_played.unwrap_or(-1))
            .then_with(|| a.game.title.to_lowercase().cmp(&b.game.title.to_lowercase()))
    });
    out
}

// --- network --------------------------------------------------------------

pub async fn fetch_text(http: &reqwest::Client, url: &str) -> Result<String, String> {
    let resp = http
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .header(
            reqwest::header::ACCEPT,
            "text/html,application/json;q=0.9,*/*;q=0.8",
        )
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| format!("network error: {e}"))?;
    let status = resp.status();
    if status.as_u16() == 429 {
        return Err("source rate-limited the request (HTTP 429) — try again shortly".into());
    }
    if !status.is_success() {
        return Err(format!("HTTP {status} for {url}"));
    }
    resp.text().await.map_err(|e| format!("response body: {e}"))
}

/// Percent-encode each path segment for the raw GitHub download URL.
pub fn gcm_download_url(gcm_path: &str) -> String {
    let encoded: Vec<String> = gcm_path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|seg| {
            let mut out = String::with_capacity(seg.len());
            for b in seg.bytes() {
                let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
                if keep {
                    out.push(b as char);
                } else {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
            out
        })
        .collect();
    format!("{GCM_RAW_BASE}{}", encoded.join("/"))
}

pub fn gcm_filename(gcm_path: &str) -> String {
    gcm_path
        .rsplit('/')
        .next()
        .unwrap_or(gcm_path)
        .trim()
        .to_string()
}

// --- sync -----------------------------------------------------------------

pub fn sync_snapshot(inner: &Inner) -> Vec<SyncProgress> {
    let mut out = Vec::new();
    for src in ["fling", "gcm"] {
        match inner.sync.get(src) {
            Some(p) => out.push(p.clone()),
            None => {
                let pages = u32::MAX;
                out.push(SyncProgress {
                    source: src.into(),
                    state: "idle".into(),
                    page: 0,
                    total_pages: if pages == u32::MAX { 0 } else { pages },
                    cards: 0,
                    details: 0,
                    message: String::new(),
                })
            }
        }
    }
    out
}

fn emit_sync(app: &tauri::AppHandle, progress: &SyncProgress) {
    use tauri::Emitter;
    let _ = app.emit("sync-progress", progress);
}

pub fn start_sync(app: tauri::AppHandle, source: Option<String>) {
    let wanted: Vec<&'static str> = match source.as_deref() {
        Some("fling") => vec!["fling"],
        Some("gcm") => vec!["gcm"],
        _ => vec!["fling", "gcm"],
    };
    for src in wanted {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            match src {
                "fling" => sync_fling(app).await,
                "gcm" => sync_gcm(app).await,
                _ => {}
            }
        });
    }
}

async fn sync_fling(app: tauri::AppHandle) {
    use tauri::Manager;
    let state = app.state::<AppState>();
    {
        let mut g = state.lock();
        if g.sync
            .get("fling")
            .map(|s| s.state == "running")
            .unwrap_or(false)
        {
            return;
        }
        let mut p = SyncProgress::idle("fling", 0);
        p.state = "running".into();
        p.message = "Fetching FLiNG index".into();
        g.sync.insert("fling".into(), p.clone());
        drop(g);
        emit_sync(&app, &p);
    }

    let Some(provider) = providers::by_id("fling") else {
        finish_sync(&app, &state, "fling", Err("FLiNG provider is not registered".into()));
        return;
    };

    let mut pages_done = 0u32;
    let mut total_cards = 0u32;
    let mut error: Option<String> = None;
    let mut page = 1u32;

    while page <= FLING_MAX_PAGES {
        let current = {
            let mut g = state.lock();
            let entry = g
                .sync
                .entry("fling".into())
                .or_insert_with(|| SyncProgress::idle("fling", 0));
            entry.page = page;
            entry.message = format!("Fetching index page {page}");
            entry.clone()
        };
        emit_sync(&app, &current);

        let url = provider.index_url(page);
        match fetch_text(&state.http, &url).await {
            Ok(body) => match provider.parse_index(&body) {
                Ok(cards) if cards.is_empty() => break,
                Ok(cards) => {
                    let mut new_cards = 0u32;
                    let mut db_error: Option<String> = None;
                    {
                        let g = state.lock();
                        for card in &cards {
                            let existing = find_catalog_game_for_slug(&g.db, &card.slug);
                            let game_id = match existing {
                                Some(id) => id,
                                None => match g.db.upsert_game("fling", card) {
                                    Ok(id) => id,
                                    Err(e) => {
                                        db_error = Some(e.to_string());
                                        continue;
                                    }
                                },
                            };
                            let hydrated = meta_for(&g.db, game_id).hydrated;
                            if let Err(e) = upsert_meta(
                                &g.db,
                                game_id,
                                Some(&card.url),
                                card.option_count,
                                card.updated.as_deref(),
                                card.game_version.as_deref(),
                            ) {
                                db_error = Some(e);
                            }
                            if !hydrated {
                                new_cards += 1;
                            }
                        }
                    }
                    if let Some(e) = db_error {
                        error = Some(e);
                        break;
                    }
                    total_cards += cards.len() as u32;
                    pages_done += 1;
                    if new_cards == 0 {
                        // Incremental stop: every card on this page is already known.
                        break;
                    }
                }
                Err(e) => {
                    error = Some(e.to_string());
                    break;
                }
            },
            Err(e) => {
                // A single dead page must not abort the whole sync. Record a
                // warning in the progress message and continue to the next
                // page; only the "no cards at all" case ends the crawl.
                let msg = format!("page {page} skipped: {e}");
                {
                    let mut g = state.lock();
                    let entry = g
                        .sync
                        .entry("fling".into())
                        .or_insert_with(|| SyncProgress::idle("fling", 0));
                    entry.message = msg.clone();
                }
                let _ = msg;
                page += 1;
                if page <= FLING_MAX_PAGES {
                    tokio::time::sleep(Duration::from_millis(FLING_INDEX_PACE_MS)).await;
                }
                continue;
            }
        }
        page += 1;
        if page <= FLING_MAX_PAGES {
            tokio::time::sleep(Duration::from_millis(FLING_INDEX_PACE_MS)).await;
        }
    }

    finish_sync_with_counts(&app, &state, "fling", error, pages_done, total_cards, 0);
}

async fn sync_gcm(app: tauri::AppHandle) {
    use tauri::Manager;
    let state = app.state::<AppState>();
    {
        let mut g = state.lock();
        if g.sync
            .get("gcm")
            .map(|s| s.state == "running")
            .unwrap_or(false)
        {
            return;
        }
        let mut p = SyncProgress::idle("gcm", 1);
        p.state = "running".into();
        p.message = "Fetching GCM trainer index".into();
        g.sync.insert("gcm".into(), p.clone());
        drop(g);
        emit_sync(&app, &p);
    }

    let Some(provider) = providers::by_id("gcm") else {
        finish_sync(
            &app,
            &state,
            "gcm",
            Err("GCM provider is not registered".into()),
        );
        return;
    };
    let url = provider.index_url(1);
    let body = match fetch_text(&state.http, &url).await {
        Ok(b) => b,
        Err(e) => {
            finish_sync(&app, &state, "gcm", Err(e));
            return;
        }
    };
    let cards = match provider.parse_index(&body) {
        Ok(c) => c,
        Err(e) => {
            finish_sync(&app, &state, "gcm", Err(e.to_string()));
            return;
        }
    };

    let mut done = 0u32;
    let mut error: Option<String> = None;
    let mut last_emit = 0u32;
    for card in &cards {
        let res: Result<(), String> = {
            let g = state.lock();
            (|| -> Result<(), String> {
                let game_id = match find_catalog_game_for_slug(&g.db, &card.slug) {
                    Some(id) => id,
                    None => g
                        .db
                        .upsert_game("gcm", card)
                        .map_err(|e| e.to_string())?,
                };
                let filename = gcm_filename(&card.url);
                let dl = TrainerDownload {
                    url: gcm_download_url(&card.url),
                    filename,
                    date: card.updated.clone(),
                    size: None,
                    // GCM replaces each trainer file in place at a stable path.
                    kind: BuildKind::AutoUpdating,
                    version_range: None,
                    option_claim: None,
                };
                g.db.upsert_build(game_id, "gcm", &dl, &[])
                    .map_err(|e| e.to_string())?;
                upsert_meta(
                    &g.db,
                    game_id,
                    None,
                    None,
                    card.updated.as_deref(),
                    None,
                )?;
                Ok(())
            })()
        };
        if let Err(e) = res {
            error = Some(e);
            break;
        }
        done += 1;
        if done - last_emit >= 25 {
            last_emit = done;
            let current = {
                let mut g = state.lock();
                let entry = g
                    .sync
                    .entry("gcm".into())
                    .or_insert_with(|| SyncProgress::idle("gcm", 1));
                entry.cards = done;
                entry.message = format!("Indexed {done} trainers");
                entry.clone()
            };
            emit_sync(&app, &current);
        }
    }

    finish_sync_with_counts(
        &app,
        &state,
        "gcm",
        error,
        if done > 0 { 1 } else { 0 },
        done,
        1,
    );
}

fn finish_sync(app: &tauri::AppHandle, state: &AppState, src: &str, result: Result<(), String>) {
    finish_sync_with_counts(app, state, src, result.err(), 0, 0, 1);
}

fn finish_sync_with_counts(
    app: &tauri::AppHandle,
    state: &AppState,
    src: &str,
    error: Option<String>,
    pages: u32,
    cards: u32,
    total_pages: u32,
) {
    let finished = {
        let mut g = state.lock();
        let entry = g
            .sync
            .entry(src.to_string())
            .or_insert_with(|| SyncProgress::idle(src, total_pages));
        entry.total_pages = total_pages;
        match error {
            Some(e) => {
                entry.state = "error".into();
                entry.message = e;
            }
            None => {
                entry.state = "done".into();
                entry.page = pages;
                entry.cards = cards;
                entry.message = if src == "fling" {
                    format!("Indexed {cards} trainers across {pages} pages")
                } else {
                    format!("Indexed {cards} trainers")
                };
            }
        }
        entry.clone()
    };
    emit_sync(app, &finished);
    if finished.state == "done" {
        {
            let g = state.lock();
            let _ = persist_setting(&g.db, &format!("last_sync:{src}"), &now_unix().to_string());
        }
        // Converge scan-bound local duplicates onto the synced catalog, then
        // hydrate every bound game that still has no builds. Deferred to a
        // task: FLiNG detail fetches are sequential network work and must
        // not stall the sync entry emission. Idempotent via ensure_hydrated.
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            use tauri::Manager;
            let st = app2.state::<AppState>();
            {
                let g = st.lock();
                let _ = merge_duplicate_games(&g.db);
            }
            ensure_hydrated_for_bound(&app2, &st).await;
            let _ = merge_duplicate_games(&st.lock().db);
        });
    }
}

// --- hydration ------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HydrateOutcome {
    pub hydrated: bool,
    pub builds_added: u32,
    pub message: Option<String>,
}

/// Fetch and parse a FLiNG detail page once. Idempotent: a game already
/// hydrated returns immediately with zero network traffic.
pub async fn hydrate_game_inner(
    state: &AppState,
    game_id: GameId,
) -> Result<HydrateOutcome, String> {
    let (game, meta) = {
        let g = state.lock();
        let game = g
            .db
            .get_game(game_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "game not found".to_string())?;
        let meta = meta_for(&g.db, game_id);
        (game, meta)
    };
    if !meta.needs_fling_detail() {
        return Ok(HydrateOutcome {
            hydrated: true,
            builds_added: 0,
            message: None,
        });
    }
    let Some(provider) = providers::by_id("fling") else {
        return Err("FLiNG provider is not registered".into());
    };
    let url = meta
        .source_url
        .clone()
        .unwrap_or_else(|| format!("https://flingtrainer.com/trainer/{}/", game.slug));
    let body = fetch_text(&state.http, &url).await?;
    let detail = provider
        .parse_detail(&body, &url)
        .map_err(|e| e.to_string())?;

    let mut added = 0u32;
    {
        let g = state.lock();
        for dl in &detail.downloads {
            g.db.upsert_build(game_id, "fling", dl, &detail.options)
                .map_err(|e| e.to_string())?;
            added += 1;
        }
        let _ = g
            .db
            .update_game_meta(game_id, detail.cover_url.as_deref(), detail.game_version.as_deref());
        mark_hydrated(
            &g.db,
            game_id,
            detail.option_count.or(Some(detail.options.len() as u32)).filter(|v| *v > 0),
            detail.updated.as_deref(),
            detail.game_version.as_deref(),
        )?;
    }
    Ok(HydrateOutcome {
        hydrated: true,
        builds_added: added,
        message: if added == 0 {
            Some("The trainer page listed no downloads — the source layout may have changed.".into())
        } else {
            None
        },
    })
}

// --- download cache / archive extraction ---------------------------------

fn read_head(path: &Path, n: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; n];
    let got = f.read(&mut buf)?;
    buf.truncate(got);
    Ok(buf)
}

fn is_zip(head: &[u8]) -> bool {
    head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06")
}
fn is_7z(head: &[u8]) -> bool {
    head.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C])
}
fn is_rar(head: &[u8]) -> bool {
    head.starts_with(b"Rar!")
}

fn pick_exe_in_dir(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<PathBuf> = None;
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !name.ends_with(".exe") {
            continue;
        }
        if name.contains("trainer") {
            return Some(p);
        }
        if best.is_none() {
            best = Some(p);
        }
    }
    best
}

fn extract_zip(bytes: &[u8], dest: &Path, build_id: BuildId) -> Result<PathBuf, String> {
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).map_err(|e| format!("cache dir: {e}"))?;
    let reader = std::io::Cursor::new(bytes);
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| format!("zip open failed: {e}"))?;
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().to_string();
        let base = raw_name.rsplit(['/', '\\']).next().unwrap_or("");
        if base.is_empty() {
            continue;
        }
        let safe = sanitize_filename(base);
        let out_path = dest.join(&safe);
        if let Ok(mut out) = std::fs::File::create(&out_path) {
            let _ = std::io::copy(&mut entry, &mut out);
        }
    }
    pick_exe_in_dir(dest).ok_or_else(|| {
        format!("archive for build #{build_id} contained no .exe trainer")
    })
}

fn external_archive_tool(head: &[u8]) -> (&'static str, Vec<PathBuf>) {
    if is_rar(head) {
        (
            "UnRAR.exe",
            vec![
                PathBuf::from(r"C:\Program Files\WinRAR\UnRAR.exe"),
                PathBuf::from(r"C:\Program Files (x86)\WinRAR\UnRAR.exe"),
            ],
        )
    } else {
        (
            "7z.exe",
            vec![
                PathBuf::from(r"C:\Program Files\7-Zip\7z.exe"),
                PathBuf::from(r"C:\Program Files (x86)\7-Zip\7z.exe"),
            ],
        )
    }
}

fn extract_external(archive: &Path, dest: &Path, head: &[u8]) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let (tool_name, known) = external_archive_tool(head);
    let tool = known
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(tool_name));
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).map_err(|e| format!("cache dir: {e}"))?;
    let status = if tool_name == "UnRAR.exe" {
        std::process::Command::new(&tool)
            .arg("x")
            .arg("-o+")
            .arg("-p-")
            .arg("-y")
            .arg(archive)
            .arg(format!("{}\\", dest.display()))
            .creation_flags(CREATE_NO_WINDOW)
            .status()
    } else {
        std::process::Command::new(&tool)
            .arg("x")
            .arg("-y")
            .arg(format!("-o{}", dest.display()))
            .arg(archive)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
    }
    .map_err(|e| {
        format!(
            "{tool_name} is required to extract this archive but could not be started ({e}). Install 7-Zip / WinRAR and retry."
        )
    })?;
    if !status.success() {
        return Err(format!(
            "{tool_name} exited with {} while extracting the trainer archive",
            status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "?".into())
        ));
    }
    pick_exe_in_dir(dest).ok_or_else(|| "archive contained no .exe trainer".into())
}

fn record_sha(state: &AppState, build_id: BuildId, path: &Path) {
    if let Ok(sha) = security::sha256_file(path) {
        let g = state.lock();
        let _ = g.db.set_build_sha256(build_id, &sha);
    }
}

/// Make sure the build's trainer file exists locally and return the path to
/// the executable (or the `.toml` / `.CT` file for native modes).
/// Issue the actual download request. FLiNG only serves binaries to a session
/// that first visited the trainer's detail page (cookies + Referer); a bare GET
/// returns 403. Prime that session here using the catalog meta's source URL.
async fn download_build_bytes(
    state: &AppState,
    build: &TrainerBuild,
    url: &str,
) -> Result<reqwest::Response, String> {
    let mut req = state
        .http
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .timeout(Duration::from_secs(300));

    if build.source_id == "fling" || url.contains("flingtrainer.com") {
        let referer = {
            let g = state.lock();
            let meta = meta_for(&g.db, build.game_id);
            let slug = g
                .db
                .get_game(build.game_id)
                .ok()
                .flatten()
                .map(|game| game.slug)
                .unwrap_or_default();
            meta.source_url
                .filter(|u| u.contains("flingtrainer.com"))
                .unwrap_or_else(|| format!("https://flingtrainer.com/trainer/{slug}/"))
        };
        // One GET to the detail page sets the three session cookies FLiNG's
        // download-attachments plugin requires. The shared client keeps them
        // in its cookie store (cookie_store = true), so subsequent builds in
        // the same session reuse the session.
        let _ = fetch_text(&state.http, &referer).await;
        req = req.header(reqwest::header::REFERER, referer);
    }

    req.send().await.map_err(|e| format!("download failed: {e}"))
}

pub async fn ensure_build_local(state: &AppState, build: &TrainerBuild) -> Result<PathBuf, String> {
    if let Some(url) = build.download_url.as_deref() {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            let p = PathBuf::from(url);
            if p.is_file() {
                return Ok(p);
            }
            return Err(format!("local trainer file is missing: {url}"));
        }
    }
    let cached = cache_file_for(&state.cache_dir, build);
    let extract_dir = extract_dir_for(&state.cache_dir, build);

    if cached.is_file() {
        if let Ok(head) = read_head(&cached, 6) {
            if is_zip(&head) {
                if let Some(exe) = pick_exe_in_dir(&extract_dir) {
                    return Ok(exe);
                }
                let bytes = std::fs::read(&cached).map_err(|e| e.to_string())?;
                return extract_zip(&bytes, &extract_dir, build.id);
            }
            if is_7z(&head) || is_rar(&head) {
                if let Some(exe) = pick_exe_in_dir(&extract_dir) {
                    return Ok(exe);
                }
                return extract_external(&cached, &extract_dir, &head);
            }
            if head.starts_with(b"MZ") {
                if let Some(want) = build.sha256.as_deref().filter(|s| !s.is_empty()) {
                    let have = security::sha256_file(&cached).map_err(|e| e.to_string())?;
                    if want.eq_ignore_ascii_case(&have) {
                        return Ok(cached);
                    }
                    // Stale or tampered cache entry: drop it and re-download.
                    let _ = std::fs::remove_file(&cached);
                } else {
                    record_sha(state, build.id, &cached);
                    return Ok(cached);
                }
            }
        }
    }

    let url = build
        .download_url
        .clone()
        .ok_or_else(|| "this build has no download URL".to_string())?;
    if !url.starts_with("http") {
        return Err(format!("unsupported download URL: {url}"));
    }
    std::fs::create_dir_all(&state.cache_dir).map_err(|e| format!("cache dir: {e}"))?;

    let resp = download_build_bytes(state, build, &url).await?;
    let status = resp.status();
    if !status.is_success() {
        let hint = if build.source_id == "gcm" {
            " This GCM index entry has no public binary; UNIMOD could not find a matching FLiNG trainer for it either."
        } else {
            ""
        };
        return Err(format!("download failed: HTTP {status}.{hint}"));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("download interrupted: {e}"))?;
    if bytes.is_empty() {
        return Err("download returned an empty file".into());
    }
    let sha = security::sha256_bytes(&bytes);
    std::fs::write(&cached, &bytes).map_err(|e| format!("cannot write cache file: {e}"))?;
    {
        let g = state.lock();
        let _ = g.db.set_build_sha256(build.id, &sha);
    }
    let head = &bytes[..bytes.len().min(6)];
    if is_zip(head) {
        extract_zip(&bytes, &extract_dir, build.id)
    } else if is_7z(head) || is_rar(head) {
        extract_external(&cached, &extract_dir, head)
    } else if bytes.starts_with(b"MZ") {
        Ok(cached)
    } else {
        Err("downloaded file is neither a Windows executable nor a supported archive".into())
    }
}

// --- local imports --------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportOutcome {
    pub game_id: GameId,
    pub build_id: BuildId,
    pub kind: BuildKind,
    pub message: String,
}

/// Derive a readable game title from a trainer filename.
pub fn title_from_stem(stem: &str) -> String {
    let cleaned = stem.replace(['_', '-'], ".");
    let mut kept: Vec<&str> = Vec::new();
    for token in cleaned.split('.') {
        let t = token.trim();
        if t.is_empty() {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if matches!(lower.as_str(), "trainer" | "trainer-fling" | "plus" | "fling" | "autoupdate" | "updated") {
            continue;
        }
        if lower.starts_with('v') && lower.get(1..2).map(|c| c.chars().all(|x| x.is_ascii_digit())).unwrap_or(false) {
            continue;
        }
        if t.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let t = t
            .trim_end_matches("-Trainer")
            .trim_end_matches("-FLiNG")
            .trim();
        if !t.is_empty() {
            kept.push(t);
        }
    }
    if kept.is_empty() {
        stem.trim().to_string()
    } else {
        kept.join(" ")
    }
}

fn option_count_text(n: usize) -> String {
    format!("{n} options")
}

fn sibling_options(path: &Path) -> Vec<OptionDef> {
    use unimod_core::providers::fling::parse_option_line;
    for ext in ["txt", "nfo"] {
        let candidate = path.with_extension(ext);
        let Ok(text) = std::fs::read_to_string(&candidate) else {
            continue;
        };
        let mut out = Vec::new();
        let mut ordinal = 0u32;
        for line in text.lines() {
            let trimmed = line.trim().trim_matches('\u{feff}');
            if trimmed.is_empty() || trimmed.len() > 200 {
                continue;
            }
            ordinal += 1;
            if let Some(opt) = parse_option_line(trimmed, ordinal, false) {
                out.push(opt);
            } else {
                let label = trimmed
                    .trim_start_matches(['-', '*', '•', ' '])
                    .trim()
                    .to_string();
                if !label.is_empty() {
                    out.push(OptionDef {
                        ordinal,
                        label,
                        hotkey: None,
                        group: "Local".into(),
                        has_submenu: false,
                        kind: OptionKind::Toggle,
                    });
                }
            }
            if out.len() >= 200 {
                break;
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

/// Import a local `.exe`, `.CT` or native `.toml` trainer.
pub fn import_local(state: &AppState, path: &Path, game_id: Option<GameId>) -> Result<ImportOutcome, String> {
    if !path.is_file() {
        return Err(format!("file not found: {}", path.display()));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("trainer")
        .to_string();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("trainer")
        .to_string();
    let path_string = path.to_string_lossy().to_string();
    let g = state.lock();

    match ext.as_str() {
        "exe" => {
            let fp = pe::fingerprint(path).map_err(|e| e.to_string())?;
            let (_classified_kind, version_range, option_claim) =
                unimod_core::providers::fling::classify_filename(&filename);
            let options = sibling_options(path);
            let title = title_from_stem(&stem);
            let target = match game_id {
                Some(id) => id,
                None => match find_game_by_title(&g.db, &title) {
                    Some(existing) => existing.id,
                    None => {
                        let card = IndexCard {
                            title: title.clone(),
                            slug: unimod_core::slugify(&title),
                            url: path_string.clone(),
                            thumb_url: None,
                            option_count: if options.is_empty() { option_claim } else { Some(options.len() as u32) },
                            game_version: version_range.clone(),
                            updated: None,
                        };
                        g.db.upsert_game("local", &card).map_err(|e| e.to_string())?
                    }
                },
            };
            let dl = TrainerDownload {
                url: path_string.clone(),
                filename: filename.clone(),
                date: None,
                size: Some(format!("{} bytes", fp.file_size)),
                kind: BuildKind::Local,
                version_range,
                option_claim,
            };
            let build_id = g
                .db
                .upsert_build(target, "local", &dl, &options)
                .map_err(|e| e.to_string())?;
            g.db.set_build_sha256(build_id, &fp.sha256)
                .map_err(|e| e.to_string())?;
            upsert_meta(
                &g.db,
                target,
                Some(&path_string),
                if options.is_empty() { None } else { Some(options.len() as u32) },
                None,
                None,
            )?;
            Ok(ImportOutcome {
                game_id: target,
                build_id,
                kind: BuildKind::Local,
                message: if options.is_empty() {
                    format!("Imported {filename} — no sibling option list found, running as a hotkey trainer")
                } else {
                    format!("Imported {filename} with {}", option_count_text(options.len()))
                },
            })
        }
        "ct" => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read .CT file: {e}"))?;
            let table = unimod_core::providers::ct::parse_ct(&text).map_err(|e| e.to_string())?;
            let options: Vec<OptionDef> = table
                .entries
                .iter()
                .enumerate()
                .map(|(i, e)| OptionDef {
                    ordinal: (i + 1) as u32,
                    label: e.description.clone(),
                    hotkey: None,
                    group: "Cheat Table".into(),
                    has_submenu: false,
                    kind: OptionKind::Toggle,
                })
                .collect();
            let title = title_from_stem(&stem);
            let target = match game_id {
                Some(id) => id,
                None => match find_game_by_title(&g.db, &title) {
                    Some(existing) => existing.id,
                    None => {
                        let card = IndexCard {
                            title: title.clone(),
                            slug: unimod_core::slugify(&title),
                            url: path_string.clone(),
                            thumb_url: None,
                            option_count: Some(options.len() as u32),
                            game_version: None,
                            updated: None,
                        };
                        g.db.upsert_game("ct", &card).map_err(|e| e.to_string())?
                    }
                },
            };
            let dl = TrainerDownload {
                url: path_string.clone(),
                filename: filename.clone(),
                date: None,
                size: None,
                kind: BuildKind::CheatTable,
                version_range: None,
                option_claim: Some(options.len() as u32),
            };
            let build_id = g
                .db
                .upsert_build(target, "ct", &dl, &options)
                .map_err(|e| e.to_string())?;
            upsert_meta(
                &g.db,
                target,
                Some(&path_string),
                Some(options.len() as u32),
                None,
                None,
            )?;
            Ok(ImportOutcome {
                game_id: target,
                build_id,
                kind: BuildKind::CheatTable,
                message: if table.requires_cheat_engine {
                    format!(
                        "Imported {filename}: {} — contains Lua/alloc scripts, runs in Cheat Engine",
                        option_count_text(options.len())
                    )
                } else {
                    format!("Imported {filename}: {}", option_count_text(options.len()))
                },
            })
        }
        "toml" => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read .toml file: {e}"))?;
            let native = local_provider::parse(&text).map_err(|e| e.to_string())?;
            let options: Vec<OptionDef> = native
                .option
                .iter()
                .enumerate()
                .map(|(i, o)| OptionDef {
                    ordinal: (i + 1) as u32,
                    label: o.label.clone(),
                    hotkey: o.hotkey.clone(),
                    group: "Native".into(),
                    has_submenu: false,
                    kind: native_option_kind(&o.kind),
                })
                .collect();
            let title = native.game.clone();
            let target = match game_id {
                Some(id) => id,
                None => match find_game_by_title(&g.db, &title) {
                    Some(existing) => existing.id,
                    None => {
                        let card = IndexCard {
                            title: title.clone(),
                            slug: unimod_core::slugify(&title),
                            url: path_string.clone(),
                            thumb_url: None,
                            option_count: Some(options.len() as u32),
                            game_version: native.version_range.clone(),
                            updated: None,
                        };
                        g.db.upsert_game("local", &card).map_err(|e| e.to_string())?
                    }
                },
            };
            let dl = TrainerDownload {
                url: path_string.clone(),
                filename: filename.clone(),
                date: None,
                size: None,
                kind: BuildKind::Native,
                version_range: native.version_range.clone(),
                option_claim: Some(options.len() as u32),
            };
            let build_id = g
                .db
                .upsert_build(target, "local", &dl, &options)
                .map_err(|e| e.to_string())?;
            upsert_meta(
                &g.db,
                target,
                Some(&path_string),
                Some(options.len() as u32),
                None,
                native.version_range.as_deref(),
            )?;
            Ok(ImportOutcome {
                game_id: target,
                build_id,
                kind: BuildKind::Native,
                message: format!(
                    "Imported native trainer for {}: {}",
                    native.game,
                    option_count_text(options.len())
                ),
            })
        }
        other => Err(format!(
            "unsupported file type `.{}` — import a .exe, .CT or native .toml trainer",
            if other.is_empty() { "?" } else { other }
        )),
    }
}

#[cfg(test)]
mod reliability_tests {
    use super::*;

    #[test]
    fn normalize_splits_letter_digit_boundaries() {
        assert_eq!(normalize_title("witcher3.exe"), "witcher 3 exe");
        assert_eq!(normalize_title("The Witcher 3: Wild Hunt"), "the witcher 3 wild hunt");
        assert_eq!(normalize_title("CONTROL"), "control");
    }

    #[test]
    fn fuzzy_title_matching_covers_scan_and_exe_names() {
        // Steam manifest name vs FLiNG catalog title.
        assert!(title_match_score("Witcher 3 Wild Hunt", "The Witcher 3: Wild Hunt") >= 80);
        // Executable stem from a scan bind.
        assert!(title_match_score("witcher3", "The Witcher 3: Wild Hunt - Remastered Trainer") >= 80);
        // Bare franchise name vs an extended edition title.
        assert!(title_match_score("control", "Control Ultimate Edition") >= 80);
        assert!(title_match_score("Control Ultimate Edition", "Control") >= 80);
        // Sequels must not collapse into each other.
        assert_eq!(title_match_score("witcher 2", "The Witcher 3: Wild Hunt"), 0);
        assert_eq!(title_match_score("war", "Warhammer 40000"), 0);
    }

    #[test]
    fn local_duplicate_merges_into_catalog_twin() {
        let db = Database::open_in_memory().expect("memory db");
        db.conn().execute_batch(SHELL_SCHEMA).expect("shell schema");
        let catalog = IndexCard {
            title: "The Witcher 3: Wild Hunt".into(),
            slug: "the-witcher-3-wild-hunt-trainer".into(),
            url: "https://flingtrainer.com/trainer/the-witcher-3-wild-hunt-trainer/".into(),
            thumb_url: None,
            option_count: Some(85),
            game_version: Some("v5.0+".into()),
            updated: None,
        };
        let catalog_id = db.upsert_game("fling", &catalog).expect("catalog insert");
        // The pre-fix scan-bind path created this local twin.
        let local_card = IndexCard {
            title: "witcher3".into(),
            slug: "witcher3".into(),
            url: r"C:\Games\Witcher 3\bin\x64\witcher3.exe".into(),
            thumb_url: None,
            option_count: None,
            game_version: None,
            updated: None,
        };
        let local_id = db.upsert_game("local", &local_card).expect("local insert");
        let binding = Binding {
            game_id: local_id,
            exe_path: r"C:\Games\Witcher 3\bin\x64\witcher3.exe".into(),
            exe_version: Some("5.0.0.0".into()),
            product_version: None,
            pe_timestamp: None,
            file_size: Some(123),
            sha256: Some("abc".into()),
            steam_buildid: Some("292030".into()),
            selected_build_id: None,
            auto_attach: true,
        };
        db.save_binding(&binding).expect("save binding");

        let merged = merge_one_local_game(&db, local_id);
        assert_eq!(merged, Some(catalog_id));
        assert!(db.get_game(local_id).expect("read").is_none());
        let moved = db.binding_for(catalog_id).expect("binding read").expect("binding moved");
        assert_eq!(moved.exe_path, binding.exe_path);
        assert_eq!(moved.steam_buildid.as_deref(), Some("292030"));
    }

    /// FLiNG's real pager URL must be live and parse into cards — the previous
    /// /trainer/page/N/ pattern 404'd and aborted sync at page 2.
    #[tokio::test]
    #[ignore = "network"]
    async fn fling_pager_url_is_live() {
        use unimod_core::providers::TrainerProvider;
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .expect("client");
        let provider = providers::by_id("fling").expect("fling provider");
        let url = provider.index_url(2);
        assert!(url.contains("/category/trainer/page/2/"), "wrong pager: {url}");
        let body = fetch_text(&client, &url).await.expect("page 2 fetch");
        let cards = provider.parse_index(&body).expect("page 2 cards");
        assert!(!cards.is_empty(), "page 2 parsed empty");
    }

    /// A FLiNG site search must parse into index cards usable by
    /// `find_fling_trainer_for`. Run explicitly (network).
    #[tokio::test]
    #[ignore = "network"]
    async fn fling_search_parses_cards() {
        use unimod_core::providers::TrainerProvider;
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .expect("client");
        let url = providers::fling::search_url("witcher 3");
        let body = fetch_text(&client, &url).await.expect("search page");
        let provider = providers::by_id("fling").expect("fling provider");
        let cards = provider.parse_index(&body).expect("search cards");
        assert!(!cards.is_empty(), "no FLiNG cards parsed from search");
        assert!(
            cards.iter().any(|c| title_match_score("witcher 3", &c.title) >= 80),
            "Witcher card missing: {:?}",
            cards.iter().map(|c| &c.title).collect::<Vec<_>>()
        );
    }

    /// End-to-end check: a real FLiNG build's download URL returns a Windows
    /// executable when the session is primed with the detail page + Referer.
    /// Run explicitly (network + provider CDN).
    #[tokio::test]
    #[ignore = "network"]
    async fn fling_session_download_returns_pe() {
        use reqwest::header::{REFERER, USER_AGENT};
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .cookie_store(true)
            .build()
            .expect("client");
        let page = "https://flingtrainer.com/trainer/the-witcher-3-wild-hunt-remastered-trainer/";
        let body = fetch_text(&client, page).await.expect("detail page");
        let url = body
            .split("href=\"")
            .filter_map(|s| s.split('"').next())
            .find(|u| u.contains("flingtrainer.com/downloads/"))
            .expect("download link")
            .to_string();
        let _ = fetch_text(&client, page).await; // prime cookies
        let resp = client
            .get(&url)
            .header(REFERER, page)
            .header(USER_AGENT, USER_AGENT)
            .send()
            .await
            .expect("download request");
        assert!(resp.status().is_success(), "status {}", resp.status());
        let bytes = resp.bytes().await.expect("bytes");
        assert!(bytes.starts_with(b"MZ"), "not a PE file");
    }

    /// Live-network check (run explicitly): the Witcher 3 Remastered FLiNG
    /// page must parse to at least one downloadable build.
    #[tokio::test]
    #[ignore = "network"]
    async fn witcher_fling_page_yields_downloads() {
        use unimod_core::providers::TrainerProvider;
        let url = "https://flingtrainer.com/trainer/the-witcher-3-wild-hunt-remastered-trainer/";
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .expect("client");
        let body = fetch_text(&client, url).await.expect("fetch page");
        let provider = providers::by_id("fling").expect("fling provider");
        let detail = provider.parse_detail(&body, url).expect("parse detail");
        assert!(!detail.downloads.is_empty(), "expected >=1 download, got none");
        assert!(
            detail.downloads.iter().any(|d| d.filename.to_ascii_lowercase().contains("witcher")),
            "download filenames: {:?}",
            detail.downloads.iter().map(|d| &d.filename).collect::<Vec<_>>()
        );
    }
}
