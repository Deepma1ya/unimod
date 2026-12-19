//! Native memory engine (execution mode 2, REA §7): open a game process, read
//! and write values, follow pointer chains and scan for AOB patterns.
//!
//! All addresses are absolute virtual addresses in the target. Every failure is
//! a typed [`CoreError`] — a protected page on an anti-cheat process surfaces as
//! `AccessDenied`, never a panic.

use crate::error::{CoreError, Result};
use std::ffi::c_void;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, MODULEENTRY32W, TH32CS_SNAPMODULE,
    TH32CS_SNAPMODULE32,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};

/// One mapped image (EXE or DLL) inside the target process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// Base file name, e.g. `eldenring.exe`.
    pub name: String,
    pub path: String,
    pub base: usize,
    pub size: usize,
}

/// An open process handle. The handle is owned; dropping closes it.
pub struct Process {
    pid: u32,
    handle: HANDLE,
}

// A Windows process HANDLE is process-wide and safe to use from any thread.
unsafe impl Send for Process {}
unsafe impl Sync for Process {}

fn wide_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

impl Process {
    fn open_with(pid: u32, access: u32) -> Result<Self> {
        // SAFETY: plain Win32 call with a scalar PID and a valid access mask.
        unsafe {
            let handle = OpenProcess(access, 0, pid);
            if handle.is_null() {
                return Err(CoreError::AccessDenied(format!("open process pid {pid}")));
            }
            Ok(Process { pid, handle })
        }
    }

    /// Open for read + write (the normal attach for a single-player trainer).
    pub fn open(pid: u32) -> Result<Self> {
        Self::open_with(
            pid,
            PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_VM_OPERATION | PROCESS_QUERY_INFORMATION,
        )
    }

    /// Open read-only — used by the inspector and by read-only option kinds.
    pub fn open_read(pid: u32) -> Result<Self> {
        Self::open_with(pid, PROCESS_VM_READ | PROCESS_QUERY_INFORMATION)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Enumerate loaded modules in load order. Empty when the snapshot fails.
    pub fn modules(&self) -> Vec<Module> {
        let mut out = Vec::new();
        // SAFETY: snapshot handle is closed below; MODULEENTRY32W is a POD
        // struct whose dwSize we initialise before the first call.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, self.pid);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return out;
            }
            let mut entry: MODULEENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
            if Module32FirstW(snap, &mut entry) != 0 {
                loop {
                    out.push(Module {
                        name: wide_to_string(&entry.szModule),
                        path: wide_to_string(&entry.szExePath),
                        base: entry.modBaseAddr as usize,
                        size: entry.modBaseSize as usize,
                    });
                    if Module32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        out
    }

    /// Find a module by base name, with or without the `.dll` extension.
    pub fn module_by_name(&self, name: &str) -> Option<Module> {
        let want = name.trim().to_ascii_lowercase();
        let want_stem = want.strip_suffix(".exe").or_else(|| want.strip_suffix(".dll")).unwrap_or(&want);
        self.modules().into_iter().find(|m| {
            let lower = m.name.to_ascii_lowercase();
            let stem = lower
                .strip_suffix(".exe")
                .or_else(|| lower.strip_suffix(".dll"))
                .unwrap_or(&lower);
            lower == want || stem == want_stem
        })
    }

    /// Read exactly `len` bytes at `addr`.
    pub fn read(&self, addr: usize, len: usize) -> Result<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        let mut buf = vec![0u8; len];
        let mut got = 0usize;
        // SAFETY: `buf` is valid for `len` bytes and lives for the call.
        let ok = unsafe {
            ReadProcessMemory(
                self.handle,
                addr as *const c_void,
                buf.as_mut_ptr() as *mut c_void,
                len,
                &mut got,
            )
        };
        if ok == 0 || got != len {
            return Err(CoreError::AccessDenied(format!(
                "read {len} bytes at 0x{addr:X} (got {got})"
            )));
        }
        Ok(buf)
    }

    /// Read up to `len` bytes; returns how many were readable. Never errors
    /// unless the call fails outright, which makes it right for scanning.
    pub fn read_partial(&self, addr: usize, len: usize) -> Result<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        let mut buf = vec![0u8; len];
        let mut got = 0usize;
        // SAFETY: same contract as `read`.
        let ok = unsafe {
            ReadProcessMemory(
                self.handle,
                addr as *const c_void,
                buf.as_mut_ptr() as *mut c_void,
                len,
                &mut got,
            )
        };
        if ok == 0 && got == 0 {
            return Err(CoreError::AccessDenied(format!(
                "read {len} bytes at 0x{addr:X}"
            )));
        }
        buf.truncate(got);
        Ok(buf)
    }

