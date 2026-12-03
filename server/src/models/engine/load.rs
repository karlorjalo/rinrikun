//! The load of the engine from the database: the rows, the vectors, the library shows with their
//! AniList rows, and the parts that come only from the catalog.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

use anyhow::{Result, bail};
use nalgebra::DMatrix;

use super::{Engine, entry_key, key_less, next_version};
use crate::models::simcache::SimColumns;
use crate::models::store::{Row, Store};
use crate::support::memo::Resettable;

impl Engine {
    pub fn load(store: &Store) -> Result<Engine> {
        let embeddings = store.embeddings()?;
        let mut rows: Vec<Row> = store.load_rows()?.into_iter().filter(|r| embeddings.contains_key(&r.id)).collect();
        let n = rows.len();
        if n == 0 {
            bail!("the database has no shows with an embedding: run `rinrikun build` first");
        }
        let pos: HashMap<String, usize> = rows.iter().enumerate().map(|(i, r)| (r.id.clone(), i)).collect();
        let dismissed: HashSet<String> = store.dismissed_ids().into_iter().filter(|i| pos.contains_key(i)).collect();
        let answers: Vec<(String, crate::models::store::Answer)> = store.interest().into_iter().filter(|(i, _)| pos.contains_key(i)).collect();
        let interest: BTreeMap<String, i64> = answers.iter().map(|(i, a)| (i.clone(), a.value)).collect();
        let interest_source: HashMap<String, Option<String>> = answers.into_iter().map(|(i, a)| (i, a.source)).collect();
        let has_places = rows.iter().any(|r| r.popularity_place.is_some_and(|p| p != 0.0));

        let dim = embeddings[&rows[0].id].len();
        let mut m = vec![0f32; n * dim];
        for (i, r) in rows.iter().enumerate() {
            let v = &embeddings[&r.id];
            if v.len() != dim {
                bail!("the embedding of {} has {} values, not {dim}", r.id, v.len());
            }
            let norm = v.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>().sqrt().max(1e-9);
            for (k, x) in v.iter().enumerate() {
                m[i * dim + k] = (*x as f64 / norm) as f32;
            }
        }

        // The AniList rows of the library shows: the build connects them (the column library_id)
        let mut duplicate_of = vec![None; n];
        let mut counterparts: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, r) in rows.iter().enumerate() {
            if r.source == "anilist" {
                if let Some(&lib) = r.library_id.as_ref().and_then(|l| pos.get(l)) {
                    duplicate_of[i] = Some(lib);
                    counterparts[lib].push(i);
                    counterparts[i].push(lib);
                }
            }
        }
        for (i, r) in rows.iter().enumerate() {
            if r.source == "library" && !counterparts[i].is_empty() {
                let mut list = counterparts[i].clone();
                list.sort_by(|&a, &b| {
                    let (ka, kb) = (entry_key(&rows[a]), entry_key(&rows[b]));
                    if key_less(&ka, &kb) {
                        std::cmp::Ordering::Less
                    } else if key_less(&kb, &ka) {
                        std::cmp::Ordering::Greater
                    } else {
                        std::cmp::Ordering::Equal
                    }
                });
                counterparts[i] = list;
            }
        }
        // A tier goes to the counterparts that have no tier
        let stored_weights = store.weights()?;
        for (id, tier, weight) in stored_weights.clone() {
            if tier.is_empty() {
                continue;
            }
            if let Some(&i) = pos.get(&id) {
                for c in counterparts[i].clone() {
                    if rows[c].tier.as_deref().is_none_or(|t| t.is_empty()) {
                        rows[c].tier = Some(tier.clone());
                        rows[c].weight = weight;
                    }
                }
            }
        }
        let owned_idx: Vec<usize> = (0..n).filter(|&i| rows[i].owned && duplicate_of[i].is_none()).collect();
        let weights: HashMap<String, f64> = rows.iter().filter(|r| r.tier.is_some()).map(|r| (r.id.clone(), r.weight)).collect();

        // A library row has the vector of its first AniList row
        let mut bridged = m.clone();
        for i in 0..n {
            if rows[i].source == "library" {
                if let Some(&c) = counterparts[i].first() {
                    bridged.copy_within(c * dim..(c + 1) * dim, i * dim);
                }
            }
        }
        // Subtract the mean of the catalog and normalize again
        let unique: Vec<usize> = (0..n).filter(|&i| duplicate_of[i].is_none()).collect();
        let mut center = vec![0f64; dim];
        for &i in &unique {
            for k in 0..dim {
                center[k] += bridged[i * dim + k] as f64;
            }
        }
        for c in center.iter_mut() {
            *c /= unique.len().max(1) as f64;
        }
        let center: Vec<f32> = center.iter().map(|&c| c as f32).collect();
        let mut eff = vec![0f32; n * dim];
        for i in 0..n {
            let row: Vec<f32> = (0..dim).map(|k| bridged[i * dim + k] - center[k]).collect();
            let norm = row.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>().sqrt().max(1e-9);
            for k in 0..dim {
                eff[i * dim + k] = (row[k] as f64 / norm) as f32;
            }
        }

        let load_id = next_version();
        let mut engine = Engine {
            rows,
            pos,
            dismissed,
            interest,
            interest_source,
            has_places,
            manual_count: store.manual_watched_ids().len(),
            stored_weights,
            rec_log: store.rec_log(),
            coords: Vec::new(),
            grid: Vec::new(),
            cell: (1.0, 1.4),
            regions: serde_json::Value::Array(Vec::new()),
            duplicate_of,
            counterparts,
            owned_idx,
            weights,
            dim,
            eff,
            tags: Vec::new(),
            tag_names: Vec::new(),
            taste_mean: Vec::new(),
            taste_solver: DMatrix::zeros(0, 0),
            row_fr: Vec::new(),
            franchise_names: Vec::new(),
            links: Vec::new(),
            entry_row: Vec::new(),
            kind_codes: Vec::new(),
            cache: Resettable::default(),
            sims: SimColumns::default(),
            load_id,
            version: load_id,
            deck_match: Mutex::new(HashMap::new()),
        };
        engine.build_tag_matrix();
        engine.build_taste_model()?;
        engine.build_franchises();
        engine.build_links();
        engine.build_entry_rows();
        engine.build_kind_codes();
        engine.read_layout(store);
        Ok(engine)
    }

    /// The map layout and the areas that the build keeps in the database. A row
    /// without a position is in the middle. The Rust engine does not compute the layout in this phase.
    fn read_layout(&mut self, store: &Store) {
        let n = self.len();
        self.coords = vec![(0.5, 0.5); n];
        self.grid = vec![(0.5, 0.5); n];
        if let Some(layout) = store.layout() {
            for i in 0..n {
                if let Some(&(x, y)) = layout.coords.get(&self.rows[i].id) {
                    self.coords[i] = (x as f32, y as f32);
                }
                if let Some(&(x, y)) = layout.grid.get(&self.rows[i].id) {
                    self.grid[i] = (x as f32, y as f32);
                }
            }
            self.cell = layout.cell;
        }
        // An AniList row of a library show is at the position of the library show
        for i in 0..n {
            if let Some(lib) = self.duplicate_of[i] {
                self.coords[i] = self.coords[lib];
                self.grid[i] = self.grid[lib];
            }
        }
        self.regions = store.regions().unwrap_or(serde_json::Value::Array(Vec::new()));
    }
}
