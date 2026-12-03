//! The command `rinrikun build`: the weekly rebuild of the catalog.
//!
//!   1. The shows of the Jellyfin library.
//!   2. The most popular anime of AniList, and the anime that the id map and the catalog point to.
//!   3. The connection of the AniList rows to the library rows (the id map, then the titles).
//!   4. The rows in the database. The tiers and the other data of the user stay.
//!   5. The embeddings of the rows whose text changed.
//!   6. The map layout and the named areas of the map.
//!
//! The answers of AniList and the id map stay in anilist_cache and idmap_cache in the project
//! folder: a build asks only for the data that is old or missing.

mod check;
mod embed;
#[cfg(test)]
pub(crate) mod fixture;
mod idmap;
mod jellyfin;
mod layout;
mod matching;
mod pool;
mod pyjson;
mod run;
mod tsne;
mod writer;

pub use check::check;
pub use run::run;

use serde_json::Value;

use pyjson::Ordered;

/// One row of the shows table, as the build makes it
#[derive(Clone, Debug, Default)]
pub struct ShowRow {
    pub id: String,
    pub source: String,
    pub title: String,
    pub title_native: String,
    /// Only an AniList row has this column; a library row writes NULL
    pub title_english: Option<String>,
    pub year: Option<Value>,
    pub format: Option<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub tag_ranks: Vec<i64>,
    pub studios: Vec<String>,
    pub overview: String,
    pub score: Option<Value>,
    pub owned: i64,
    pub tmdbid: Option<String>,
    pub anilist_id: Option<i64>,
    pub poster: Option<String>,
    pub relations: Vec<i64>,
    pub recommendations: Vec<(i64, i64)>,
    pub library_id: Option<String>,
    pub provider_ids: Option<Ordered>,
    pub seasons: Vec<i64>,
    pub added_at: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<Value>,
    pub popularity_place: Option<i64>,
    /// The library rows of the other Jellyfin items of the same show (not a column)
    pub merged_ids: Vec<String>,
}