    /// REA §6 write rails: every page the write span touches must be committed
    /// and writable (`VirtualQueryEx`), the 4 KB page guard checks both sides of
    /// a crossing span, and `PAGE_GUARD` / `PAGE_NOACCESS` pages are refused.
    fn validate_write_region(&self, addr: usize, len: usize) -> Result<()> {
        use windows_sys::Win32::System::Memory::{
            VirtualQueryEx, MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_EXECUTE_READWRITE,
            PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_READWRITE, PAGE_WRITECOPY,
        };
        if len == 0 {
            return Ok(());
        }
        let end = addr
            .checked_add(len - 1)
            .ok_or_else(|| CoreError::Invalid("write span overflows the address space".into()))?;
        let mut cursor = addr & !0xFFF;
        // A legitimate value write touches at most a page boundary or two;
        // anything that needs more regions than this is not a native value write.
        for _ in 0..16 {
            let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            let got = unsafe {
                VirtualQueryEx(
                    self.handle,
                    cursor as *const c_void,
                    &mut mbi,
                    std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                )
            };
            if got == 0 {
                return Err(CoreError::AccessDenied(format!(
                    "cannot query memory protection at 0x{cursor:X}"
                )));
            }
            let base = mbi.BaseAddress as usize;
            if base != cursor {
                return Err(CoreError::AccessDenied(format!(
                    "region for 0x{cursor:X} starts at 0x{base:X} — refusing split write"
                )));
            }
            let protection = mbi.Protect & 0xFF;
            let writable = matches!(
                protection,
                PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
            );
            if mbi.State != MEM_COMMIT || !writable || (mbi.Protect & PAGE_GUARD) != 0 {
                return Err(CoreError::AccessDenied(format!(
                    "refusing write at 0x{cursor:X}: state=0x{:X} protect=0x{:X}",
                    mbi.State, mbi.Protect
                )));
            }
            let region_end = base.checked_add(mbi.RegionSize).unwrap_or(usize::MAX);
            if end < region_end {
                return Ok(());
            }
            cursor = region_end;
        }
        Err(CoreError::AccessDenied(
            "write span crosses too many memory regions".into(),
        ))
    }

    /// Write `bytes` at `addr` — every byte must land in a validated writable
    /// region or it errors.
    pub fn write(&self, addr: usize, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.validate_write_region(addr, bytes.len())?;
        let mut written = 0usize;
        // SAFETY: `bytes` is valid for its length and outlives the call.
        let ok = unsafe {
            WriteProcessMemory(
                self.handle,
                addr as *mut c_void,
                bytes.as_ptr() as *const c_void,
                bytes.len(),
                &mut written,
            )
        };
        if ok == 0 || written != bytes.len() {
            return Err(CoreError::AccessDenied(format!(
                "write {} bytes at 0x{addr:X} (wrote {written})",
                bytes.len()
            )));
        }
        Ok(())
    }

