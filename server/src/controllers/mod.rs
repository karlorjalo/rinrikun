//! The controllers: the HTTP handlers of the server. This file has the router: each address of
//! the API with its handler. A handler checks the parameters, asks the model or changes the
//! data (app/state.rs), and gives the JSON that a view makes.

mod changes;
mod error;
mod lists;
mod pages;
mod params;
mod pictures;
mod shows;

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::Value;
use tower_http::compression::CompressionLayer;

use self::error::{not_found, wrong_method};
use crate::app::answers::Answers;
use crate::app::prepared::Prepared;
use crate::app::state::{Shared, compute};
use crate::models::engine::Engine;
use crate::views;

/// Each address of the server with its handler. An address that gives the JSON of one view
/// without a parameter has no handler of its own: `simple` gives the answer of the view.
pub fn router(app: Shared) -> Router {
    Router::new()
        .route("/api/profile", get(|s| simple(s, views::profile::profile)))
        .route("/api/vector-map", get(|s, h| prepared(s, h, Answers::fixed_map)))
        .route("/api/vector-map/match", get(|s| simple(s, views::map::map_match)))
        .route("/api/vector-map/user", get(|s| simple(s, views::map::map_user)))
        .route("/api/weights", get(|s| simple(s, views::profile::weights)).post(changes::post_weights).delete(changes::delete_weights))
        .route("/api/review-queue", get(shows::review_queue))
        .route("/api/ratings", get(|s| simple(s, views::lists::ratings)))
        .route("/api/watched", get(|s| simple(s, views::lists::watched)).post(changes::post_watched))
        .route("/api/dismissed", get(|s| simple(s, views::lists::dismissed)).post(changes::post_dismissed))
        .route("/api/discover", get(lists::discover))
        .route("/api/interest", get(|s| simple(s, views::lists::watch_list)).post(changes::post_interest))
        .route("/api/interest/results", get(|s| simple(s, views::profile::interest_results)))
        .route("/api/frames", get(pictures::pictures))
        .route("/api/similar", get(lists::similar))
        .route("/api/show/{*id}", get(shows::show))
        .route("/api/recommend", get(lists::recommend))
        .route("/api/recommend/steps", get(lists::steps))
        .route("/api/rec-log", get(|s| simple(s, views::profile::rec_log)))
        .route("/api/shows", get(|s, h| prepared(s, h, Answers::titles)))
        .route("/api/poster/{*id}", get(pictures::poster))
        // A wildcard does not match an empty rest: "/next/" needs its own route
        .route("/next", get(old_address))
        .route("/next/", get(old_address))
        .route("/next/{*rest}", get(old_address))
        .fallback(fallback)
        .method_not_allowed_fallback(wrong_method)
        .layer(CompressionLayer::new())
        .with_state(app)
}

/// The answer of a view that needs only the engine
async fn simple(State(app): State<Shared>, work: fn(&Engine) -> Value) -> Json<Value> {
    Json(compute(&app, work).await)
}

/// A large answer that the server keeps with its gzip bytes and its ETag (see app/answers.rs)
async fn prepared(State(app): State<Shared>, headers: HeaderMap, work: fn(&Answers, &Engine) -> Arc<Prepared>) -> Response {
    let shared = app.clone();
    let prepared = compute(&app, move |engine| work(&shared.answers, engine)).await;
    crate::app::prepared::answer(&prepared, &headers)
}

/// Each address that has no route of this server. A GET request outside /api is a page. An
/// unknown address of the API gets 404, and a change of a page gets 405.
async fn fallback(State(app): State<Shared>, request: Request) -> Response {
    let path = request.uri().path();
    if path == "/api" || path.starts_with("/api/") {
        return not_found("Not Found").into_response();
    }
    if request.method() == Method::GET || request.method() == Method::HEAD {
        return pages::page(&app, request).await;
    }
    wrong_method().await.into_response()
}

/// /next and each address below it: the address of the page while it was new. It now goes to the
/// same address without /next (a permanent redirect).
async fn old_address(request: Request) -> Response {
    let rest = request.uri().path().strip_prefix("/next").unwrap_or("");
    let rest = if rest.is_empty() { "/" } else { rest };
    let query = request.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    match HeaderValue::from_str(&format!("{rest}{query}")) {
        Ok(location) => (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, location)]).into_response(),
        Err(_) => not_found("Not Found").into_response(),
    }
}
