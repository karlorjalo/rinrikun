//! The engine: the data of all shows and the formulas of the recommender. A name in backticks
//! (`_liked`) is the name of the function in the first version of the app (Python), which was the
//! reference of this code. The git history of that version tells why each formula is as it is.
//!
//! The files of this folder:
//!
//!   - load.rs: the load of the engine from the database
//!   - tags.rs, taste.rs, franchises.rs: the parts that come only from the catalog
//!   - tier.rs: the tier model and the tier guess
//!   - content.rs: the content score
//!   - matching.rs: the match in percent, and the similar shows

mod content;
mod franchises;
mod load;
mod matching;
mod tags;
mod taste;
mod tier;

pub use tier::{LeaveOut, tier_value};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use nalgebra::DMatrix;

use crate::models::math::Sparse;
use crate::models::simcache::SimColumns;
use crate::models::store::{LogEntry, Row};
use crate::support::memo::{Memo, Resettable};

/// `_watchable`: the show can be a recommendation. It is released, and it is not a music video.
pub fn watchable(row: &Row) -> bool {
    row.status.as_deref() != Some("NOT_YET_RELEASED") && row.format.as_deref() != Some("music")
}

/// `_entry_key`: the order that puts the entry point of a franchise first
fn entry_key(row: &Row) -> (bool, u8, f64, String) {
    let format_rank = match row.format.as_deref() {
        Some("tv") | Some("series") => 0,
        Some("tv_short") | Some("ona") => 1,
        _ => 2,
    };
    let year = match row.year {
        Some(y) if y != 0.0 => y,
        _ => 9999.0,
    };
    (!watchable(row), format_rank, year, row.id.clone())
}

fn key_less(a: &(bool, u8, f64, String), b: &(bool, u8, f64, String)) -> bool {
    (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)).then_with(|| a.3.cmp(&b.3)).is_lt()
}

/// The results of the model that the engine keeps until the data of the user changes. Requests
/// at the same time wait for one computation of a value (see support/memo.rs). The engine
/// forgets all of them at the same time (`clear_cache` puts a new, empty Cache in place).
#[derive(Default)]
struct Cache {
    matches: Memo<Vec<f32>>,
    guesses: Memo<Vec<f32>>,
}

/// The numbers of the versions of the data: one counter for the whole program, thus two engines
/// never have the same number
static VERSIONS: AtomicU64 = AtomicU64::new(1);

fn next_version() -> u64 {
    VERSIONS.fetch_add(1, Ordering::Relaxed)
}

pub struct Engine {
    pub rows: Vec<Row>,
    pub pos: HashMap<String, usize>,
    /// The shows that the user removed from the recommendations
    pub dismissed: HashSet<String>,
    /// The answers of the Discover deck (1 = interested, 0 = not interested), in the order of the ids
    pub interest: BTreeMap<String, i64>,
    /// The source of each answer: "deck" or "page"
    pub interest_source: HashMap<String, Option<String>>,
    pub has_places: bool,
    /// The number of the shows that the user marked as watched by hand, as the database has them
    pub manual_count: usize,
    /// The tiers as the database has them: (id, tier, weight)
    pub stored_weights: Vec<(String, String, f64)>,
    /// The log of the recommendations
    pub rec_log: Vec<LogEntry>,
    /// The map position and the grid cell of each row, and the size of a cell
    pub coords: Vec<(f32, f32)>,
    pub grid: Vec<(f32, f32)>,
    pub cell: (f64, f64),
    /// The named areas of the map, as the build keeps them in the database
    pub regions: serde_json::Value,
    /// For an AniList row of a library show: the library row
    pub duplicate_of: Vec<Option<usize>>,
    /// The rows that are the same show as the row: the AniList rows of a library row, and the
    /// library row of an AniList row
    pub counterparts: Vec<Vec<usize>>,
    /// The shows of the user, without the AniList rows of the library shows
    pub owned_idx: Vec<usize>,
    /// The weight of each row that has a tier
    pub weights: HashMap<String, f64>,
    pub dim: usize,
    /// The centered and normalized embeddings, `dim` values for each row
    pub eff: Vec<f32>,
    /// The TF-IDF vector of the tags and the genres of each row
    pub tags: Vec<Sparse>,
    pub tag_names: Vec<String>,
    taste_mean: Vec<f64>,
    taste_solver: DMatrix<f64>,
    /// The franchise of each row, as a position in `franchise_names`
    pub row_fr: Vec<usize>,
    pub franchise_names: Vec<String>,
    /// The franchises with a link to each franchise, and the weights of the links
    pub links: Vec<(Vec<usize>, Vec<f32>)>,
    /// The entry point of each franchise
    pub entry_row: Vec<Option<usize>>,
    /// The group of each row for the year, the format, the number of episodes and the crowd score. -1 = not known.
    pub kind_codes: Vec<[i64; 4]>,
    cache: Resettable<Cache>,
    /// The text similarity of each show to the liked shows and the D shows (models/simcache.rs). The
    /// vectors do not change while this engine lives, thus a change of the user does not clear it.
    sims: SimColumns,
    /// The number that this engine got at its load, and the number of the data of the user as it
    /// is now (see `load_id` and `version`)
    load_id: u64,
    version: u64,
    /// The match of each card that the Discover deck gave, until the user answers it
    pub deck_match: Mutex<HashMap<String, f32>>,
}

