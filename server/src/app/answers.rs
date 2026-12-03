//! The answers that the server keeps until the data changes: the lists without a seed, the
//! steps of the lists, the titles of all shows, and the fixed part of the map.

use std::sync::Arc;

use anyhow::Result;
use serde_json::Value;

use crate::app::prepared::Prepared;
use crate::models::engine::Engine;
use crate::models::lists::RecommendOptions;
use crate::views;

/// The options of a list without a seed: the key of the list in the kept answers
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ListKey {
    pub k: usize,
    pub diverse: bool,
    pub new_only: bool,
    pub usual: bool,
    pub links: bool,
}

impl ListKey {
    pub fn of(o: &RecommendOptions) -> ListKey {
        ListKey { k: o.k, diverse: o.diverse, new_only: o.new_only, usual: o.usual, links: o.links }
    }

    /// The options of the list of this key
    pub fn options(&self) -> RecommendOptions<'static> {
        RecommendOptions { k: self.k, seed: None, diverse: self.diverse, new_only: self.new_only, usual: self.usual, links: self.links }
    }
}

/// The options of the steps of a list: the key of the steps in the kept answers
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct StepsKey {
    pub k: usize,
    pub usual: bool,
    pub links: bool,
    pub new_only: bool,
}

/// The list of GET /api/recommend. A list without a seed is kept until the data changes. A list
/// with a seed is fast (about 6 ms), and it is not kept.
pub fn list(engine: &Engine, o: &RecommendOptions) -> Result<Value> {
    if o.seed.is_some() {
        return views::lists::recommend(engine, o);
    }
    engine.cached_list(ListKey::of(o), || views::lists::recommend(engine, o).map_err(|error| format!("{error:#}"))).map_err(anyhow::Error::msg)
}

/// The steps of GET /api/recommend/steps, kept until the data changes
pub fn steps(engine: &Engine, k: usize, usual: bool, links: bool, new_only: bool) -> Value {
    engine.cached_steps(StepsKey { k, usual, links, new_only }, || views::lists::steps(engine, k, usual, links, new_only))
}

/// The answer of /api/shows, kept until the data changes
pub fn titles(engine: &Engine) -> Arc<Prepared> {
    engine.cached_titles(|| Arc::new(Prepared::new(&views::map::titles(engine))))
}

/// The answer of /api/vector-map (the fixed part of the map), made one time and kept while the
/// engine lives: a change of the user does not change it
pub fn fixed_map(engine: &Engine) -> Arc<Prepared> {
    engine.cached_fixed_map(|| Arc::new(Prepared::new(&views::map::vector_map(engine))))
}
