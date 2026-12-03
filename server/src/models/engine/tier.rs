//! The tier model: a ridge regression from the tags of a show to the tier that the user gives
//! it, and the tier guess for each show.

use std::collections::{HashMap, HashSet};

use nalgebra::{DMatrix, DVector};

use super::Engine;
use crate::models::math;

/// Strength of the ridge regression of the tier model
const TIER_RIDGE: f64 = 3.0;

/// The tier model needs this number of rated shows
const TIER_MODEL_MIN_RATED: usize = 20;

/// A removed show counts as a C-tier show in the tier model
const DISMISSED_TIER: f64 = 1.0;

/// The letter of a tier guess: the first limit that the guess reaches
const TIER_GUESS_LIMITS: [(&str, f64); 4] = [("S", 3.5), ("A", 2.5), ("B", 1.5), ("C", 0.5)];

/// The tier as a number: 4 = S, 0 = D
pub fn tier_value(tier: Option<&str>) -> Option<f64> {
    match tier? {
        "S" => Some(4.0),
        "A" => Some(3.0),
        "B" => Some(2.0),
        "C" => Some(1.0),
        "D" => Some(0.0),
        _ => None,
    }
}

/// For a model prediction: which rows get the prediction of a model without some data
#[derive(Clone, Copy, PartialEq)]
pub enum LeaveOut {
    Nothing,
    /// A row that the model learned from gets the prediction of a model without this row
    Row,
    /// A row gets the prediction of a model without the shows of its franchise
    Franchise,
}

