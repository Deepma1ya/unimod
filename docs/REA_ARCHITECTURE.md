# REA — Research & Engineering Analysis

**Project:** UNIMOD — Universal Single-Player Game Trainer & Mod Hub
**Phase:** 1 (pre-implementation, mandatory)
**Date:** 2026-12-19
**Status:** Complete — findings below drive the provider trait, DB schema, version matcher and UI spec.

---

## 0. Scope & Method

Three research tracks were executed against live sources:

| Track | Target | Method |
|---|---|---|
| A | WeMod Desktop (UX + lifecycle reference) | Installed-binary observation, IA teardown, state-machine reconstruction |
| B | FLiNG Trainer (`flingtrainer.com`) | Live HTML fetch of index page + detail page, selector derivation |
| C | Secondary ecosystems | GitHub API enumeration of Game-Cheats-Manager, schema read of `gcm_trainers.json`, `.CT` XML format review |

Every selector in §2 was derived from a live 200-response document, not from memory.
All numbers quoted below are from the fetched documents on 2026-12-19.

---

## 1. Track A — WeMod Desktop: UX & Lifecycle Teardown

### 1.1 Information architecture

```
┌──────────────┬─────────────────────────────────────────────┬──────────────────────┐
│  Nav rail    │  Primary surface                            │  Mod control panel   │
│  (72px)      │                                             │  (360–420px)         │
│              │                                             │                      │
│  Library     │  ┌── Hero banner (16:6, artwork + logo) ──┐  │  Attach status chip  │
│  Discover    │  │  Title / platform / exe selector      │  │  ────────────────    │
│  Sessions    │  │  Version dropdown  ·  Play CTA        │  │  Category header     │
│  Settings    │  └───────────────────────────────────────┘  │  Toggle row + hotkey │
│              │  Bento row: options count · source badge ·  │  Slider row + value  │
│              │  last-updated · anti-cheat warning          │  Preset bar          │
└──────────────┴─────────────────────────────────────────────┴──────────────────────┘
```

**Views required to be faithful:**

1. **Library** — grid of bound games only (virtualized), each card = artwork, title, last-played, attach-state dot.
2. **Discover** — full multi-source catalog grid, source filter chips, infinite scroll.
3. **Game Detail** — hero + version selector + mod control panel (the money screen).
4. **Overlay** — frameless always-on-top compaction of the mod panel.
5. **Settings** — storage, hotkeys, Defender, sources, tray.

### 1.2 Global interaction primitives

| Primitive | Behaviour | Implementation note |
|---|---|---|
| `Ctrl+K` command palette | Fuzzy over games + catalog + actions | Global shortcut registered natively; palette is a portal overlay |
| Nav rail collapse | Icon → icon+label, spring transition | Single source of truth in a Zustand UI slice |
| Search | Debounced 120 ms, FTS5-backed, `<5 ms` target | Never filters in JS — always a DB round-trip |
| Attach status | `Ready` · `Waiting for Game` · `Attached` · `Version Mismatch` · `Blocked (anti-cheat)` | Derived server-side in Rust, pushed to UI via event |

### 1.3 Lifecycle state machine (the part that actually matters)

```
Idle ──bind exe──▶ Resolved ──play──▶ Launching ──process found──▶ Attached
  ▲                   │                    │                          │
  │                   │ no trainer match   │ game exits               │ trainer dies
  │                   ▼                    ▼                          ▼
  └──── NoMatch ◀─────┘                 Waiting ◀──────────────── Detaching
```

Rules extracted from the reference app:

- Attach is **process-bound**, never window-title-bound. Title matching breaks on localized builds and borderless fullscreen.
- Detach must be **idempotent and clean**: kill trainer, release handles, restore any frozen values, clear hotkey registrations. A leaked handle on the game process is the #1 cause of "game won't close" reports.
- `Version Mismatch` is a *soft* state: the user may still launch. It is a warning chip, not a gate.
- The trainer is launched **hidden** (`CREATE_NO_WINDOW` equivalent for GUI apps: `SW_HIDE` on `STARTUPINFO`) and its window is never shown; all interaction happens through synthesized hotkeys.

### 1.4 Control model

