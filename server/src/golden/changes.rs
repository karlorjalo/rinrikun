//! The changes of the data of the user: the answer of each change, and its effect on the next
//! answers. Each change goes into the database, and the server has it in memory at once.

use axum::http::Method;
use serde_json::json;

use super::{Server, ask, get_of};

#[tokio::test]
async fn golden_answers_of_each_change() {
    // No page server and no library server: nothing listens on port 0
    let mut s = Server::start("changes", true, "http://127.0.0.1:0");
    let map = s.send("map-before", get_of("/api/vector-map").short()).await;
    let titles = s.send("titles-before", get_of("/api/shows").short()).await;
    s.send("ratings-before", get_of("/api/ratings").short()).await;

    // A tier for a show of the user without a tier. The letter can be small.
    s.post("tier", "/api/weights", json!({"id": "al:155", "tier": "a"})).await;
    s.get("tier-show", "/api/show/al:155").await;
    s.get("tier-profile", "/api/profile").await;
    s.get("tier-weights", "/api/weights").await;
    s.get("tier-map-user", "/api/vector-map/user").await;
    s.send("tier-ratings", get_of("/api/ratings").short()).await;
    s.send("tier-map-match", get_of("/api/vector-map/match").short()).await;
    // The titles have the tiers, thus their ETag is new. The fixed part of the map is the same.
    s.send("tier-titles", get_of("/api/shows").header("if-none-match", &titles.etag).short()).await;
    s.send("tier-map", get_of("/api/vector-map").header("if-none-match", &map.etag)).await;

    // A library show with two anime: the tier goes to the three rows
    s.post("tier-library", "/api/weights", json!({"id": "jf:a07", "tier": "S"})).await;
    s.get("tier-library-anime", "/api/show/al:142").await;
    s.post("tier-none", "/api/weights", json!({"id": "jf:a07", "tier": null})).await;
    s.send("tier-delete", ask(Method::DELETE, "/api/weights?id=al:101")).await;
    s.get("tier-delete-weights", "/api/weights").await;
    s.send("tier-review-queue", get_of("/api/review-queue?unrated_only=true").short()).await;

    // Watched by hand: a new show of the user, and back. A library show stays a show of the user.
    s.post("watched", "/api/watched", json!({"id": "al:162"})).await;
    s.get("watched-list", "/api/watched").await;
    s.get("watched-profile", "/api/profile").await;
    s.post("watched-not", "/api/watched", json!({"id": "al:162", "watched": false})).await;
    s.post("watched-library", "/api/watched", json!({"id": "jf:a01", "watched": 0})).await;
    s.get("watched-show", "/api/show/al:162").await;

    // Removed shows. `al:120` and `al:133` have the answer "not interested": a removal replaces
    // the answer, and to put the show back deletes the answer.
    s.post("dismissed", "/api/dismissed", json!({"id": "al:164"})).await;
    s.post("dismissed-answered", "/api/dismissed", json!({"id": "al:120", "dismissed": true})).await;
    s.post("dismissed-back", "/api/dismissed", json!({"id": "al:164", "dismissed": false})).await;
    s.post("dismissed-back-answered", "/api/dismissed", json!({"id": "al:133", "dismissed": 0})).await;
    s.get("dismissed-list", "/api/dismissed").await;

    // The answers of the Discover deck. The answer of a card keeps the match that the deck showed.
    let deck = s.get("discover", "/api/discover?count=4").await.json();
    let card = |n: usize| deck["cards"][n]["id"].as_str().unwrap().to_string();
    s.post("interest", "/api/interest", json!({"id": card(0), "value": true, "source": "deck"})).await;
    s.post("interest-not", "/api/interest", json!({"id": card(1), "value": 0, "source": "deck"})).await;
    // "Interested" puts a removed show back
    s.post("interest-removed", "/api/interest", json!({"id": "al:106", "value": true})).await;
    s.post("interest-none", "/api/interest", json!({"id": "al:108", "value": null})).await;
    s.post("interest-own-show", "/api/interest", json!({"id": "al:102", "value": true})).await;
    s.get("interest-watch-list", "/api/interest").await;
    s.get("interest-results", "/api/interest/results").await;
    s.get("interest-discover", "/api/discover?count=4").await;

    // A list without a seed goes into the log, with its formula. A list with a seed does not.
    s.get("recommend", "/api/recommend?k=8").await;
    s.get("recommend-log", "/api/rec-log").await;
    s.get("recommend-usual", "/api/recommend?k=8&kinds=usual&links=false").await;
    s.get("recommend-usual-log", "/api/rec-log").await;
    s.send("recommend-again", get_of("/api/recommend?k=8").short()).await;
    s.send("recommend-seed", get_of("/api/recommend?k=5&seed=al:101").short()).await;
    s.send("recommend-seed-log", get_of("/api/rec-log").short()).await;
    s.get("steps", "/api/recommend/steps?k=8").await;

    // The changes that the server refuses
    s.post("weights-unknown", "/api/weights", json!({"id": "nope", "tier": "A"})).await;
    s.post("weights-no-id", "/api/weights", json!({"tier": "A"})).await;
    s.send("weights-delete-no-id", ask(Method::DELETE, "/api/weights")).await;
    s.send("watched-no-json", ask(Method::POST, "/api/watched")).await;
    s.send("page-no-server", get_of("/profile")).await;
    s.end();
}