impl Engine {
    /// `_predicted_tier`: the tier that the tier model predicts for each row, as a number (4 = S, 0 = D)
    pub fn predicted_tier(&self, indices: &[usize], leave_out: LeaveOut) -> Vec<f64> {
        let rated: Vec<usize> = self.owned_idx.iter().copied().filter(|&i| tier_value(self.rows[i].tier.as_deref()).is_some()).collect();
        let dismissed = self.dismissed_rows();
        let mut learned = rated.clone();
        learned.extend(&dismissed);
        let values: Vec<f64> = rated
            .iter()
            .map(|&i| tier_value(self.rows[i].tier.as_deref()).unwrap())
            .chain(dismissed.iter().map(|_| DISMISSED_TIER))
            .collect();
        if rated.len() < TIER_MODEL_MIN_RATED || math::std(&values) < 1e-9 {
            return vec![0.0; indices.len()];
        }
        let size = self.tag_size();
        let count = learned.len();
        // One f64 copy of each learned row, made one time: the loop below uses each row many times
        let dense64: Vec<Vec<f64>> = learned.iter().map(|&i| self.tags[i].to_dense(size).into_iter().map(f64::from).collect()).collect();
        let mut gram = DMatrix::<f64>::zeros(count, count);
        for a in 0..count {
            for b in a..count {
                let v = self.tags[learned[a]].dot_dense64(&dense64[b]);
                gram[(a, b)] = v;
                gram[(b, a)] = v;
            }
        }
        let mut system = gram.clone();
        for a in 0..count {
            system[(a, a)] += TIER_RIDGE;
        }
        let mean = math::mean(&values);
        let inverse = system.clone().cholesky().map(|c| c.inverse()).unwrap_or_else(|| system.clone().try_inverse().unwrap_or(DMatrix::zeros(count, count)));
        // R' alpha: the weights of the tags
        let tag_weights = |solution: &DVector<f64>| -> Vec<f64> {
            let mut w = vec![0f64; size];
            for (n, &row) in learned.iter().enumerate() {
                for (&c, &v) in self.tags[row].index.iter().zip(&self.tags[row].value) {
                    w[c] += v as f64 * solution[n];
                }
            }
            w
        };
        let centered = DVector::from_iterator(count, values.iter().map(|v| v - mean));
        let alpha = &inverse * &centered;
        let w = tag_weights(&alpha);
        let mut predicted: Vec<f64> = indices.iter().map(|&i| self.tags[i].dot_dense64(&w) + mean).collect();
        match leave_out {
            LeaveOut::Nothing => {}
            LeaveOut::Row => {
                let hat = &gram * &inverse;
                let v = DVector::from_vec(values.clone());
                let hat_values = &hat * &v;
                let total: f64 = values.iter().sum();
                let mut without = vec![0f64; count];
                for a in 0..count {
                    let leverage = hat[(a, a)];
                    let rest = (1.0 - leverage).max(1e-6);
                    let fit_values = (hat_values[a] - leverage * values[a]) / rest;
                    let fit_ones = (hat.row(a).sum() - leverage) / rest;
                    let mean_without = (total - values[a]) / (count.max(2) - 1) as f64;
                    without[a] = fit_values + mean_without * (1.0 - fit_ones);
                }
                let position: HashMap<usize, usize> = learned.iter().enumerate().map(|(n, &row)| (row, n)).collect();
                for (n, row) in indices.iter().enumerate() {
                    if let Some(&p) = position.get(row) {
                        predicted[n] = without[p];
                    }
                }
            }
            LeaveOut::Franchise => {
                let learned_fr: Vec<usize> = learned.iter().map(|&i| self.row_fr[i]).collect();
                let mut wanted: HashMap<usize, Vec<usize>> = HashMap::new();
                for (n, &row) in indices.iter().enumerate() {
                    wanted.entry(self.row_fr[row]).or_default().push(n);
                }
                let mut franchises: Vec<usize> = learned_fr.clone();
                franchises.sort();
                franchises.dedup();
                for f in franchises {
                    let Some(places) = wanted.get(&f) else { continue };
                    let keep: Vec<bool> = learned_fr.iter().map(|&g| g != f).collect();
                    if !keep.iter().any(|&k| k) {
                        continue;
                    }
                    let gone: Vec<usize> = (0..count).filter(|&a| !keep[a]).collect();
                    let kept: Vec<f64> = (0..count).filter(|&a| keep[a]).map(|a| values[a]).collect();
                    let mean_f = math::mean(&kept);
                    let rhs = DVector::from_iterator(count, (0..count).map(|a| if keep[a] { values[a] - mean_f } else { 0.0 }));
                    let mut solution = &inverse * rhs;
                    let small = DMatrix::from_fn(gone.len(), gone.len(), |a, b| inverse[(gone[a], gone[b])]);
                    let part = DVector::from_iterator(gone.len(), gone.iter().map(|&a| solution[a]));
                    if let Some(fix) = small.lu().solve(&part) {
                        for a in 0..count {
                            let correction: f64 = gone.iter().enumerate().map(|(g, &b)| inverse[(a, b)] * fix[g]).sum();
                            solution[a] -= correction;
                        }
                    }
                    let w = tag_weights(&solution);
                    for &n in places {
                        predicted[n] = self.tags[indices[n]].dot_dense64(&w) + mean_f;
                    }
                }
            }
        }
        // The predictions are float32 values
        predicted.iter().map(|&v| v as f32 as f64).collect()
    }

    /// `tier_guess`: the tier that the tier model predicts for each row, NaN if the user has too few ratings
    pub fn tier_guess(&self) -> Vec<f32> {
        self.cache.get().guesses.get_or_compute(|| self.compute_guess())
    }

    fn compute_guess(&self) -> Vec<f32> {
        let n = self.len();
        let mut out = vec![f32::NAN; n];
        let rated: Vec<&str> = self.owned_idx.iter().filter_map(|&i| self.rows[i].tier.as_deref()).filter(|t| tier_value(Some(t)).is_some()).collect();
        let distinct: HashSet<&&str> = rated.iter().collect();
        if rated.len() >= TIER_MODEL_MIN_RATED && distinct.len() > 1 {
            let unique = self.unique_rows();
            let predicted = self.predicted_tier(&unique, LeaveOut::Row);
            for (k, &j) in unique.iter().enumerate() {
                out[j] = predicted[k] as f32;
            }
            for i in 0..n {
                if let Some(lib) = self.duplicate_of[i] {
                    out[i] = out[lib];
                }
            }
        }
        out
    }

    /// The letter of a tier guess
    pub fn guess_letter(guess: f32) -> Option<&'static str> {
        if guess.is_nan() {
            return None;
        }
        Some(TIER_GUESS_LIMITS.iter().find(|(_, limit)| guess as f64 >= *limit).map(|(l, _)| *l).unwrap_or("D"))
    }
}