impl Engine {
    /// Forget the match and the tier guess: the data of the user changed. The similarity columns
    /// stay: they do not depend on the user.
    pub fn clear_cache(&self) {
        self.cache.reset();
    }

    /// A number for the data of the user as it is now. It is different after each change of
    /// that data, and for each loaded engine. The engine does not use the number: the server
    /// keeps answers for one version (app/answers.rs).
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The number that this engine got at its load. It stays the same while the engine lives.
    pub fn load_id(&self) -> u64 {
        self.load_id
    }

    /// The data of the user changed: the engine gets a new version
    pub(super) fn new_version(&mut self) {
        self.version = next_version();
    }

    /// The number of similarity columns that the engine keeps (for the timing command)
    pub(crate) fn sim_column_count(&self) -> usize {
        self.sims.len()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn eff_row(&self, i: usize) -> &[f32] {
        &self.eff[i * self.dim..(i + 1) * self.dim]
    }

    pub fn is_duplicate(&self, i: usize) -> bool {
        self.duplicate_of[i].is_some()
    }

    /// The rows that are not AniList rows of a library show
    pub fn unique_rows(&self) -> Vec<usize> {
        (0..self.len()).filter(|&i| !self.is_duplicate(i)).collect()
    }

    /// `_tag_source`: the row that supplies the tags and the AniList data of row i
    pub fn tag_source(&self, i: usize) -> usize {
        if self.rows[i].source == "library" {
            if let Some(&c) = self.counterparts[i].first() {
                return c;
            }
        }
        i
    }

    /// `other_titles`: the titles of a row that are not its two main titles, for the search
    pub fn other_titles(&self, j: usize) -> Vec<String> {
        let r = &self.rows[j];
        let text = |row: usize, key: &str| self.rows[row].data.get(key).and_then(|v| v.as_str()).map(str::to_string);
        let mut names = vec![text(j, "title_english")];
        if r.source == "library" {
            for &other in &self.counterparts[j] {
                names.extend([text(other, "title"), text(other, "title_english"), text(other, "title_native")]);
            }
        }
        let key = |s: &str| s.trim().to_lowercase();
        let mut seen: Vec<String> = vec![key(&text(j, "title").unwrap_or_default()), key(&text(j, "title_native").unwrap_or_default())];
        let mut out = Vec::new();
        for name in names.into_iter().flatten() {
            let name = name.trim().to_string();
            if !name.is_empty() && !seen.contains(&name.to_lowercase()) {
                seen.push(name.to_lowercase());
                out.push(name);
            }
        }
        out
    }

    /// `_refused`: the user removed the show, or answered "not interested"
    pub fn refused(&self, id: &str) -> bool {
        self.dismissed.contains(id) || self.interest.get(id) == Some(&0)
    }

    /// `_dismissed_rows`: the rows that the user removed and does not have
    pub fn dismissed_rows(&self) -> Vec<usize> {
        let mut ids: Vec<&String> = self.dismissed.iter().collect();
        ids.sort();
        ids.into_iter()
            .map(|id| self.pos[id])
            .filter(|&i| !self.rows[i].owned && !self.is_duplicate(i))
            .collect()
    }

    pub fn owned_franchises(&self) -> HashSet<usize> {
        self.owned_idx.iter().map(|&i| self.row_fr[i]).collect()
    }

    /// `_liked`: the shows of the user that describe what the user likes, with their weights
    pub fn liked(&self) -> (Vec<usize>, Vec<f32>) {
        let liked: Vec<usize> =
            self.owned_idx.iter().copied().filter(|&i| self.weights.get(&self.rows[i].id).copied().unwrap_or(0.0) >= 1.0).collect();
        if !liked.is_empty() {
            let w = liked.iter().map(|&i| self.weights[&self.rows[i].id] as f32).collect();
            return (liked, w);
        }
        let mut liked: Vec<usize> =
            self.owned_idx.iter().copied().filter(|&i| !matches!(self.rows[i].tier.as_deref(), Some("C") | Some("D"))).collect();
        if liked.is_empty() {
            liked = self.owned_idx.clone();
        }
        let w = vec![1f32; liked.len()];
        (liked, w)
    }
}
