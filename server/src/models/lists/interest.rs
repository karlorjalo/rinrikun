//! The numbers of the answers of the Discover deck: how the answers go with the match.

use super::discover::{DISCOVER_GROUPS, DISCOVER_POPULAR};
use super::round3;
use crate::models::engine::Engine;

/// One group of the answers of the Discover deck
pub struct AnswerGroup {
    pub low: f64,
    pub high: f64,
    pub answers: usize,
    pub interested: usize,
}

pub struct InterestResults {
    pub answers: usize,
    pub interested: usize,
    pub not_interested: usize,
    pub groups: Vec<AnswerGroup>,
    /// (pairs, auc)
    pub model: Option<(usize, f64)>,
    pub popular: Option<f64>,
}

impl Engine {
    /// `interest_results`: the answers of the Discover deck by the match of the shows
    pub fn interest_results(&self) -> InterestResults {
        let matches = self.match_percent();
        let deck: Vec<(f64, i64)> = self
            .interest
            .iter()
            .filter(|(id, _)| self.interest_source.get(*id).and_then(|s| s.as_deref()) == Some("deck"))
            .map(|(id, &v)| (self.pos[id], v))
            .filter(|&(j, _)| !self.rows[j].owned && self.well_known(j) && !matches[j].is_nan())
            .map(|(j, v)| (matches[j] as f64, v))
            .collect();
        let mut groups = Vec::new();
        let mut high: Option<f64> = None;
        for (low, _) in DISCOVER_GROUPS {
            let inside: Vec<i64> = deck.iter().filter(|(m, _)| *m >= low && high.is_none_or(|h| *m < h)).map(|&(_, v)| v).collect();
            groups.push(AnswerGroup {
                low,
                high: high.unwrap_or(100.0),
                answers: inside.len(),
                interested: inside.iter().sum::<i64>() as usize,
            });
            high = Some(low);
        }
        let answers: Vec<(usize, i64)> = self.interest.iter().map(|(id, &v)| (self.pos[id], v)).filter(|&(j, _)| !self.rows[j].owned).collect();
        let yes: Vec<usize> = (0..answers.len()).filter(|&n| answers[n].1 != 0).collect();
        let no: Vec<usize> = (0..answers.len()).filter(|&n| answers[n].1 == 0).collect();
        let mut model = None;
        if yes.len() >= 3 && no.len() >= 3 {
            let rows: Vec<usize> = answers.iter().map(|&(j, _)| j).collect();
            let scores = self.taste_scores(&rows, true);
            let mut above = 0f64;
            for &y in &yes {
                for &n in &no {
                    let d = scores[y] - scores[n];
                    above += if d > 0.0 { 1.0 } else if d == 0.0 { 0.5 } else { 0.0 };
                }
            }
            let pairs = yes.len() * no.len();
            model = Some((pairs, round3(above / pairs as f64)));
        }
        let interested = self.interest.values().filter(|&&v| v != 0).count();
        InterestResults {
            answers: self.interest.len(),
            interested,
            not_interested: self.interest.len() - interested,
            groups,
            model,
            popular: self.has_places.then_some(DISCOVER_POPULAR),
        }
    }
}
