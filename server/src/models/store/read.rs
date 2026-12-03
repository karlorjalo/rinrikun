//! The reads of the database: the shows with their columns, the data of the user, the
//! embeddings, and the map layout.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Number, Value};

use super::{Answer, COLUMNS, Layout, LogEntry, Row, Store, number, truthy};

/// The columns that hold JSON, with the value for a row that has no data
const JSON_COLUMNS: [(&str, bool); 8] = [
    // (name, the empty value is a map and not a list)
    ("genres", false),
    ("tags", false),
    ("tag_ranks", false),
    ("studios", false),
    ("relations", false),
    ("recommendations", false),
    ("provider_ids", true),
    ("seasons", false),
];

/// A value of the database as JSON
fn to_json(value: SqlValue) -> Value {
    match value {
        SqlValue::Null | SqlValue::Blob(_) => Value::Null,
        SqlValue::Integer(v) => Value::Number(v.into()),
        SqlValue::Real(v) => Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null),
        SqlValue::Text(v) => Value::String(v),
    }
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Null => None,
        other => Some(other.to_string()),
    }
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map(|items| items.iter().filter_map(text).collect()).unwrap_or_default()
}

impl Store {
    /// Open the database without the right to change it
    pub fn open_read_only(path: &Path) -> Result<Store> {
        let con = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .with_context(|| format!("cannot open the database {}", path.display()))?;
        Ok(Store { con })
    }

