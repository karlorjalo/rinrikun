//! The hybrid score: the content score, the crowd links, the tier penalty and the "usual kinds"
//! part. It gives the order of a list of recommendations.

use std::collections::{HashMap, HashSet};

use super::as_f32;
use crate::models::engine::{Engine, LeaveOut};
use crate::models::math;

/// Weight of the AniList user recommendations in the hybrid score
const LINK_WEIGHT: f64 = 0.5;

/// Weight of a show of the user without a tier, as a source of links
const UNRATED_LINK_WEIGHT: f32 = 0.75;

/// The tier penalty starts this number of standard deviations below the mean of the candidates
const TIER_MARGIN: f64 = 0.5;
const TIER_PENALTY: f64 = 1.0;

/// Weight of the "usual kinds" part of the hybrid score
const KIND_WEIGHT: f64 = 1.0;

/// The number of groups of each property of a kind: year, format, number of episodes, crowd score
const KIND_SIZES: [usize; 4] = [7, 7, 6, 2];

/// The result of `_hybrid`
pub struct Hybrid {
    pub scores: Vec<f64>,
    pub best: Vec<usize>,
    pub liked: Vec<usize>,
    /// For a franchise: the liked show with the strongest link to it
    pub link_source: HashMap<usize, usize>,
    /// The score after each part of the formula
    pub stages: Vec<(&'static str, Vec<f64>)>,
}

impl Engine {
    /// `_link_sources`: the shows that give links, with their weights
    pub fn link_sources(&self, liked: &[usize], liked_w: &[f32]) -> (Vec<usize>, Vec<f32>) {
        let liked_set: HashSet<usize> = liked.iter().copied().collect();
        let disliked: HashSet<usize> = self
            .owned_idx
            .iter()
            .filter(|&&i| matches!(self.rows[i].tier.as_deref(), Some("C") | Some("D")))
            .map(|&i| self.row_fr[i])
            .collect();
        let unrated: Vec<usize> = self
            .owned_idx
            .iter()
            .copied()
            .filter(|&i| self.rows[i].tier.is_none() && !liked_set.contains(&i) && !disliked.contains(&self.row_fr[i]))
            .collect();
        let mut rows = liked.to_vec();
        let mut weights = liked_w.to_vec();
        weights.extend(std::iter::repeat_n(UNRATED_LINK_WEIGHT, unrated.len()));
        rows.extend(unrated);
        (rows, weights)
    }

    /// `_link_scores`: the link score of each franchise, and the source show with the strongest link to it
    pub fn link_scores(&self, sources: &[usize], weights: &[f32]) -> (Vec<f32>, HashMap<usize, usize>) {
        let count = self.links.len();
        let mut weight = vec![0f32; count];
        let mut best_row: HashMap<usize, usize> = HashMap::new();
        for (&i, &w) in sources.iter().zip(weights) {
            let f = self.row_fr[i];
            if w > weight[f] {
                weight[f] = w;
                best_row.insert(f, i);
            }
        }
        let mut score = vec![0f32; count];
        let mut strongest = vec![0f32; count];
        let mut strongest_source = vec![usize::MAX; count];
        for f in 0..count {
            if weight[f] == 0.0 {
                continue;
            }
            let (others, link_weights) = &self.links[f];
            for (&g, &lw) in others.iter().zip(link_weights) {
                let value = lw * weight[f];
                score[g] += value;
                if value > strongest[g] {
                    strongest[g] = value;
                    strongest_source[g] = f;
                }
            }
        }
        let source = (0..count).filter(|&g| strongest[g] > 0.0).map(|g| (g, best_row[&strongest_source[g]])).collect();
        (score, source)
    }

    /// `_kind_tables`: for each property, the value of each group and the value for a row without the property
    fn kind_tables(&self, indices: &[usize], owned: &HashSet<usize>) -> Vec<Option<(Vec<f64>, f64)>> {
        let library: Vec<usize> = owned.iter().filter_map(|&f| self.entry_row[f]).collect();
        KIND_SIZES
            .iter()
            .enumerate()
            .map(|(col, &size)| {
                let cand: Vec<i64> = indices.iter().map(|&i| self.kind_codes[i][col]).filter(|&c| c >= 0).collect();
                let lib: Vec<i64> = library.iter().map(|&i| self.kind_codes[i][col]).filter(|&c| c >= 0).collect();
                if cand.is_empty() || lib.is_empty() {
                    return None;
                }
                let count = |codes: &[i64]| {
                    let mut n = vec![0f64; size];
                    for &c in codes {
                        n[c as usize] += 1.0;
                    }
                    n
                };
                let (n_cand, n_lib) = (count(&cand), count(&lib));
                let (sum_cand, sum_lib) = (n_cand.iter().sum::<f64>(), n_lib.iter().sum::<f64>());
                let ratio: Vec<f64> = (0..size)
                    .map(|g| ((n_lib[g] + 0.5) / (sum_lib + 0.5 * size as f64)).ln() - ((n_cand[g] + 0.5) / (sum_cand + 0.5 * size as f64)).ln())
                    .collect();
                let unknown = math::mean(&cand.iter().map(|&c| ratio[c as usize]).collect::<Vec<_>>());
                Some((ratio, unknown))
            })
            .collect()
    }

    /// `_kind_values`: the kind score of each row
    fn kind_values(&self, indices: &[usize], tables: &[Option<(Vec<f64>, f64)>]) -> Vec<f64> {
        let mut total = vec![0f64; indices.len()];
        for (col, table) in tables.iter().enumerate() {
            let Some((ratio, unknown)) = table else { continue };
            for (n, &i) in indices.iter().enumerate() {
                let code = self.kind_codes[i][col];
                total[n] += if code >= 0 { ratio[code as usize] } else { *unknown };
            }
        }
        as_f32(total)
    }

    /// `_hybrid`: the score of each candidate that gives the order of a list
    pub fn hybrid(&self, cand: &[usize], usual: bool, owned: &HashSet<usize>, links: bool) -> Hybrid {
        let content = self.content(cand, &[]);
        let mut scores = as_f32(content.scores);
        let mut stages = vec![("content", scores.clone())];
        let mut link_source = HashMap::new();
        if links {
            let (sources, weights) = self.link_sources(&content.liked, &content.liked_w);
            let (link_score, source) = self.link_scores(&sources, &weights);
            link_source = source;
            let cand_links: Vec<f64> = cand.iter().map(|&j| link_score[self.row_fr[j]] as f64).collect();
            let z = math::zscore(&cand_links);
            scores = as_f32(scores.iter().zip(&z).map(|(s, l)| s + LINK_WEIGHT * l).collect());
            stages.push(("links", scores.clone()));
        }
        let predicted = self.predicted_tier(cand, LeaveOut::Nothing);
        let low: Vec<f64> = math::zscore(&predicted).iter().map(|z| (0f64).max(-z - TIER_MARGIN)).collect();
        scores = as_f32(scores.iter().zip(&low).map(|(s, l)| s - TIER_PENALTY * l).collect());
        if low.iter().any(|&l| l != 0.0) {
            stages.push(("tier", scores.clone()));
        }
        if usual {
            let tables = self.kind_tables(cand, owned);
            let kind = self.kind_values(cand, &tables);
            let z = math::zscore(&kind);
            scores = as_f32(scores.iter().zip(&z).map(|(s, k)| s + KIND_WEIGHT * k).collect());
            stages.push(("kind", scores.clone()));
        }
        Hybrid { scores, best: content.best, liked: content.liked, link_source, stages }
    }
}
