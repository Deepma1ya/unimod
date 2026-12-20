//! Tauri shell: plugin registration, managed state, global hotkeys, tray,
//! close-to-tray behaviour and the background watcher.
//!
//! The frontend never touches the filesystem or processes directly; every
//! capability flows through the commands in `crate::commands`.

pub mod attach;
pub mod commands;
pub mod repo;
pub mod state;

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_plugin_global_shortcut::{
    Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
};
use tauri_plugin_window_state::StateFlags;

use crate::state::{AppState, Inner};

pub const USER_AGENT: &str = repo::USER_AGENT;

#[derive(Default)]
struct HotkeySlots {
    map: HashMap<u32, &'static str>,
}

/// Map a Win32 virtual-key code (as produced by the core hotkey parser) to
/// the `keyboard-types` code the global-hotkey registry understands.
fn vk_to_code(vk: u32) -> Option<Code> {
    Some(match vk {
        0x41 => Code::KeyA,
        0x42 => Code::KeyB,
        0x43 => Code::KeyC,
        0x44 => Code::KeyD,
        0x45 => Code::KeyE,
        0x46 => Code::KeyF,
        0x47 => Code::KeyG,
        0x48 => Code::KeyH,
        0x49 => Code::KeyI,
        0x4A => Code::KeyJ,
        0x4B => Code::KeyK,
        0x4C => Code::KeyL,
        0x4D => Code::KeyM,
        0x4E => Code::KeyN,
        0x4F => Code::KeyO,
        0x50 => Code::KeyP,
        0x51 => Code::KeyQ,
        0x52 => Code::KeyR,
        0x53 => Code::KeyS,
        0x54 => Code::KeyT,
        0x55 => Code::KeyU,
        0x56 => Code::KeyV,
        0x57 => Code::KeyW,
        0x58 => Code::KeyX,
        0x59 => Code::KeyY,
        0x5A => Code::KeyZ,
        0x30 => Code::Digit0,
        0x31 => Code::Digit1,
        0x32 => Code::Digit2,
        0x33 => Code::Digit3,
        0x34 => Code::Digit4,
        0x35 => Code::Digit5,
        0x36 => Code::Digit6,
        0x37 => Code::Digit7,
        0x38 => Code::Digit8,
        0x39 => Code::Digit9,
        0x60 => Code::Numpad0,
        0x61 => Code::Numpad1,
        0x62 => Code::Numpad2,
        0x63 => Code::Numpad3,
        0x64 => Code::Numpad4,
        0x65 => Code::Numpad5,
        0x66 => Code::Numpad6,
        0x67 => Code::Numpad7,
        0x68 => Code::Numpad8,
        0x69 => Code::Numpad9,
        0x6A => Code::NumpadMultiply,
        0x6B => Code::NumpadAdd,
        0x6D => Code::NumpadSubtract,
        0x6E => Code::NumpadDecimal,
        0x6F => Code::NumpadDivide,
        0x70 => Code::F1,
        0x71 => Code::F2,
        0x72 => Code::F3,
        0x73 => Code::F4,
        0x74 => Code::F5,
        0x75 => Code::F6,
        0x76 => Code::F7,
        0x77 => Code::F8,
        0x78 => Code::F9,
        0x79 => Code::F10,
        0x7A => Code::F11,
        0x7B => Code::F12,
        0x7C => Code::F13,
        0x7D => Code::F14,
        0x7E => Code::F15,
        0x7F => Code::F16,
        0x80 => Code::F17,
        0x81 => Code::F18,
        0x82 => Code::F19,
        0x83 => Code::F20,
        0x84 => Code::F21,
        0x85 => Code::F22,
        0x86 => Code::F23,
        0x87 => Code::F24,
        0x09 => Code::Tab,
        0x0D => Code::Enter,
        0x1B => Code::Escape,
        0x20 => Code::Space,
        0x08 => Code::Backspace,
        0x2E => Code::Delete,
        0x2D => Code::Insert,
        0x24 => Code::Home,
        0x23 => Code::End,
        0x21 => Code::PageUp,
        0x22 => Code::PageDown,
        0x25 => Code::ArrowLeft,
        0x26 => Code::ArrowUp,
        0x27 => Code::ArrowRight,
        0x28 => Code::ArrowDown,
        0x13 => Code::Pause,
        0x2C => Code::PrintScreen,
        0x91 => Code::ScrollLock,
        0x14 => Code::CapsLock,
        0x90 => Code::NumLock,
        0xC0 => Code::Backquote,
        0xBD => Code::Minus,
        0xBB => Code::Equal,
        0xDB => Code::BracketLeft,
        0xDD => Code::BracketRight,
        0xDC => Code::Backslash,
        0xBA => Code::Semicolon,
        0xDE => Code::Quote,
        0xBC => Code::Comma,
        0xBE => Code::Period,
        0xBF => Code::Slash,
        _ => return None,
    })
}

