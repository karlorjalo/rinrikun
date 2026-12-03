//! The franchises of the catalog: the groups of related shows, the crowd links between them, the
//! entry point of each franchise, and the kind of each row.

use std::collections::{HashMap, HashSet};

use super::{Engine, entry_key, key_less};
use crate::models::math;

/// The limits between the groups of the kinds of a show
const KIND_YEARS: [f64; 6] = [1990.0, 2000.0, 2005.0, 2010.0, 2015.0, 2020.0];
const KIND_EPISODES: [f64; 5] = [2.0, 7.0, 14.0, 27.0, 61.0];
const KIND_SCORES: [f64; 1] = [6.5];

impl Engine {
    /// `_build_franchises`: group the rows into franchises with the AniList relations
    pub(super) fn build_franchises(&mut self) {
        let mut parent: HashMap<i64, i64> = HashMap::new();
        fn find(parent: &mut HashMap<i64, i64>, a: i64) -> i64 {
            parent.entry(a).or_insert(a);
            let mut a = a;
            while parent[&a] != a {
                let grand = parent[&parent[&a]];
                parent.insert(a, grand);
                a = grand;
            }
            a
        }
        for r in &self.rows {
            if let Some(id) = r.anilist_id {
                for &other in &r.relations {
                    // The order of the two finds decides the root of the franchise: find(b) first
                    let root = find(&mut parent, other);
                    let key = find(&mut parent, id);
                    parent.insert(key, root);
                }
            }
        }
        let mut franchise: HashMap<String, String> = HashMap::new();
        for r in &self.rows {
            if let Some(id) = r.anilist_id {
                franchise.insert(r.id.clone(), format!("al:{}", find(&mut parent, id)));
            }
        }
        let mut of_row = Vec::with_capacity(self.len());
        for i in 0..self.len() {
            let id = &self.rows[i].id;
            let name = match franchise.get(id) {
                Some(f) => f.clone(),
                None => {
                    let source = &self.rows[self.tag_source(i)].id;
                    let f = franchise.get(source).cloned().unwrap_or_else(|| id.clone());
                    franchise.insert(id.clone(), f.clone());
                    f
                }
            };
            of_row.push(name);
        }
        let mut names: Vec<String> = of_row.iter().cloned().collect::<HashSet<_>>().into_iter().collect();
        names.sort();
        let index: HashMap<&String, usize> = names.iter().enumerate().map(|(k, f)| (f, k)).collect();
        self.row_fr = of_row.iter().map(|f| index[f]).collect();
        self.franchise_names = names;
    }

    /// `_build_links`: the links between franchises from the AniList user recommendations
    pub(super) fn build_links(&mut self) {
        let count = self.franchise_names.len();
        let mut by_anilist: HashMap<i64, usize> = HashMap::new();
        for (i, r) in self.rows.iter().enumerate() {
            if let Some(id) = r.anilist_id {
                by_anilist.insert(id, self.row_fr[i]);
            }
        }
        let mut directed: HashMap<(usize, usize), f64> = HashMap::new();
        for (i, r) in self.rows.iter().enumerate() {
            let a = self.row_fr[i];
            for &(other, rating) in &r.recommendations {
                if let Some(&b) = by_anilist.get(&other) {
                    if b != a && rating > 0.0 {
                        *directed.entry((a, b)).or_insert(0.0) += rating;
                    }
                }
            }
        }
        let mut pairs: HashMap<(usize, usize), f64> = HashMap::new();
        for (&(a, b), &rating) in &directed {
            let key = if a < b { (a, b) } else { (b, a) };
            let value = pairs.entry(key).or_insert(0.0);
            *value = value.max(rating);
        }
        let mut degree = vec![0f64; count];
        for (&(a, b), &rating) in &pairs {
            degree[a] += rating;
            degree[b] += rating;
        }
        for d in degree.iter_mut() {
            *d = d.max(1.0);
        }
        let mut neighbors: Vec<Vec<(usize, f32)>> = vec![Vec::new(); count];
        for (&(a, b), &rating) in &pairs {
            let weight = (rating / (degree[a] * degree[b]).sqrt()) as f32;
            neighbors[a].push((b, weight));
            neighbors[b].push((a, weight));
        }
        self.links = neighbors
            .into_iter()
            .map(|mut row| {
                row.sort_by_key(|&(b, _)| b);
                (row.iter().map(|&(b, _)| b).collect(), row.iter().map(|&(_, w)| w).collect())
            })
            .collect();
    }

    /// `_build_entry_rows`: the entry point of each franchise
    pub(super) fn build_entry_rows(&mut self) {
        let mut best: Vec<Option<(usize, (bool, u8, f64, String))>> = vec![None; self.franchise_names.len()];
        for j in 0..self.len() {
            if self.is_duplicate(j) {
                continue;
            }
            let key = entry_key(&self.rows[j]);
            let slot = &mut best[self.row_fr[j]];
            if slot.as_ref().is_none_or(|(_, old)| key_less(&key, old)) {
                *slot = Some((j, key));
            }
        }
        self.entry_row = best.into_iter().map(|b| b.map(|(j, _)| j)).collect();
    }

    /// `_build_kind_codes`: the group of each row for each property of its kind
    pub(super) fn build_kind_codes(&mut self) {
        self.kind_codes = (0..self.len())
            .map(|i| {
                let r = &self.rows[self.tag_source(i)];
                let mut codes = [-1i64; 4];
                if r.anilist_id.is_none() {
                    return codes;
                }
                let (year, episodes, score) = (r.year.unwrap_or(0.0), r.episodes.unwrap_or(0.0), r.score.unwrap_or(0.0));
                if year > 0.0 {
                    codes[0] = math::bisect_right(&KIND_YEARS, year);
                }
                codes[1] = match r.format.as_deref().unwrap_or("") {
                    "tv" | "series" => 0,
                    "movie" => 1,
                    "ova" => 2,
                    "ona" => 3,
                    "special" => 4,
                    "tv_short" => 5,
                    _ => 6,
                };
                if episodes > 0.0 {
                    codes[2] = math::bisect_right(&KIND_EPISODES, episodes);
                }
                if score > 0.0 {
                    codes[3] = math::bisect_right(&KIND_SCORES, score);
                }
                codes
            })
            .collect();
    }
}
