//! The answers that the server keeps until the data changes: the lists without a seed, the
//! steps of the lists, the titles of all shows, and the fixed part of the map.
//!
//! The engine gives two numbers. `version()` is new after each change of the data of the user,
//! and `load_id()` is new for each loaded engine. The answers here are for one version, and the
//! fixed part of the map is for one load: an answer for a different number is not used again.
//! A caller asks while it holds the read lock of the engine, thus it always gets an answer for
//! the data that it reads. Requests at the same time wait for one computation (support/memo.rs).

use std::sync::{Arc, Mutex};

use anyhow::Result;
use serde_json::Value;

use crate::app::prepared::Prepared;
use crate::models::engine::Engine;
use crate::models::lists::RecommendOptions;
use crate::support::memo::{Memo, MemoMap};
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

/// The answers for one version of the data of the user. A new version gets a new, empty
/// group: a new field needs no other code.
#[derive(Default)]
struct ForVersion {
    /// The lists of recommendations without a seed, as the API gives them
    lists: MemoMap<ListKey, Result<Value, String>>,
    /// The steps of the lists, as the API gives them
    steps: MemoMap<StepsKey, Value>,
    /// The answer of /api/shows, with its gzip bytes and its ETag
    titles: Memo<Arc<Prepared>>,
}

/// The kept answers of the server
#[derive(Default)]
pub struct Answers {
    /// A version of the data of the user, and its answers
    by_version: Mutex<(u64, Arc<ForVersion>)>,
    /// A load of the engine, and the fixed part of its map
    by_load: Mutex<(u64, Arc<Memo<Arc<Prepared>>>)>,
}

/// Make the answer of /api/vector-map (the fixed part of the map). It takes about 0.4 s for the
/// full catalog, thus the load of an engine makes it before the first request.
pub fn make_fixed_map(engine: &Engine) -> Arc<Prepared> {
    Arc::new(Prepared::new(&views::map::vector_map(engine)))
}

impl Answers {
    /// The answers for the version of the data that this engine has now
    fn for_version(&self, engine: &Engine) -> Arc<ForVersion> {
        let mut kept = self.by_version.lock().unwrap();
        if kept.0 != engine.version() {
            *kept = (engine.version(), Arc::default());
        }
        kept.1.clone()
    }

    /// The list of GET /api/recommend. A list without a seed is kept until the data changes. A
    /// list with a seed is fast (about 6 ms), and it is not kept.
    pub fn list(&self, engine: &Engine, o: &RecommendOptions) -> Result<Value> {
        if o.seed.is_some() {
            return views::lists::recommend(engine, o);
        }
        let compute = || views::lists::recommend(engine, o).map_err(|error| format!("{error:#}"));
        self.for_version(engine).lists.get_or_compute(&ListKey::of(o), compute).map_err(anyhow::Error::msg)
    }

    /// The steps of GET /api/recommend/steps, kept until the data changes
    pub fn steps(&self, engine: &Engine, k: usize, usual: bool, links: bool, new_only: bool) -> Value {
        let key = StepsKey { k, usual, links, new_only };
        self.for_version(engine).steps.get_or_compute(&key, || views::lists::steps(engine, k, usual, links, new_only))
    }

    /// The answer of /api/shows, kept until the data changes
    pub fn titles(&self, engine: &Engine) -> Arc<Prepared> {
        self.for_version(engine).titles.get_or_compute(|| Arc::new(Prepared::new(&views::map::titles(engine))))
    }

    /// The answer of /api/vector-map (the fixed part of the map), kept while the engine lives:
    /// a change of the user does not change it
    pub fn fixed_map(&self, engine: &Engine) -> Arc<Prepared> {
        let cell = {
            let mut kept = self.by_load.lock().unwrap();
            if kept.0 != engine.load_id() {
                *kept = (engine.load_id(), Arc::default());
            }
            kept.1.clone()
        };
        cell.get_or_compute(|| make_fixed_map(engine))
    }

    /// Keep the fixed part of the map of a loaded engine. The caller puts the engine in place at
    /// the same time, thus no request waits for the map of a new engine.
    pub fn set_fixed_map(&self, engine: &Engine, fixed_map: Arc<Prepared>) {
        let cell: Arc<Memo<Arc<Prepared>>> = Arc::default();
        cell.get_or_compute(|| fixed_map);
        *self.by_load.lock().unwrap() = (engine.load_id(), cell);
    }
}
