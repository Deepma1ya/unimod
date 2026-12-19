//! Library + game-detail commands. Reads the catalog DB, binds an executable
//! to a catalog/custom game, manages presets and drives them through
//! `attach::apply_payload`.
use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use unimod_core::engine::pe;
use unimod_core::engine::process;
use unimod_core::models::*;
use unimod_core::scanners;
use unimod_core::slugify;

use crate::attach as engine;
use crate::repo;
use crate::state::*;

#[derive(Debug, Clone, Serialize)]
pub struct BootstrapView {
    pub settings: SettingsView,
    pub library: Vec<repo::LibraryEntry>,
    pub catalog: repo::CatalogPage,
    pub sync: Vec<SyncProgress>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GameDetailView {
    pub game: Game,
    pub binding: Option<Binding>,
    pub builds: Vec<repo::RankedBuild>,
    pub selected_build_id: Option<i64>,
    pub recommended_build_id: Option<i64>,
    pub state: AttachState,
    pub state_label: String,
    pub blocked_reason: Option<String>,
    pub meta: repo::CatalogMeta,
    pub attachment: Option<engine::InteractionView>,
    pub presets: Vec<Preset>,
    pub last_played: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DetectedEntry {
    pub title: String,
    pub exe_path: String,
    pub launcher: String,
    pub build_id: Option<String>,
    pub game_id: Option<i64>,
    pub bound: bool,
}

#[tauri::command]
pub async fn bootstrap(app: AppHandle) -> Result<BootstrapView, String> {
    let state = app.state::<AppState>();
    let settings = super::settings::settings_view(&app);
    let library = repo::library_entries(&state);
    let (catalog, sync) = {
        let inner = state.lock();
        (
            repo::catalog_search(&inner, "", &[], 60),
            repo::sync_snapshot(&inner),
        )
    };
    Ok(BootstrapView { settings, library, catalog, sync })
}

#[tauri::command]
pub async fn search_catalog(
    app: AppHandle,
    query: String,
    sources: Vec<String>,
    limit: Option<u32>,
) -> Result<repo::CatalogPage, String> {
    let state = app.state::<AppState>();
    let inner = state.lock();
    Ok(repo::catalog_search(&inner, &query, &sources, limit.unwrap_or(120)))
}

#[tauri::command]
pub async fn get_game_detail(app: AppHandle, game_id: i64) -> Result<GameDetailView, String> {
    let state = app.state::<AppState>();
    // Reliability core: opening a game with no builds fetches its FLiNG
    // detail page (and merges local duplicates into catalog twins) before
    // the view is composed, so "no trainer builds indexed" resolves itself
    // on first open instead of demanding a manual sync/hydrate sequence.
    let game_id = repo::ensure_hydrated(&app, &state, game_id)
        .await?
        .unwrap_or(game_id);
    let processes = process::list_processes();
    let (game, binding, ranked, meta, presets, last_played, blocked_reason, attachment, state_val) = {
        let inner = state.lock();
        let game = inner
            .db
            .get_game(game_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("game {game_id} not found"))?;
        let binding = inner.db.binding_for(game_id).map_err(|e| e.to_string())?;
        let builds = inner.db.builds_for_game(game_id).map_err(|e| e.to_string())?;
        let ranked = repo::rank_for(&builds, binding.as_ref());
        let state_val =
            repo::derive_state(&inner, game_id, binding.as_ref(), &ranked, &processes);
        let meta = repo::meta_for(&inner.db, game_id);
        let presets = inner.db.list_presets(game_id).map_err(|e| e.to_string())?;
        let last = repo::last_played(&inner, game_id);
        let blocked = inner.blocked.get(&game_id).cloned();
        let attachment = inner
            .attachments
            .get(&game_id)
            .map(|a| engine::interaction_view(&inner, a));
        (game, binding, ranked, meta, presets, last, blocked, attachment, state_val)
    };
    let _ = &processes;
    let selected_build_id = binding
        .as_ref()
        .and_then(|b| b.selected_build_id)
        .or_else(|| {
            let inner = state.lock();
            inner.selections.get(&game_id).copied()
        })
        .or_else(|| ranked.first().map(|r| r.build.id))
        .filter(|id| ranked.iter().any(|r| r.build.id == *id));
    let recommended_build_id = ranked.first().map(|r| r.build.id);
    Ok(GameDetailView {
        game,
        binding,
        builds: ranked,
        selected_build_id,
        recommended_build_id,
        state: state_val,
        state_label: state_val.label().to_string(),
        blocked_reason,
        meta,
        attachment,
        presets,
        last_played,
    })
}

#[tauri::command]
pub async fn hydrate_game(app: AppHandle, game_id: i64) -> Result<repo::HydrateOutcome, String> {
    let state = app.state::<AppState>();
    // Manual retry: clear the 24 h attempt marker so the fetch runs again.
    repo::clear_hydrate_attempt(&state, game_id);
    let before = {
        let inner = state.lock();
        inner.db.builds_for_game(game_id).map(|b| b.len()).unwrap_or(0)
    };
    let resolved = repo::ensure_hydrated(&app, &state, game_id)
        .await?
        .unwrap_or(game_id);
    let after = {
        let inner = state.lock();
        inner.db.builds_for_game(resolved).map(|b| b.len()).unwrap_or(0)
    };
    engine::emit_state_now(&app, resolved);
    Ok(repo::HydrateOutcome {
        hydrated: true,
        builds_added: after.saturating_sub(before) as u32,
        message: if after == 0 {
            Some("No trainer builds found for this game on FLiNG or GCM yet.".into())
        } else {
            None
        },
    })
}

#[tauri::command]
pub async fn scan_installed(app: AppHandle) -> Result<Vec<DetectedEntry>, String> {
    let state = app.state::<AppState>();
    let inner = state.lock();
    let detected = scanners::scan_installed();
    let mut out = Vec::with_capacity(detected.len());
    for d in detected {
        let game_id = repo::find_game_by_title(&inner.db, &d.title)
            .map(|g| g.id)
            .or_else(|| repo::find_catalog_game_for_slug(&inner.db, &slugify(&d.title)));
        let bound = game_id
            .map(|id| inner.db.binding_for(id).ok().flatten().is_some())
            .unwrap_or(false);
        out.push(DetectedEntry {
            title: d.title,
            exe_path: d.exe_path,
            launcher: d.launcher,
            build_id: d.build_id,
            game_id,
            bound,
        });
    }
    Ok(out)
}

#[tauri::command]
pub async fn bind_exe(
    app: AppHandle,
    game_id: Option<i64>,
    exe_path: String,
    steam_buildid: Option<String>,
) -> Result<Binding, String> {
    let path = PathBuf::from(&exe_path);
    if !path.is_file() {
        return Err(format!("executable not found: {exe_path}"));
    }
    let fp = pe::fingerprint(&path).map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    let b = {
        let mut inner = state.lock();
        let gid = match game_id {
            Some(id) => id,
            None => {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let title = repo::title_from_stem(&stem);
                repo::ensure_local_game(&inner.db, &title, &exe_path)?
            }
        };
        let b = Binding {
            game_id: gid,
            exe_path: exe_path.clone(),
            exe_version: fp.file_version,
            product_version: fp.product_version,
            pe_timestamp: fp.pe_timestamp,
            file_size: Some(fp.file_size),
            sha256: Some(fp.sha256),
            steam_buildid,
            selected_build_id: None,
            auto_attach: inner.bool_setting(KEY_AUTO_ATTACH_DEFAULT, true),
        };
        inner.db.save_binding(&b).map_err(|e| e.to_string())?;
        inner.selections.remove(&gid);
        b
    };
    // Bind-time hydration: fetch builds (or merge into the catalog twin)
    // now, so the game opens with trainers ready instead of an empty picker.
    let final_id = repo::ensure_hydrated(&app, &state, b.game_id)
        .await?
        .unwrap_or(b.game_id);
    let saved = {
        let inner = state.lock();
        inner
            .db
            .binding_for(final_id)
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                let mut nb = b.clone();
                nb.game_id = final_id;
                nb
            })
    };
    engine::emit_state_now(&app, final_id);
    Ok(saved)
}

