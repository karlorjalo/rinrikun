//! The lists of the engine: the recommendations, the steps of a list, the Discover deck, the
//! review order and the numbers of the answers. A name in backticks is the name of the function
//! in the first version of the app (see engine/mod.rs).
//!
//! The files of this folder:
//!
//!   - hybrid.rs: the score that gives the order of a list
//!   - recommend.rs: the candidates and the lists of recommendations
//!   - steps.rs: the steps from the catalog to a list
//!   - discover.rs, interest.rs: the Discover deck and the numbers of its answers
//!   - review.rs: the order of the Review tab
//!   - random.rs: the random generator of the Discover deck

mod discover;
mod hybrid;
mod interest;
mod random;
mod recommend;
mod review;
mod steps;

pub use random::Random;
pub use recommend::{RecommendOptions, Recommendation};

use std::collections::{BTreeSet, HashSet};

use crate::models::engine::Engine;

/// Round to 3 decimals. A value exactly between two numbers goes to the even digit.
fn round3(x: f64) -> f64 {
    format!("{x:.3}").parse().unwrap_or(x)
}

/// The values as float32 values: the scores of the engine are float32 values
fn as_f32(x: Vec<f64>) -> Vec<f64> {
    x.into_iter().map(|v| v as f32 as f64).collect()
}

impl Engine {
    /// `_refused_ids`: the shows that the user removed, and the shows with the answer "not interested"
    pub fn refused_ids(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.dismissed.iter().cloned().collect();
        out.extend(self.interest.iter().filter(|(_, v)| **v == 0).map(|(id, _)| id.clone()));
        out
    }

    /// `_one_per_franchise`: the first k entries of an order, with one entry for each franchise at most.
    /// With `index_map`, the entries are positions in it.
    pub fn one_per_franchise(&self, order: impl IntoIterator<Item = usize>, k: usize, index_map: Option<&[usize]>) -> Vec<usize> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        if k == 0 {
            return out;
        }
        for j in order {
            let row = index_map.map_or(j, |m| m[j]);
            if seen.insert(self.row_fr[row]) {
                out.push(j);
                if out.len() >= k {
                    break;
                }
            }
        }
        out
    }
}