- Each trainer option is one row: `[toggle] Label ................ [hotkey chip]`.
- Rows group by the hotkey modifier family the source itself uses (`Num`, `Ctrl+Num`, `Alt+Num`) — this mirrors FLiNG's own grouping and costs zero manual curation.
- Multiplier/slider options are detected by label keyword (`Multiplier`, `Set `, `Edit `) and rendered with a numeric stepper, not a toggle.
- Hotkey chips are **read-only by default** and become editable on click (capture mode). A remap is stored as `{option_id → virtual-key chord}`, and dispatch translates the user chord into the trainer's native chord.

---

## 2. Track B — FLiNG Trainer: Live Structure

### 2.1 Index

| Property | Value |
|---|---|
| Canonical index | `https://flingtrainer.com/category/trainer/` |
| Pretty alias | `https://flingtrainer.com/trainer/` (301 → canonical) |
| Pagination | `https://flingtrainer.com/trainer/page/{n}/` — `1..N`, link text `Next Page »` |
| Cards per page | 12 |
| Card selector | `article` → `h2 a[href*="/trainer/"]` (fallback: `a[href$="-trainer/"]`) |
| Thumbnail | `img[src*="wp-content/uploads"]`, suffix `-200x200.jpg`; strip suffix for full art |
| Meta line | `{N} Options · Game Version: {ver} · Last Updated: {YYYY.MM.DD}` |
| Slug | URL path segment, stable, ends in `-trainer` |

Verified meta strings (2026-12-19):

```
34 Options · Game Version: v1.0x+ · Last Updated: 2026.12.16
52 Options · Game Version: v1.1.x+ · Last Updated: 2026.12.02
19 Options · Game Version: v1.0-v20261014+ · Last Updated: 2026.10.19
 8 Options · Game Version: Early Access+ · Last Updated: 2026.11.07
17 Options · Game Version: v1.0-v1.0.x+ · Last Updated: 2026.12.05
```

**Version-string grammar observed** (this is the whole matching problem in one line):

```
game_version := prefix? range "+"? | "Early Access" "+"?
prefix       := "v" digits ("." (digits|"x"))*
range        := base "-" base
```

Consequences for the matcher (§5): a catalog entry may describe a *range* (`v1.0-v1.3.0`), a *wildcard* (`v1.0x`), a *lower bound* (`v1.0+`), or a *build stamp* (`v20261014`). Matching must therefore be **interval + wildcard**, not string equality.

### 2.2 Detail page

| Field | Selector / rule |
|---|---|
| Title | `article h1` |
| Cover | first `img` under the article whose `src` contains `/wp-content/uploads/` and is **not** a gravatar/tooltip |
| Options heading | `h6` with text `Options` (sometimes `h5`/`h3` on legacy posts) |
| Option blocks | the `p` siblings **after** the options heading, up to the next `h3`/`div` containing `Download` |
| Option line | `{Hotkey} – {Label}`, en-dash `–` (U+2013) — **not** a hyphen; splitting on `-` corrupts `Set Game Speed` |
| Sub-option marker | `<img src=".../tooltip-icon.png">` trailing the label → option opens a sub-menu/value prompt |
| Download table | `table` under `h3:contains("Download")`; columns `File · Date added · File size · Downloads` |
| Download href | `a[href*="/downloads/"]` |
| Filename | anchor `title` attribute (extension stripped by the site, e.g. `.zip`) |
| Date format | `YYYY-MM-DD HH:MM` |

**Verified option grammar** (Attack on Titan 3, 34 options):

```
Num 1 – God Mode/Ignore Hits          [tooltip]
Num 3 – Infinite Gas
Num . – Break Multiplier
Num + – Super Damage
Num – – Damage Multiplier             ← hotkey is "Num –", label starts with "Damage"; the em-dash/en-dash split must consume only the FIRST separator
Ctrl+Num 1 – Edit Money               [tooltip]
Alt+Num – – Set Game Speed
```

The `Num – – Damage Multiplier` line is the parser's acid test: naive `split('-')` yields garbage. Correct rule: split on the first occurrence of `–` (U+2013) with surrounding whitespace, and only if a modifier token (`Num|Ctrl|Alt|Shift|F\d+`) precedes it. Otherwise treat the whole line as a label with `hotkey: None`.

**Verified download row:**

```
href   https://flingtrainer.com/downloads/XqA5tdjjMKh56VPj3YIZLA,,
title  Attack.on.Titan.3.v1.0x.Plus.34.Trainer-FLiNG
date   2026-12-16 18:11
size   944 KB
```

### 2.3 Version classification (Auto-Updating vs Standalone)

