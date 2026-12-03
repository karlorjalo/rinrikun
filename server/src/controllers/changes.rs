//! The handlers that change the data of the user. A server with --read-only gives 405.

use axum::Json;
use axum::extract::{Query, State};
use serde_json::{Value, json};

use super::error::{Answer, invalid};
use super::params::{Params, known_id, yes};
use crate::app::state::{Shared, change};
use crate::models::store::truthy;

/// POST /api/weights {id, tier}: give a show a tier. A tier of null takes the tier away.
pub(super) async fn post_weights(State(app): State<Shared>, Json(body): Json<Value>) -> Answer {
    let id = known_id(&app, body["id"].as_str())?;
    let tier = body["tier"].as_str().map(str::to_string);
    Ok(Json(change(&app, move |e, s| e.set_show_tier(s, &id, tier.as_deref())).await?))
}

/// DELETE /api/weights?id=...: take the tier away
pub(super) async fn delete_weights(State(app): State<Shared>, Query(p): Params) -> Answer {
    let id = p.get("id").ok_or_else(|| invalid("id"))?;
    let id = known_id(&app, Some(id))?;
    Ok(Json(change(&app, move |e, s| e.set_show_tier(s, &id, None)).await?))
}

/// POST /api/watched {id, watched}: mark a show as watched, or take the mark away
pub(super) async fn post_watched(State(app): State<Shared>, Json(body): Json<Value>) -> Answer {
    let id = known_id(&app, body["id"].as_str())?;
    let watched = yes(&body, "watched", true);
    let answer = change(&app, move |e, s| {
        let owned = e.set_watched(s, &id, watched)?;
        Ok(json!({"id": id, "watched": watched, "owned": owned}))
    })
    .await?;
    Ok(Json(answer))
}

/// POST /api/dismissed {id, dismissed}: remove a show from the recommendations, or put it back
pub(super) async fn post_dismissed(State(app): State<Shared>, Json(body): Json<Value>) -> Answer {
    let id = known_id(&app, body["id"].as_str())?;
    let dismissed = yes(&body, "dismissed", true);
    let answer = change(&app, move |e, s| {
        e.set_dismissed(s, &id, dismissed)?;
        Ok(json!({"id": id, "dismissed": dismissed}))
    })
    .await?;
    Ok(Json(answer))
}

/// POST /api/interest {id, value, source}: the answer of the user for a show. A value of null deletes the answer.
pub(super) async fn post_interest(State(app): State<Shared>, Json(body): Json<Value>) -> Answer {
    let id = known_id(&app, body["id"].as_str())?;
    let value = body.get("value").filter(|v| !v.is_null()).map(truthy);
    let source = if body["source"].as_str() == Some("deck") { "deck" } else { "page" };
    let answer = change(&app, move |e, s| {
        e.set_interest(s, &id, value, source)?;
        let interest = e.interest.get(&id).copied();
        Ok(json!({"id": id, "interest": interest, "dismissed": e.refused(&id) as i64, "counts": e.interest_counts()}))
    })
    .await?;
    Ok(Json(answer))
}
