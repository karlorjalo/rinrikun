//! The lists of recommendations: the candidates, the list in the order of the hybrid score, the
//! list with more variety, and the list for a seed.

use std::collections::HashSet;

use anyhow::{Context, Result};
use rayon::prelude::*;

use crate::models::engine::{Engine, watchable};
use crate::models::math::{self, dot};

/// The weight of the relevance in the diverse list (maximal marginal relevance)
const DIVERSE_LAMBDA: f64 = 0.65;

/// The options of a list of recommendations
pub struct RecommendOptions<'a> {
    pub k: usize,
    pub seed: Option<&'a str>,
    pub diverse: bool,
    pub new_only: bool,
    pub usual: bool,
    pub links: bool,
}

/// One recommendation
pub struct Recommendation {
    pub row: usize,
    /// The similarity to the seed, for a list with a seed
    pub similarity: Option<f32>,
    pub matched_favorite: Option<String>,
    pub linked_favorite: Option<String>,
    pub franchise_owned: bool,
}

impl Engine {
    /// The candidates of a list: the shows that the user does not have, and for a new franchise only its entry point
    pub fn candidates(&self, skip: &HashSet<usize>, owned: &HashSet<usize>) -> Vec<usize> {
        (0..self.len())
            .filter(|&j| {
                let r = &self.rows[j];
                let f = self.row_fr[j];
                !r.owned
                    && !self.is_duplicate(j)
                    && !skip.contains(&f)
                    && watchable(r)
                    && !self.refused(&r.id)
                    && (owned.contains(&f) || self.entry_row[f] == Some(j))
            })
            .collect()
    }

    /// `_favorite_title`: the title of a liked show for the reason of a recommendation
    pub fn favorite_title(&self, i: usize) -> Option<String> {
        let r = &self.rows[i];
        r.title_native.clone().filter(|t| !t.is_empty()).or_else(|| r.title.clone())
    }

    /// `recommend`: the recommendations. `diverse` gives the list with more variety, `new_only`
    /// leaves out the franchises of the user, `usual` selects the formula "usual kinds", and
    /// `links` adds the crowd links. A list with a seed is in the order of the similarity to the seed.
    pub fn recommend(&self, k: usize, seed: Option<&str>, diverse: bool, new_only: bool, usual: bool, links: bool) -> Result<Vec<Recommendation>> {
        let owned = self.owned_franchises();
        let skip = if new_only { owned.clone() } else { HashSet::new() };
        let mut out = Vec::new();
        if k == 0 {
            return Ok(out);
        }
        if let Some(seed) = seed {
            let &s = self.pos.get(seed).with_context(|| format!("unknown seed id {seed}"))?;
            let sims: Vec<f32> = (0..self.len()).into_par_iter().map(|j| dot(self.eff_row(j), self.eff_row(s))).collect();
            let exclude: HashSet<usize> = std::iter::once(s).chain(self.counterparts[s].iter().copied()).collect();
            let order = math::argsort_desc(&sims.iter().map(|&v| v as f64).collect::<Vec<_>>());
            let allowed = order.into_iter().filter(|&j| {
                let r = &self.rows[j];
                !exclude.contains(&j) && !r.owned && !skip.contains(&self.row_fr[j]) && watchable(r) && !self.refused(&r.id)
            });
            for j in self.one_per_franchise(allowed, k, None) {
                out.push(Recommendation {
                    row: j,
                    similarity: Some(sims[j]),
                    matched_favorite: None,
                    linked_favorite: None,
                    franchise_owned: owned.contains(&self.row_fr[j]),
                });
            }
            return Ok(out);
        }
        let cand = self.candidates(&skip, &owned);
        if cand.is_empty() {
            return Ok(out);
        }
        let hybrid = self.hybrid(&cand, usual, &owned, links);
        let order = if diverse { self.diverse_order(&cand, &hybrid.scores, k) } else {
            self.one_per_franchise(math::argsort_desc(&hybrid.scores), k, Some(&cand))
        };
        for j in order {
            let row = cand[j];
            out.push(Recommendation {
                row,
                similarity: None,
                matched_favorite: self.favorite_title(hybrid.liked[hybrid.best[j]]),
                linked_favorite: hybrid.link_source.get(&self.row_fr[row]).and_then(|&source| self.favorite_title(source)),
                franchise_owned: owned.contains(&self.row_fr[row]),
            });
        }
        Ok(out)
    }

    /// Maximal marginal relevance: balance the score against the similarity to the shows already selected
    fn diverse_order(&self, cand: &[usize], scores: &[f64], k: usize) -> Vec<usize> {
        let (min, max) = scores.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &s| (a.min(s), b.max(s)));
        let span = max - min;
        let base: Vec<f64> = scores.iter().map(|&s| if span > 1e-9 { ((s - min) / span) as f32 as f64 } else { 0.0 }).collect();
        let mut open: Vec<bool> = vec![true; cand.len()];
        let mut nearest = vec![f32::NEG_INFINITY; cand.len()];
        let mut selected: Vec<usize> = Vec::new();
        while selected.len() < k && open.iter().any(|&o| o) {
            let pick = if selected.is_empty() {
                (0..cand.len()).fold(0, |best, j| if base[j] > base[best] { j } else { best })
            } else {
                let mut best: Option<(usize, f64)> = None;
                for j in (0..cand.len()).filter(|&j| open[j]) {
                    let mmr = (DIVERSE_LAMBDA * base[j] - (1.0 - DIVERSE_LAMBDA) * nearest[j] as f64) as f32 as f64;
                    if best.is_none_or(|(_, b)| mmr > b) {
                        best = Some((j, mmr));
                    }
                }
                best.unwrap().0
            };
            selected.push(pick);
            let f = self.row_fr[cand[pick]];
            for j in 0..cand.len() {
                if open[j] && self.row_fr[cand[j]] == f {
                    open[j] = false;
                }
            }
            let picked = self.eff_row(cand[pick]);
            let open_rows: Vec<usize> = (0..cand.len()).filter(|&j| open[j]).collect();
            let sims: Vec<f32> = open_rows.par_iter().map(|&j| dot(self.eff_row(cand[j]), picked)).collect();
            for (&j, &s) in open_rows.iter().zip(&sims) {
                nearest[j] = nearest[j].max(s);
            }
        }
        selected
    }
}
