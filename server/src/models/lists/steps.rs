//! The steps from the catalog to a list of recommendations, for the animation of the map.

use std::collections::HashSet;

use crate::models::engine::{Engine, tier_value};
use crate::models::math;

/// One step of the story of the list
pub struct Step {
    pub key: &'static str,
    pub count: usize,
    /// The map points of the shows that stay, or None for all shows
    pub points: Option<Vec<usize>>,
}

/// The numbers of the data of the user for the texts of the steps
pub struct StepInfo {
    pub shows: usize,
    pub franchises: usize,
    pub removed: usize,
    pub liked: usize,
    pub rated: usize,
    pub sources: usize,
}

impl Engine {
    /// The position of each row on the map: the rows that are not AniList rows of a library show
    pub fn map_points(&self) -> Vec<Option<usize>> {
        let mut out = vec![None; self.len()];
        let mut n = 0;
        for (i, slot) in out.iter_mut().enumerate() {
            if !self.is_duplicate(i) {
                *slot = Some(n);
                n += 1;
            }
        }
        out
    }

    /// `recommendation_steps`: the steps from the catalog to the list, for the animation of the map
    pub fn recommendation_steps(&self, k: usize, usual: bool, links: bool, new_only: bool) -> (StepInfo, Vec<Step>) {
        let owned = self.owned_franchises();
        let skip = if new_only { owned.clone() } else { HashSet::new() };
        let cand = self.candidates(&skip, &owned);
        let point_of = self.map_points();
        let (liked, liked_w) = self.liked();
        let rated = self.owned_idx.iter().filter(|&&i| tier_value(self.rows[i].tier.as_deref()).is_some()).count();
        let sources: HashSet<usize> = self.link_sources(&liked, &liked_w).0.iter().map(|&i| self.row_fr[i]).collect();
        let has_shows = !self.owned_idx.is_empty();
        let info = StepInfo {
            shows: self.owned_idx.len(),
            franchises: owned.len(),
            removed: self.refused_ids().len(),
            liked: if has_shows { liked.len() } else { 0 },
            rated,
            sources: if has_shows { sources.len() } else { 0 },
        };
        let points = |keep: &[usize]| keep.iter().map(|&j| point_of[cand[j]].unwrap()).collect::<Vec<_>>();
        let mut steps = vec![
            Step { key: "catalog", count: point_of.iter().filter(|p| p.is_some()).count(), points: None },
            Step { key: "new", count: cand.len(), points: Some(cand.iter().map(|&j| point_of[j].unwrap()).collect()) },
        ];
        if !cand.is_empty() && has_shows {
            let stages = self.hybrid(&cand, usual, &owned, links).stages;
            let ratio = (k as f64 / cand.len() as f64).min(1.0).powf(1.0 / (stages.len() + 1) as f64);
            for (n, (key, scores)) in stages.iter().enumerate() {
                let size = k.max((cand.len() as f64 * ratio.powi(n as i32 + 1)).round_ties_even() as usize);
                let keep = self.one_per_franchise(math::argsort_desc(scores), size, Some(&cand));
                steps.push(Step { key, count: keep.len(), points: Some(points(&keep)) });
            }
            let keep = self.one_per_franchise(math::argsort_desc(&stages.last().unwrap().1), k, Some(&cand));
            steps.push(Step { key: "list", count: keep.len(), points: Some(points(&keep)) });
        }
        (info, steps)
    }
}
