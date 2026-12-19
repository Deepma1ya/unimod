# Page — Game Detail (`/game/:id`)

**Read `../MASTER.md` first. This file overrides it for Game Detail.**

The money screen. Everything the user does to a game happens here.

## Layout (two columns, 1fr / 400px, collapses below 1100px)
```
┌───────────────────────────────┬────────────────────────────────────┐
│ HERO  16:6 (min 220px)        │  ATTACH PANEL (sticky, top 24px)    │
│  radial glow top-left 14%     │  ┌──────────────────────────────┐   │
│  art + bottom scrim to #09090B│  │ StatusChip  ·  pid 0x2A1C    │   │
│  Title 28/600         [Play]  │  │ ─────────────────────────────│   │
│  mono: v1.3.0 · buildid 12345 │  │ VersionSelect ▾  Recommended │   │
│  chips: FLiNG · 29 options    │  │ ─────────────────────────────│   │
├───────────────────────────────┤  │ [ Toggle rows … ]            │   │
│ EXE BIND ROW                  │  │ [ Slider rows … ]            │   │
│  path · FileVersion · SHA-256 │  │ ─────────────────────────────│   │
│  [Re-bind] [Open folder]      │  │ [Apply last preset] [Save]   │   │
│                               │  └──────────────────────────────┘   │
│ OPTIONS (grouped by hotkey    │                                     │
│          modifier family)     │                                     │
│  Num / Ctrl+Num / Alt+Num     │                                     │
└───────────────────────────────┴─────────────────────────────────────┘
```

## Components
- `VersionSelect` — dropdown listing every build across every source.
  Each row: `version_range` (mono) · source badge · kind chip (`Standalone` /
  `Auto-updating` / `.CT` / `Native`) · date. The top-scoring match carries
  `Recommended · Matches v1.3.0`. Current selection shows a check.
  Keyboard: ↑/↓, Enter, Esc. Never truncates a version string.
- `ToggleRow` — `[switch] Label … [hotkey chip]`. Row height 44px, hairline between.
  Switch is a 36×20 pill, 140ms spring. Active: accent track + 14% accent glow.
- `SliderRow` — label + value input (mono) + range track. Used when label matches
  `Multiplier|Set |Edit |Speed`.
- `HotkeyChip` — mono 11px, `--color-surface-hover` bg, hairline border, radius 6px.
  Click → capture mode ("press keys…"), Esc cancels.
- `AntiCheatBanner` — danger hairline banner + the source's offline instructions.

## States
`Idle → Resolved → Launching → Attached → Detaching`, plus `NoMatch` and
`Blocked(anti-cheat)`. Driven only by Rust events — never optimistically set.

## Do not
- Never show an option row for a build that is not selected.
- Never gate Play on `Version Mismatch` — it is a chip, not a wall.
