//! Installed-game auto-detection (REA §4).
//!
//! Launcher manifests are parsed as plain text/JSON — no registry, no WMI, no
//! subprocess. Everything that touches the filesystem fails soft: a missing
//! launcher is a normal condition, not an error.

use crate::models::DetectedGame;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppManifest {
    pub appid: String,
    pub name: String,
    pub installdir: String,
    pub buildid: Option<String>,
}

/// Every `"path"  "..."` value in `libraryfolders.vdf`, unescaped.
pub fn parse_library_folders(vdf: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("\"path\"") else {
            continue;
        };
        let value = rest.trim().trim_matches('"');
        if !value.is_empty() {
            out.push(value.replace("\\\\", "\\"));
        }
    }
    out
}

/// Extract a quoted VDF/KV value by key (`"key"` then tabs then `"value"`).
fn kv_string(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix(&needle) else {
            continue;
        };
        let value = rest.trim().trim_matches('"');
        if !value.is_empty() {
            return Some(value.replace("\\\\", "\\"));
        }
    }
    None
}

pub fn parse_app_manifest(acf: &str) -> Option<AppManifest> {
    let appid = kv_string(acf, "appid")?;
    let name = kv_string(acf, "name")?;
    let installdir = kv_string(acf, "installdir")?;
    Some(AppManifest {
        appid,
        name,
        installdir,
        buildid: kv_string(acf, "buildid"),
    })
}

pub fn parse_epic_manifest(json: &str) -> Option<DetectedGame> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let title = v.get("DisplayName")?.as_str()?.to_string();
    let install = v.get("InstallLocation")?.as_str()?.to_string();
    let exe = v.get("LaunchExecutable")?.as_str()?.to_string();
    let path = Path::new(&install).join(exe);
    Some(DetectedGame {
        title,
        exe_path: path.to_string_lossy().to_string(),
        launcher: "epic".into(),
        build_id: v
            .get("AppVersion")
            .and_then(|a| a.as_str())
            .map(|s| s.to_string()),
    })
}

/// GOG Galaxy `goggame-<id>.info`: play task list carries the exe.
pub fn parse_gog_info(json: &str, root: &Path) -> Option<DetectedGame> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let title = v.get("name")?.as_str()?.to_string();
    let task = v.get("playTasks")?.as_array()?.iter().find(|t| {
        t.get("isPrimary").and_then(|b| b.as_bool()).unwrap_or(false)
    })?;
    let rel = task.get("path")?.as_str()?;
    // GOG manifests use forward slashes; Windows paths need backslashes.
    let rel = if cfg!(windows) {
        rel.replace('/', "\\")
    } else {
        rel.to_string()
    };
    Some(DetectedGame {
        title,
        exe_path: root.join(rel).to_string_lossy().to_string(),
        launcher: "gog".into(),
        build_id: v.get("gameId").and_then(|g| g.as_str()).map(|s| s.to_string()),
    })
}

/// Heuristic: pick the most likely playable exe in a game folder.
pub fn pick_main_exe(dir: &Path, game_name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let needle: String = game_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect();
    let mut candidates: Vec<(u32, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()).map(|e| !e.eq_ignore_ascii_case("exe")).unwrap_or(true) {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if ["unins", "redist", "vcredist", "dxsetup", "crash", "setup", "eac"]
            .iter()
            .any(|bad| stem.contains(bad))
        {
            continue;
        }
        let flat: String = stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let score = if !needle.is_empty() && (flat == needle || needle.contains(&flat) || flat.contains(&needle)) {
            100
        } else {
            10
        };
        candidates.push((score, path));
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates.into_iter().next().map(|(_, p)| p)
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

fn scan_steam() -> Vec<DetectedGame> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for candidate in [
        env_path("PROGRAMFILES(X86)").map(|p| p.join("Steam")),
        env_path("PROGRAMFILES").map(|p| p.join("Steam")),
        Some(PathBuf::from(r"C:\Steam")),
    ]
    .into_iter()
    .flatten()
    {
        if candidate.is_dir() {
            roots.push(candidate);
        }
    }
    let mut out = Vec::new();
    for root in roots {
        let vdf = root.join(r"steamapps\libraryfolders.vdf");
        let mut libs = vec![root.clone()];
        if let Ok(text) = std::fs::read_to_string(&vdf) {
            libs.extend(parse_library_folders(&text).into_iter().map(PathBuf::from));
        }
        for lib in libs {
            let steamapps = lib.join("steamapps");
            let Ok(entries) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                    continue;
                }
                let Ok(acf) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                let Some(m) = parse_app_manifest(&acf) else {
                    continue;
                };
                let common = steamapps.join("common").join(&m.installdir);
                if let Some(exe) = pick_main_exe(&common, &m.name) {
                    out.push(DetectedGame {
                        title: m.name,
                        exe_path: exe.to_string_lossy().to_string(),
                        launcher: "steam".into(),
                        build_id: m.buildid,
                    });
                }
            }
        }
    }
    out
}

