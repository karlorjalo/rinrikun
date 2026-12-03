//! The checks of the parameters of a request. A value that is not valid gives 422.

use std::collections::HashMap;

use axum::extract::Query;
use serde_json::Value;

use super::error::{ApiError, invalid, not_found, read_only};
use crate::app::state::App;
use crate::models::store::truthy;

pub type Params = Query<HashMap<String, String>>;

/// A yes/no value of a query: true, 1, yes, on or false, 0, no, off
pub fn flag(p: &HashMap<String, String>, name: &str, default: bool) -> Result<bool, ApiError> {
    match p.get(name).map(|v| v.to_ascii_lowercase()) {
        None => Ok(default),
        Some(v) if ["true", "1", "yes", "on"].contains(&v.as_str()) => Ok(true),
        Some(v) if ["false", "0", "no", "off"].contains(&v.as_str()) => Ok(false),
        Some(_) => Err(invalid(name)),
    }
}

/// A whole number of a query, from `low` to `high`
pub fn whole(p: &HashMap<String, String>, name: &str, default: usize, low: usize, high: usize) -> Result<usize, ApiError> {
    match p.get(name) {
        None => Ok(default),
        Some(v) => v.trim().parse::<usize>().ok().filter(|n| (low..=high).contains(n)).ok_or_else(|| invalid(name)),
    }
}

pub fn choice<'a>(p: &'a HashMap<String, String>, name: &str, default: &'a str, allowed: &[&str]) -> Result<&'a str, ApiError> {
    let value = p.get(name).map(String::as_str).unwrap_or(default);
    if allowed.contains(&value) { Ok(value) } else { Err(invalid(name)) }
}

/// The id of the show of a change. A missing id or an id that is not in the data gives 404. A
/// server with --read-only gives 405 first.
pub fn known_id(app: &App, id: Option<&str>) -> Result<String, ApiError> {
    if app.store.is_none() {
        return Err(read_only());
    }
    match id {
        Some(id) if !id.is_empty() && app.engine.read().unwrap().pos.contains_key(id) => Ok(id.to_string()),
        _ => Err(not_found("unknown show id")),
    }
}

/// A yes/no value of a change: a missing value has the default, and an empty or zero value is false
pub fn yes(body: &Value, name: &str, default: bool) -> bool {
    body.get(name).map(truthy).unwrap_or(default)
}
