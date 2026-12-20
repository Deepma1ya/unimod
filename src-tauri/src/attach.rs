//! Attachment lifecycle: the three execution modes (REA §6), option driving,
//! overlay window plumbing and the events the UI listens for.
//!
//! Mode 1 — managed standalone `.exe`: spawned hidden, driven by synthesizing
//!          the trainer's own advertised chord (foreground pulse → SendInput).
//! Mode 2 — native TOML memory engine: AOB scan → `match + offset`, guarded
//!          writes, original bytes restored on detach, 250 ms freeze tick.
//! Mode 3 — `.CT` companion: Cheat Engine spawned with the table, killed on
//!          detach / game exit when it was spawned by us.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use unimod_core::engine::memory::Process;
use unimod_core::engine::{hotkeys, process};
use unimod_core::exec;
use unimod_core::models::*;
use unimod_core::providers::local::{self as local_provider, NativeOption};
use unimod_core::security;

use crate::repo;
use crate::state::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveOptionView {
    pub ordinal: u32,
    pub id: String,
    pub label: String,
    pub hotkey: Option<String>,
    pub kind: OptionKind,
    pub active: bool,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteractionView {
    pub game_id: GameId,
    pub build_id: BuildId,
    pub kind: BuildKind,
    pub kind_label: String,
    pub mode_label: String,
    pub pid: u32,
    pub options: Vec<ActiveOptionView>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayEntry {
    pub game_id: GameId,
    pub game_title: String,
    pub kind: BuildKind,
    pub mode_label: String,
    pub pid: u32,
    pub options: Vec<ActiveOptionView>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OverlayPayload {
    pub visible: bool,
    pub collapsed: bool,
    pub entries: Vec<OverlayEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachStateEvent {
    pub game_id: GameId,
    pub state: AttachState,
    pub state_label: String,
    pub blocked_reason: Option<String>,
}

pub fn interaction_view(inner: &Inner, a: &Attachment) -> InteractionView {
    let _ = inner;
    InteractionView {
        game_id: a.game_id,
        build_id: a.build_id,
        kind: a.kind,
        kind_label: a.kind.label().to_string(),
        mode_label: a.mode_label().to_string(),
        pid: a.pid,
        options: a
            .options
            .iter()
            .map(|o| ActiveOptionView {
                ordinal: o.ordinal,
                id: o.id.clone(),
                label: o.label.clone(),
                hotkey: o.hotkey.clone(),
                kind: o.kind,
                active: o.active,
                value: o.value,
            })
            .collect(),
        notes: a.notes.clone(),
    }
}

pub fn overlay_payload_of(inner: &Inner) -> OverlayPayload {
    let mut entries: Vec<OverlayEntry> = inner
        .attachments
        .values()
        .map(|a| {
            let title = inner
                .db
                .get_game(a.game_id)
                .ok()
                .flatten()
                .map(|g| g.title)
                .unwrap_or_else(|| format!("Game #{}", a.game_id));
            OverlayEntry {
                game_id: a.game_id,
                game_title: title,
                kind: a.kind,
                mode_label: a.mode_label().to_string(),
                pid: a.pid,
                options: a
                    .options
                    .iter()
                    .map(|o| ActiveOptionView {
                        ordinal: o.ordinal,
                        id: o.id.clone(),
                        label: o.label.clone(),
                        hotkey: o.hotkey.clone(),
                        kind: o.kind,
                        active: o.active,
                        value: o.value,
                    })
                    .collect(),
                notes: a.notes.clone(),
            }
        })
        .collect();
    entries.sort_by_key(|e| e.game_id);
    OverlayPayload {
        visible: inner.overlay_visible,
        collapsed: inner.overlay_collapsed,
        entries,
    }
}

pub fn emit_attach_state(app: &AppHandle, game_id: GameId, state: AttachState, reason: Option<String>) {
    let _ = app.emit(
        "attach-state",
        AttachStateEvent {
            game_id,
            state,
            state_label: state.label().to_string(),
            blocked_reason: reason,
        },
    );
}

pub fn emit_overlay(app: &AppHandle) {
    let payload = {
        let state = app.state::<AppState>();
        let g = state.lock();
        overlay_payload_of(&g)
    };
    let _ = app.emit("overlay-payload", payload);
}

/// Recompute and emit the state chip for one game from live processes.
pub fn emit_state_now(app: &AppHandle, game_id: GameId) {
    let processes = process::list_processes();
    let (st, reason) = {
        let state = app.state::<AppState>();
        let g = state.lock();
        (
            repo::state_for_game(&g, game_id, &processes),
            g.blocked.get(&game_id).cloned(),
        )
    };
    emit_attach_state(app, game_id, st, reason);
}

// --- attach ---------------------------------------------------------------

fn active_from_def(def: &OptionDef) -> ActiveOption {
    ActiveOption {
        ordinal: def.ordinal,
        id: def.ordinal.to_string(),
        label: def.label.clone(),
        hotkey: def.hotkey.clone(),
        kind: def.kind,
        active: false,
        value: 0.0,
        native: None,
        addr: None,
        original: None,
    }
}

async fn prepare_attachment(
    state: &AppState,
    game_id: GameId,
    pid: u32,
    build: &TrainerBuild,
    mut notes: Vec<String>,
) -> Result<Attachment, String> {
    match build.kind {
        BuildKind::Standalone | BuildKind::AutoUpdating | BuildKind::Local => {
            let trainer_path = repo::ensure_build_local(state, build).await?;
            let ext = trainer_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "toml" {
                return Err(format!(
                    "{} is a native TOML trainer classified as {} — import it as a native trainer instead.",
                    trainer_path.display(),
                    build.kind.label()
                ));
            }
            if ext == "ct" {
                return Err(format!(
                    "{} is a Cheat Engine table classified as {} — import it as a .CT trainer instead.",
                    trainer_path.display(),
                    build.kind.label()
                ));
            }
            let trainer_pid = exec::spawn_hidden(&trainer_path, &[])
                .map_err(|e| format!("cannot start trainer: {e}"))?;
            // The trainer creates its window asynchronously; give its message
            // loop a beat before the first hotkey pulse can find it.
            tokio::time::sleep(Duration::from_millis(700)).await;
            let options: Vec<ActiveOption> = build.options.iter().map(active_from_def).collect();
            if options.is_empty() {
                notes.push(
                    "This trainer has no per-option list — it reacts to its own hotkeys directly while attached."
                        .into(),
                );
            }
            Ok(Attachment {
                game_id,
                build_id: build.id,
                kind: build.kind,
                pid,
                trainer_pid: Some(trainer_pid),
                trainer_path: Some(trainer_path),
                process: None,
                native_exe: None,
                options,
                notes,
                attached_at: Instant::now(),
            })
        }
        BuildKind::Native => {
            let toml_path = repo::ensure_build_local(state, build).await?;
            let text = std::fs::read_to_string(&toml_path)
                .map_err(|e| format!("cannot read {}: {e}", toml_path.display()))?;
            let native = local_provider::parse(&text).map_err(|e| e.to_string())?;
            let options: Vec<ActiveOption> = native
                .option
                .iter()
                .enumerate()
                .map(|(i, o)| ActiveOption {
                    ordinal: (i + 1) as u32,
                    id: o.id.clone(),
                    label: o.label.clone(),
                    hotkey: o.hotkey.clone(),
                    kind: native_option_kind(&o.kind),
                    active: false,
                    value: o.off,
                    native: Some(o.clone()),
                    addr: None,
                    original: None,
                })
                .collect();
            let proc = Process::open(pid)
                .map_err(|e| format!("cannot open game process (PID {pid}): {e}"))?;
            notes.push(format!(
                "Native engine attached to PID {pid} — AOB patterns resolve against `{}` and original bytes are restored on detach.",
                native.game_exe
            ));
            Ok(Attachment {
                game_id,
                build_id: build.id,
                kind: BuildKind::Native,
                pid,
                trainer_pid: None,
                trainer_path: Some(toml_path),
                process: Some(proc),
                native_exe: Some(native.game_exe.clone()),
                options,
                notes,
                attached_at: Instant::now(),
            })
        }
        BuildKind::CheatTable => {
            let ct_path = repo::ensure_build_local(state, build).await?;
            let explicit = {
                let g = state.lock();
                g.setting(KEY_CHEAT_ENGINE_PATH).unwrap_or("").to_string()
            };
            let ce = detect_cheat_engine(&explicit).ok_or_else(|| {
                "Cheat Engine was not found — install Cheat Engine 7.x or set its path in Settings → Execution."
                    .to_string()
            })?;
            let child = std::process::Command::new(&ce)
                .arg(&ct_path)
                .spawn()
                .map_err(|e| format!("cannot start Cheat Engine ({}): {e}", ce.display()))?;
            notes.push(format!(
                "Opened {} in Cheat Engine — select the game process (PID {pid}) in CE's process list to activate the table. CE is closed when UNIMOD detaches or the game exits.",
                ct_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("the table")
            ));
            let options: Vec<ActiveOption> = build.options.iter().map(active_from_def).collect();
            Ok(Attachment {
                game_id,
                build_id: build.id,
                kind: BuildKind::CheatTable,
                pid,
                trainer_pid: Some(child.id()),
                trainer_path: Some(ce),
                process: None,
                native_exe: None,
                options,
                notes,
                attached_at: Instant::now(),
            })
        }
    }
}

pub async fn attach_game_inner(app: &AppHandle, game_id: GameId) -> Result<InteractionView, String> {
    let state = app.state::<AppState>();
    {
        let g = state.lock();
        if let Some(a) = g.attachments.get(&game_id) {
            return Ok(interaction_view(&g, a));
        }
        if g.attaching.contains(&game_id) {
            return Err("An attach is already in progress for this game.".into());
        }
    }

    let mut builds = {
        let g = state.lock();
        g.db.builds_for_game(game_id).map_err(|e| e.to_string())?
    };
    if builds.is_empty() {
        // Index-only FLiNG rows get their detail page parsed on first attach.
        let _ = repo::hydrate_game_inner(&state, game_id).await;
        builds = {
            let g = state.lock();
            g.db.builds_for_game(game_id).map_err(|e| e.to_string())?
        };
    }

    let binding = {
        let g = state.lock();
        g.db.binding_for(game_id).map_err(|e| e.to_string())?
    }
    .ok_or_else(|| {
        "No executable is bound to this game yet — bind the game's .exe first.".to_string()
    })?;

    let ranked = repo::rank_for(&builds, Some(&binding));
    let selected_id = {
        let g = state.lock();
        binding
            .selected_build_id
            .or_else(|| g.selections.get(&game_id).copied())
    };
    let mut build = match selected_id {
        Some(id) => builds
            .iter()
            .find(|b| b.id == id)
            .cloned()
            .ok_or_else(|| "The selected build is no longer in the catalog — pick another build.".to_string())?,
        None => ranked
            .first()
            .map(|r| r.build.clone())
            .ok_or_else(|| {
                "No trainer builds are indexed for this game yet — UNIMOD is looking up FLiNG automatically.".to_string()
                    .to_string()
            })?,
    };

    // GCM index rows are metadata only — their binaries live behind a private
    // API. Transparently resolve a downloadable FLiNG build for this title so
    // one-click attaching works without any manual import.
    let title = {
        let g = state.lock();
        g.db
            .get_game(game_id)
            .ok()
            .flatten()
            .map(|game| game.title)
            .unwrap_or_default()
    };
    if build.source_id == "gcm" {
        if let Some(fling_game) = repo::find_fling_trainer_for(app, &state, &title).await {
            let replacement = {
                let g = state.lock();
                let bs = g.db.builds_for_game(fling_game).unwrap_or_default();
                repo::rank_for(&bs, Some(&binding)).first().map(|r| r.build.clone())
            };
            if let Some(b) = replacement {
                build = b;
            }
        }
        if build.source_id == "gcm" {
            return Err(
                "No publicly downloadable trainer is available for this game — FLiNG has no matching page and GCM's binaries need its own app.".into(),
            );
        }
    }

    let processes = process::list_processes();
    let pid = repo::find_running_pid(&processes, &binding.exe_path).ok_or_else(|| {
        format!(
            "{} is not running — launch the game first.",
            repo::exe_display_name(&binding.exe_path)
        )
    })?;

    let mut notes: Vec<String> = Vec::new();
    if let Some(r) = ranked.iter().find(|r| r.build.id == build.id) {
        if r.score == 0 {
            notes.push(format!(
                "This build is unverified against the bound executable ({}).",
                repo::exe_display_name(&binding.exe_path)
            ));
        }
    }

    // Guardrail (REA §8): blocking-by-default for modes 2/3; advisory for mode 1.
    if let Some(ac) = security::active_anticheat(&processes) {
        if matches!(build.kind, BuildKind::Native | BuildKind::CheatTable) {
            let reason = format!(
                "{} is active — native memory trainers are blocked while an anti-cheat is running. {}",
                ac.name, ac.offline_note
            );
            {
                let mut g = state.lock();
                g.blocked.insert(game_id, reason.clone());
            }
            emit_attach_state(app, game_id, AttachState::Blocked, Some(reason.clone()));
            return Err(reason);
        }
        notes.push(format!("{} is active. {}", ac.name, ac.offline_note));
    }

    {
        let mut g = state.lock();
        g.attaching.insert(game_id);
        g.blocked.remove(&game_id);
    }

    let prepared = match prepare_attachment(&state, game_id, pid, &build, notes).await {
        Ok(a) => a,
        Err(e) => {
            {
                let mut g = state.lock();
                g.attaching.remove(&game_id);
            }
            emit_state_now(app, game_id);
            return Err(e);
        }
    };

    let view = {
        let mut g = state.lock();
        g.attaching.remove(&game_id);
        g.blocked.remove(&game_id);
        g.attachments.insert(game_id, prepared);
        g.selections.insert(game_id, build.id);
        let now = repo::now_unix();
        let key = format!("last_played:{game_id}");
        g.settings.insert(key.clone(), now.to_string());
        let _ = repo::persist_setting(&g.db, &key, &now.to_string());
        match g.attachments.get(&game_id) {
            Some(a) => interaction_view(&g, a),
            None => return Err("attachment vanished during attach".into()),
        }
    };

    emit_attach_state(app, game_id, AttachState::Attached, None);
    emit_overlay(app);
    Ok(view)
}

// --- detach ---------------------------------------------------------------

fn cleanup_attachment(a: &Attachment) {
    if a.kind == BuildKind::Native {
        if let Some(proc) = a.process.as_ref() {
            for opt in &a.options {
                if let (Some(addr), Some(orig)) = (opt.addr, opt.original.as_ref()) {
                    if !orig.is_empty() {
                        let _ = proc.write(addr, orig);
                    }
                }
            }
        }
    } else if let Some(tpid) = a.trainer_pid {
        // Only ever terminates the trainer / Cheat Engine process we spawned —
        // never the game process.
        let _ = process::terminate(tpid);
    }
}

pub fn detach_game_inner(app: &AppHandle, game_id: GameId) -> Result<(), String> {
    let state = app.state::<AppState>();
    let removed = { state.lock().attachments.remove(&game_id) };
    if let Some(a) = removed {
        cleanup_attachment(&a);
    }
    emit_state_now(app, game_id);
    emit_overlay(app);
    Ok(())
}

pub fn detach_all(app: &AppHandle) -> usize {
    let ids: Vec<GameId> = {
        let state = app.state::<AppState>();
        let g = state.lock();
        g.attachments.keys().copied().collect()
    };
    let count = ids.len();
    for id in ids {
        let _ = detach_game_inner(app, id);
    }
    count
}

fn set_blocked(app: &AppHandle, game_id: GameId, reason: Option<String>) {
    let state = app.state::<AppState>();
    {
        let mut g = state.lock();
        match &reason {
            Some(r) => {
                g.blocked.insert(game_id, r.clone());
            }
            None => {
                g.blocked.remove(&game_id);
            }
        }
    }
    if reason.is_some() {
        emit_attach_state(app, game_id, AttachState::Blocked, reason);
    } else {
        emit_state_now(app, game_id);
    }
}

// --- option driving -------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub enum Drive {
    Toggle,
    SetValue(f64),
}

fn resolve_native_addr(
    proc: &Process,
    exe: &str,
    native: &NativeOption,
    label: &str,
) -> Result<usize, String> {
    let module = proc
        .module_by_name(exe)
        .ok_or_else(|| format!("module `{exe}` is not loaded in the game process — is the trainer for this build?"))?;
    let hit = proc
        .scan_aob(&module, &native.aob)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| {
            format!("AOB pattern for `{label}` was not found in `{exe}` — the game build may not match this trainer.")
        })?;
    let addr = hit
        .checked_add_signed(native.offset as isize)
        .filter(|a| *a != 0)
        .ok_or_else(|| format!("offset {} for `{label}` resolves outside the address space", native.offset))?;
    Ok(addr)
}

fn commit_option<F: FnOnce(&mut ActiveOption)>(
    app: &AppHandle,
    game_id: GameId,
    option_id: &str,
    apply: F,
) -> Result<InteractionView, String> {
    let state = app.state::<AppState>();
    let view = {
        let mut g = state.lock();
        {
            let a = g
                .attachments
                .get_mut(&game_id)
                .ok_or_else(|| "This game detached while the option was being driven.".to_string())?;
            let opt = a
                .options
                .iter_mut()
                .find(|o| o.id == option_id)
                .ok_or_else(|| format!("Unknown option `{option_id}`."))?;
            apply(opt);
        }
        let a = g
            .attachments
            .get(&game_id)
            .ok_or_else(|| "This game detached while the option was being driven.".to_string())?;
        interaction_view(&g, a)
    };
    let _ = app.emit("option-state", &view);
    emit_overlay(app);
    Ok(view)
}

pub fn drive_option(
    app: &AppHandle,
    game_id: GameId,
    option_id: &str,
    drive: Drive,
) -> Result<InteractionView, String> {
    let state = app.state::<AppState>();
    let (kind, pid, trainer_pid, native_exe, opt) = {
        let g = state.lock();
        let a = g
            .attachments
            .get(&game_id)
            .ok_or_else(|| "This game is not attached.".to_string())?;
        let opt = a
            .options
            .iter()
            .find(|o| o.id == option_id)
            .cloned()
            .ok_or_else(|| format!("Unknown option `{option_id}`."))?;
        (a.kind, a.pid, a.trainer_pid, a.native_exe.clone(), opt)
    };

    match kind {
        BuildKind::Standalone | BuildKind::AutoUpdating | BuildKind::Local => {
            if matches!(drive, Drive::SetValue(_)) {
                return Err(format!(
                    "`{}` is a hotkey option — toggle it instead of setting a value.",
                    opt.label
                ));
            }
            let raw = opt
                .hotkey
                .clone()
                .ok_or_else(|| format!("`{}` has no hotkey in the trainer's option list.", opt.label))?;
            let hk = hotkeys::parse_hotkey(&raw)
                .ok_or_else(|| format!("`{raw}` is not a chord UNIMOD can synthesize."))?;
            let tpid = trainer_pid
                .ok_or_else(|| "Trainer process is not tracked for this attachment.".to_string())?;
            pulse_and_send(tpid, hk)?;
            commit_option(app, game_id, option_id, |o| {
                o.active = !o.active;
                o.value = if o.active { 1.0 } else { 0.0 };
            })
        }
        BuildKind::Native => {
            let native = opt
                .native
                .clone()
                .ok_or_else(|| format!("`{}` has no native program attached.", opt.label))?;
            let (target_active, target_value) = match drive {
                Drive::Toggle => {
                    let next = !opt.active;
                    (next, if next { native.on } else { native.off })
                }
                Drive::SetValue(v) => (true, v),
            };
            let exe = native_exe.ok_or_else(|| "Native trainer has no game_exe.".to_string())?;
            let proc = Process::open(pid)
                .map_err(|e| format!("cannot open game process (PID {pid}): {e}"))?;
            let addr = match opt.addr {
                Some(a) => a,
                None => resolve_native_addr(&proc, &exe, &native, &opt.label)?,
            };
            let width = native_width(&native.value_type);
            let original = match &opt.original {
                Some(o) => o.clone(),
                None => proc.read_partial(addr, width).map_err(|e| {
                    format!("cannot snapshot the original value for `{}`: {e}", opt.label)
                })?,
            };
            proc.write_number(addr, &native.value_type, target_value)
                .map_err(|e| format!("write failed for `{}`: {e}", opt.label))?;
            commit_option(app, game_id, option_id, move |o| {
                o.addr = Some(addr);
                o.original = Some(original);
                o.active = target_active;
                o.value = target_value;
            })
        }
        BuildKind::CheatTable => Err(
            "Cheat-table entries are driven inside Cheat Engine — UNIMOD only launches and cleans up the table."
                .into(),
        ),
    }
}

pub fn apply_payload(app: &AppHandle, game_id: GameId, payload: &str) -> Result<InteractionView, String> {
    let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(payload)
        .map_err(|e| format!("preset payload is not a JSON object: {e}"))?;
    let opts: Vec<(String, OptionKind, bool, f64)> = {
        let state = app.state::<AppState>();
        let g = state.lock();
        let a = g
            .attachments
            .get(&game_id)
            .ok_or_else(|| "This game is not attached.".to_string())?;
        a.options
            .iter()
            .map(|o| (o.id.clone(), o.kind, o.active, o.value))
            .collect()
    };
    for (id, kind, active, value) in opts {
        let Some(raw) = map.get(&id) else { continue };
        let num = raw
            .as_f64()
            .or_else(|| raw.as_bool().map(|b| if b { 1.0 } else { 0.0 }));
        let Some(num) = num else { continue };
        match kind {
            OptionKind::Toggle | OptionKind::Submenu => {
                let want = num >= 0.5;
                if want != active {
                    drive_option(app, game_id, &id, Drive::Toggle)?;
                }
            }
            OptionKind::Slider | OptionKind::Number => {
                if (num - value).abs() > f64::EPSILON || !active {
                    drive_option(app, game_id, &id, Drive::SetValue(num))?;
                }
            }
        }
    }
    let state = app.state::<AppState>();
    let g = state.lock();
    let a = g
        .attachments
        .get(&game_id)
        .ok_or_else(|| "This game is not attached.".to_string())?;
    Ok(interaction_view(&g, a))
}

// --- mode 1 hotkey synthesis ---------------------------------------------

#[cfg(windows)]
fn find_trainer_window(pid: u32) -> Option<isize> {
    use core::ffi::c_void;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };

    struct Ctx {
        pid: u32,
        best: isize,
        best_score: u8,
    }

    unsafe extern "system" fn visit(hwnd: *mut c_void, lparam: isize) -> i32 {
        let ctx = &mut *(lparam as *mut Ctx);
        let mut wpid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut wpid);
        if wpid != ctx.pid {
            return 1;
        }
        let visible = IsWindowVisible(hwnd) != 0;
        let mut title = [0u16; 64];
        let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        let score: u8 = if visible {
            3
        } else if n > 0 {
            2
        } else {
            1
        };
        if score > ctx.best_score {
            ctx.best_score = score;
            ctx.best = hwnd as isize;
        }
        1
    }

    let mut ctx = Ctx {
        pid,
        best: 0,
        best_score: 0,
    };
    unsafe {
        EnumWindows(Some(visit), &mut ctx as *mut Ctx as isize);
    }
    if ctx.best != 0 {
        Some(ctx.best)
    } else {
        None
    }
}

