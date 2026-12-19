//! Provenance, hashing and the single-player anti-cheat guardrail (REA §8–9).

pub mod defender;

use crate::models::ProcessInfo;
use sha2::{Digest, Sha256};
use std::path::Path;

pub struct AntiCheat {
    pub name: &'static str,
    pub service: &'static str,
    pub processes: &'static [&'static str],
    /// Single-player/offline instruction the source provides. Never an online bypass.
    pub offline_note: &'static str,
}

pub const ANTI_CHEATS: &[AntiCheat] = &[
    AntiCheat {
        name: "Easy Anti-Cheat",
        service: "EasyAntiCheat",
        processes: &["EasyAntiCheat.exe", "EasyAntiCheat_EOS.exe", "start_protected_game.exe"],
        offline_note: "For single-player titles that bundle EAC, launch the game with its offline flag (e.g. `start_protected_game.exe` is what starts the protected client — use the game's own single-player launcher instead).",
    },
    AntiCheat {
        name: "BattlEye",
        service: "BEService",
        processes: &["BEService.exe", "BEService_x64.exe"],
        offline_note: "BattlEye is only active in supported online modes; play offline / disable the service for the session before using a trainer.",
    },
    AntiCheat {
        name: "Riot Vanguard",
        service: "vgc",
        processes: &["vgc.exe", "vgtray.exe"],
        offline_note: "Vanguard runs at boot and protects online games. UNIMOD never attaches while it is active.",
    },
    AntiCheat {
        name: "Ricochet",
        service: "Ricochet",
        processes: &["Ricochet.exe"],
        offline_note: "Ricochet is active only in online play; use single-player / offline mode.",
    },
];

fn normalise(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .trim_end_matches(".exe")
        .to_string()
}

pub fn anticheat_for_process(name: &str) -> Option<&'static AntiCheat> {
    let key = normalise(name);
    ANTI_CHEATS.iter().find(|ac| {
        normalise(ac.service) == key || ac.processes.iter().any(|p| normalise(p) == key)
    })
}

/// Scan the live process list. Called before every attach.
pub fn active_anticheat(processes: &[ProcessInfo]) -> Option<&'static AntiCheat> {
    processes.iter().find_map(|p| anticheat_for_process(&p.name))
}

pub fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

/// Streaming hash — an 80 GB game install must not be read into memory.
pub fn sha256_file(path: &Path) -> crate::error::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn procs(names: &[&str]) -> Vec<ProcessInfo> {
        names
            .iter()
            .enumerate()
            .map(|(i, n)| ProcessInfo {
                pid: (i + 1) as u32,
                name: n.to_string(),
            })
            .collect()
    }

    #[test]
    fn detects_anticheat_by_process_or_service_name() {
        assert_eq!(
            active_anticheat(&procs(&["explorer.exe", "EasyAntiCheat_EOS.exe"])).map(|a| a.name),
            Some("Easy Anti-Cheat")
        );
        assert_eq!(
            active_anticheat(&procs(&["BEService.exe"])).map(|a| a.name),
            Some("BattlEye")
        );
        assert_eq!(
            active_anticheat(&procs(&["vgc.exe"])).map(|a| a.name),
            Some("Riot Vanguard")
        );
        assert!(active_anticheat(&procs(&["eldenring.exe", "steam.exe"])).is_none());
    }

    #[test]
    fn matching_is_case_and_extension_insensitive() {
        assert!(anticheat_for_process("EACService").is_none());
        assert!(anticheat_for_process("easyanticheat").is_some());
        assert!(anticheat_for_process("EASYAANTICHEAT.EXE").is_none());
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hex(&[0x00, 0x0f, 0xff]), "000fff");
    }

    #[test]
    fn sha256_file_streams_from_disk() {
        let dir = std::env::temp_dir().join("unimod-test-hash");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("abc.txt");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(sha256_file(&p).unwrap(), sha256_bytes(b"abc"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