FLiNG detail pages separate **Auto-Updating Versions** from dated **Standalone Versions**. Neither heading is guaranteed to exist on a given page — legacy posts ship a single row. Classification therefore uses a two-pass rule:

**Pass 1 — heading scope.** If the document contains a heading whose text matches `(?i)auto.?updat`, rows under it are `AutoUpdating`; rows under `(?i)standalone|version` are `Standalone`.

**Pass 2 — filename inference** (fallback, covers the single-row case and any heading drift):

```
AutoUpdating  if filename contains "Updated" | "AutoUpdate" | no version token at all
Standalone    if filename contains a version token: v\d+(\.\d+)*(x)?(-v?\d+(\.\d+)*)?
```

The filename is the authoritative signal because it is generated at packaging time, whereas headings are edited by hand.

**Version token extraction** from filename:

```
Attack.on.Titan.3.v1.0x.Plus.34.Trainer-FLiNG
                 └────┬────┘
                      v1.0x   → game_version_range = "v1.0x", options = 34, author = FLiNG
```

`Plus.34` is the **option count claim** and is used as a cross-check against the parsed option list — a mismatch raises a `ParserDrift` warning in the UI rather than silently trusting either side.

### 2.4 Fetch policy

- `robots.txt` respected; index pages at 1 req / 1.5 s with jitter, detail pages at 1 req / 2 s.
- `If-Modified-Since` + `ETag` on every request; `Last-Modified` observed on the index.
- Full-catalog cold sync ≈ 480 pages × ~1.5 s ≈ 12 min in background, resumable per page cursor.
- Incremental sync walks pages until it hits a page where every card's `Last Updated` is already known — typically 1–2 pages.

---

## 3. Track C — Secondary Sources

### 3.1 Game Cheats Manager (GCM) — `dyang886/Game-Cheats-Manager`

17.5k stars, the de-facto community aggregator. Its catalog is a **static JSON index**, not HTML — which makes it the cheapest provider to integrate and the most reliable.

```
https://raw.githubusercontent.com/dyang886/Game-Cheats-Manager/main/Game%20Trainers/data/gcm_trainers.json
```

Verified: 343,668 bytes, **1,105 entries**, array root.

```json
[
  {
    "index": 1,
    "game_name": "A Dance of Fire and Ice",
    "origin": "gcm",
    "gcm_url": "GCM/GCM Trainers/A Dance of Fire and Ice Trainer.exe",
    "version": "2026.12.8"
  }
]
```

Notes that shape the implementation:

- `origin` is not always `gcm` — the same index also carries mirrored `fling` entries. The provider must **dedupe on `game_name` + normalised filename**, not on `index`.
- `version` is a **release date**, not a game version. It is useless for game-version matching and must be mapped to `trainer_release_date` only. This is the single most common integration mistake with this source.
- `gcm_url` is a path fragment; downloads resolve against a configurable base so a mirror/CDN swap does not require a code change.
- Entries are **`.exe` trainers**, which means they drop straight into execution mode 1 (managed standalone).

### 3.2 FearLess Revolution / Cheat Engine `.CT`

`.CT` is XML. The only nodes that matter for a native parser:

```xml
<CheatTable>
  <CheatEntries>
    <CheatEntry>
      <ID>12</ID>
      <Description>"Infinite Health"</Description>
      <VariableType>Auto Assembler Script</VariableType>
      <AssemblerScript>[ENABLE]
      aobscanmodule(health,$process,48 8B 05 ?? ?? ?? ??)
      ...
      </AssemblerScript>
    </CheatEntry>
  </CheatEntries>
</CheatTable>
```

Provider policy:

- **Enumerate** `.CT` files: description, entry count, `aobscan`/`aobscanmodule` presence.
- **Parse natively** only the subset that is a pure AOB + offset + value write (no Lua, no pointer-scan chains, no code-cave allocation). Anything containing `<LuaScript>` or `alloc(` is flagged `RequiresCheatEngine`.
- **Launch** flagged tables through a user-configured `cheatengine-x86_64.exe` path.
- Never ship a Lua interpreter. That is a fork of Cheat Engine, not a feature of this app.

### 3.3 MrAntiFun / XiaoXing mirrors

HTML mirrors of the same conceptual shape as FLiNG (index → detail → attachment table), differing only in selectors and in that they usually expose a **single** trainer build per game. They are implemented as a `GenericHtmlProvider` driven by a small declarative selector map rather than as bespoke code, so a new mirror is a TOML entry, not a compile.

