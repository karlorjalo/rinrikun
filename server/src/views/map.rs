//! The map as JSON: the fixed part, the part of the user, and the match of the points. The
//! titles of all shows are here too: they are the second large answer that the server keeps.

use serde_json::{Map, Value, json};

use super::show::poster_of;
use crate::models::engine::Engine;
use crate::models::math::round1;

fn round_to(x: f64, places: usize) -> f64 {
    format!("{x:.places$}").parse().unwrap_or(x)
}

/// GET /api/vector-map: the fixed part of the map: the points, the areas and the size of a
/// cell. It has no data of the user, thus it stays the same until the engine loads again. The
/// server keeps its answer for that time (app/answers.rs), and the browser keeps it too.
pub fn vector_map(engine: &Engine) -> Value {
    let mut points = Vec::new();
    for i in engine.unique_rows() {
        let r = &engine.rows[i];
        let genres: Vec<Value> = r.data["genres"].as_array().map(|g| g.iter().take(2).cloned().collect()).unwrap_or_default();
        let mut point = json!({
            "id": r.id,
            "x": round_to(engine.coords[i].0 as f64, 4), "y": round_to(engine.coords[i].1 as f64, 4),
            "gx": round_to(engine.grid[i].0 as f64, 5), "gy": round_to(engine.grid[i].1 as f64, 5),
            "title": r.data["title"], "title_native": r.data["title_native"], "year": r.data["year"],
            "poster": poster_of(engine, i), "genres": genres,
            "score": engine.rows[engine.tag_source(i)].data["score"],
        });
        let aka = engine.other_titles(i);
        if !aka.is_empty() {
            point["aka"] = Value::from(aka);
        }
        points.push(point);
    }
    json!({
        "points": points,
        "regions": engine.regions,
        "cell": {"w": engine.cell.0, "h": engine.cell.1},
    })
}

/// GET /api/vector-map/user: the part of the user of the map: the points of the shows that
/// the user has or that have a tier, by the id of the show. Each other point is a catalog
/// show. The answer is small, and the page asks for it at each load.
pub fn map_user(engine: &Engine) -> Value {
    let shows: Map<String, Value> = engine
        .unique_rows()
        .into_iter()
        .map(|i| &engine.rows[i])
        .filter(|r| r.owned || r.tier.is_some())
        .map(|r| (r.id.clone(), json!({"owned": r.owned as i64, "tier": r.tier})))
        .collect();
    json!({"shows": shows})
}

/// GET /api/vector-map/match: the match of each point of the map
pub fn map_match(engine: &Engine) -> Value {
    let matches = engine.match_percent();
    Value::from(
        engine.unique_rows()
            .into_iter()
            .map(|i| if matches[i].is_nan() { Value::Null } else { Value::from(round1(matches[i] as f64)) })
            .collect::<Vec<_>>(),
    )
}

/// GET /api/shows: the titles of all shows, for the search box
pub fn titles(engine: &Engine) -> Value {
    Value::from(
        (0..engine.len())
            .map(|i| {
                let r = &engine.rows[i];
                json!({
                    "id": r.id, "title": r.data["title"], "title_native": r.data["title_native"], "year": r.data["year"],
                    "poster": poster_of(engine, i), "owned": r.owned as i64, "manual_watched": r.manual_watched as i64,
                    "tier": r.tier, "weight": r.weight, "aka": engine.other_titles(i),
                })
            })
            .collect::<Vec<_>>(),
    )
}
