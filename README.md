<div align="center">

# UNIMOD

**Universal single-player game trainer manager for Windows.**

One library for standalone trainer executables, native memory-engine trainers and
Cheat Engine tables — matched against the exact game build you have installed,
driven from one window (and one in-game overlay).

</div>

## Download

Grab `UNIMOD_0.1.0_x64-setup.exe` from the [latest release](https://github.com/Deepma1ya/unimod/releases)
or from the local **`Publish/`** folder produced by `scripts/publish.ps1` — it
contains the portable `unimod.exe` plus the NSIS installer. The portable exe
needs the Microsoft Edge WebView2 runtime (the installer fetches it
automatically via the download bootstrapper).

## Features

- **Auto-detected games** — Steam, Epic, GOG, Xbox, Ubisoft, EA and Rockstar
  installs are scanned; bind any `.exe` manually and UNIMOD fingerprints it
  (PE version info + SHA-256).
- **Smart version matching** — every catalog build is scored against your
  executable (exact hash → verified build, version-range bands, older builds)
  and the picker shows `Recommended · Matches v1.3.0` first.
- **Three execution modes**
  1. *Standalone trainers* (`.exe` from FLiNG / GCM) — spawned hidden and driven
     by synthesizing their own advertised hotkeys. No game memory is touched.
  2. *Native trainers* (UNIMOD TOML) — AOB scan, guarded writes, freeze tick,
     original bytes restored on detach.
  3. *Cheat Engine tables* (`.CT`) — launched as a companion; UNIMOD spawns and
     cleans up Cheat Engine with the table loaded.
- **Providers** — FLiNG Trainer index + detail hydration, Game Cheats Manager
  static index, local imports (`.exe` / `.ct` / `.toml` with sibling option
  lists) and `.CT` imports.
- **In-game overlay** — frameless, transparent, always-on-top 340px panel
  (`Alt+M`, Esc hides, collapses to a dot). Never steals focus from the game.
- **Safety guardrails** — single-player only. Native and `.CT` modes are
  refused while a known anti-cheat (EAC, BattlEye, Vanguard, VAC, FACEIT) is
  running; standalone trainers never write memory. Version mismatches warn but
  never block.
- **Everything local** — SQLite + FTS5 catalog, per-game presets, tray
  auto-attach, global hotkeys (overlay `Alt+M`, panic detach `Ctrl+Alt+Q`,
  command palette `Ctrl+K`), Defender cache exclusion helper, persisted
  settings, optional update channel.

## Architecture

| Layer | Where | Notes |
|---|---|---|
| Domain core | `src-tauri/crates/unimod-core` | Providers, matcher, SQLite/FTS5, memory engine, PE fingerprinting, process watcher — zero Tauri dependency, fully unit-tested (`cargo test -p unimod-core`) |
| Tauri shell | `src-tauri/src` | Commands (`commands/`), attach/overlay engine (`attach.rs`), catalog sync + import (`repo.rs`), shared state (`state.rs`) |
| Frontend | `src/` | React 19 + TypeScript + Tailwind v4, Zustand store, TanStack virtualized lists, Framer Motion micro-interactions |
| Overlay | `src/OverlayApp.tsx` | Second Vite entry (`overlay.html`), separate frameless window |

Start with [`docs/REA_ARCHITECTURE.md`](docs/REA_ARCHITECTURE.md) for the full
design record, and [`design-system/unimod/MASTER.md`](design-system/unimod/MASTER.md)
for the visual system.

## Build from source

Requirements: Rust (MSVC target for the shipped shell), Node 20+, and the
Windows 10/11 SDK + VS Build Tools for MSVC linking.

```powershell
npm install
npm run tauri build            # frontend + release exe + NSIS installer
```

Or step by step:

```powershell
npm run build                  # tsc --noEmit && vite build  -> dist/
cargo check --manifest-path src-tauri/Cargo.toml
cargo test -p unimod-core --manifest-path src-tauri/Cargo.toml
```

### Publish bundle

```powershell
.\scripts\publish.ps1          # copies exe + installer + notes into Publish\
```

`Publish/` always holds the runnable artifact set: `unimod.exe` (portable),
the NSIS setup exe when a bundle build produced one, and `README.txt`
(WebView2 note, data-dir locations, checksums).

## Data locations

- Catalog database + settings: `%APPDATA%/com.unimod.app/unimod.db`
- Downloaded trainers: `…/com.unimod.app/trainers/` (the folder the optional
  Defender exclusion targets)

## Disclaimer

UNIMOD is a single-player trainer manager. Use it only in offline /
single-player contexts; using trainers in multiplayer games can get your
accounts banned. Trainers themselves are third-party software downloaded from
their sources — UNIMOD indexes and launches them, it does not ship them.

## License

MIT — see [LICENSE](LICENSE).
