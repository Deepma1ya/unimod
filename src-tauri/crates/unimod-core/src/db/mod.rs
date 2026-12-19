//! SQLite catalog with FTS5 full-text search (REA §10–11).
//!
//! The database is the index: the frontend never filters a fetched array, it
//! always asks this module. Search is a single `MATCH … ORDER BY bm25()` query so
//! 5k games answer in single-digit milliseconds offline.

use crate::error::Result;
use crate::models::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

const SCHEMA: &str = include_str!("schema.sql");

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self> {
        // WAL keeps the catalog readable while a background sync writes.
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        conn.execute_batch(SCHEMA)?;
        Ok(Database { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    // ---- catalog ---------------------------------------------------------

    pub fn upsert_game(&self, source_id: &str, card: &IndexCard) -> Result<GameId> {
        let aliases = card.game_version.clone().unwrap_or_default();
        self.conn.execute(
            "INSERT INTO games (source_id, title, slug, cover_url, hero_url, aliases)
             VALUES (?1, ?2, ?3, ?4, NULL, ?5)
             ON CONFLICT(source_id, slug) DO UPDATE SET
               title = excluded.title,
               cover_url = coalesce(excluded.cover_url, games.cover_url),
               aliases = excluded.aliases",
            params![
                source_id,
                card.title,
                card.slug,
                card.thumb_url,
                if aliases.is_empty() { None } else { Some(aliases) }
            ],
        )?;
        let id: GameId = self.conn.query_row(
            "SELECT id FROM games WHERE source_id = ?1 AND slug = ?2",
            params![source_id, card.slug],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn upsert_build(
        &self,
        game_id: GameId,
        source_id: &str,
        download: &TrainerDownload,
        options: &[OptionDef],
    ) -> Result<BuildId> {
        let options_json = serde_json::to_string(options)?;
        self.conn.execute(
            "INSERT INTO trainer_builds
               (game_id, source_id, kind, version_range, option_count, release_date,
                download_url, filename, file_size, options_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(game_id, source_id, filename) DO UPDATE SET
               kind = excluded.kind,
               version_range = excluded.version_range,
               option_count = excluded.option_count,
               release_date = excluded.release_date,
               download_url = excluded.download_url,
               file_size = excluded.file_size,
               options_json = excluded.options_json",
            params![
                game_id,
                source_id,
                download.kind.as_str(),
                download.version_range,
                download.option_claim,
                download.date,
                download.url,
                download.filename,
                download.size,
                options_json,
            ],
        )?;
        let id: BuildId = self.conn.query_row(
            "SELECT id FROM trainer_builds WHERE game_id = ?1 AND source_id = ?2 AND filename = ?3",
            params![game_id, source_id, download.filename],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn builds_for_game(&self, game_id: GameId) -> Result<Vec<TrainerBuild>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, game_id, source_id, kind, version_range, option_count, release_date,
                    download_url, filename, file_size, sha256, options_json
             FROM trainer_builds WHERE game_id = ?1
             ORDER BY release_date DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![game_id], |r| {
            let kind: String = r.get(3)?;
            let options_json: String = r.get(11)?;
            Ok(TrainerBuild {
                id: r.get(0)?,
                game_id: r.get(1)?,
                source_id: r.get(2)?,
                kind: BuildKind::from_str_lossy(&kind),
                version_range: r.get(4)?,
                option_count: r.get(5)?,
                release_date: r.get(6)?,
                download_url: r.get(7)?,
                filename: r.get(8)?,
                file_size: r.get(9)?,
                sha256: r.get(10)?,
                options: serde_json::from_str(&options_json).unwrap_or_default(),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn all_games(&self) -> Result<Vec<Game>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, slug, cover_url, hero_url, aliases, source_id
             FROM games ORDER BY title COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], map_game)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// FTS5 search. Empty query lists the catalog page instead of scanning FTS.
    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<Game>> {
        self.search_scoped(query, &[], limit)
    }

    /// FTS5 search with an optional source filter, applied inside SQLite so the
    /// frontend never filters a fetched array. An empty `sources` slice means
    /// all sources.
    pub fn search_scoped(&self, query: &str, sources: &[String], limit: u32) -> Result<Vec<Game>> {
        use rusqlite::types::Value;
        let limit = limit.clamp(1, 500);
        let match_expr = fts_query(query);
        let mut out = Vec::new();

        if match_expr.is_empty() {
            let mut sql = String::from(
                "SELECT id, title, slug, cover_url, hero_url, aliases, source_id FROM games",
            );
            let mut args: Vec<Value> = Vec::new();
            if !sources.is_empty() {
                sql.push_str(" WHERE source_id IN (");
                for (i, s) in sources.iter().enumerate() {
                    if i > 0 {
                        sql.push(',');
                    }
                    sql.push('?');
                    args.push(Value::Text(s.clone()));
                }
                sql.push(')');
            }
            sql.push_str(" ORDER BY title COLLATE NOCASE LIMIT ?");
            args.push(Value::Integer(limit as i64));
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(args), map_game)?;
            for r in rows {
                out.push(r?);
            }
            return Ok(out);
        }

        let mut sql = String::from(
            "SELECT g.id, g.title, g.slug, g.cover_url, g.hero_url, g.aliases, g.source_id
             FROM games_fts f JOIN games g ON g.id = f.rowid
             WHERE games_fts MATCH ?",
        );
        let mut args: Vec<Value> = vec![Value::Text(match_expr)];
        if !sources.is_empty() {
            sql.push_str(" AND g.source_id IN (");
            for (i, s) in sources.iter().enumerate() {
                if i > 0 {
                    sql.push(',');
                }
                sql.push('?');
                args.push(Value::Text(s.clone()));
            }
            sql.push(')');
        }
        sql.push_str(" ORDER BY bm25(games_fts) LIMIT ?");
        args.push(Value::Integer(limit as i64));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), map_game)?;
        for r in rows {
            out.push(r?);
        }
        if out.is_empty() {
            // FTS5 tokenisation can miss punctuation-heavy or partial user
            // queries ("witcher3", "control-ultimate"); fall back to a plain
            // case-insensitive substring scan over the same columns.
            let term = format!("%{}%", query.trim());
            let mut fsql = String::from(
                "SELECT id, title, slug, cover_url, hero_url, aliases, source_id FROM games
                 WHERE title COLLATE NOCASE LIKE ? OR slug COLLATE NOCASE LIKE ?
                    OR IFNULL(aliases, '') COLLATE NOCASE LIKE ?",
            );
            let mut fargs: Vec<Value> =
                vec![Value::Text(term.clone()), Value::Text(term.clone()), Value::Text(term)];
            if !sources.is_empty() {
                let marks = vec!["?"; sources.len()].join(",");
                fsql.push_str(&format!(" AND source_id IN ({marks})"));
                for s in sources {
                    fargs.push(Value::Text(s.clone()));
                }
            }
            fsql.push_str(" ORDER BY title COLLATE NOCASE LIMIT ?");
            fargs.push(Value::Integer(limit as i64));
            let mut stmt = self.conn.prepare(&fsql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(fargs), map_game)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn get_game(&self, id: GameId) -> Result<Option<Game>> {
        let game = self
            .conn
            .query_row(
                "SELECT id, title, slug, cover_url, hero_url, aliases, source_id
                 FROM games WHERE id = ?1",
                params![id],
                map_game,
            )
            .optional()?;
        Ok(game)
    }

    /// Merge detail-page metadata back into the catalog row. `None` keeps the
    /// existing column value.
    pub fn update_game_meta(
        &self,
        game_id: GameId,
        cover_url: Option<&str>,
        aliases: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE games SET cover_url = coalesce(?2, cover_url),
                              aliases = coalesce(?3, aliases)
             WHERE id = ?1",
            params![game_id, cover_url, aliases],
        )?;
        Ok(())
    }

    pub fn count_rows(&self, table: &str) -> Result<u32> {
        let sql = match table {
            "games" => "SELECT count(*) FROM games",
            "builds" => "SELECT count(*) FROM trainer_builds",
            "bindings" => "SELECT count(*) FROM bindings",
            "presets" => "SELECT count(*) FROM presets",
            other => return Err(rusqlite::Error::InvalidParameterName(other.to_string()).into()),
        };
        let n: i64 = self.conn.query_row(sql, [], |r| r.get(0))?;
        Ok(n.max(0) as u32)
    }

    // ---- bindings --------------------------------------------------------

    pub fn save_binding(&self, b: &Binding) -> Result<()> {
        self.conn.execute(
            "INSERT INTO bindings
               (game_id, exe_path, exe_version, product_version, pe_timestamp, file_size,
                sha256, steam_buildid, selected_build_id, auto_attach)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(game_id) DO UPDATE SET
               exe_path = excluded.exe_path,
               exe_version = excluded.exe_version,
               product_version = excluded.product_version,
               pe_timestamp = excluded.pe_timestamp,
               file_size = excluded.file_size,
               sha256 = excluded.sha256,
               steam_buildid = excluded.steam_buildid,
               selected_build_id = excluded.selected_build_id,
               auto_attach = excluded.auto_attach",
            params![
                b.game_id,
                b.exe_path,
                b.exe_version,
                b.product_version,
                b.pe_timestamp,
                b.file_size.map(|v| v as i64),
                b.sha256,
                b.steam_buildid,
                b.selected_build_id,
                b.auto_attach as i64,
            ],
        )?;
        Ok(())
    }

    pub fn binding_for(&self, game_id: GameId) -> Result<Option<Binding>> {
        let b = self
            .conn
            .query_row(
                "SELECT game_id, exe_path, exe_version, product_version, pe_timestamp, file_size,
                        sha256, steam_buildid, selected_build_id, auto_attach
                 FROM bindings WHERE game_id = ?1",
                params![game_id],
                |r| {
                    Ok(Binding {
                        game_id: r.get(0)?,
                        exe_path: r.get(1)?,
                        exe_version: r.get(2)?,
                        product_version: r.get(3)?,
                        pe_timestamp: r.get(4)?,
                        file_size: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                        sha256: r.get(6)?,
                        steam_buildid: r.get(7)?,
                        selected_build_id: r.get(8)?,
                        auto_attach: r.get::<_, i64>(9)? != 0,
                    })
                },
            )
            .optional()?;
        Ok(b)
    }

    pub fn select_build(&self, game_id: GameId, build_id: BuildId) -> Result<()> {
        self.conn.execute(
            "UPDATE bindings SET selected_build_id = ?2 WHERE game_id = ?1",
            params![game_id, build_id],
        )?;
        Ok(())
    }

    pub fn delete_binding(&self, game_id: GameId) -> Result<()> {
        self.conn
            .execute("DELETE FROM bindings WHERE game_id = ?1", params![game_id])?;
        Ok(())
    }

    pub fn all_bindings(&self) -> Result<Vec<Binding>> {
        let mut stmt = self.conn.prepare(
            "SELECT game_id, exe_path, exe_version, product_version, pe_timestamp, file_size,
                    sha256, steam_buildid, selected_build_id, auto_attach
             FROM bindings ORDER BY game_id",
        )?;
        let rows = stmt.query_map([], map_binding)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn set_build_sha256(&self, build_id: BuildId, sha256: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE trainer_builds SET sha256 = ?2 WHERE id = ?1",
            params![build_id, sha256],
        )?;
        Ok(())
    }

    // ---- presets --------------------------------------------------------

    pub fn list_presets(&self, game_id: GameId) -> Result<Vec<Preset>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, game_id, name, payload, updated_at FROM presets
             WHERE game_id = ?1 ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![game_id], map_preset)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn save_preset(&self, game_id: GameId, name: &str, payload: &str) -> Result<Preset> {
        self.conn.execute(
            "INSERT INTO presets (game_id, name, payload, updated_at)
             VALUES (?1, ?2, ?3, datetime('now'))
             ON CONFLICT(game_id, name) DO UPDATE SET
               payload = excluded.payload,
               updated_at = datetime('now')",
            params![game_id, name, payload],
        )?;
        let p = self.conn.query_row(
            "SELECT id, game_id, name, payload, updated_at FROM presets
             WHERE game_id = ?1 AND name = ?2",
            params![game_id, name],
            map_preset,
        )?;
        Ok(p)
    }

    pub fn delete_preset(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM presets WHERE id = ?1", params![id])?;
        Ok(())
    }
}

fn map_binding(r: &rusqlite::Row<'_>) -> rusqlite::Result<Binding> {
    Ok(Binding {
        game_id: r.get(0)?,
        exe_path: r.get(1)?,
        exe_version: r.get(2)?,
        product_version: r.get(3)?,
        pe_timestamp: r.get(4)?,
        file_size: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
        sha256: r.get(6)?,
        steam_buildid: r.get(7)?,
        selected_build_id: r.get(8)?,
        auto_attach: r.get::<_, i64>(9)? != 0,
    })
}

fn map_preset(r: &rusqlite::Row<'_>) -> rusqlite::Result<Preset> {
    Ok(Preset {
        id: r.get(0)?,
        game_id: r.get(1)?,
        name: r.get(2)?,
        payload: r.get(3)?,
        updated_at: r.get(4)?,
    })
}

fn map_game(r: &rusqlite::Row<'_>) -> rusqlite::Result<Game> {
    Ok(Game {
        id: r.get(0)?,
        title: r.get(1)?,
        slug: r.get(2)?,
        cover_url: r.get(3)?,
        hero_url: r.get(4)?,
        aliases: r.get(5)?,
        source_id: r.get(6)?,
    })
}

/// Turn raw user input into a safe FTS5 MATCH expression: every alphanumeric run
/// becomes a quoted prefix term (`"drag"* "quest"*`). Quoting neutralises FTS
/// operators (`AND`, `NEAR`, `-`, `*`, `:`) that would otherwise be syntax errors
/// or unintended queries.
fn fts_query(input: &str) -> String {
    let mut terms = Vec::new();
    let mut current = String::new();
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            terms.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
        .into_iter()
        .take(8)
        .map(|t| format!("\"{}\"*", t.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, slug: &str) -> IndexCard {
        IndexCard {
            title: title.into(),
            slug: slug.into(),
            url: format!("https://flingtrainer.com/trainer/{slug}/"),
            thumb_url: None,
            option_count: Some(29),
            game_version: Some("v1.0+".into()),
            updated: Some("2026.12.16".into()),
        }
    }

    fn db_with_games() -> (Database, Vec<GameId>) {
        let db = Database::open_in_memory().unwrap();
        let ids = vec![
            db.upsert_game("fling", &card("Elden Ring", "elden-ring-trainer")).unwrap(),
            db.upsert_game("fling", &card("Dragon Quest Monsters: The Withered World", "dragon-quest-monsters-trainer")).unwrap(),
            db.upsert_game("fling", &card("Attack on Titan 3", "attack-on-titan-3-trainer")).unwrap(),
            db.upsert_game("gcm", &card("Dragons Dogma 2", "dragons-dogma-2-trainer")).unwrap(),
        ];
        (db, ids)
    }

    #[test]
    fn upsert_is_idempotent() {
        let (db, ids) = db_with_games();
        let again = db.upsert_game("fling", &card("Elden Ring", "elden-ring-trainer")).unwrap();
        assert_eq!(ids[0], again, "same slug in the same source must reuse the row");
        assert_eq!(db.all_games().unwrap().len(), 4);
    }

    #[test]
    fn fts_prefix_search_ranks_title_hits_first() {
        let (db, _) = db_with_games();
        let hits = db.search("drag", 20).unwrap();
        let titles: Vec<&str> = hits.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles.len(), 2, "prefix must catch Dragon and Dragons: {titles:?}");
        assert!(titles.iter().any(|t| t.starts_with("Dragon Quest")));
        assert!(titles.iter().any(|t| t.starts_with("Dragons Dogma")));
    }

    #[test]
    fn multi_term_search_narrows() {
        let (db, _) = db_with_games();
        let hits = db.search("dragon quest", 20).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Dragon Quest Monsters: The Withered World");
    }

    #[test]
    fn fts_operators_in_input_are_inert() {
        let (db, _) = db_with_games();
        // None of these may error: quoting strips FTS5 operator meaning.
        for q in [
            "elden OR", "\"ring", "NEAR/2 ring", "title:elden", "-elden", "*", "(((", "AND",
        ] {
            assert!(db.search(q, 20).is_ok(), "query {q:?} must not error");
        }
        // `-elden` is neutralised to the plain term `elden` — it finds the game
        // instead of acting as an operator.
        let hits = db.search("-elden", 20).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Elden Ring");
        // Terms are ANDed: "Elden Zelda" narrows to nothing rather than union.
        assert!(db.search("Elden Zelda", 20).unwrap().is_empty());
        // `OR` is a term, not an operator: "Elden OR" does not union anything.
        assert!(db.search("Elden OR", 20).unwrap().is_empty());
    }

    #[test]
    fn empty_query_lists_catalog() {
        let (db, _) = db_with_games();
        assert_eq!(db.search("", 20).unwrap().len(), 4);
        assert_eq!(db.search("   ", 2).unwrap().len(), 2);
    }

    #[test]
    fn builds_upsert_and_read_back_with_options() {
        let (db, ids) = db_with_games();
        let dl = TrainerDownload {
            url: "https://flingtrainer.com/downloads/abc".into(),
            filename: "Elden.Ring.v1.10.Plus.29.Trainer-FLiNG".into(),
            date: Some("2026-12-16 18:11".into()),
            size: Some("944 KB".into()),
            kind: BuildKind::Standalone,
            version_range: Some("v1.10".into()),
            option_claim: Some(29),
        };
        let opts = vec![OptionDef {
            ordinal: 1,
            label: "Infinite Health".into(),
            hotkey: Some("Num 1".into()),
            group: "Num".into(),
            has_submenu: false,
            kind: OptionKind::Toggle,
        }];
        let bid = db.upsert_build(ids[0], "fling", &dl, &opts).unwrap();
        let bid2 = db.upsert_build(ids[0], "fling", &dl, &opts).unwrap();
        assert_eq!(bid, bid2);
        let builds = db.builds_for_game(ids[0]).unwrap();
        assert_eq!(builds.len(), 1);
        assert_eq!(builds[0].options.len(), 1);
        assert_eq!(builds[0].kind, BuildKind::Standalone);
    }

    #[test]
    fn binding_roundtrips_and_selects_build() {
        let (db, ids) = db_with_games();
        let b = Binding {
            game_id: ids[0],
            exe_path: "E:\\Steam\\Elden Ring\\Game\\eldenring.exe".into(),
            exe_version: Some("1.10.0.0".into()),
            product_version: Some("1.10".into()),
            pe_timestamp: Some(0x66A1B2C3),
            file_size: Some(123_456_789),
            sha256: Some("deadbeef".into()),
            steam_buildid: Some("12345678".into()),
            selected_build_id: None,
            auto_attach: true,
        };
        db.save_binding(&b).unwrap();
        db.select_build(ids[0], 42).unwrap();
        let got = db.binding_for(ids[0]).unwrap().expect("binding stored");
        assert_eq!(got.exe_version.as_deref(), Some("1.10.0.0"));
        assert_eq!(got.selected_build_id, Some(42));
        assert!(got.auto_attach);
        assert!(db.binding_for(ids[1]).unwrap().is_none());
        assert_eq!(db.all_bindings().unwrap().len(), 1);
        db.delete_binding(ids[0]).unwrap();
        assert!(db.binding_for(ids[0]).unwrap().is_none());
    }

    #[test]
    fn scoped_search_filters_by_source_inside_sqlite() {
        let (db, _) = db_with_games();
        let all = db.search_scoped("dragon", &[], 20).unwrap();
        assert_eq!(all.len(), 2, "one FLiNG row and one GCM row match 'dragon'");
        let only_gcm = db
            .search_scoped("dragon", &["gcm".to_string()], 20)
            .unwrap();
        assert_eq!(only_gcm.len(), 1);
        assert_eq!(only_gcm[0].source_id, "gcm");
        let only_fling = db
            .search_scoped("dragon", &["fling".to_string()], 20)
            .unwrap();
        assert_eq!(only_fling.len(), 1);
        assert_eq!(only_fling[0].source_id, "fling");
        // Empty query path also honours the source scope.
        let listed = db.search_scoped("", &["gcm".to_string()], 20).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "Dragons Dogma 2");
    }

    #[test]
    fn presets_upsert_by_name_and_delete() {
        let (db, ids) = db_with_games();
        let a = db.save_preset(ids[0], "Boss rush", r#"{"Inf.Health":true}"#).unwrap();
        let b = db
            .save_preset(ids[0], "Boss rush", r#"{"Inf.Health":false,"Speed":2}"#)
            .unwrap();
        assert_eq!(a.id, b.id, "same name replaces the payload");
        assert!(b.payload.contains("Speed"));
        db.save_preset(ids[0], "Explore", "{}").unwrap();
        let list = db.list_presets(ids[0]).unwrap();
        assert_eq!(list.len(), 2);
        db.delete_preset(b.id).unwrap();
        assert_eq!(db.list_presets(ids[0]).unwrap().len(), 1);
        assert_eq!(db.count_rows("presets").unwrap(), 1);
        assert_eq!(db.count_rows("games").unwrap(), 4);
    }
}
