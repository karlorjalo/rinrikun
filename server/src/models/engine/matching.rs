//! The match of each show in percent, and the shows that are most similar to a show.

use std::collections::HashSet;

use anyhow::{Context, Result};
use rayon::prelude::*;

use super::tier::LeaveOut;
use super::{Engine, watchable};
use crate::models::math::{self, dot};

/// The weight of the predicted tier in the match
const MATCH_TIER_WEIGHT: f64 = 0.25;

impl Engine {
    /// `match_percent`: the match of each row in percent, NaN for a row without a match
    pub fn match_percent(&self) -> Vec<f32> {
        self.cache.get().matches.get_or_compute(|| self.compute_match())
    }

    fn compute_match(&self) -> Vec<f32> {
        let n = self.len();
        let mut out = vec![f32::NAN; n];
        let owned = self.owned_franchises();
        let unique = self.unique_rows();
        let cand: Vec<usize> = unique
            .iter()
            .copied()
            .filter(|&j| {
                let r = &self.rows[j];
                let f = self.row_fr[j];
                !r.owned
                    && watchable(r)
                    && !self.refused(&r.id)
                    && (owned.contains(&f) || (self.entry_row[f] == Some(j) && !self.interest.contains_key(&r.id)))
            })
            .collect();
        if cand.is_empty() || self.owned_idx.is_empty() {
            return out;
        }
        let in_cand: HashSet<usize> = cand.iter().copied().collect();
        let extra: Vec<usize> = unique.iter().copied().filter(|j| !in_cand.contains(j)).collect();
        let content = self.content(&cand, &extra);
        let predicted = self.predicted_tier(&cand, LeaveOut::Nothing);
        let z = math::zscore(&predicted);
        let scores: Vec<f64> = content.scores.iter().zip(&z).map(|(s, p)| (s + MATCH_TIER_WEIGHT * p) as f32 as f64).collect();
        // The reference: the franchises that the user does not have
        let new: Vec<f64> = cand.iter().zip(&scores).filter(|(j, _)| !owned.contains(&self.row_fr[**j])).map(|(_, &s)| s).collect();
        let mut reference = if new.is_empty() { scores.clone() } else { new };
        reference.sort_by(f64::total_cmp);
        let percent = |s: f64| (100.0 * math::count_below(&reference, s) as f64 / reference.len() as f64) as f32;
        for (k, &j) in cand.iter().enumerate() {
            out[j] = percent(scores[k]);
        }
        if !extra.is_empty() {
            let extra_predicted = self.predicted_tier(&extra, LeaveOut::Franchise);
            let scaled = math::scale_like(&predicted, &extra_predicted);
            for (k, &j) in extra.iter().enumerate() {
                out[j] = percent((content.extra_scores[k] + MATCH_TIER_WEIGHT * scaled[k]) as f32 as f64);
            }
        }
        // An AniList row of a library show has the match of the library show
        for i in 0..n {
            if let Some(lib) = self.duplicate_of[i] {
                out[i] = out[lib];
            }
        }
        out
    }

    /// `similar_to`: the k shows that are most similar to a show, with their similarity
    pub fn similar_to(&self, id: &str, k: usize) -> Result<Vec<(usize, f32)>> {
        let &i = self.pos.get(id).with_context(|| format!("unknown id {id}"))?;
        let sims: Vec<f32> = (0..self.len()).into_par_iter().map(|j| dot(self.eff_row(j), self.eff_row(i))).collect();
        let order = math::argsort_desc(&sims.iter().map(|&s| s as f64).collect::<Vec<_>>());
        let exclude: HashSet<usize> = std::iter::once(i).chain(self.counterparts[i].iter().copied()).collect();
        Ok(order.into_iter().filter(|j| !exclude.contains(j)).take(k).map(|j| (j, sims[j])).collect())
    }
}
