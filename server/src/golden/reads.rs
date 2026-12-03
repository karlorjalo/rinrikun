//! The answers of a server that only reads (--read-only): each GET address of the API, the
//! errors of the parameters, the pictures, the pages, and the refusal of each change.

use axum::http::Method;
use serde_json::json;

use super::{Server, ask, get_of, post_of, stand_in};

#[tokio::test]
async fn golden_answers_of_a_server_that_only_reads() {
    let other = stand_in().await;
    let mut s = Server::start("reads", false, &other);

    // The Profile tab. The fixed part of the map and the titles have an ETag and gzip bytes.
    s.get("profile", "/api/profile").await;
    let map = s.get("map", "/api/vector-map").await;
    s.send("map-gzip", get_of("/api/vector-map").header("accept-encoding", "gzip, deflate, br").short()).await;
    s.send("map-not-changed", get_of("/api/vector-map").header("if-none-match", &map.etag)).await;
    s.send("map-other-etag", get_of("/api/vector-map").header("if-none-match", "\"an-old-version\"").short()).await;
    s.get("map-match", "/api/vector-map/match").await;
    s.get("map-user", "/api/vector-map/user").await;
    s.get("weights", "/api/weights").await;
    s.get("interest-results", "/api/interest/results").await;
    s.get("rec-log", "/api/rec-log").await;
    let titles = s.get("titles", "/api/shows").await;
    s.send("titles-gzip", get_of("/api/shows").header("accept-encoding", "gzip").short()).await;
    s.send("titles-not-changed", get_of("/api/shows").header("if-none-match", &format!("W/{}", titles.etag))).await;

    // The lists of cards
    s.get("ratings", "/api/ratings").await;
    s.send("ratings-gzip", get_of("/api/ratings").header("accept-encoding", "gzip").short()).await;
    s.get("watched", "/api/watched").await;
    s.get("dismissed", "/api/dismissed").await;
    s.get("watch-list", "/api/interest").await;
    s.get("review-queue", "/api/review-queue").await;
    s.get("review-queue-unrated", "/api/review-queue?unrated_only=true").await;
    s.get("discover", "/api/discover?count=6").await;
    s.get("discover-next", "/api/discover").await;

    // One show: an anime of a library show, a library show with an anime, a library show
    // without an anime, an anime of a franchise of the user
    s.get("show-anime-of-library", "/api/show/al:103").await;
    s.get("show-library", "/api/show/jf:a01").await;
    s.get("show-library-only", "/api/show/jf:a08").await;
    s.get("show-catalog", "/api/show/al:123").await;
    s.get("similar", "/api/similar?id=al:101&k=5").await;
    s.get("similar-library", "/api/similar?id=jf:a07&k=4").await;

    // The Recommendations tab
    s.get("recommend", "/api/recommend?k=8").await;
    s.get("recommend-default", "/api/recommend").await;
    s.get("recommend-diverse", "/api/recommend?k=8&mode=diverse").await;
    s.get("recommend-usual-new", "/api/recommend?k=8&kinds=usual&links=false&new_only=true").await;
    s.get("recommend-seed", "/api/recommend?k=6&seed=al:101").await;
    s.get("recommend-seed-new", "/api/recommend?k=6&seed=jf:a01&new_only=1").await;
    s.get("steps", "/api/recommend/steps?k=8").await;
    s.get("steps-usual-all", "/api/recommend/steps?k=8&kinds=usual&links=false&new_only=false").await;
    // A read-only server writes no list into the log
    s.send("rec-log-same", get_of("/api/rec-log").short()).await;

    // The pictures: from the files of the cache, and the poster of a library show
    s.get("frames", "/api/frames?ids=al:103,jf:a02,jf:a08,nope,al:103").await;
    let many: Vec<String> = (101..=151).map(|id| format!("al:{id}")).collect();
    s.get("frames-too-many", &format!("/api/frames?ids={}", many.join(","))).await;
    s.get("frames-no-ids", "/api/frames").await;
    s.get("poster", "/api/poster/jf:a08").await;
    s.get("poster-not-library", "/api/poster/al:101").await;
    s.get("poster-none", "/api/poster/jf:a10").await;
    s.get("poster-unknown", "/api/poster/nope").await;

    // The errors of the parameters
    s.get("show-unknown", "/api/show/nope").await;
    s.get("similar-no-id", "/api/similar").await;
    s.get("similar-unknown", "/api/similar?id=nope").await;
    s.get("similar-k-too-large", "/api/similar?id=al:101&k=101").await;
    s.get("recommend-k-zero", "/api/recommend?k=0").await;
    s.get("recommend-mode", "/api/recommend?mode=other").await;
    s.get("recommend-seed-unknown", "/api/recommend?seed=nope").await;
    s.get("review-queue-flag", "/api/review-queue?unrated_only=maybe").await;
    s.get("discover-count", "/api/discover?count=51").await;
    s.get("steps-kinds", "/api/recommend/steps?kinds=none").await;

    // The addresses outside the API: the old address, and the pages of the page server
    s.get("api-unknown", "/api/nothing").await;
    s.get("old-address", "/next/profile?tab=map").await;
    s.get("old-address-root", "/next").await;
    let page = get_of("/profile?x=1")
        .header("accept", "text/html")
        .header("accept-language", "en")
        .header("cookie", "theme=dark")
        .header("user-agent", "golden-test")
        .header("x-secret", "not passed on");
    s.send("page", page).await;
    s.send("page-redirect", get_of("/old").header("user-agent", "golden-test")).await;
    s.send("page-missing", get_of("/no-such-page").header("user-agent", "golden-test")).await;
    s.send("page-post", ask(Method::POST, "/profile")).await;

    // A change: this server only reads
    s.post("weights-read-only", "/api/weights", json!({"id": "al:101", "tier": "A"})).await;
    s.send("weights-delete-read-only", ask(Method::DELETE, "/api/weights?id=al:101")).await;
    s.post("watched-read-only", "/api/watched", json!({"id": "al:110"})).await;
    s.post("dismissed-read-only", "/api/dismissed", json!({"id": "al:110"})).await;
    s.post("interest-read-only", "/api/interest", json!({"id": "al:110", "value": true})).await;
    s.send("weights-put", post_of("/api/weights", json!({})).method(Method::PUT)).await;
    s.end();
}
