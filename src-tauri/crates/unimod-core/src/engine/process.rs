//! Process enumeration and the adaptive watcher (REA §10).
//!
//! Polling with `CreateToolhelp32Snapshot` is ~1 ms and uses no WMI service; an
//! adaptive interval (2 s → 30 s while nothing is bound or running) is what keeps
//! idle CPU under the 0.2 % budget.

use crate::error::{CoreError, Result};
use crate::models::ProcessInfo;

/// Exponential idle backoff shared by the watcher and tested without any OS call.
#[derive(Debug, Clone)]
pub struct Backoff {
    base_ms: u64,
    max_ms: u64,
    current_ms: u64,
}

impl Backoff {
    pub fn new(base_ms: u64, max_ms: u64) -> Self {
        Backoff {
            base_ms: base_ms.max(100),
            max_ms: max_ms.max(base_ms),
            current_ms: base_ms.max(100),
        }
    }

    pub fn current_ms(&self) -> u64 {
        self.current_ms
    }

    /// A game was found / launched: reset to the hot interval.
    pub fn on_hit(&mut self) -> u64 {
        self.current_ms = self.base_ms;
        self.current_ms
    }

    /// Nothing running: double, clamped to the ceiling.
    pub fn on_miss(&mut self) -> u64 {
        self.current_ms = self.current_ms.saturating_mul(2).min(self.max_ms);
        self.current_ms
    }
}

#[cfg(windows)]
pub fn list_processes() -> Vec<ProcessInfo> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                out.push(ProcessInfo {
                    pid: entry.th32ProcessID,
                    name: String::from_utf16_lossy(&entry.szExeFile[..len]),
                });
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
pub fn list_processes() -> Vec<ProcessInfo> {
    Vec::new()
}

fn same_name(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let l = s.trim().to_ascii_lowercase();
        let l = l.strip_suffix(".exe").unwrap_or(&l).to_string();
        l
    };
    norm(a) == norm(b)
}

/// Find a running process by image name (with or without `.exe`).
pub fn find_process(name: &str) -> Option<u32> {
    list_processes()
        .into_iter()
        .find(|p| same_name(&p.name, name))
        .map(|p| p.pid)
}

pub fn is_running(name: &str) -> bool {
    find_process(name).is_some()
}

#[cfg(windows)]
pub fn terminate(pid: u32) -> Result<()> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if handle.is_null() {
            return Err(CoreError::AccessDenied(format!("terminate pid {pid}")));
        }
        let ok = TerminateProcess(handle, 0);
        CloseHandle(handle);
        if ok == 0 {
            return Err(CoreError::AccessDenied(format!("terminate pid {pid}")));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn terminate(_pid: u32) -> Result<()> {
    Err(CoreError::Invalid("terminate is Windows-only".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_to_ceiling_and_resets_on_hit() {
        let mut b = Backoff::new(2000, 30000);
        assert_eq!(b.current_ms(), 2000);
        assert_eq!(b.on_miss(), 4000);
        assert_eq!(b.on_miss(), 8000);
        assert_eq!(b.on_miss(), 16000);
        assert_eq!(b.on_miss(), 30000);
        assert_eq!(b.on_miss(), 30000, "clamped at ceiling");
        assert_eq!(b.on_hit(), 2000, "a hit returns to the hot interval");
    }

    #[test]
    fn process_name_matching_ignores_case_and_extension() {
        assert!(same_name("eldenring.exe", "ELDENRING"));
        assert!(same_name("Game.EXE", "game.exe"));
        assert!(!same_name("game.exe", "game2.exe"));
    }

    #[test]
    fn process_enumeration_never_panics_and_includes_self() {
        let procs = list_processes();
        if cfg!(windows) {
            assert!(!procs.is_empty());
            assert!(procs.iter().any(|p| p.pid == std::process::id()));
        }
    }
}
