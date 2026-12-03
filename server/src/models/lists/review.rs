//! The order of the Review tab: the shows of the user, the shows without a tier first.

use crate::models::engine::Engine;
use crate::models::math;

impl Engine {
    /// `watch_next_order`: shows without a tier, the shows that the user will probably rate highest first
    pub fn watch_next_order(&self, rows: Vec<usize>) -> Vec<usize> {
        if rows.len() < 2 {
            return rows;
        }
        let matches = self.match_percent();
        let values: Vec<f64> = rows.iter().map(|&j| if matches[j].is_nan() { 0.0 } else { matches[j] as f64 }).collect();
        let mut score = math::zscore(&math::ranks(&values));
        let guesses = self.tier_guess();
        let guess: Vec<f64> = rows.iter().map(|&j| guesses[j] as f64).collect();
        if !guess.iter().any(|g| g.is_nan()) {
            let z = math::zscore(&guess);
            for (s, g) in score.iter_mut().zip(&z) {
                *s += g;
            }
        }
        math::argsort_desc(&score).into_iter().map(|k| rows[k]).collect()
    }

    /// `review_queue`: the shows of the user, the shows without a tier first
    pub fn review_queue(&self, unrated_only: bool) -> Vec<usize> {
        let unrated: Vec<usize> = self.owned_idx.iter().copied().filter(|&i| self.rows[i].tier.is_none()).collect();
        let mut order = self.watch_next_order(unrated);
        if !unrated_only {
            let matches = self.match_percent();
            let value = |i: usize| if matches[i].is_nan() { -1.0 } else { matches[i] as f64 };
            let mut rated: Vec<usize> = self.owned_idx.iter().copied().filter(|&i| self.rows[i].tier.is_some()).collect();
            rated.sort_by(|&a, &b| value(b).total_cmp(&value(a)));
            order.extend(rated);
        }
        order
    }
}
