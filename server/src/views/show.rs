//! One show as JSON: the full row, the card of a list, and the match.

use serde_json::{Map, Value};

use crate::models::engine::Engine;
use crate::models::math::round1;
use crate::models::store::truthy;

/// The fields of the data of a row that the page never reads: no answer has them
const UNUSED_FIELDS: [&str; 3] = ["recommendations", "provider_ids", "added_at"];
/// The long fields that a card in a list does not show. The answers with all fields:
/// /api/show (the detail window), /api/discover and /api/review-queue (the cards of the decks).
const CARD_LEFT_OUT: [&str; 3] = ["overview", "studios", "tag_ranks"];

/// `display_similarity`: a centered cosine (-1 to 1) as a percentage (0 to 100)
fn display_similarity(sim: f32) -> f64 {
    round1((1.0 + sim as f64) * 50.0)
}

/// `poster_of`: the address of the poster of a row. A library row uses the poster of its
/// AniList entry, or the address of this server that passes the poster on from Jellyfin.
pub(super) fn poster_of(engine: &Engine, j: usize) -> Value {
    let r = &engine.rows[j];
    if r.source != "library" {
        return r.data["poster"].clone();
    }
    let source = engine.tag_source(j);
    if source != j && truthy(&engine.rows[source].data["poster"]) {
        return engine.rows[source].data["poster"].clone();
    }
    if truthy(&r.data["poster"]) { Value::from(format!("/api/poster/{}", r.id)) } else { Value::Null }
}

/// `public_row`: a copy of a row for the API. A library row gets the AniList id and the
/// crowd score of its AniList entry. Its own rating moves to `library_score`. The fields that
/// the page never reads (UNUSED_FIELDS) are not in the copy.
fn public_row(engine: &Engine, j: usize) -> Map<String, Value> {
    let r = &engine.rows[j];
    let mut out = r.data.clone();
    for key in UNUSED_FIELDS {
        out.remove(key);
    }
    out.insert("owned".into(), Value::from(r.owned as i64));
    out.insert("manual_watched".into(), Value::from(r.manual_watched as i64));
    out.insert("tier".into(), r.tier.clone().map(Value::from).unwrap_or(Value::Null));
    out.insert("weight".into(), Value::from(r.weight));
    out.insert("dismissed".into(), Value::from(engine.refused(&r.id) as i64));
    out.insert("interest".into(), engine.interest.get(&r.id).map(|&v| Value::from(v)).unwrap_or(Value::Null));
    out.insert("poster".into(), poster_of(engine, j));
    let source = engine.tag_source(j);
    if source != j {
        out.insert("anilist_id".into(), engine.rows[source].data["anilist_id"].clone());
        out.insert("library_score".into(), r.data["score"].clone());
        out.insert("score".into(), engine.rows[source].data["score"].clone());
    }
    out
}

/// `_result`: a row of a list, with its similarity to a seed and the tags that it shares with the seed
fn result(engine: &Engine, j: usize, similarity: Option<f32>, seed: Option<usize>) -> Map<String, Value> {
    let mut out = public_row(engine, j);
    if let Some(s) = similarity {
        out.insert("similarity".into(), Value::from(display_similarity(s)));
    }
    let shared: Vec<String> = match seed {
        Some(s) => {
            let mut tags: Vec<String> = engine.rows[s].tags.iter().filter(|t| engine.rows[j].tags.contains(t)).cloned().collect();
            tags.sort();
            tags.dedup();
            tags
        }
        None => Vec::new(),
    };
    out.insert("shared_tags".into(), Value::from(shared));
    out
}

/// A row of a list of cards: `result` without the long fields that a card does not show
/// (CARD_LEFT_OUT). The detail window of the page gets the full row from /api/show.
pub(super) fn card(engine: &Engine, j: usize, similarity: Option<f32>, seed: Option<usize>) -> Map<String, Value> {
    let mut out = result(engine, j, similarity, seed);
    for key in CARD_LEFT_OUT {
        out.remove(key);
    }
    out
}

/// `with_match`: add the match, and for a row without a tier the letter of the tier guess
pub(super) fn with_match(engine: &Engine, mut results: Vec<Map<String, Value>>) -> Vec<Value> {
    let matches = engine.match_percent();
    let guesses = engine.tier_guess();
    results
        .iter_mut()
        .map(|r| {
            let j = engine.pos[r["id"].as_str().unwrap_or_default()];
            let m = matches[j];
            r.insert("match".into(), if m.is_nan() { Value::Null } else { Value::from(round1(m as f64)) });
            let letter = if r.get("tier").is_none_or(Value::is_null) { Engine::guess_letter(guesses[j]) } else { None };
            r.insert("tier_guess".into(), letter.map(Value::from).unwrap_or(Value::Null));
            Value::Object(std::mem::take(r))
        })
        .collect()
}

/// The rows with all their fields, for the cards of the Discover deck and of the Review tab
pub(super) fn listed(engine: &Engine, rows: impl IntoIterator<Item = usize>) -> Vec<Value> {
    with_match(engine, rows.into_iter().map(|j| result(engine, j, None, None)).collect())
}

/// The rows for a list of cards
pub(super) fn listed_cards(engine: &Engine, rows: impl IntoIterator<Item = usize>) -> Vec<Value> {
    with_match(engine, rows.into_iter().map(|j| card(engine, j, None, None)).collect())
}

/// GET /api/show/{id}
pub fn show(engine: &Engine, id: &str) -> Option<Value> {
    let &j = engine.pos.get(id)?;
    with_match(engine, vec![public_row(engine, j)]).pop()
}
