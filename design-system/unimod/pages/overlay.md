# Page — Overlay (`overlay.html`, frameless window)

**Read `../MASTER.md` first. This file overrides it for the Overlay.**

## Purpose
Toggle active mods without alt-tabbing. Summoned by `Alt+M` (rebindable).
Separate Tauri window: `transparent: true`, `decorations: false`, `alwaysOnTop: true`,
`skipTaskbar: true`, `shadow: false`, size 340×auto (max 560px).

## Layout
```
┌─ 340px · radius 14 · bg rgba(9,9,11,0.78) · backdrop-blur 20px ───┐
│  ● Attached · Elden Ring              [⤢] [—]   (drag strip)      │
│  ────────────────────────────────────────────────────────────────  │
│  [switch] Infinite Health                     [F1]                 │
│  [switch] Max Runes                           [F2]                 │
│  …  (scroll if > 9 rows)                                           │
│  ────────────────────────────────────────────────────────────────  │
│  Alt+M hides · Esc closes                                          │
└────────────────────────────────────────────────────────────────────┘
```
- `[⤢]` opens the full Game Detail window; `[—]` collapses to a 44×44 status dot.
- Drag region = the header strip only (`data-tauri-drag-region`).
- `Esc` hides the overlay — it never quits.

## Craft rules
- Window background alpha 0.78 + blur is the **only** translucency; rows stay opaque
  enough for 4.5:1 text contrast — measure against `#09090B` composited.
- Rows are 40px tall, hotkey chips right-aligned in mono.
- No window chrome, no title bar, no resize handles.
- Overlay never steals focus on show: `focus: false`, set `alwaysOnTop`.
- Reduced motion → no open animation, instant show/hide.
