//! The lists of shows as JSON: the tabs of the page, the recommendations and the Discover deck.

use anyhow::Result;
use serde_json::{Value, json};

use super::show::{card, listed, listed_cards, with_match};
use crate::models::engine::Engine;
use crate::models::lists::{Random, RecommendOptions, Recommendation};

/// GET /api/ratings: the rated shows of the user, by tier and then by match
pub fn ratings(engine: &Engine) -> Value {
    let mut out = listed_cards(engine, engine.owned_idx.iter().copied().filter(|&i| engine.rows[i].tier.is_some()));
    let order = |t: Option<&str>| match t {
        Some("S") => 0,
        Some("A") => 1,
        Some("B") => 2,
        Some("C") => 3,
        Some("D") => 4,
        _ => 99,
    };
    // A stable sort: the highest match first, and -0.0 is equal to 0.0
    out.sort_by(|a, b| {
        let key = |v: &Value| (order(v["tier"].as_str()), v["match"].as_f64().unwrap_or(0.0));
        let (ka, kb) = (key(a), key(b));
        ka.0.cmp(&kb.0).then(kb.1.partial_cmp(&ka.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    Value::from(out)
}

/// GET /api/watched: the shows that the user marked as watched by hand
pub fn watched(engine: &Engine) -> Value {
    Value::from(listed_cards(engine, (0..engine.len()).filter(|&i| engine.rows[i].manual_watched && !engine.is_duplicate(i))))
}

/// GET /api/dismissed: the shows that the user does not want
pub fn dismissed(engine: &Engine) -> Value {
    Value::from(listed_cards(engine, engine.refused_ids().iter().map(|id| engine.pos[id])))
}

/// GET /api/review-queue
pub fn review_queue(engine: &Engine, unrated_only: bool) -> Value {
    Value::from(listed(engine, engine.review_queue(unrated_only)))
}

/// GET /api/interest: the watch list, the highest match first
pub fn watch_list(engine: &Engine) -> Value {
    let rows = engine.interest.iter().filter(|&(_, &v)| v != 0).map(|(id, _)| engine.pos[id]).filter(|&j| !engine.rows[j].owned);
    let mut out = listed_cards(engine, rows);
    out.sort_by(|a, b| b["match"].as_f64().unwrap_or(0.0).total_cmp(&a["match"].as_f64().unwrap_or(0.0)));
    Value::from(out)
}

/// GET /api/similar
pub fn similar(engine: &Engine, id: &str, k: usize) -> Result<Value> {
    let seed = engine.pos[id];
    let list = engine.similar_to(id, k)?;
    Ok(Value::from(with_match(engine, list.iter().map(|&(j, s)| card(engine, j, Some(s), Some(seed))).collect())))
}

/// GET /api/recommend: a list of recommendations. The server writes a list without a seed into
/// the log (controllers/lists.rs), and it keeps such a list until the data changes
/// (app/answers.rs).
pub fn recommend(engine: &Engine, o: &RecommendOptions) -> Result<Value> {
    let list = engine.recommend(o.k, o.seed, o.diverse, o.new_only, o.usual, o.links)?;
    let rows = list
        .iter()
        .map(|rec: &Recommendation| {
            let mut out = card(engine, rec.row, rec.similarity, None);
            if let Some(f) = &rec.matched_favorite {
                out.insert("matched_favorite".into(), Value::from(f.clone()));
            }
            if let Some(f) = &rec.linked_favorite {
                out.insert("linked_favorite".into(), Value::from(f.clone()));
            }
            out.insert("franchise_owned".into(), Value::from(rec.franchise_owned));
            out
        })
        .collect();
    Ok(Value::from(with_match(engine, rows)))
}

/// GET /api/recommend/steps. The server keeps the steps until the data changes (app/answers.rs).
pub fn steps(engine: &Engine, k: usize, usual: bool, links: bool, new_only: bool) -> Value {
    let (info, steps) = engine.recommendation_steps(k, usual, links, new_only);
    json!({
        "kinds": if usual { "usual" } else { "all" },
        "links": links,
        "k": k,
        "info": {"shows": info.shows, "franchises": info.franchises, "removed": info.removed,
                 "liked": info.liked, "rated": info.rated, "sources": info.sources},
        "steps": steps.iter().map(|s| json!({"key": s.key, "count": s.count, "points": s.points})).collect::<Vec<_>>(),
    })
}

/// GET /api/discover: random cards, and the numbers of the answers
pub fn discover(engine: &Engine, count: usize, random: &mut Random) -> Value {
    let cards = engine.discover(count, random);
    let interested = engine.interest.values().filter(|&&v| v != 0).count();
    json!({
        "cards": listed(engine, cards.into_iter().map(|(j, _)| j)),
        "counts": {"interested": interested, "not_interested": engine.interest.len() - interested},
    })
}
