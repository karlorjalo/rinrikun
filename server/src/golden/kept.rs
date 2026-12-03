//! The answers that the server keeps (app/answers.rs) follow the data: a change of the user
//! gives new answers, and the fixed part of the map stays while the engine lives.

use std::sync::Arc;

use super::invented_app;
use crate::app::reload::{load, replace_engine};
use crate::app::state::change;
use crate::models::lists::RecommendOptions;
use crate::views;

/// Nothing listens on port 0: these tests ask for no page and no poster
const NO_SERVER: &str = "http://127.0.0.1:0";

fn list() -> RecommendOptions<'static> {
    RecommendOptions { k: 8, seed: None, diverse: false, new_only: false, usual: false, links: true }
}

#[tokio::test]
async fn a_change_of_the_user_gives_a_new_version_with_new_answers() {
    let app = invented_app("kept-change", true, NO_SERVER);
    let (version, titles, map) = {
        let engine = app.engine.read().unwrap();
        app.answers.list(&engine, &list()).unwrap();
        (engine.version(), app.answers.titles(&engine), app.answers.fixed_map(&engine))
    };
    {
        // The same version: the same kept answer, not a new one
        let engine = app.engine.read().unwrap();
        assert!(Arc::ptr_eq(&titles, &app.answers.titles(&engine)));
    }

    change(&app, |engine, store| engine.set_show_tier(store, "al:155", Some("S"))).await.unwrap();

    let engine = app.engine.read().unwrap();
    assert_ne!(engine.version(), version);
    // The titles have the tiers: the answer is new. The list is the list for the data of now.
    assert_ne!(app.answers.titles(&engine).etag, titles.etag);
    assert_eq!(app.answers.list(&engine, &list()).unwrap(), views::lists::recommend(&engine, &list()).unwrap());
    // The fixed part of the map has no data of the user: the same answer as before
    assert!(Arc::ptr_eq(&map, &app.answers.fixed_map(&engine)));
}

#[tokio::test]
async fn the_log_of_a_list_keeps_the_version() {
    let app = invented_app("kept-log", true, NO_SERVER);
    let (version, titles) = {
        let engine = app.engine.read().unwrap();
        (engine.version(), app.answers.titles(&engine))
    };

    change(&app, |engine, store| engine.log_list(store, &[("al:144".to_string(), 0)], "all")).await.unwrap();

    let engine = app.engine.read().unwrap();
    assert_eq!(engine.version(), version);
    assert!(Arc::ptr_eq(&titles, &app.answers.titles(&engine)));
}

#[test]
fn a_loaded_engine_has_its_own_numbers_and_its_own_map() {
    let app = invented_app("kept-load", false, NO_SERVER);
    let (load_id, version, map) = {
        let engine = app.engine.read().unwrap();
        (engine.load_id(), engine.version(), app.answers.fixed_map(&engine))
    };

    // The watcher loads the data again after a change of the database by a different program
    let loaded = load(&app.db).unwrap();
    let new_map = loaded.fixed_map.clone();
    assert_ne!(loaded.engine.load_id(), load_id);
    assert_ne!(loaded.engine.version(), version);
    replace_engine(&app, loaded);

    // The server gives the map that came with the new engine, and makes no other one
    let engine = app.engine.read().unwrap();
    assert!(Arc::ptr_eq(&new_map, &app.answers.fixed_map(&engine)));
    assert!(!Arc::ptr_eq(&map, &new_map));
}
