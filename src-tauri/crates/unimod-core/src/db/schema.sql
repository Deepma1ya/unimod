-- UNIMOD catalog schema (REA §11).
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS games (
    id         INTEGER PRIMARY KEY,
    source_id  TEXT NOT NULL,
    title      TEXT NOT NULL,
    slug       TEXT NOT NULL,
    cover_url  TEXT,
    hero_url   TEXT,
    aliases    TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (source_id, slug)
);

CREATE TABLE IF NOT EXISTS trainer_builds (
    id            INTEGER PRIMARY KEY,
    game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    source_id     TEXT NOT NULL,
    kind          TEXT NOT NULL,
    version_range TEXT,
    option_count  INTEGER,
    release_date  TEXT,
    download_url  TEXT,
    filename      TEXT NOT NULL,
    file_size     TEXT,
    sha256        TEXT,
    options_json  TEXT NOT NULL DEFAULT '[]',
    fetched_at    TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (game_id, source_id, filename)
);

CREATE TABLE IF NOT EXISTS bindings (
    game_id           INTEGER PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
    exe_path          TEXT NOT NULL,
    exe_version       TEXT,
    product_version   TEXT,
    pe_timestamp      INTEGER,
    file_size         INTEGER,
    sha256            TEXT,
    steam_buildid     TEXT,
    selected_build_id INTEGER,
    auto_attach       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS presets (
    id         INTEGER PRIMARY KEY,
    game_id    INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    payload    TEXT NOT NULL DEFAULT '{}',
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (game_id, name)
);

-- External-content FTS5 index over games(title, aliases); triggers keep it in sync.
CREATE VIRTUAL TABLE IF NOT EXISTS games_fts USING fts5(
    title,
    aliases,
    content='games',
    content_rowid='id',
    tokenize='porter unicode61'
);

CREATE TRIGGER IF NOT EXISTS games_ai AFTER INSERT ON games BEGIN
    INSERT INTO games_fts(rowid, title, aliases)
    VALUES (new.id, new.title, coalesce(new.aliases, ''));
END;

CREATE TRIGGER IF NOT EXISTS games_ad AFTER DELETE ON games BEGIN
    INSERT INTO games_fts(games_fts, rowid, title, aliases)
    VALUES ('delete', old.id, old.title, coalesce(old.aliases, ''));
END;

CREATE TRIGGER IF NOT EXISTS games_au AFTER UPDATE ON games BEGIN
    INSERT INTO games_fts(games_fts, rowid, title, aliases)
    VALUES ('delete', old.id, old.title, coalesce(old.aliases, ''));
    INSERT INTO games_fts(rowid, title, aliases)
    VALUES (new.id, new.title, coalesce(new.aliases, ''));
END;
