//! The numbers of the Profile tab as JSON: the profile, the answers of the Discover deck, the
//! log of the lists, and the tiers.

use serde_json::{Map, Value, json};

use crate::models::engine::Engine;

/// GET /api/profile
pub fn profile(engine: &Engine) -> Value {
    let mut summary = Map::new();
    for t in ["S", "A", "B", "C", "D", "unrated"] {
        summary.insert(t.into(), Value::from(0));
    }
    for &i in &engine.owned_idx {
        let key = match engine.rows[i].tier.as_deref() {
            Some(t) if summary.contains_key(t) && t != "unrated" => t.to_string(),
            _ => "unrated".to_string(),
        };
        let count = summary[&key].as_i64().unwrap() + 1;
        summary.insert(key, Value::from(count));
    }
    json!({
        "tier_summary": summary,
        "owned_count": engine.owned_idx.len(),
        "library_count": engine.owned_idx.iter().filter(|&&i| engine.rows[i].source == "library").count(),
        "manual_count": engine.manual_count,
        "total_count": engine.len(),
    })
}

/// GET /api/interest/results
pub fn interest_results(engine: &Engine) -> Value {
    let r = engine.interest_results();
    json!({
        "answers": r.answers,
        "interested": r.interested,
        "not_interested": r.not_interested,
        "groups": r.groups.iter().map(|g| json!({"low": g.low, "high": g.high, "answers": g.answers, "interested": g.interested})).collect::<Vec<_>>(),
        "model": r.model.map(|(pairs, auc)| json!({"pairs": pairs, "auc": auc})),
        "popular": r.popular.map(|p| p as i64),
    })
}

/// GET /api/rec-log: what the user did with the shows that the lists of recommendations gave
pub fn rec_log(engine: &Engine) -> Value {
    let order = ["S", "A", "B", "C", "D"];
    let mut mine: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for &i in &engine.owned_idx {
        mine.entry(engine.row_fr[i]).or_default().push(i);
    }
    let (mut shown, mut added, mut unrated, mut removed) = (0, 0, 0, 0);
    let mut since: Option<String> = None;
    let mut tiers = [0usize; 5];
    let mut formulas = [[0usize; 3]; 2];
    let mut shows = Vec::new();
    for entry in &engine.rec_log {
        let Some(&j) = engine.pos.get(&entry.id) else { continue };
        let formula = if entry.kinds.as_deref().unwrap_or("").ends_with("no links") { 1 } else { 0 };
        shown += 1;
        formulas[formula][0] += 1;
        if since.as_ref().is_none_or(|s| entry.first_seen < *s) {
            since = Some(entry.first_seen.clone());
        }
        if let Some(rows) = mine.get(&engine.row_fr[j]) {
            added += 1;
            formulas[formula][1] += 1;
            let tier = rows.iter().filter_map(|&i| order.iter().position(|t| Some(*t) == engine.rows[i].tier.as_deref())).min();
            match tier {
                Some(t) => tiers[t] += 1,
                None => unrated += 1,
            }
            let r = &engine.rows[rows[0]];
            shows.push((entry.first_seen.clone(), r.id.clone(), json!({
                "id": r.id, "title": r.data["title"], "title_native": r.data["title_native"],
                "tier": tier.map(|t| order[t]), "first_seen": entry.first_seen, "best_rank": entry.best_rank,
            })));
        } else if engine.refused(&entry.id) {
            removed += 1;
            formulas[formula][2] += 1;
        }
    }
    shows.sort_by(|a, b| (&b.0, &b.1).cmp(&(&a.0, &a.1)));
    let counts = |f: [usize; 3]| json!({"shown": f[0], "added": f[1], "removed": f[2]});
    json!({
        "since": since, "shown": shown, "added": added, "unrated": unrated, "removed": removed,
        "tiers": order.iter().zip(tiers).map(|(t, n)| (t.to_string(), Value::from(n))).collect::<Map<_, _>>(),
        "shows": shows.into_iter().map(|(_, _, v)| v).collect::<Vec<_>>(),
        "formulas": {"links": counts(formulas[0]), "no links": counts(formulas[1])},
    })
}

/// GET /api/weights: the tiers as the database has them
pub fn weights(engine: &Engine) -> Value {
    Value::from(
        engine.stored_weights
            .iter()
            .map(|(id, tier, weight)| (id.clone(), json!({"tier": tier, "weight": weight})))
            .collect::<Map<_, _>>(),
    )
}