fn build_shortcut(spec: &str) -> Option<Shortcut> {
    let parsed = unimod_core::engine::hotkeys::parse_hotkey(spec)?;
    let key = vk_to_code(parsed.key)?;
    let mut mods = Modifiers::empty();
    if parsed.modifiers & unimod_core::engine::hotkeys::MOD_ALT != 0 {
        mods.insert(Modifiers::ALT);
    }
    if parsed.modifiers & unimod_core::engine::hotkeys::MOD_CTRL != 0 {
        mods.insert(Modifiers::CONTROL);
    }
    if parsed.modifiers & unimod_core::engine::hotkeys::MOD_SHIFT != 0 {
        mods.insert(Modifiers::SHIFT);
    }
    if parsed.modifiers & unimod_core::engine::hotkeys::MOD_WIN != 0 {
        mods.insert(Modifiers::SUPER);
    }
    let m = if mods.is_empty() { None } else { Some(mods) };
    Some(Shortcut::new(m, key))
}

/// (Re)register the overlay/panic global hotkeys from current settings.
pub fn reload_hotkeys(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let (overlay, panic) = {
        let inner = state.lock();
        (inner.overlay_hotkey(), inner.panic_hotkey())
    };
    let _ = app.global_shortcut().unregister_all();
    let mut slots = HotkeySlots::default();
    let mut to_register = Vec::new();
    if let Some(s) = build_shortcut(&overlay) {
        slots.map.insert(s.id(), "overlay");
        to_register.push(s);
    }
    if let Some(s) = build_shortcut(&panic) {
        if !slots.map.contains_key(&s.id()) {
            slots.map.insert(s.id(), "panic");
            to_register.push(s);
        }
    }
    for s in to_register {
        let _ = app.global_shortcut().register(s);
    }
    if let Some(cell) = app.try_state::<Mutex<HotkeySlots>>() {
        let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
        *guard = slots;
    }
}

