//! The handlers for the lists: the recommendations, their steps, the similar shows and the
//! Discover deck.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde_json::Value;

use super::error::{Answer, ApiError, invalid, not_found};
use super::params::{Params, choice, flag, whole};
use crate::app::answers::ListKey;
use crate::app::state::{Shared, change, compute};
use crate::models::lists::{Random, RecommendOptions};
use crate::views;

/// GET /api/recommend: a list of recommendations, or the shows near a seed
pub(super) async fn recommend(State(app): State<Shared>, Query(p): Params) -> Answer {
    let k = whole(&p, "k", 20, 1, 100)?;
    let seed = p.get("seed").filter(|s| !s.is_empty()).cloned();
    let diverse = choice(&p, "mode", "hybrid", &["hybrid", "diverse"])? == "diverse";
    let new_only = flag(&p, "new_only", false)?;
    let usual = choice(&p, "kinds", "all", &["all", "usual"])? == "usual";
    let links = flag(&p, "links", true)?;
    let has_seed = seed.is_some();
    let shared = app.clone();
    let list = compute(&app, move |e| {
        if seed.as_ref().is_some_and(|s| !e.pos.contains_key(s)) {
            return Err(not_found("unknown seed"));
        }
        let options = RecommendOptions { k, seed: seed.as_deref(), diverse, new_only, usual, links };
        shared.answers.list(e, &options).map(Json).map_err(|err| ApiError(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))
    })
    .await?;
    // The log of a list without a seed, with its formula (the API of the Recommendations tab shows
    // it). A list from the kept answers goes into the log too.
    if !has_seed {
        *app.last_list.lock().unwrap() = Some(ListKey { k, diverse, new_only, usual, links });
    }
    if !has_seed && app.store.is_some() {
        let shows = new_shows(&list.0);
        let kinds = format!("{}{}", if usual { "usual" } else { "all" }, if links { "" } else { ", no links" });
        change(&app, move |e, s| e.log_list(s, &shows, &kinds)).await?;
    }
    Ok(list)
}

/// The shows of a list that go into the log: the id and the place of each show of a new franchise
fn new_shows(list: &Value) -> Vec<(String, usize)> {
    list.as_array()
        .map(|rows| {
            rows.iter()
                .enumerate()
                .filter(|(_, r)| !r["franchise_owned"].as_bool().unwrap_or(false))
                .filter_map(|(place, r)| Some((r["id"].as_str()?.to_string(), place)))
                .collect()
        })
        .unwrap_or_default()
}

/// GET /api/recommend/steps: the steps from the catalog to a list, for the animation of the map
pub(super) async fn steps(State(app): State<Shared>, Query(p): Params) -> Answer {
    let k = whole(&p, "k", 40, 1, 100)?;
    let new_only = flag(&p, "new_only", true)?;
    let usual = choice(&p, "kinds", "all", &["all", "usual"])? == "usual";
    let links = flag(&p, "links", true)?;
    let shared = app.clone();
    Ok(Json(compute(&app, move |e| shared.answers.steps(e, k, usual, links, new_only)).await))
}

/// GET /api/similar: the shows that are most similar to a show
pub(super) async fn similar(State(app): State<Shared>, Query(p): Params) -> Answer {
    let id = p.get("id").cloned().ok_or_else(|| invalid("id"))?;
    let k = whole(&p, "k", 24, 1, 100)?;
    compute(&app, move |e| {
        if !e.pos.contains_key(&id) {
            return Err(not_found("unknown id"));
        }
        views::lists::similar(e, &id, k).map(Json).map_err(|err| ApiError(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))
    })
    .await
}

/// GET /api/discover: random cards for the Discover deck
pub(super) async fn discover(State(app): State<Shared>, Query(p): Params) -> Answer {
    let count = whole(&p, "count", 12, 1, 50)?;
    let seed = app.random.lock().unwrap().unit().to_bits();
    Ok(Json(compute(&app, move |e| views::lists::discover(e, count, &mut Random::new(seed))).await))
}
