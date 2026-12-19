//! Attachment and overlay commands layered on the engine in `crate::attach`.
use tauri::{AppHandle, Manager};

use crate::attach as engine;
use crate::repo;
use crate::state::*;

#[tauri::command]
pub async fn attach_game(
    app: AppHandle,
    game_id: i64,
) -> Result<engine::InteractionView, String> {
    engine::attach_game_inner(&app, game_id).await
}

#[tauri::command]
pub async fn detach_game(app: AppHandle, game_id: i64) -> Result<(), String> {
    engine::detach_game_inner(&app, game_id)
}

#[tauri::command]
pub async fn toggle_option(
    app: AppHandle,
    game_id: i64,
    option_id: String,
) -> Result<engine::InteractionView, String> {
    engine::drive_option(&app, game_id, &option_id, engine::Drive::Toggle)
}

#[tauri::command]
pub async fn set_option_value(
    app: AppHandle,
    game_id: i64,
    option_id: String,
    value: f64,
) -> Result<engine::InteractionView, String> {
    engine::drive_option(&app, game_id, &option_id, engine::Drive::SetValue(value))
}

#[tauri::command]
pub async fn attach_status(app: AppHandle, game_id: i64) -> Option<engine::InteractionView> {
    let state = app.state::<AppState>();
    let inner = state.lock();
    inner
        .attachments
        .get(&game_id)
        .map(|a| engine::interaction_view(&inner, a))
}

#[tauri::command]
pub async fn get_overlay_payload(app: AppHandle) -> engine::OverlayPayload {
    let state = app.state::<AppState>();
    let inner = state.lock();
    engine::overlay_payload_of(&inner)
}

#[tauri::command]
pub async fn show_overlay(app: AppHandle) -> Result<(), String> {
    engine::show_overlay(&app)
}

#[tauri::command]
pub async fn hide_overlay(app: AppHandle) -> Result<(), String> {
    engine::hide_overlay(&app)
}

#[tauri::command]
pub async fn toggle_overlay(app: AppHandle) -> Result<bool, String> {
    engine::toggle_overlay(&app)
}

#[tauri::command]
pub async fn set_overlay_collapsed(app: AppHandle, collapsed: bool) -> Result<bool, String> {
    let state = app.state::<AppState>();
    {
        let mut inner = state.lock();
        inner.overlay_collapsed = collapsed;
        let flag = if collapsed { "true" } else { "false" };
        repo::persist_setting(&inner.db, KEY_OVERLAY_COLLAPSED, flag)?;
        inner.settings.insert(KEY_OVERLAY_COLLAPSED.into(), flag.into());
    }
    engine::emit_overlay(&app);
    Ok(collapsed)
}

#[tauri::command]
pub async fn panic_detach(app: AppHandle) -> usize {
    engine::panic_detach_all(&app)
}
