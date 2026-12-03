//! The taste model: a ridge regression from the tags of a show to how much the user likes it.

use std::collections::HashMap;

use anyhow::{Context, Result};
use nalgebra::{DMatrix, DVector};

use super::Engine;

/// Strength of the ridge regression of the taste model, relative to the mean variance of one tag
const TASTE_RIDGE: f64 = 1.0;

/// The values that the taste model learns for a disliked show and for the answers of the Discover deck
const TASTE_DISLIKED: f64 = -1.0;
const TASTE_INTERESTED: f64 = 0.5;
const TASTE_NOT_INTERESTED: f64 = -0.5;

impl Engine {
    /// `_build_taste_model`: the part of the taste model that comes only from the catalog
    pub(super) fn build_taste_model(&mut self) -> Result<()> {
        let size = self.tag_size();
        let unique = self.unique_rows();
        let mut mean = vec![0f64; size];
        for &i in &unique {
            for (&c, &v) in self.tags[i].index.iter().zip(&self.tags[i].value) {
                mean[c] += v as f64;
            }
        }
        for v in mean.iter_mut() {
            *v /= unique.len().max(1) as f64;
        }
        // The Gram matrix of the centered tag vectors: the sum of t t' minus n m m'
        let mut gram = DMatrix::<f64>::zeros(size, size);
        for &i in &unique {
            let t = &self.tags[i];
            for (a, &va) in t.index.iter().zip(&t.value) {
                for (b, &vb) in t.index.iter().zip(&t.value) {
                    gram[(*a, *b)] += va as f64 * vb as f64;
                }
            }
        }
        let count = unique.len() as f64;
        for a in 0..size {
            for b in 0..size {
                gram[(a, b)] -= count * mean[a] * mean[b];
            }
        }
        let ridge = (TASTE_RIDGE * gram.trace() / size as f64).max(1e-9);
        for a in 0..size {
            gram[(a, a)] += ridge;
        }
        self.taste_solver = gram.cholesky().context("the taste model has no solution")?.inverse();
        self.taste_mean = mean;
        Ok(())
    }

    /// `_taste_scores`: the score of the taste model for each row. With `leave_out`, a row gets the
    /// score of a model that did not learn from the shows of its franchise.
    pub fn taste_scores(&self, indices: &[usize], leave_out: bool) -> Vec<f64> {
        let (liked, liked_w) = self.liked();
        let mut disliked: Vec<usize> =
            self.owned_idx.iter().copied().filter(|&i| matches!(self.rows[i].tier.as_deref(), Some("C") | Some("D"))).collect();
        disliked.extend(self.dismissed_rows());
        let answers: Vec<(usize, i64)> = self
            .interest
            .iter()
            .map(|(id, &v)| (self.pos[id], v))
            .filter(|&(j, _)| !self.rows[j].owned)
            .collect();
        let mut examples: Vec<(usize, f64)> = liked.iter().zip(&liked_w).map(|(&i, &w)| (i, w as f64)).collect();
        examples.extend(disliked.iter().map(|&i| (i, TASTE_DISLIKED)));
        examples.extend(answers.iter().map(|&(j, v)| (j, if v != 0 { TASTE_INTERESTED } else { TASTE_NOT_INTERESTED })));
        if examples.is_empty() || indices.is_empty() {
            return vec![0.0; indices.len()];
        }
        let size = self.tag_size();
        // The sum of the centered tag vectors of the examples, each multiplied by its value
        let centered_sum = |list: &[(usize, f64)]| -> DVector<f64> {
            let mut sum = DVector::<f64>::zeros(size);
            for &(row, value) in list {
                for c in 0..size {
                    sum[c] -= self.taste_mean[c] * value;
                }
                for (&c, &v) in self.tags[row].index.iter().zip(&self.tags[row].value) {
                    sum[c] += v as f64 * value;
                }
            }
            sum
        };
        let weights = &self.taste_solver * centered_sum(&examples);
        let weights: Vec<f64> = weights.iter().copied().collect();
        let offset: f64 = self.taste_mean.iter().zip(&weights).map(|(m, w)| m * w).sum();
        let mut scores: Vec<f64> = indices.iter().map(|&i| self.tags[i].dot_dense64(&weights) - offset).collect();
        if leave_out {
            // The model without one franchise: the weights minus the part of the examples of this franchise
            let mut by_franchise: HashMap<usize, Vec<(usize, f64)>> = HashMap::new();
            for &(row, value) in &examples {
                by_franchise.entry(self.row_fr[row]).or_default().push((row, value));
            }
            let own: HashMap<usize, (Vec<f64>, f64)> = by_franchise
                .into_iter()
                .map(|(f, list)| {
                    let w: Vec<f64> = (&self.taste_solver * centered_sum(&list)).iter().copied().collect();
                    let offset = self.taste_mean.iter().zip(&w).map(|(m, x)| m * x).sum();
                    (f, (w, offset))
                })
                .collect();
            for (n, &i) in indices.iter().enumerate() {
                if let Some((w, offset)) = own.get(&self.row_fr[i]) {
                    scores[n] -= self.tags[i].dot_dense64(w) - offset;
                }
            }
        }
        scores.into_iter().map(|v| v as f32 as f64).collect()
    }
}
