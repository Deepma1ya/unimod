# Page — Library (`/`)

**Read `../MASTER.md` first. This file overrides it for the Library view only.**

## Purpose
The user's bound games. Nothing else. A game appears here only after a `.exe` is bound.

## Layout
```
┌─ content (24px pad) ───────────────────────────────────────────────┐
│  Header row:  "Library"  (28px/600)        [Search… ⌘K]  [+ Bind exe] │
│  ────────────────────────────────────────────────────────────────  │
│  Stat strip (3 hairline cards, 1fr each):                            │
│    Bound games · Trainers cached · Updates available                 │
│  ────────────────────────────────────────────────────────────────  │
│  Virtualized grid · minmax(240px,1fr) · row height 212px · gap 16px  │
│  ┌──────────────┐ ┌──────────────┐ ┌──────────────┐                  │
│  │ 16:9 art     │ │ 16:9 art     │ │ 16:9 art     │                  │
│  │ Title        │ │ Title        │ │ Title        │                  │
│  │ v1.3.0 · FLiNG│ │ …           │ │ …            │                  │
│  └──────────────┘ └──────────────┘ └──────────────┘                  │
└────────────────────────────────────────────────────────────────────┘
```

## Components
- `GameCard` — 16:9 cover, bottom gradient scrim, title 14/600, meta line in mono 11px
  (`v1.3.0 · FLiNG · 29 options`), top-right `StatusChip` (dot + label).
  Hover: `translateY(-2px)`, border → `--color-hairline-strong`, 200ms ease-out.
- `EmptyState` — no games bound: one line of copy, one primary action (`Bind an .exe`),
  a monospace hint `steam · epic · gog · xbox · local`.
- `StatusChip` — `Ready` (dim) · `Waiting` (warn) · `Attached` (ok, pulse dot) ·
  `Mismatch` (warn) · `Blocked` (danger).

## States
| State | Render |
|---|---|
| loading | 6 skeleton cards, no spinner |
| empty | EmptyState (§ above) |
| populated | virtual grid ≥ 5k items at 60 fps |
| error | inline hairline banner with the Rust error string, retry button |

## Motion
Stagger-in on first mount only (`opacity 0→1, y 8→0`, 240ms, 12ms each, max 20 items).
`prefers-reduced-motion` → no transform, no stagger.

## Do not
- No filter sidebar here (that lives in Discover).
- No modal on card click — navigate straight to `game-detail`.
