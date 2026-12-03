//! The handlers for one show and for the review queue.

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};

use super::error::{Answer, not_found};
use super::params::{Params, flag};
use crate::app::state::{Shared, compute};
use crate::views;

/// GET /api/show/{id}: one show with all its fields, for the detail window
pub(super) async fn show(State(app): State<Shared>, UrlPath(id): UrlPath<String>) -> Answer {
    compute(&app, move |e| views::show::show(e, &id).map(Json).ok_or_else(|| not_found("unknown id"))).await
}

/// GET /api/review-queue: the shows of the Review tab, the shows without a tier first
pub(super) async fn review_queue(State(app): State<Shared>, Query(p): Params) -> Answer {
    let unrated_only = flag(&p, "unrated_only", false)?;
    Ok(Json(compute(&app, move |e| views::lists::review_queue(e, unrated_only)).await))
}
