//! Settings, Defender exclusion, storage, update channel and dialog helpers.
use std::path::PathBuf;

use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::UpdaterExt;
use unimod_core::security;

use crate::repo;
use crate::state::*;

#[derive(Debug, Clone, Serialize)]
pub struct StorageInfo {
    pub cache_bytes: u64,
    pub cache_files: u32,
    pub data_bytes: u64,
    pub db_bytes: u64,
    pub games: u32,
    pub builds: u32,
    pub bindings: u32,
    pub presets: u32,
    pub cache_dir: String,
    pub data_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub configured: bool,
    pub available: bool,
    pub version: Option<String>,
    pub current_version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
}

pub fn settings_view(app: &AppHandle) -> SettingsView {
    let state = app.state::<AppState>();
    let inner = state.lock();
    let explicit = inner
        .setting(KEY_CHEAT_ENGINE_PATH)
        .unwrap_or("")
        .to_string();
    SettingsView {
        overlay_hotkey: inner.overlay_hotkey(),
        panic_hotkey: inner.panic_hotkey(),
        auto_attach_default: inner.bool_setting(KEY_AUTO_ATTACH_DEFAULT, true),
        start_in_tray: inner.bool_setting(KEY_START_IN_TRAY, false),
        minimize_to_tray: inner.bool_setting(KEY_MINIMIZE_TO_TRAY, true),
        check_updates: inner.bool_setting(KEY_CHECK_UPDATES, true),
        defender_excluded: inner.bool_setting(KEY_DEFENDER_EXCLUDED, false),
        cheat_engine_path: explicit.clone(),
        cheat_engine_detected: detect_cheat_engine(&explicit)
            .map(|p| p.to_string_lossy().to_string()),
        overlay_collapsed: inner.overlay_collapsed,
        update_channel_ready: state.update_channel_ready,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        data_dir: state.data_dir.to_string_lossy().to_string(),
        cache_dir: state.cache_dir.to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub async fn get_settings(app: AppHandle) -> SettingsView {
    settings_view(&app)
}

#[tauri::command]
pub async fn set_setting(
    app: AppHandle,
    key: String,
    value: String,
) -> Result<SettingsView, String> {
    let allowed = [
        KEY_OVERLAY_HOTKEY,
        KEY_PANIC_HOTKEY,
        KEY_AUTO_ATTACH_DEFAULT,
        KEY_START_IN_TRAY,
        KEY_MINIMIZE_TO_TRAY,
        KEY_CHECK_UPDATES,
        KEY_CHEAT_ENGINE_PATH,
        KEY_OVERLAY_COLLAPSED,
    ];
    if !allowed.contains(&key.as_str()) {
        return Err(format!("setting '{key}' is not writable"));
    }
    let state = app.state::<AppState>();
    {
        let mut inner = state.lock();
        repo::persist_setting(&inner.db, &key, &value)?;
        if key == KEY_OVERLAY_COLLAPSED {
            inner.overlay_collapsed = value == "true";
        }
        inner.settings.insert(key.clone(), value.clone());
    }
    if key == KEY_OVERLAY_HOTKEY || key == KEY_PANIC_HOTKEY {
        crate::reload_hotkeys(&app);
    }
    if key == KEY_OVERLAY_COLLAPSED {
        crate::attach::emit_overlay(&app);
    }
    Ok(settings_view(&app))
}

fn utf16le_base64(script: &str) -> String {
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[tauri::command]
pub async fn defender_exclusion(app: AppHandle, add: bool) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let cache_dir = state.cache_dir.clone();
    if !security::defender::is_scoped_cache_path(&cache_dir) {
        return Err(
            "refusing to touch Defender exclusions outside the UNIMOD cache directory".into(),
        );
    }
    let verb = if add { "Add-MpPreference" } else { "Remove-MpPreference" };
    let literal = security::defender::ps_literal(&cache_dir.to_string_lossy());
    let inner_script = format!("{verb} -ExclusionPath {literal}");
    let encoded = utf16le_base64(&inner_script);
    let outer = format!(
        "$p = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-EncodedCommand','{encoded}') -Verb RunAs -WindowStyle Hidden -PassThru -Wait; exit $p.ExitCode"
    );
    let status = tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &outer,
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd.status()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Defender exclusion was cancelled or failed (UAC declined?)".into());
    }
    {
        let mut inner = state.lock();
        let flag = if add { "true" } else { "false" };
        repo::persist_setting(&inner.db, KEY_DEFENDER_EXCLUDED, flag)?;
        inner.settings.insert(KEY_DEFENDER_EXCLUDED.into(), flag.into());
    }
    Ok(add)
}

pub fn storage_info(app: &AppHandle) -> StorageInfo {
    let state = app.state::<AppState>();
    let (cache_bytes, cache_files) = dir_stats(&state.cache_dir);
    let (data_bytes, _) = dir_stats(&state.data_dir);
    let db_bytes = std::fs::metadata(&state.db_path).map(|m| m.len()).unwrap_or(0);
    let inner = state.lock();
    let count = |table: &str| inner.db.count_rows(table).unwrap_or(0);
    StorageInfo {
        cache_bytes,
        cache_files,
        data_bytes,
        db_bytes,
        games: count("games"),
        builds: count("builds"),
        bindings: count("bindings"),
        presets: count("presets"),
        cache_dir: state.cache_dir.to_string_lossy().to_string(),
        data_dir: state.data_dir.to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub async fn get_storage_info(app: AppHandle) -> StorageInfo {
    storage_info(&app)
}

#[tauri::command]
pub async fn clear_cache(app: AppHandle) -> Result<StorageInfo, String> {
    let state = app.state::<AppState>();
    let cache_dir = state.cache_dir.clone();
    drop(state);
    if cache_dir.exists() {
        let entries = std::fs::read_dir(&cache_dir).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                std::fs::remove_dir_all(&p).map_err(|e| e.to_string())?;
            } else {
                std::fs::remove_file(&p).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(storage_info(&app))
}

#[tauri::command]
pub async fn check_updates(app: AppHandle) -> Result<UpdateInfo, String> {
    let state = app.state::<AppState>();
    let current = env!("CARGO_PKG_VERSION").to_string();
    if !state.update_channel_ready {
        return Ok(UpdateInfo {
            configured: false,
            available: false,
            version: None,
            current_version: current,
            notes: None,
            date: None,
        });
    }
    let updater = app.updater().map_err(|e| e.to_string())?;
    match updater.check().await.map_err(|e| e.to_string())? {
        Some(u) => Ok(UpdateInfo {
            configured: true,
            available: true,
            version: Some(u.version.clone()),
            current_version: u.current_version.clone(),
            notes: u.body.clone(),
            date: u.date.map(|d| d.to_string()),
        }),
        None => Ok(UpdateInfo {
            configured: true,
            available: false,
            version: None,
            current_version: current,
            notes: None,
            date: None,
        }),
    }
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    if !state.update_channel_ready {
        return Err("update channel is not configured".into());
    }
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "UNIMOD is already up to date".to_string())?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    Ok("Update installed — restart UNIMOD to finish".into())
}

#[tauri::command]
pub async fn pick_trainer_file(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Choose a trainer, table or TOML config")
        .add_filter("Trainer / Cheat Table / TOML", &["exe", "ct", "toml"])
        .pick_file(move |fp| {
            let mapped = fp.and_then(|f| {
                f.as_path()
                    .map(|p| p.to_string_lossy().into_owned())
            });
            let _ = tx.send(mapped);
        });
    rx.await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_game_exe(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Choose the game executable")
        .add_filter("Executable", &["exe"])
        .pick_file(move |fp| {
            let mapped = fp.and_then(|f| {
                f.as_path()
                    .map(|p| p.to_string_lossy().into_owned())
            });
            let _ = tx.send(mapped);
        });
    rx.await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("only http(s) links can be opened".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reveal_path(app: AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err(format!("path does not exist: {path}"));
    }
    let state = app.state::<AppState>();
    let canon = p.canonicalize().map_err(|e| e.to_string())?;
    let roots: Vec<PathBuf> = [&state.cache_dir, &state.data_dir]
        .iter()
        .filter_map(|d| d.canonicalize().ok())
        .collect();
    drop(state);
    if !roots.iter().any(|root| canon.starts_with(root)) {
        return Err("only UNIMOD data paths can be revealed".into());
    }
    app.opener()
        .reveal_item_in_dir(canon)
        .map_err(|e| e.to_string())
}
