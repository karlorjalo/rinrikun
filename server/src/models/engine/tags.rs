//! The tag matrix: one TF-IDF vector for each row from its genres and its tags.

use std::collections::{BTreeMap, HashMap};

use super::Engine;
use crate::models::math::Sparse;

impl Engine {
    /// `_build_tag_matrix`: one TF-IDF vector for each row from its genres and its tags, weighted by tag rank
    pub(super) fn build_tag_matrix(&mut self) {
        let n = self.len();
        let mut vocab: HashMap<String, usize> = HashMap::new();
        let mut names: Vec<String> = Vec::new();
        let mut column = |key: String| -> usize {
            if let Some(&c) = vocab.get(&key) {
                return c;
            }
            vocab.insert(key.clone(), names.len());
            names.push(key[2..].to_string());
            names.len() - 1
        };
        let mut feats: Vec<BTreeMap<usize, f32>> = Vec::with_capacity(n);
        for i in 0..n {
            let r = &self.rows[self.tag_source(i)];
            let mut f = BTreeMap::new();
            for (k, t) in r.tags.iter().enumerate() {
                let rank = match r.tag_ranks.get(k).copied().flatten() {
                    Some(v) if v != 0.0 => v,
                    _ => 50.0,
                };
                f.insert(column(format!("t:{t}")), (rank / 100.0) as f32);
            }
            for g in &r.genres {
                f.insert(column(format!("g:{g}")), 1.0);
            }
            feats.push(f);
        }
        let size = names.len().max(1);
        let mut df = vec![0usize; size];
        for f in &feats {
            for (&c, &v) in f {
                if v > 0.0 {
                    df[c] += 1;
                }
            }
        }
        let idf: Vec<f32> = df.iter().map(|&d| (((n + 1) as f64 / (d + 1) as f64).ln() + 1.0) as f32).collect();
        self.tags = feats
            .into_iter()
            .map(|f| {
                let mut out = Sparse::default();
                for (c, v) in f {
                    out.index.push(c);
                    out.value.push(v * idf[c]);
                }
                let norm = out.value.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>().sqrt().max(1e-9);
                for v in out.value.iter_mut() {
                    *v = (*v as f64 / norm) as f32;
                }
                out
            })
            .collect();
        self.tag_names = names;
    }

    pub(super) fn tag_size(&self) -> usize {
        self.tag_names.len().max(1)
    }
}
