//! The database of the shows (SQLite): the shows, the data of the user, the map, and the log of
//! the lists. The build writes the shows and the map (commands/build/writer.rs). The server reads
//! them (read.rs), and it writes the data of the user (write.rs).

mod read;
mod write;

use std::collections::HashMap;

use rusqlite::Connection;
use serde_json::{Map, Value};

/// The columns of the shows table that the build writes (store.COLUMNS), in their order
pub const COLUMNS: [&str; 26] = [
    "id", "source", "title", "title_native", "year", "format", "genres", "tags", "tag_ranks", "studios",
    "overview", "score", "owned", "tmdbid", "anilist_id", "poster", "relations", "recommendations",
    "library_id", "provider_ids", "seasons", "added_at", "status", "episodes", "title_english",
    "popularity_place",
];

/// One show of the database
#[derive(Clone, Debug)]
pub struct Row {
    pub id: String,
    pub source: String,
    /// All columns as the API gives them: the JSON columns are parsed. It also has
    /// "manual_watched", "tier" and "weight".
    pub data: Map<String, Value>,
    /// The user has the show: it is in the library, or the user marked it as watched by hand
    pub owned: bool,
    pub manual_watched: bool,
    pub tier: Option<String>,
    pub weight: f64,
    pub anilist_id: Option<i64>,
    pub library_id: Option<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub title: Option<String>,
    pub title_native: Option<String>,
    pub year: Option<f64>,
    pub episodes: Option<f64>,
    pub score: Option<f64>,
    pub popularity_place: Option<f64>,
    pub tags: Vec<String>,
    /// The rank of each tag. None is a missing rank.
    pub tag_ranks: Vec<Option<f64>>,
    pub genres: Vec<String>,
    /// The AniList ids of the related anime (sequel, prequel, side story)
    pub relations: Vec<i64>,
    /// The AniList user recommendations: (AniList id, rating)
    pub recommendations: Vec<(i64, f64)>,
}

/// An answer of the Discover deck
#[derive(Clone, Debug)]
pub struct Answer {
    pub value: i64,
    pub source: Option<String>,
}

/// One show of the log of the recommendations
#[derive(Clone, Debug)]
pub struct LogEntry {
    pub id: String,
    pub first_seen: String,
    pub best_rank: i64,
    pub kinds: Option<String>,
}

/// The map layout that the build keeps in the database
pub struct Layout {
    pub coords: HashMap<String, (f64, f64)>,
    pub grid: HashMap<String, (f64, f64)>,
    pub cell: (f64, f64),
}

pub struct Store {
    con: Connection,
}

/// A value as a number. A text with a number is a number too.
pub fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// True for a value that is not empty, not 0 and not null
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}
