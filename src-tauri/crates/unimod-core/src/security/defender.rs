//! Windows Defender exclusion helper (REA §9).
//!
//! Builds the exact elevated PowerShell command line. The app only ever exempts
//! its own trainer cache — never a user-chosen directory, never a drive root.

use std::path::Path;

pub const POWERSHELL: &str = "powershell.exe";

/// PowerShell single-quoted literal: `'` is doubled, everything else is literal.
pub fn ps_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Arguments for `powershell.exe` that add (`add = true`) or remove the exclusion.
pub fn exclusion_args(path: &Path, add: bool) -> Vec<String> {
    let literal = ps_literal(&path.to_string_lossy());
    let verb = if add { "Add-MpPreference" } else { "Remove-MpPreference" };
    vec![
        "-NoProfile".to_string(),
        "-NonInteractive".to_string(),
        "-ExecutionPolicy".to_string(),
        "Bypass".to_string(),
        "-Command".to_string(),
        format!("{verb} -ExclusionPath {literal}"),
    ]
}

/// Refuse anything that is not a scoped trainer-cache path (defence in depth —
/// the UI never offers one, but the command is also reachable over IPC).
pub fn is_scoped_cache_path(path: &Path) -> bool {
    let text = path.to_string_lossy().to_lowercase();
    let looks_like_root = text.len() <= 4 || text.ends_with(":\\") || text == "c:\\windows" || text == "c:\\program files";
    let mentions_cache = text.contains("unimod") && (text.contains("trainers") || text.contains("cache"));
    !looks_like_root && mentions_cache
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn builds_add_and_remove_commands() {
        let p = PathBuf::from(r"C:\Users\mitkk\AppData\Roaming\unimod\trainers");
        let add = exclusion_args(&p, true);
        assert_eq!(add[0], "-NoProfile");
        assert!(add.last().unwrap().starts_with("Add-MpPreference -ExclusionPath '"));
        assert!(add.last().unwrap().contains(r"unimod\trainers"));
        let remove = exclusion_args(&p, false);
        assert!(remove.last().unwrap().starts_with("Remove-MpPreference"));
    }

    #[test]
    fn escapes_single_quotes_in_paths() {
        assert_eq!(ps_literal(r"C:\it's here"), r"'C:\it''s here'");
        let args = exclusion_args(&PathBuf::from(r"C:\o'brien\unimod\trainers"), true);
        assert!(args.last().unwrap().contains("''brien"));
    }

    #[test]
    fn scope_guard_rejects_drive_roots_and_windows() {
        assert!(is_scoped_cache_path(Path::new(r"C:\Users\x\AppData\Roaming\unimod\trainers")));
        assert!(!is_scoped_cache_path(Path::new(r"C:\")));
        assert!(!is_scoped_cache_path(Path::new(r"C:\Windows")));
        assert!(!is_scoped_cache_path(Path::new(r"D:\Games")));
    }
}
