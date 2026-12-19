# Page — Discover (`/discover`)

**Read `../MASTER.md` first. This file overrides it for Discover.**

## Purpose
The full multi-source catalog, searchable offline through SQLite FTS5.

## Layout
```
┌─ sticky toolbar (backdrop-blur 12px, hairline bottom) ─────────────┐
│  [Search catalog…]   Source chips: All · FLiNG · GCM · Local · CT   │
│  right: sort ▾ (Newest · A→Z · Options)     [Sync]  (spinner inline)│
├────────────────────────────────────────────────────────────────────┘
│  result count in mono 11px: "1,105 trainers · 4 sources"            │
│  virtualized grid · minmax(220px,1fr) · 6 columns @1440             │
│    card: 16:9 art · title · mono "29 options · 2026.12.16"          │
└────────────────────────────────────────────────────────────────────┘
```

## Components
- `SourceChip` — pill, active = accent 14% bg + accent border, inactive = hairline.
  Count badge in mono. Toggling re-queries the DB, never filters client-side.
- `SyncButton` — idle / syncing (inline spinner + `page 12/480`) / done / error.
  A sync must survive navigation: state lives in the Zustand store, not the page.

## Search behaviour
- Debounce 120 ms → `invoke('search_catalog', { query, sources, limit: 120 })`.
- Empty query → stored catalog page (no full scan).
- FTS5 prefix token: `"dark"*` matched against `games.title` + `aliases`.

## Do not
- No client-side filtering of a fetched array — the DB is the index.
- No infinite spinner: every network state ends in `done` or `error` with a retry.