#[tauri::command]
pub async fn unbind_game(app: AppHandle, game_id: i64) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let mut inner = state.lock();
        inner.db.delete_binding(game_id).map_err(|e| e.to_string())?;
        inner.selections.remove(&game_id);
    }
    engine::emit_state_now(&app, game_id);
    Ok(())
}

#[tauri::command]
pub async fn select_build(
    app: AppHandle,
    game_id: i64,
    build_id: i64,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let mut inner = state.lock();
        inner
            .db
            .select_build(game_id, build_id)
            .map_err(|e| e.to_string())?;
        inner.selections.insert(game_id, build_id);
    }
    engine::emit_state_now(&app, game_id);
    Ok(())
}

#[tauri::command]
pub async fn set_auto_attach(app: AppHandle, game_id: i64, enabled: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let inner = state.lock();
    inner
        .db
        .conn()
        .execute(
            "UPDATE bindings SET auto_attach = ?2 WHERE game_id = ?1",
            rusqlite::params![game_id, enabled as i64],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn import_local(
    app: AppHandle,
    path: String,
    game_id: Option<i64>,
) -> Result<repo::ImportOutcome, String> {
    let state = app.state::<AppState>();
    let outcome = repo::import_local(&state, &PathBuf::from(&path), game_id)?;
    engine::emit_state_now(&app, outcome.game_id);
    Ok(outcome)
}

#[tauri::command]
pub async fn list_presets(app: AppHandle, game_id: i64) -> Result<Vec<Preset>, String> {
    let state = app.state::<AppState>();
    let inner = state.lock();
    inner.db.list_presets(game_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_preset(
    app: AppHandle,
    game_id: i64,
    name: String,
    payload: String,
) -> Result<Preset, String> {
    let state = app.state::<AppState>();
    let inner = state.lock();
    inner
        .db
        .save_preset(game_id, &name, &payload)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_preset(app: AppHandle, id: i64) -> Result<(), String> {
    let state = app.state::<AppState>();
    let inner = state.lock();
    inner.db.delete_preset(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_preset(
    app: AppHandle,
    game_id: i64,
    preset_id: i64,
) -> Result<engine::InteractionView, String> {
    let preset = {
        let state = app.state::<AppState>();
        let inner = state.lock();
        inner
            .db
            .list_presets(game_id)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|p| p.id == preset_id)
            .ok_or_else(|| format!("preset {preset_id} not found"))?
    };
    engine::apply_payload(&app, game_id, &preset.payload)
}
