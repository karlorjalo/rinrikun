//! The model: the data of the shows and the formulas of the recommender. The model knows no
//! JSON shape of an answer and no HTTP.

pub mod changes;
pub mod engine;
pub mod lists;
pub mod math;
pub mod simcache;
pub mod store;
