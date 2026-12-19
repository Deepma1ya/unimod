# Page — Settings (`/settings`)

**Read `../MASTER.md` first. This file overrides it for Settings.**

## Layout
Single column, max-width 720px, centered, sections separated by hairline + 32px pad.

```
Settings
─────────────────────────────────────────────────────────────
SOURCES                     (section label, mono 11px, dim)
  [✓] FLiNG Trainer      flingtrainer.com       priority 1   [Sync]
  [✓] Game Cheats Manager raw.githubusercontent… priority 2  [Sync]
  [ ] FearLess .CT        manual importer        priority 3
  [✓] Local files         E:\UNIMOD\local        priority 0   [Reveal]
─────────────────────────────────────────────────────────────
HOTKEYS
  Summon overlay             [ Alt+M ]   (capture on click)
  Command palette            [ Ctrl+K ]
  Panic detach (all)         [ Ctrl+Alt+Q ]
─────────────────────────────────────────────────────────────
WINDOWS
  [ Defender exclusion ]   adds E:\…\trainers to Add-MpPreference
  [ ] Start in system tray / auto-attach on game launch
  [ ] Check for trainer updates on startup
─────────────────────────────────────────────────────────────
STORAGE
  Cache size 412 MB · 1,105 trainers · 3 bound games   [Open folder]
  App data   C:\Users\…\AppData\Roaming\unimod
─────────────────────────────────────────────────────────────
```

## Rules
- Every toggle is a real setting persisted via `invoke('set_setting', …)`; no local-only state.
- Defender button states its exact effect before the click, then reports the elevated
  result inline (`excluded` / `cancelled` / the PowerShell stderr line).
- Hotkey capture: click chip → "press keys…" → Esc cancels, Backspace clears.
- Destructive row (Clear cache) is right-aligned, danger text, confirm inline.