#[cfg(windows)]
fn pulse_and_send(trainer_pid: u32, hk: hotkeys::Hotkey) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindowVisible, SetForegroundWindow, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE,
    };

    let Some(raw) = find_trainer_window(trainer_pid) else {
        // Some trainers use RegisterHotKey on a message-only window or have not
        // created their window yet — the chord still lands if the process lives.
        let alive = process::list_processes().iter().any(|p| p.pid == trainer_pid);
        if !alive {
            return Err("The trainer process exited — detach and attach again.".into());
        }
        return hotkeys::send_hotkey(hk).map_err(|e| e.to_string());
    };
    let hwnd = raw as *mut core::ffi::c_void;
    let was_visible = unsafe { IsWindowVisible(hwnd) != 0 };
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetForegroundWindow(hwnd);
    }
    std::thread::sleep(Duration::from_millis(45));
    let res = hotkeys::send_hotkey(hk).map_err(|e| e.to_string());
    std::thread::sleep(Duration::from_millis(45));
    if !was_visible {
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
    res
}

#[cfg(not(windows))]
fn pulse_and_send(_trainer_pid: u32, _hk: hotkeys::Hotkey) -> Result<(), String> {
    Err("hotkey synthesis is Windows-only".into())
}

// --- overlay window -------------------------------------------------------

