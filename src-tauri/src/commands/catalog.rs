//! Provider sync + build download commands.
use tauri::{AppHandle, Manager};

use crate::repo;
use crate::state::*;

#[tauri::command]
pub async fn sync_providers(
    app: AppHandle,
    source: Option<String>,
) -> Result<Vec<SyncProgress>, String> {
    repo::start_sync(app.clone(), source);
    let state = app.state::<AppState>();
    let inner = state.lock();
    Ok(repo::sync_snapshot(&inner))
}

#[tauri::command]
pub async fn sync_status(app: AppHandle) -> Result<Vec<SyncProgress>, String> {
    let state = app.state::<AppState>();
    let inner = state.lock();
    Ok(repo::sync_snapshot(&inner))
}

#[tauri::command]
pub async fn download_build(app: AppHandle, build_id: i64) -> Result<String, String> {
    let state = app.state::<AppState>();
    let build = {
        let inner = state.lock();
        repo::build_by_id(&inner.db, build_id)
            .ok_or_else(|| format!("build {build_id} not found"))?
    };
    let path = repo::ensure_build_local(&state, &build).await?;
    Ok(path.to_string_lossy().to_string())
}