pub fn run() {
    let builder = tauri::Builder::default()
        // Single-instance first: a second launch focuses the running window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::all() & !StateFlags::VISIBLE)
                .skip_initial_state("overlay")
                .build(),
        )
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    let action = app
                        .try_state::<Mutex<HotkeySlots>>()
                        .and_then(|cell| {
                            cell.lock()
                                .ok()
                                .and_then(|g| g.map.get(&shortcut.id()).copied())
                        });
                    match action {
                        Some("overlay") => {
                            let _ = attach::toggle_overlay(app);
                        }
                        Some("panic") => {
                            attach::panic_detach_all(app);
                        }
                        _ => {}
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("app data dir: {e}"))?;
            std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
            let cache_dir = data_dir.join("trainers");
            std::fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;
            let db_path = data_dir.join("unimod.db");
            let db = repo::init_db(&db_path)?;
            let settings = repo::load_settings(&db);
            let overlay_collapsed = settings
                .get(state::KEY_OVERLAY_COLLAPSED)
                .map(|v| v == "true")
                .unwrap_or(false);
            let start_in_tray = settings
                .get(state::KEY_START_IN_TRAY)
                .map(|v| v == "true")
                .unwrap_or(false);
            let inner = Inner {
                db,
                settings,
                selections: HashMap::new(),
                attachments: HashMap::new(),
                attaching: std::collections::HashSet::new(),
                blocked: HashMap::new(),
                sync: HashMap::new(),
                hydrated: std::collections::HashSet::new(),
                overlay_visible: false,
                overlay_collapsed,
                generation: 0,
            };
            let http = reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .cookie_store(true)
                .timeout(Duration::from_secs(30))
                .build()
                .map_err(|e| e.to_string())?;
            let update_channel_ready = app
                .handle()
                .config()
                .plugins
                .0
                .get("updater")
                .and_then(|v| v.get("endpoints"))
                .and_then(|v| v.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false);
            app.manage(AppState {
                inner: Mutex::new(inner),
                http,
                data_dir: data_dir.clone(),
                cache_dir,
                db_path,
                update_channel_ready,
                quitting: std::sync::atomic::AtomicBool::new(false),
            });
            app.manage(Mutex::new(HotkeySlots::default()));
            reload_hotkeys(app.handle());

            let menu = Menu::with_items(
                app,
                &[
                    &MenuItem::with_id(app, "show", "Open UNIMOD", true, None::<&str>)?,
                    &MenuItem::with_id(app, "overlay", "Toggle overlay", true, None::<&str>)?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(app, "detach", "Detach everything", true, None::<&str>)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::quit(app, Some("Quit UNIMOD"))?,
                ],
            )?;
            TrayIconBuilder::with_id("unimod")
                .icon(
                    app.default_window_icon()
                        .cloned()
                        .ok_or("no app icon")?,
                )
                .tooltip("UNIMOD")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "overlay" => {
                        let _ = attach::toggle_overlay(app);
                    }
                    "detach" => {
                        attach::detach_all(app);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)
                .map_err(|e| e.to_string())?;

            if start_in_tray {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            attach::spawn_watcher(app.handle().clone());

            // Startup auto-sync: an empty catalog (or one untouched for over
            // a day) syncs in the background so Discover, the palette and
            // version matching have data without a manual click.
            {
                let handle = app.handle().clone();
                let stale_sources: Vec<&'static str> = {
                    let st = handle.state::<AppState>();
                    let g = st.lock();
                    let games = g.db.count_rows("games").unwrap_or(0);
                    let now = repo::now_unix();
                    let mut due = Vec::new();
                    for src in ["fling", "gcm"] {
                        let last = g
                            .setting(&format!("last_sync:{src}"))
                            .and_then(|v| v.parse::<i64>().ok());
                        let stale = match last {
                            Some(ts) => now - ts > 24 * 60 * 60,
                            None => true,
                        };
                        if games == 0 || stale {
                            due.push(src);
                        }
                    }
                    due
                };
                for src in stale_sources {
                    repo::start_sync(handle.clone(), Some(src.to_string()));
                }
                // Bound games whose catalog twin arrived in an earlier
                // session (or that were bound before auto-hydration) get
                // their builds in the background.
                let app_h = handle.clone();
                tauri::async_runtime::spawn(async move {
                    use tauri::Manager;
                    let st = app_h.state::<AppState>();
                    repo::ensure_hydrated_for_bound(&app_h, &st).await;
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let app = window.app_handle();
                    if let Some(state) = app.try_state::<AppState>() {
                        let quitting = state.quitting.load(Ordering::SeqCst);
                        let minimize = {
                            let inner = state.lock();
                            inner.bool_setting(state::KEY_MINIMIZE_TO_TRAY, true)
                        };
                        if !quitting && minimize {
                            api.prevent_close();
                            let _ = window.hide();
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::library::bootstrap,
            commands::library::search_catalog,
            commands::library::get_game_detail,
            commands::library::hydrate_game,
            commands::library::scan_installed,
            commands::library::bind_exe,
            commands::library::unbind_game,
            commands::library::select_build,
            commands::library::set_auto_attach,
            commands::library::import_local,
            commands::library::list_presets,
            commands::library::save_preset,
            commands::library::delete_preset,
            commands::library::apply_preset,
            commands::catalog::sync_providers,
            commands::catalog::sync_status,
            commands::catalog::download_build,
            commands::attach::attach_game,
            commands::attach::detach_game,
            commands::attach::toggle_option,
            commands::attach::set_option_value,
            commands::attach::attach_status,
            commands::attach::get_overlay_payload,
            commands::attach::show_overlay,
            commands::attach::hide_overlay,
            commands::attach::toggle_overlay,
            commands::attach::set_overlay_collapsed,
            commands::attach::panic_detach,
            commands::settings::get_settings,
            commands::settings::set_setting,
            commands::settings::defender_exclusion,
            commands::settings::get_storage_info,
            commands::settings::clear_cache,
            commands::settings::check_updates,
            commands::settings::install_update,
            commands::settings::pick_trainer_file,
            commands::settings::pick_game_exe,
            commands::settings::open_external,
            commands::settings::reveal_path,
        ]);

    let app = match builder.build(tauri::generate_context!()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error while building UNIMOD: {e}");
            std::process::exit(1);
        }
    };
    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = &event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                if !state.quitting.load(Ordering::SeqCst) {
                    let minimize = {
                        let inner = state.lock();
                        inner.bool_setting(state::KEY_MINIMIZE_TO_TRAY, true)
                    };
                    if minimize {
                        api.prevent_exit();
                    }
                }
            }
        }
        if let RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.quitting.store(true, Ordering::SeqCst);
            }
            attach::detach_all(app_handle);
        }
    });
}