#[cfg(windows)]
fn overlay_raw_show(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_SHOWNOACTIVATE,
    };
    let h = hwnd as *mut core::ffi::c_void;
    unsafe {
        ShowWindow(h, SW_SHOWNOACTIVATE);
        SetWindowPos(
            h,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

#[cfg(windows)]
fn overlay_raw_hide(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    unsafe {
        ShowWindow(hwnd as *mut core::ffi::c_void, SW_HIDE);
    }
}

fn overlay_hwnd(app: &AppHandle) -> Option<isize> {
    let win = app.get_webview_window("overlay")?;
    let h = win.hwnd().ok()?;
    Some(h.0 as isize)
}

fn position_overlay(app: &AppHandle) {
    let Some(win) = app.get_webview_window("overlay") else {
        return;
    };
    let Ok(Some(monitor)) = win.primary_monitor() else {
        return;
    };
    let scale = monitor.scale_factor();
    if scale <= 0.0 {
        return;
    }
    let width = monitor.size().width as f64 / scale;
    let height = monitor.size().height as f64 / scale;
    let x = (width - 340.0 - 20.0).max(0.0);
    let y = 48.0_f64.min((height - 560.0 - 20.0).max(0.0));
    let _ = win.set_position(tauri::Position::Logical(tauri::LogicalPosition::new(x, y)));
}

pub fn show_overlay(app: &AppHandle) -> Result<(), String> {
    let win = app
        .get_webview_window("overlay")
        .ok_or_else(|| "Overlay window is not configured.".to_string())?;
    {
        let state = app.state::<AppState>();
        let mut g = state.lock();
        g.overlay_visible = true;
    }
    position_overlay(app);
    #[cfg(windows)]
    {
        if let Some(raw) = overlay_hwnd(app) {
            overlay_raw_show(raw);
        } else {
            let _ = win.show();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = win.show();
    }
    emit_overlay(app);
    Ok(())
}

pub fn hide_overlay(app: &AppHandle) -> Result<(), String> {
    {
        let state = app.state::<AppState>();
        let mut g = state.lock();
        g.overlay_visible = false;
    }
    #[cfg(windows)]
    {
        if let Some(raw) = overlay_hwnd(app) {
            overlay_raw_hide(raw);
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(win) = app.get_webview_window("overlay") {
            let _ = win.hide();
        }
    }
    emit_overlay(app);
    Ok(())
}

pub fn toggle_overlay(app: &AppHandle) -> Result<bool, String> {
    let visible = {
        let state = app.state::<AppState>();
        let v = state.lock().overlay_visible;
        v
    };
    if visible {
        hide_overlay(app)?;
        Ok(false)
    } else {
        show_overlay(app)?;
        Ok(true)
    }
}

pub fn panic_detach_all(app: &AppHandle) -> usize {
    let n = detach_all(app);
    let _ = hide_overlay(app);
    n
}

// --- background watcher ---------------------------------------------------

/// Adaptive process watcher + freeze tick (REA §10): process snapshot on a
/// 2 s → 30 s backoff while idle, 250 ms freeze tick only while a native
/// attachment is live.
pub fn spawn_watcher(app: AppHandle) {
    let spawn = std::thread::Builder::new()
        .name("unimod-watcher".into())
        .spawn(move || {
            let mut backoff = process::Backoff::new(2000, 30_000);
            let mut next_poll = Instant::now();
            let mut next_freeze = Instant::now();
            loop {
                let has_native = {
                    let state = app.state::<AppState>();
                    let g = state.lock();
                    g.attachments.values().any(|a| a.kind == BuildKind::Native)
                };
                let now = Instant::now();
                let until_poll = next_poll.saturating_duration_since(now);
                let wait_ms = if has_native {
                    250u64
                } else {
                    // Wake at most once a second while idle so polling stays on schedule.
                    (until_poll.as_millis() as u64).clamp(250, 1000)
                };
                std::thread::sleep(Duration::from_millis(wait_ms));

                let now = Instant::now();
                if has_native && now >= next_freeze {
                    freeze_tick(&app);
                    next_freeze = now + Duration::from_millis(250);
                }
                if now >= next_poll {
                    let hit = poll_tick(&app);
                    let interval = if hit {
                        backoff.on_hit()
                    } else {
                        backoff.on_miss()
                    };
                    next_poll = Instant::now() + Duration::from_millis(interval);
                }
            }
        });
    if let Err(e) = spawn {
        eprintln!("unimod: watcher thread failed to start: {e}");
    }
}

fn freeze_tick(app: &AppHandle) {
    let state = app.state::<AppState>();
    let g = state.lock();
    for a in g.attachments.values() {
        if a.kind != BuildKind::Native {
            continue;
        }
        let Some(proc) = a.process.as_ref() else { continue };
        for opt in &a.options {
            if !opt.active {
                continue;
            }
            let (Some(addr), Some(native)) = (opt.addr, opt.native.as_ref()) else {
                continue;
            };
            let _ = proc.write_number(addr, &native.value_type, opt.value);
        }
    }
}

fn poll_tick(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let processes = process::list_processes();
    let ac = security::active_anticheat(&processes);

    // 1) Anti-cheat started mid-session → force-detach native/CT attachments.
    if let Some(ac) = ac {
        let offending: Vec<GameId> = {
            let g = state.lock();
            g.attachments
                .iter()
                .filter(|(_, a)| matches!(a.kind, BuildKind::Native | BuildKind::CheatTable))
                .map(|(id, _)| *id)
                .collect()
        };
        for gid in offending {
            let _ = detach_game_inner(app, gid);
            set_blocked(
                app,
                gid,
                Some(format!(
                    "{} started — the memory trainer was detached. {}",
                    ac.name, ac.offline_note
                )),
            );
        }
    }

    // 2) Cleanup attachments whose game process exited.
    let live: std::collections::HashSet<u32> = processes.iter().map(|p| p.pid).collect();
    let dead: Vec<GameId> = {
        let g = state.lock();
        g.attachments
            .iter()
            .filter(|(_, a)| !live.contains(&a.pid))
            .map(|(id, _)| *id)
            .collect()
    };
    for gid in dead {
        let _ = detach_game_inner(app, gid);
    }

    // 3) Auto-attach for running, bound games.
    let (global_auto, bindings) = {
        let g = state.lock();
        (
            g.bool_setting(KEY_AUTO_ATTACH_DEFAULT, true),
            g.db.all_bindings().unwrap_or_default(),
        )
    };
    let mut any_running = false;
    for b in &bindings {
        if repo::find_running_pid(&processes, &b.exe_path).is_none() {
            continue;
        }
        any_running = true;
        let eligible = {
            let g = state.lock();
            !g.attachments.contains_key(&b.game_id)
                && !g.blocked.contains_key(&b.game_id)
                && !g.attaching.contains(&b.game_id)
        };
        if !global_auto || !b.auto_attach || !eligible {
            continue;
        }
        let has_build = {
            let g = state.lock();
            g.db.builds_for_game(b.game_id)
                .map(|v| !v.is_empty())
                .unwrap_or(false)
        };
        if !has_build {
            continue;
        }
        let app2 = app.clone();
        let gid = b.game_id;
        if let Err(e) = tauri::async_runtime::block_on(attach_game_inner(&app2, gid)) {
            // A failed download is NOT an anti-cheat block — never write it
            // into `blocked` (that slot is reserved for guardrail refusals and
            // drives the red "Attach blocked" banner). Non-guardrail failures
            // get a short cooldown so the watcher does not retry a dead URL
            // every tick, and the state chip falls back to its live state.
            let is_guardrail = e.contains("anti-cheat") || e.contains("blocked while");
            if is_guardrail {
                let already = { state.lock().blocked.get(&gid).cloned() };
                if already.as_deref() != Some(e.as_str()) {
                    set_blocked(app, gid, Some(e));
                }
            } else {
                let key = format!("attach_fail:{gid}");
                {
                    let mut g = state.lock();
                    g.blocked.remove(&gid);
                    let _ = repo::persist_setting(&g.db, &key, &repo::now_unix().to_string());
                    g.settings.insert(key, repo::now_unix().to_string());
                }
                emit_state_now(app, gid);
                let _ = app.emit(
                    "attach-error",
                    serde_json::json!({ "game_id": gid, "reason": e }),
                );
            }
        }
    }
    any_running
}
