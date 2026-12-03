//! The answers of the changes as JSON.

use serde_json::{Value, json};

use crate::models::changes::TierChange;
use crate::models::engine::Engine;

/// POST and DELETE /api/weights
pub fn tier(change: &TierChange) -> Value {
    json!({"id": change.id, "tier": change.tier, "weight": change.weight, "ids": change.ids})
}

/// POST /api/watched
pub fn watched(id: &str, watched: bool, owned: i64) -> Value {
    json!({"id": id, "watched": watched, "owned": owned})
}

/// POST /api/dismissed
pub fn dismissed(id: &str, dismissed: bool) -> Value {
    json!({"id": id, "dismissed": dismissed})
}

/// POST /api/interest: the answer that the show has now, and the numbers of all answers
pub fn interest(engine: &Engine, id: &str) -> Value {
    let counts = engine.interest_counts();
    json!({
        "id": id,
        "interest": engine.interest.get(id).copied(),
        "dismissed": engine.refused(id) as i64,
        "counts": {"interested": counts.interested, "not_interested": counts.not_interested},
    })
}
