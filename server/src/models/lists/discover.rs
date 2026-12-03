//! The Discover deck: random shows that the user does not know, in groups by their match.

use super::Random;
use crate::models::engine::{Engine, watchable};

/// The Discover deck draws only from this number of the most popular anime
pub const DISCOVER_POPULAR: f64 = 5000.0;

/// The groups of the Discover deck: (lowest match of the group, part of the cards)
pub const DISCOVER_GROUPS: [(f64, f64); 4] = [(99.0, 0.25), (95.0, 0.25), (80.0, 0.25), (0.0, 0.25)];

impl Engine {
    /// `_well_known`: the row is one of the most popular anime, or the database has no popularity places
    pub fn well_known(&self, j: usize) -> bool {
        !self.has_places || self.rows[j].popularity_place.is_some_and(|p| p != 0.0 && p <= DISCOVER_POPULAR)
    }

    /// `discover`: random shows for the Discover deck, in the groups of DISCOVER_GROUPS.
    /// Return the rows and their match.
    pub fn discover(&self, count: usize, random: &mut Random) -> Vec<(usize, f32)> {
        let owned = self.owned_franchises();
        let matches = self.match_percent();
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); DISCOVER_GROUPS.len()];
        for j in 0..self.len() {
            let r = &self.rows[j];
            let f = self.row_fr[j];
            if r.owned
                || self.is_duplicate(j)
                || owned.contains(&f)
                || !watchable(r)
                || self.refused(&r.id)
                || self.interest.contains_key(&r.id)
                || !self.well_known(j)
                || self.entry_row[f] != Some(j)
                || matches[j].is_nan()
            {
                continue;
            }
            let m = matches[j] as f64;
            let g = DISCOVER_GROUPS.iter().position(|(low, _)| m >= *low).unwrap_or(DISCOVER_GROUPS.len() - 1);
            groups[g].push(j);
        }
        let mut picked = Vec::new();
        while picked.len() < count {
            let filled: Vec<usize> = (0..groups.len()).filter(|&g| !groups[g].is_empty()).collect();
            if filled.is_empty() {
                break;
            }
            let parts: Vec<f64> = filled.iter().map(|&g| DISCOVER_GROUPS[g].1).collect();
            let total: f64 = parts.iter().sum();
            let g = if total > 0.0 {
                let mut point = random.unit() * total;
                let mut chosen = *filled.last().unwrap();
                for (&g, &p) in filled.iter().zip(&parts) {
                    if point < p {
                        chosen = g;
                        break;
                    }
                    point -= p;
                }
                chosen
            } else {
                filled[random.below(filled.len())]
            };
            let at = random.below(groups[g].len());
            let j = groups[g].swap_remove(at);
            picked.push((j, matches[j]));
        }
        // The answer of a card keeps the match that the deck showed: see set_interest
        let mut deck = self.deck_match.lock().unwrap();
        for &(j, m) in &picked {
            deck.insert(self.rows[j].id.clone(), m);
        }
        picked
    }
}