    fn ids(&self, sql: &str) -> HashSet<String> {
        // A database from an older version does not have each table
        let Ok(mut statement) = self.con.prepare(sql) else { return HashSet::new() };
        let Ok(rows) = statement.query_map([], |row| row.get::<_, String>(0)) else { return HashSet::new() };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn manual_watched_ids(&self) -> HashSet<String> {
        self.ids("SELECT id FROM watched_manual")
    }

    pub fn dismissed_ids(&self) -> HashSet<String> {
        self.ids("SELECT id FROM dismissed")
    }

    /// The answers of the Discover deck, by the id of the show
    pub fn interest(&self) -> HashMap<String, Answer> {
        let Ok(mut statement) = self.con.prepare("SELECT id, value, source FROM interest") else { return HashMap::new() };
        let Ok(rows) = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, Answer { value: row.get(1)?, source: row.get(2)? }))
        }) else {
            return HashMap::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    /// The log of the recommendations, in the order of the table
    pub fn rec_log(&self) -> Vec<LogEntry> {
        let Ok(mut statement) = self.con.prepare("SELECT id, first_seen, last_seen, best_rank, days, kinds FROM rec_log") else {
            return Vec::new();
        };
        let Ok(rows) = statement.query_map([], |row| {
            Ok(LogEntry { id: row.get(0)?, first_seen: row.get(1)?, best_rank: row.get(3)?, kinds: row.get(5)? })
        }) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    /// The tiers: (id, tier, weight), in the order of the table. The order decides which tier a
    /// counterpart gets.
    pub fn weights(&self) -> Result<Vec<(String, String, f64)>> {
        let mut statement = self.con.prepare("SELECT id, tier, weight FROM show_weights")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The shows, in the order of their ids
    pub fn load_rows(&self) -> Result<Vec<Row>> {
        let manual = self.manual_watched_ids();
        let weights: HashMap<String, (String, f64)> =
            self.weights()?.into_iter().map(|(id, tier, weight)| (id, (tier, weight))).collect();
        // A database from an older version does not have the newest columns
        let existing: HashSet<String> = {
            let mut statement = self.con.prepare("PRAGMA table_info(shows)")?;
            let names = statement.query_map([], |row| row.get::<_, String>(1))?;
            names.collect::<rusqlite::Result<_>>()?
        };
        let names: Vec<&str> = COLUMNS.iter().copied().filter(|c| existing.contains(*c)).collect();
        let sql = format!("SELECT {} FROM shows ORDER BY id", names.join(","));
        let mut statement = self.con.prepare(&sql)?;
        let mut cursor = statement.query([])?;
        let mut out = Vec::new();
        while let Some(record) = cursor.next()? {
            let mut data = Map::new();
            for column in COLUMNS {
                data.insert(column.to_string(), Value::Null);
            }
            for (n, name) in names.iter().enumerate() {
                data.insert(name.to_string(), to_json(record.get::<_, SqlValue>(n)?));
            }
            for (column, is_map) in JSON_COLUMNS {
                let parsed = match data.get(column) {
                    Some(Value::String(s)) if !s.is_empty() => serde_json::from_str(s).unwrap_or(Value::Null),
                    _ => Value::Null,
                };
                let empty = if is_map { Value::Object(Map::new()) } else { Value::Array(Vec::new()) };
                data.insert(column.to_string(), if parsed.is_null() { empty } else { parsed });
            }
            let id = text(&data["id"]).unwrap_or_default();
            let is_manual = manual.contains(&id);
            let owned = truthy(&data["owned"]) || is_manual;
            data.insert("owned".into(), Value::from(owned as i64));
            data.insert("manual_watched".into(), Value::from(is_manual as i64));
            let (tier, weight) = match weights.get(&id) {
                Some((tier, weight)) => (Some(tier.clone()), *weight),
                None => (None, 1.0),
            };
            data.insert("tier".into(), tier.clone().map(Value::String).unwrap_or(Value::Null));
            data.insert("weight".into(), Value::from(weight));
            let ranks = data["tag_ranks"]
                .as_array()
                .map(|items| items.iter().map(number).collect())
                .unwrap_or_default();
            let relations = data["relations"].as_array().map(|items| items.iter().filter_map(|v| v.as_i64()).collect()).unwrap_or_default();
            let recommendations = data["recommendations"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|pair| {
                            let pair = pair.as_array()?;
                            Some((pair.first()?.as_i64()?, number(pair.get(1)?)?))
                        })
                        .collect()
                })
                .unwrap_or_default();
            out.push(Row {
                source: text(&data["source"]).unwrap_or_default(),
                owned,
                manual_watched: is_manual,
                tier,
                weight,
                anilist_id: data["anilist_id"].as_i64().or_else(|| number(&data["anilist_id"]).map(|v| v as i64)),
                library_id: text(&data["library_id"]).filter(|s| !s.is_empty()),
                format: text(&data["format"]),
                status: text(&data["status"]),
                title: text(&data["title"]),
                title_native: text(&data["title_native"]),
                year: number(&data["year"]),
                episodes: number(&data["episodes"]),
                score: number(&data["score"]),
                popularity_place: number(&data["popularity_place"]),
                tags: strings(&data["tags"]),
                tag_ranks: ranks,
                genres: strings(&data["genres"]),
                relations,
                recommendations,
                id,
                data,
            });
        }
        Ok(out)
    }

    /// The embedding of each show that has one
    pub fn embeddings(&self) -> Result<HashMap<String, Vec<f32>>> {
        let mut statement = self.con.prepare("SELECT id, embedding FROM shows WHERE embedding IS NOT NULL")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)))?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, blob) = row?;
            if blob.is_empty() {
                continue;
            }
            let values = blob.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            out.insert(id, values);
        }
        Ok(out)
    }

    /// The map layout that the build keeps in the database, or None
    pub fn layout(&self) -> Option<Layout> {
        let cell: String = self.con.query_row("SELECT value FROM meta WHERE key='layout_cell'", [], |row| row.get(0)).ok()?;
        let (width, height) = cell.split_once(',')?;
        let read = |table: &str| -> Option<HashMap<String, (f64, f64)>> {
            let mut statement = self.con.prepare(&format!("SELECT id, x, y FROM {table}")).ok()?;
            let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, (row.get(1)?, row.get(2)?)))).ok()?;
            Some(rows.filter_map(|r| r.ok()).collect())
        };
        Some(Layout { coords: read("layout")?, grid: read("layout_grid")?, cell: (width.parse().ok()?, height.parse().ok()?) })
    }

    /// The areas of the map that the build keeps in the database, if they are for the layout of now
    pub fn regions(&self) -> Option<Value> {
        let value = |key: &str| -> Option<String> { self.con.query_row("SELECT value FROM meta WHERE key=?", [key], |row| row.get(0)).ok() };
        if value("regions_signature")? != value("layout_signature")? {
            return None;
        }
        serde_json::from_str(&value("regions")?).ok()
    }
}