    pub fn read_u64(&self, addr: usize) -> Result<u64> {
        let b = self.read(addr, 8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(&b);
        Ok(u64::from_le_bytes(a))
    }

    /// Pointer chain: dereference at `base`, add `offsets[0]`, dereference
    /// again, add `offsets[1]`, … The result is the final address.
    pub fn resolve_chain(&self, base: usize, offsets: &[usize]) -> Result<usize> {
        let mut addr = base;
        for off in offsets {
            let ptr = self.read_u64(addr)? as usize;
            addr = ptr.wrapping_add(*off);
        }
        Ok(addr)
    }

    pub fn write_f32(&self, addr: usize, v: f32) -> Result<()> {
        self.write(addr, &v.to_le_bytes())
    }

    pub fn write_i32(&self, addr: usize, v: i32) -> Result<()> {
        self.write(addr, &v.to_le_bytes())
    }

    pub fn write_i64(&self, addr: usize, v: i64) -> Result<()> {
        self.write(addr, &v.to_le_bytes())
    }

    pub fn write_u8(&self, addr: usize, v: u8) -> Result<()> {
        self.write(addr, &[v])
    }

    /// Write a value described by a native-TOML `type` (`f32` | `i32` | `i64` | `u8`).
    pub fn write_number(&self, addr: usize, value_type: &str, v: f64) -> Result<()> {
        match value_type.to_ascii_lowercase().as_str() {
            "f32" => self.write_f32(addr, v as f32),
            "i32" => self.write_i32(addr, v as i32),
            "i64" => self.write_i64(addr, v as i64),
            "u8" => self.write_u8(addr, v as u8),
            other => Err(CoreError::Invalid(format!(
                "unknown value type `{other}` (expected f32, i32, i64 or u8)"
            ))),
        }
    }

    /// Scan a whole module for an AOB pattern, returning the first match.
    ///
    /// Reads in 1 MiB windows with `pattern.len() - 1` bytes of overlap so a
    /// match spanning a window boundary is still found. A window the target
    /// refuses to hand over is skipped, not fatal.
    pub fn scan_bytes(&self, module: &Module, pattern: &[Option<u8>]) -> Option<usize> {
        if pattern.is_empty() || module.size < pattern.len() {
            return None;
        }
        const CHUNK: usize = 1 << 20;
        let overlap = pattern.len() - 1;
        let mut off = 0usize;
        while off < module.size {
            let remaining = module.size - off;
            let want = CHUNK.min(remaining);
            let read_len = want.saturating_add(overlap).min(remaining);
            if let Ok(data) = self.read_partial(module.base + off, read_len) {
                if data.len() >= pattern.len() {
                    if let Some(pos) = scan_pattern(&data, pattern) {
                        return Some(module.base + off + pos);
                    }
                }
            }
            off += CHUNK;
        }
        None
    }

    /// `scan_bytes` for the string form: `48 8B 05 ?? ?? ?? ?? 48 85 C0`.
    pub fn scan_aob(&self, module: &Module, pattern: &str) -> Result<Option<usize>> {
        let parsed = parse_aob(pattern)?;
        Ok(self.scan_bytes(module, &parsed))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcess and is owned by this value.
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

/// Parse an AOB pattern. `??` and `?` are wildcards; every other token must be
/// exactly two hex digits.
pub fn parse_aob(pattern: &str) -> Result<Vec<Option<u8>>> {
    let tokens: Vec<&str> = pattern.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(CoreError::Invalid("empty AOB pattern".into()));
    }
    let mut out = Vec::with_capacity(tokens.len());
    for t in tokens {
        if t == "?" || t == "??" {
            out.push(None);
            continue;
        }
        if t.len() != 2 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(CoreError::Invalid(format!(
                "bad AOB token `{t}` in `{pattern}`"
            )));
        }
        let byte = u8::from_str_radix(t, 16)
            .map_err(|_| CoreError::Invalid(format!("bad AOB token `{t}` in `{pattern}`")))?;
        out.push(Some(byte));
    }
    Ok(out)
}

/// First offset where `pattern` matches `haystack`, honouring wildcards.
pub fn scan_pattern(haystack: &[u8], pattern: &[Option<u8>]) -> Option<usize> {
    if pattern.is_empty() || pattern.len() > haystack.len() {
        return None;
    }
    let last_start = haystack.len() - pattern.len();
    // Anchor on the first concrete byte so the inner scan only visits real
    // candidates — one compare per byte in the common case.
    let Some(anchor) = pattern.iter().position(|p| p.is_some()) else {
        return Some(0); // an all-wildcard pattern matches at offset 0
    };
    let want = pattern[anchor].unwrap_or(0);
    let max_j = last_start + anchor;
    let mut j = anchor;
    while j <= max_j {
        let shift = haystack[j..=max_j].iter().position(|&b| b == want)?;
        j += shift;
        let i = j - anchor;
        if pattern
            .iter()
            .enumerate()
            .all(|(k, p)| p.is_none_or(|b| haystack[i + k] == b))
        {
            return Some(i);
        }
        j += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed_module(bytes: &[u8]) -> Module {
        Module {
            name: "test".into(),
            path: String::new(),
            base: bytes.as_ptr() as usize,
            size: bytes.len(),
        }
    }

    #[test]
    fn parses_and_validates_aob_patterns() {
        let p = parse_aob("48 8B 05 ?? ?? ?? ?? 48 85 C0").unwrap();
        assert_eq!(p.len(), 10);
        assert_eq!(p[0], Some(0x48));
        assert_eq!(p[3], None);
        assert!(parse_aob("").is_err());
        assert!(parse_aob("ZZ 11").is_err());
        assert!(parse_aob("4 8B").is_err());
        assert!(parse_aob("48 8B ? 10").is_ok());
    }

    #[test]
    fn scan_pattern_finds_first_match_and_respects_wildcards() {
        let hay = [0x90, 0x48, 0x8B, 0x05, 0x11, 0x22, 0x33, 0x44, 0x48, 0x85, 0xC0];
        let pat = parse_aob("48 8B 05 ?? ?? ?? ?? 48 85 C0").unwrap();
        assert_eq!(scan_pattern(&hay, &pat), Some(1));

        let absent = parse_aob("48 8B 06 ??").unwrap();
        assert_eq!(scan_pattern(&hay, &absent), None);

        assert_eq!(scan_pattern(&hay, &parse_aob("48").unwrap()), Some(1));
        assert_eq!(scan_pattern(&hay, &parse_aob("?? C0").unwrap()), Some(9));
        assert_eq!(scan_pattern(&hay, &parse_aob("90").unwrap()), Some(0));
        assert_eq!(
            scan_pattern(&[0u8; 4], &parse_aob("48 8B 05 ?? ?? ?? ?? 48 85 C0").unwrap()),
            None,
            "pattern longer than the haystack cannot match"
        );
    }

    #[test]
    fn scan_pattern_sees_matches_at_the_very_end() {
        let hay = [0x01, 0x02, 0x03, 0xAB, 0xCD];
        assert_eq!(scan_pattern(&hay, &parse_aob("AB CD").unwrap()), Some(3));
        assert_eq!(scan_pattern(&hay, &parse_aob("CD").unwrap()), Some(4));
        assert_eq!(scan_pattern(&hay, &parse_aob("02 03 AB CD").unwrap()), Some(1));
    }

    #[test]
    fn live_read_write_scan_and_pointer_chain_on_self() {
        let pid = std::process::id();
        let proc = Process::open(pid).expect("open self process");

        // --- write/read round-trip on a heap value -----------------------
        let mut value: f32 = 1.0;
        let slot = &mut value as *mut f32 as usize;
        proc.write_number(slot, "f32", 4242.5).unwrap();
        assert_eq!(value, 4242.5);
        proc.write_number(slot, "i32", -77.0).unwrap();
        let raw = proc.read(slot, 4).unwrap();
        assert_eq!(i32::from_le_bytes(raw.try_into().unwrap()), -77);
        assert!(proc.write_number(slot, "u128", 1.0).is_err());

        // --- pointer chain: pointer -> value, offset 0 -------------------
        let target: u64 = 0xDEAD_BEEF_CAFE;
        let cell: Box<usize> = Box::new(&target as *const u64 as usize);
        let base = &*cell as *const usize as usize;
        let resolved = proc.resolve_chain(base, &[0]).unwrap();
        assert_eq!(resolved, &target as *const u64 as usize);
        assert_eq!(proc.read_u64(resolved).unwrap(), 0xDEAD_BEEF_CAFE);

        // --- module scan against a heap buffer ---------------------------
        let buf: Box<[u8]> = vec![0xCC; 4096].into_boxed_slice();
        let mut owned = buf;
        // Pattern layout: 48 8B 05 ?? ?? ?? ?? 48 85 C0 — the tail fixed bytes
        // sit 7..10 bytes past the match start.
        owned[0x123] = 0x48;
        owned[0x124] = 0x8B;
        owned[0x125] = 0x05;
        owned[0x12A] = 0x48;
        owned[0x12B] = 0x85;
        owned[0x12C] = 0xC0;
        let module = boxed_module(&owned);
        let hit = proc
            .scan_aob(&module, "48 8B 05 ?? ?? ?? ?? 48 85 C0")
            .unwrap();
        assert_eq!(hit, Some(module.base + 0x123));

        // --- module enumeration includes the test binary -----------------
        let mods = proc.modules();
        assert!(!mods.is_empty(), "own process always has at least one module");
        assert!(mods.iter().any(|m| m.size > 0));
    }

    #[test]
    fn opening_a_dead_pid_is_access_denied_not_a_panic() {
        let err = Process::open(0);
        assert!(err.is_err());
    }
}
