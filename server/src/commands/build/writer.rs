//! The database with the right to change it, for the build: the tables, the rows of the shows,
//! the embeddings and the map layout.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, params};
use serde_json::Value;

use super::pyjson::{self, dumps, dumps_ordered};
use super::{ShowRow, layout};

/// The tables of store.py (SCHEMA)
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS shows (id TEXT PRIMARY KEY, source TEXT, title TEXT, title_native TEXT, year INTEGER,
  format TEXT, genres TEXT, tags TEXT, tag_ranks TEXT, studios TEXT, overview TEXT, score REAL, owned INTEGER,
  tmdbid TEXT, anilist_id INTEGER, poster TEXT, text_hash TEXT, embedding BLOB);
CREATE TABLE IF NOT EXISTS watched_manual (id TEXT PRIMARY KEY, created_at TEXT DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS show_weights (id TEXT PRIMARY KEY, tier TEXT NOT NULL, weight REAL NOT NULL, updated_at TEXT DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS dismissed (id TEXT PRIMARY KEY, created_at TEXT DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS interest (id TEXT PRIMARY KEY, value INTEGER NOT NULL, match REAL, source TEXT, created_at TEXT DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS layout (id TEXT PRIMARY KEY, x REAL NOT NULL, y REAL NOT NULL);
CREATE TABLE IF NOT EXISTS layout_grid (id TEXT PRIMARY KEY, x REAL NOT NULL, y REAL NOT NULL);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS rec_log (id TEXT PRIMARY KEY, first_seen TEXT NOT NULL, last_seen TEXT NOT NULL, best_rank INTEGER NOT NULL, days INTEGER NOT NULL, kinds TEXT);
";

/// A JSON number or text as a value of SQLite: a whole number is an INTEGER, another number a REAL
fn sql(value: &Option<Value>) -> SqlValue {
    match value {
        None | Some(Value::Null) => SqlValue::Null,
        Some(Value::Bool(b)) => SqlValue::Integer(*b as i64),
        Some(Value::Number(n)) => n.as_i64().map(SqlValue::Integer).unwrap_or_else(|| SqlValue::Real(n.as_f64().unwrap_or(0.0))),
        Some(Value::String(s)) => SqlValue::Text(s.clone()),
        Some(other) => SqlValue::Text(other.to_string()),
    }
}

fn text(value: &Option<String>) -> SqlValue {
    value.clone().map(SqlValue::Text).unwrap_or(SqlValue::Null)
}

/// The database with the right to change it, with the tables and the columns of store.py
pub(super) struct Writer {
    con: Connection,
}

impl Writer {
    pub(super) fn open(path: &Path) -> Result<Writer> {
        let con = Connection::open(path).with_context(|| format!("cannot open the database {}", path.display()))?;
        // The server can write at the same time: wait for its lock
        con.busy_timeout(std::time::Duration::from_secs(30))?;
        con.execute_batch(SCHEMA)?;
        // Older databases do not have the columns that later features added
        let columns: HashSet<String> = {
            let mut statement = con.prepare("PRAGMA table_info(shows)")?;
            let names = statement.query_map([], |row| row.get::<_, String>(1))?;
            names.collect::<rusqlite::Result<_>>()?
        };
        for column in ["relations", "recommendations", "library_id", "provider_ids", "seasons", "added_at", "status", "episodes", "title_english", "popularity_place"] {
            if !columns.contains(column) {
                let kind = if column == "episodes" || column == "popularity_place" { "INTEGER" } else { "TEXT" };
                con.execute_batch(&format!("ALTER TABLE shows ADD COLUMN {column} {kind}"))?;
            }
        }
        Ok(Writer { con })
    }

    fn weights(&self) -> Result<HashMap<String, (String, f64)>> {
        let mut statement = self.con.prepare("SELECT id, tier, weight FROM show_weights")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, (row.get::<_, String>(1)?, row.get::<_, f64>(2)?))))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// `copy_weight`: give the tier of one show to a show that has no tier
    pub(super) fn copy_weight(&self, from: &str, to: &str) -> Result<bool> {
        let weights = self.weights()?;
        let (Some((tier, weight)), false) = (weights.get(from), weights.contains_key(to)) else { return Ok(false) };
        self.con.execute(
            "INSERT OR REPLACE INTO show_weights (id, tier, weight, updated_at) VALUES (?1, ?2, ?3, datetime('now'))",
            params![to, tier.to_uppercase(), weight],
        )?;
        Ok(true)
    }

    /// `delete_library_rows_except`: delete the library rows that the library does not have now.
    /// The tier of such a show stays: if the show comes back with the same id, it has its tier again.
    pub(super) fn delete_library_rows_except(&self, keep: &HashSet<&str>) -> Result<usize> {
        let ids: Vec<String> = {
            let mut statement = self.con.prepare("SELECT id FROM shows WHERE source='library'")?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let gone: Vec<&String> = ids.iter().filter(|id| !keep.contains(id.as_str())).collect();
        for id in &gone {
            self.con.execute("DELETE FROM shows WHERE id=?1", [id])?;
        }
        Ok(gone.len())
    }

    pub(super) fn manual_watched_ids(&self) -> Result<HashSet<String>> {
        let mut statement = self.con.prepare("SELECT id FROM watched_manual")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// `upsert_rows`: a new row is added, a row that is there gets the new values (not its
    /// text_hash and its embedding)
    pub(super) fn upsert_rows(&mut self, rows: &[&ShowRow]) -> Result<()> {
        let columns = crate::models::store::COLUMNS;
        let updates: Vec<String> = columns.iter().filter(|c| **c != "id" && **c != "source").map(|c| format!("{c}=excluded.{c}")).collect();
        let statement = format!(
            "INSERT INTO shows ({}) VALUES ({}) ON CONFLICT(id) DO UPDATE SET {}",
            columns.join(","),
            (1..=columns.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(","),
            updates.join(", ")
        );
        let change = self.con.transaction()?;
        {
            let mut insert = change.prepare(&statement)?;
            for r in rows {
                let list = |items: &[String]| SqlValue::Text(dumps(&Value::from(items.to_vec())));
                let numbers = |items: &[i64]| SqlValue::Text(dumps(&Value::from(items.to_vec())));
                let values: [SqlValue; 26] = [
                    SqlValue::Text(r.id.clone()),
                    SqlValue::Text(r.source.clone()),
                    SqlValue::Text(r.title.clone()),
                    SqlValue::Text(r.title_native.clone()),
                    sql(&r.year),
                    text(&r.format),
                    list(&r.genres),
                    list(&r.tags),
                    numbers(&r.tag_ranks),
                    list(&r.studios),
                    SqlValue::Text(r.overview.clone()),
                    sql(&r.score),
                    SqlValue::Integer(r.owned),
                    text(&r.tmdbid),
                    r.anilist_id.map(SqlValue::Integer).unwrap_or(SqlValue::Null),
                    text(&r.poster),
                    numbers(&r.relations),
                    SqlValue::Text(dumps(&Value::from(r.recommendations.iter().map(|&(a, b)| Value::from(vec![a, b])).collect::<Vec<_>>()))),
                    text(&r.library_id),
                    SqlValue::Text(r.provider_ids.as_ref().map(dumps_ordered).unwrap_or_else(|| "{}".into())),
                    numbers(&r.seasons),
                    text(&r.added_at),
                    text(&r.status),
                    sql(&r.episodes),
                    text(&r.title_english),
                    r.popularity_place.map(SqlValue::Integer).unwrap_or(SqlValue::Null),
                ];
                insert.execute(rusqlite::params_from_iter(values.iter()))?;
            }
        }
        change.commit()?;
        Ok(())
    }

    /// The id, the text_hash and "has an embedding" of each row
    pub(super) fn hashes(&self) -> Result<HashMap<String, (Option<String>, bool)>> {
        let mut statement = self.con.prepare("SELECT id, text_hash, embedding IS NOT NULL AND length(embedding) > 0 FROM shows")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, (row.get::<_, Option<String>>(1)?, row.get::<_, bool>(2)?))))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn save_embeddings(&mut self, items: &[(&str, &[f32], String)]) -> Result<()> {
        let change = self.con.transaction()?;
        for (id, vector, hash) in items {
            let blob: Vec<u8> = vector.iter().flat_map(|x| x.to_le_bytes()).collect();
            change.execute("UPDATE shows SET embedding=?1 WHERE id=?2", params![blob, id])?;
            change.execute("UPDATE shows SET text_hash=?1 WHERE id=?2", params![hash, id])?;
        }
        change.commit()?;
        Ok(())
    }

    fn meta(&self, key: &str) -> Option<String> {
        self.con.query_row("SELECT value FROM meta WHERE key=?1", [key], |row| row.get(0)).ok()
    }

    /// The kept layout if its signature is `signature`: the position and the cell of each row, and the size of a cell
    pub(super) fn kept_layout(&self, signature: &str) -> Result<Option<(layout::Kept, (f64, f64))>> {
        if self.meta("layout_signature").as_deref() != Some(signature) {
            return Ok(None);
        }
        let Some(cell) = self.meta("layout_cell") else { return Ok(None) };
        let Some((w, h)) = cell.split_once(',') else { return Ok(None) };
        let read = |table: &str| -> Result<HashMap<String, [f32; 2]>> {
            let mut statement = self.con.prepare(&format!("SELECT id, x, y FROM {table}"))?;
            let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, [row.get::<_, f64>(1)? as f32, row.get::<_, f64>(2)? as f32])))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let coords = read("layout")?;
        let grid = read("layout_grid")?;
        let both = coords.into_iter().filter_map(|(id, p)| grid.get(&id).map(|c| (id, (p, *c)))).collect();
        Ok(Some((both, (w.parse()?, h.parse()?))))
    }

    /// `save_layout` and `save_regions`
    pub(super) fn save_layout(&mut self, map: &layout::Layout) -> Result<()> {
        let Some(signature) = &map.signature else { return Ok(()) };
        let change = self.con.transaction()?;
        change.execute("DELETE FROM layout", [])?;
        change.execute("DELETE FROM layout_grid", [])?;
        {
            let mut position = change.prepare("INSERT INTO layout (id, x, y) VALUES (?1, ?2, ?3)")?;
            let mut cell = change.prepare("INSERT INTO layout_grid (id, x, y) VALUES (?1, ?2, ?3)")?;
            for (id, p, c) in &map.rows {
                position.execute(params![id, p[0] as f64, p[1] as f64])?;
                cell.execute(params![id, c[0] as f64, c[1] as f64])?;
            }
        }
        let set = "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)";
        change.execute(set, params!["layout_signature", signature])?;
        change.execute(set, params!["layout_cell", format!("{},{}", pyjson::float_repr(map.cell.0), pyjson::float_repr(map.cell.1))])?;
        let regions = format!("[{}]", map.regions.iter().map(layout::Region::json).collect::<Vec<_>>().join(", "));
        change.execute(set, params!["regions", regions])?;
        change.execute(set, params!["regions_signature", signature])?;
        change.commit()?;
        Ok(())
    }
}