fn scan_epic() -> Vec<DetectedGame> {
    let mut out = Vec::new();
    let manifests = env_path("PROGRAMDATA")
        .map(|p| p.join(r"Epic\EpicGamesLauncher\Data\Manifests"))
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests"));
    let Ok(entries) = std::fs::read_dir(&manifests) else {
        return out;
    };
    for entry in entries.flatten() {
        if entry.path().extension().and_then(|e| e.to_str()) != Some("item") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(entry.path()) {
            if let Some(game) = parse_epic_manifest(&text) {
                if Path::new(&game.exe_path).exists() {
                    out.push(game);
                }
            }
        }
    }
    out
}

fn scan_xbox() -> Vec<DetectedGame> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(r"C:\XboxGames") else {
        return out;
    };
    for entry in entries.flatten() {
        let content = entry.path().join("Content");
        if let Some(title) = entry.file_name().to_str().map(|s| s.to_string()) {
            if let Some(exe) = pick_main_exe(&content, &title) {
                out.push(DetectedGame {
                    title,
                    exe_path: exe.to_string_lossy().to_string(),
                    launcher: "xbox".into(),
                    build_id: None,
                });
            }
        }
    }
    out
}

/// Best-effort scan across every launcher that keeps a plain-text manifest.
pub fn scan_installed() -> Vec<DetectedGame> {
    let mut out = scan_steam();
    out.extend(scan_epic());
    out.extend(scan_xbox());
    out.sort_by(|a, b| a.title.cmp(&b.title));
    out.dedup_by(|a, b| a.exe_path.eq_ignore_ascii_case(&b.exe_path));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const VDF: &str = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"228980"		"1234"
		}
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
		"label"		"games"
	}
	"2"
	{
		"path"		"E:\\Steam Library"
	}
}
"#;

    const ACF: &str = r#"
"AppState"
{
	"appid"		"1245620"
	"name"		"ELDEN RING"
	"StateFlags"		"4"
	"installdir"		"ELDEN RING"
	"buildid"		"18200000"
}
"#;

    const EPIC: &str = r#"{"FormatVersion":0,"DisplayName":"Control","InstallLocation":"C:/Program Files/Epic Games/Control","LaunchExecutable":"Control.exe","AppVersion":"1.2.0"}"#;

    const GOG: &str = r#"{"name":"Cyberpunk 2077","gameId":"1423049311","playTasks":[{"isPrimary":true,"path":"bin/x64/Cyberpunk2077.exe"},{"isPrimary":false,"path":"REDprelauncher.exe"}]}"#;

    #[test]
    fn library_folders_unescape_windows_paths() {
        let libs = parse_library_folders(VDF);
        assert_eq!(
            libs,
            vec![
                r"C:\Program Files (x86)\Steam".to_string(),
                r"D:\SteamLibrary".to_string(),
                r"E:\Steam Library".to_string(),
            ]
        );
    }

    #[test]
    fn app_manifest_carries_buildid_for_version_matching() {
        let m = parse_app_manifest(ACF).expect("manifest parses");
        assert_eq!(m.appid, "1245620");
        assert_eq!(m.name, "ELDEN RING");
        assert_eq!(m.installdir, "ELDEN RING");
        assert_eq!(m.buildid.as_deref(), Some("18200000"));
    }

    #[test]
    fn epic_and_gog_manifests_produce_games() {
        let e = parse_epic_manifest(EPIC).unwrap();
        assert_eq!(e.title, "Control");
        assert_eq!(e.launcher, "epic");
        assert!(e.exe_path.ends_with(r"Control\Control.exe") || e.exe_path.ends_with("Control/Control.exe"));

        let g = parse_gog_info(GOG, Path::new(r"D:\GOG\Cyberpunk 2077")).unwrap();
        assert_eq!(g.title, "Cyberpunk 2077");
        assert!(g.exe_path.ends_with(r"bin\x64\Cyberpunk2077.exe"));
        assert_eq!(g.build_id.as_deref(), Some("1423049311"));
    }

    #[test]
    fn malformed_manifests_return_none_not_a_panic() {
        assert!(parse_app_manifest("garbage").is_none());
        assert!(parse_epic_manifest("{}").is_none());
        assert!(parse_gog_info("not json", Path::new("x")).is_none());
    }
}
