//! The content score: how near a candidate is to the shows that the user likes, by its text and
//! by its tags, with a penalty for a show that is near a D-tier show.

use rayon::prelude::*;

use super::Engine;
use crate::models::math;

/// Centered cosine similarity at which the D-tier penalty starts
const D_SIM_START: f64 = 0.5;

/// Number of nearest liked shows that give the score of a candidate
const LIKED_K: usize = 5;

/// Weight of the D-tier penalty, in standard deviations
const D_PENALTY: f64 = 1.0;

/// The result of `_content`
pub struct Content {
    pub scores: Vec<f64>,
    pub extra_scores: Vec<f64>,
    /// For each candidate: the position in `liked` of its nearest liked show
    pub best: Vec<usize>,
    pub liked: Vec<usize>,
    pub liked_w: Vec<f32>,
}

impl Engine {
    /// `_content`: the content score of each candidate, and of each extra row on the scale of the candidates
    pub fn content(&self, cand: &[usize], extra: &[usize]) -> Content {
        let d_rows: Vec<usize> = self.owned_idx.iter().copied().filter(|&i| self.rows[i].tier.as_deref() == Some("D")).collect();
        let (liked, liked_w) = self.liked();
        // The text similarity of each show to each D show and to each liked show. The engine keeps
        // these columns (models/simcache.rs): `column[j]` is the similarity of show j to the show of the
        // column, with the same bits as `dot(self.eff_row(j), self.eff_row(show))`.
        let d_columns = self.sims.get(&self.eff, self.dim, &d_rows);
        let liked_columns = self.sims.get(&self.eff, self.dim, &liked);
        let penalty = |best: f32| (0f64).max(best as f64 - D_SIM_START) / (1.0 - D_SIM_START);
        let mut d_penalty = vec![0f64; cand.len()];
        let mut extra_d = vec![0f64; extra.len()];
        if !d_rows.is_empty() {
            d_penalty = cand.par_iter().map(|&c| penalty(d_columns.iter().map(|column| column[c]).fold(f32::NEG_INFINITY, f32::max))).collect();
            extra_d = extra
                .par_iter()
                .map(|&e| {
                    let best = d_rows
                        .iter()
                        .zip(&d_columns)
                        .filter(|&(&d, _)| self.row_fr[d] != self.row_fr[e])
                        .map(|(_, column)| column[e])
                        .fold(f32::NEG_INFINITY, f32::max);
                    if best == f32::NEG_INFINITY { 0.0 } else { penalty(best) }
                })
                .collect();
        }
        let size = self.tag_size();
        let liked_tags: Vec<Vec<f32>> = liked.iter().map(|&l| self.tags[l].to_dense(size)).collect();
        let text_sim = |rows: &[usize]| {
            let rows = rows.to_vec();
            let liked_columns = &liked_columns;
            move |c: usize, l: usize| liked_columns[l][rows[c]]
        };
        let tag_sim = |rows: &[usize]| {
            let rows = rows.to_vec();
            let liked_tags = &liked_tags;
            move |c: usize, l: usize| self.tags[rows[c]].dot_dense(&liked_tags[l])
        };
        let (text_score, best) = math::knn_score(cand.len(), &liked_w, text_sim(cand), LIKED_K);
        let (tag_score, _) = math::knn_score(cand.len(), &liked_w, tag_sim(cand), LIKED_K);
        let half_sum = |a: &[f64], b: &[f64]| -> Vec<f64> { a.iter().zip(b).map(|(x, y)| 0.5 * x + 0.5 * y).collect() };
        let nearest = half_sum(&math::zscore(&text_score), &math::zscore(&tag_score));
        let taste = self.taste_scores(cand, false);
        let content = half_sum(&math::zscore(&nearest), &math::zscore(&taste));
        let scores: Vec<f64> = math::zscore(&content).iter().zip(&d_penalty).map(|(s, d)| s - D_PENALTY * d).collect();
        let mut extra_scores = vec![0f64; extra.len()];
        if !extra.is_empty() {
            let skip = |e: usize, l: usize| self.row_fr[extra[e]] == self.row_fr[liked[l]];
            let extra_text = math::knn_score_without(extra.len(), &liked_w, text_sim(extra), skip, LIKED_K);
            let extra_tag = math::knn_score_without(extra.len(), &liked_w, tag_sim(extra), skip, LIKED_K);
            let extra_nearest = half_sum(&math::scale_like(&text_score, &extra_text), &math::scale_like(&tag_score, &extra_tag));
            let extra_taste = self.taste_scores(extra, true);
            let extra_content = half_sum(&math::scale_like(&nearest, &extra_nearest), &math::scale_like(&taste, &extra_taste));
            extra_scores = math::scale_like(&content, &extra_content).iter().zip(&extra_d).map(|(s, d)| s - D_PENALTY * d).collect();
        }
        Content { scores, extra_scores, best, liked, liked_w }
    }
}