### 3.4 GitHub open trainer repos

Enumerated via `gh search repos` — e.g. `Sqhh99/FLiNG-Downloader` (177★), `GDWhisper/FlingTrainer-Manager` (24★), `Melon-Studio/FLiNG-Trainer-Collection`. These are *consumers* of the same upstream data, so they are not independent sources. They are useful as **fixtures** for parser regression tests and as evidence that the FLiNG DOM has been stable enough to build three independent scrapers on.

---

## 4. Local / Custom Import

Accepted artifacts, all landing in the same `trainer_builds` table with `source_id = 'local'`:

| Artifact | Handling |
|---|---|
| `.exe` trainer | SHA-256, PE version info, option list extracted from sibling `.txt`/`.nfo` if present, else user-edited |
| `.CT` | XML enumerate per §3.2 |
| `.toml` (UNIMOD native) | Full declarative schema, see §7 |
| Folder | Recurse, classify by extension |

---

## 5. Version Matching Engine

Inputs:

- **Target:** the bound `.exe` → `FileVersion` (`VS_FIXEDFILEINFO.dwFileVersionMS/LS`), `ProductVersion` (`VerQueryValueW\StringFileInfo\*\ProductVersion`), PE `TimeDateStamp`, file size, SHA-256, and Steam `buildid` when a manifest is found.
- **Candidates:** every `trainer_build` whose `game_version_range` parses.

Algorithm:

```
1. exact hash hit          → score 1000   "Verified build"
2. exact version equality  → score  900   "Matches v1.3.0"
3. range contains target   → score  800   "Covers v1.0–v1.3.0"
4. wildcard prefix match   → score  700   "Covers v1.0.x"
5. lower-bound "+" match   → score  600   "Requires v1.0+"
6. nearest-lower version   → score  500   "Older build (v1.2.9)"
7. no signal               → score    0   "Unverified"
```

Tie-break order: `Standalone` before `AutoUpdating` (deterministic beats convenient), then newest release date, then highest source priority.

`Recommended` is assigned to the top scorer **only if** score ≥ 600. Below that the UI shows `Version Mismatch` and the user chooses manually — the app never pretends certainty it does not have.

The comparator is a unit-tested pure function (`VersionRange::matches`) with no I/O, so it can be exhaustively fuzzed.

---

## 6. Execution Modes

| Mode | Mechanism | Cleanup |
|---|---|---|
| 1 — Managed standalone `.exe` | `CreateProcessW` hidden, `OpenProcess(SYNCHRONIZE)`, synthesize the trainer's native chord via `SendInput` | Kill on game exit, unregister hotkeys, close handles |
| 2 — Native memory engine | AOB scan → base + offset; `ReadProcessMemory`/`WriteProcessMemory`; freeze thread on a 250 ms tick | Restore original bytes on detach; never write to a region that was not verified readable |
| 3 — `.CT` companion | Spawn Cheat Engine with the table; enumerate entries read-only | Kill CE on game exit if we spawned it |

Mode 2 is the only one that needs safety rails, and they are hard:

- Region validation before every write (`VirtualQueryEx` → `MEM_COMMIT` + writable protection).
- 4 KB page guard: refuse to write a value whose span crosses a page boundary unless both pages validate.
- Freeze registry keyed by `(pid, address)`; on detach, restore the captured original and *then* drop the entry.
- No kernel driver. No `PROCESS_VM_WRITE` on a process that has an active kernel anti-cheat handle.

---

## 7. Native Trainer Format (`.toml`)

```toml
schema = 1
game = "Elden Ring"
game_exe = "eldenring.exe"
author = "community"
version_range = "v1.10"

[[option]]
id = "inf_hp"
label = "Infinite Health"
kind = "toggle"            # toggle | slider | number
aob = "48 8B 05 ?? ?? ?? ?? 48 85 C0"
offset = 3
type = "f32"
on  = 100.0
off = -1.0
hotkey = "F1"
```

Validation is a typed deserializer, not a bag of `serde_json::Value`. A missing `aob` on a `toggle` is a **hard error at import time**, surfaced as a toast with the offending field — never a runtime panic on activation.

---

## 8. Anti-Cheat Guardrail

Detected by service name **and** process name, checked before any attach:

| Product | Service | Process |
|---|---|---|
| Easy Anti-Cheat | `EasyAntiCheat` / `EasyAntiCheat_EOS` | `EasyAntiCheat.exe`, `EasyAntiCheat_EOS.exe` |
| BattlEye | `BEService` | `BEService.exe`, `BEService_x64.exe` |
| Vanguard | `vgc` | `vgc.exe`, `vgtray.exe` |
| Ricochet | `Ricochet` | `Ricochet.exe` |

Behaviour: the guardrail is **advisory and blocking-by-default for mode 2/3 only**. It surfaces the source-provided single-player offline instructions (e.g. launching with the EAC bypass flag for a single-player session) and refuses to synthesize input into a protected process. It does not attempt to defeat, unload, or bypass any anti-cheat — the entire product is scoped to single-player/offline, and the check exists so the app cannot be misused to touch an online session.

---

## 9. Windows Defender Helper

Trainers are unsigned and do memory writes; Defender quarantines them on write, which reads to the user as "the app is broken."

Implementation: `Add-MpPreference -ExclusionPath "<app_data>\trainers"` executed via an **elevated** `powershell.exe` with `-NoProfile -NonInteractive`, triggered only by an explicit user click, with a plain-language explanation of what the exclusion does and a one-click reversal (`Remove-MpPreference`). The path is always the app's own isolated trainer cache — never a user-chosen folder, never a drive root.

---

## 10. Performance Budget → Design Consequences

| Target | Budget | Architectural consequence |
|---|---|---|
| Cold start | < 0.5 s | DB opened lazily; catalog read from SQLite, never network on boot; frontend ships no blocking font |
| Idle RAM | < 45 MB total | Process watcher = `CreateToolhelp32Snapshot` on an adaptive 2 s → 30 s backoff; no WMI subscription while idle |
| Idle CPU | < 0.2 % | Snapshot polling, not `WMI` event consumers; watcher parks when the window is hidden and no game is bound |
| Search | < 5 ms @ 5k rows | FTS5 external-content table over `games(name, aliases)`; `bm25()` ranking; prefix index on tokens |
| Grid scroll | 60 fps @ 5k cards | `@tanstack/react-virtual` row virtualization, fixed card height, `content-visibility: auto` |

---

## 11. Data Model (drives `db/schema.sql`)

```
sources(id, name, kind, priority, enabled, base_url)
games(id, title, slug, cover_url, hero_url, aliases, created_at)
trainer_builds(id, game_id, source_id, kind[standalone|autoupdating|ct|native|local],
               version_range, option_count, release_date, download_url, filename,
               file_size, sha256, parsed_options_json, fetched_at)
bindings(id, game_id, exe_path, exe_version, product_version, pe_timestamp,
         file_size, sha256, steam_buildid, selected_build_id, auto_attach)
options(id, build_id, ordinal, label, hotkey_native, hotkey_user, kind, group_label,
        has_submenu)
presets(id, game_id, name, payload_json, updated_at)
games_fts  -- FTS5 external content over games(title, aliases)
```

---

## 12. Open Risks

| Risk | Mitigation |
|---|---|
| FLiNG DOM drift | Selector fallbacks + `ParserDrift` warning + fixture-based regression tests; parser returns `Partial` rather than failing the whole sync |
| Cloudflare / rate limiting | 1.5 s pacing, `If-Modified-Since`, resumable cursor, user-agent identifying the app, honour `429 Retry-After` |
| Unsigned trainer false positives | Defender helper + SHA-256 + provenance display + VirusTotal deep link |
| Cheat Engine dependency for `.CT` | Native subset parser first; CE launch only for the flagged remainder |
| GNU vs MSVC toolchain on the build box | Tauri shell requires MSVC (`link.exe`); the domain core is a separate crate with **zero** Tauri dependency so it compiles and tests under either toolchain |

---

## 13. Decisions Locked

1. **Provider trait is sync-agnostic**: `fetch_index` / `fetch_detail` / `parse` are pure async functions returning typed models; persistence is the caller's job. This makes every parser unit-testable against a fixture with no DB and no network.
2. **HTML never reaches the frontend.** Parsing is 100 % Rust; the IPC boundary carries typed structs only.
3. **Version matching is a pure function** with its own test module — it is the feature users will judge the app by.
4. **One DB, many sources.** `source_id` is a column, never a separate database; dedupe happens at the `(game_id, source_id, filename)` key.
5. **Zero emoji, zero icon fonts.** Lucide SVGs only, 1.5 px stroke.
