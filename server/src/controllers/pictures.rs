//! The handlers for the pictures: the frames of the Discover deck, and the posters of the library.

use axum::Json;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value};

use super::error::{Answer, ApiError, invalid, not_found};
use super::params::Params;
use crate::app::state::{Shared, compute};
use crate::services::frames;

/// The largest number of shows in one request for pictures
const FRAMES_MAX: usize = 50;

/// GET /api/frames: the pictures of some shows, by the id of the show. The server asks AniList for
/// a show without a good file, and it keeps the answer in a file (see services/frames.rs). A show is not
/// in the result if it has no AniList entry, or if AniList gave no answer.
pub(super) async fn pictures(State(app): State<Shared>, Query(p): Params) -> Answer {
    let ids = p.get("ids").filter(|ids| ids.len() <= 2000).cloned().ok_or_else(|| invalid("ids"))?;
    let wanted = compute(&app, move |e| {
        let mut wanted: Vec<(String, i64)> = Vec::new();
        for id in ids.split(',') {
            let Some(&j) = e.pos.get(id) else { continue };
            if let Some(anilist) = e.rows[e.tag_source(j)].data["anilist_id"].as_i64() {
                if !wanted.iter().any(|(w, _)| w == id) {
                    wanted.push((id.to_string(), anilist));
                }
            }
        }
        wanted
    })
    .await;
    if wanted.len() > FRAMES_MAX {
        return Err(ApiError(StatusCode::BAD_REQUEST, format!("too many shows: the limit is {FRAMES_MAX}")));
    }
    // The request to AniList runs without the lock of the engine: a change of the data does not wait for it
    let cache = app.root.join("anilist_cache").join("frames");
    let out = tokio::task::spawn_blocking(move || {
        let mut found = frames::get_pictures(&cache, wanted.iter().map(|(_, anilist)| *anilist));
        let out: Map<String, Value> = wanted.into_iter().filter_map(|(id, anilist)| found.remove(&anilist).map(|p| (id, p))).collect();
        out
    })
    .await
    .expect("the request for the pictures stopped");
    Ok(Json(Value::Object(out)))
}

/// GET /api/poster/{id}: pass the poster of a library show on from Jellyfin.
///
/// The address of a poster of the library is on the Jellyfin server. A browser on a different
/// computer frequently cannot reach that server, but this server can. Only a library show without
/// an AniList entry uses this address: the other shows use the poster from AniList.
pub(super) async fn poster(State(app): State<Shared>, UrlPath(id): UrlPath<String>) -> Response {
    let address = compute(&app, move |e| {
        let r = &e.rows[*e.pos.get(&id)?];
        let poster = r.data.get("poster")?.as_str().filter(|p| !p.is_empty())?;
        (r.source == "library").then(|| poster.to_string())
    })
    .await;
    let Some(address) = address else { return not_found("no poster").into_response() };
    // A poster in the interface is small, thus ask Jellyfin for a small picture
    let url = format!("{address}{}maxWidth=400&quality=90", if address.contains('?') { '&' } else { '?' });
    let client = app.posters.clone();
    let answer = tokio::task::spawn_blocking(move || -> Result<(String, Vec<u8>), ureq::Error> {
        let mut answer = client.get(&url).call()?;
        // The type without its parameters. Without a type: text/plain.
        let kind = answer
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .map(|v| v.trim().to_ascii_lowercase())
            .filter(|v| v.contains('/'))
            .unwrap_or_else(|| "text/plain".into());
        let body = answer.body_mut().with_config().limit(32 << 20).read_to_vec()?;
        Ok((kind, body))
    })
    .await;
    match answer {
        Ok(Ok((kind, body))) => {
            let mut response = Response::new(Body::from(body));
            let headers = response.headers_mut();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_str(&kind).unwrap_or(HeaderValue::from_static("text/plain")));
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("max-age=86400"));
            response
        }
        _ => ApiError(StatusCode::BAD_GATEWAY, "the library server did not give the poster".into()).into_response(),
    }
}
