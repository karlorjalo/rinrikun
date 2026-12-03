//! rinrikun: a personal anime recommender. This program is the server of the app and its tools.
//!
//!   rinrikun serve <database> [--listen address]... [--root folder] [--web address] [--read-only]
//!       the HTTP server: the API, and the page through the page server (web/)
//!   rinrikun build [--root folder] [--db file] [--refresh-anilist] [--pool-only]
//!       the weekly rebuild of the catalog: Jellyfin, AniList, embeddings, map
//!   rinrikun build-check <database> [--embed N] [--tsne]
//!       check the text hashes, the embeddings and the map of a database (reads only)
//!   rinrikun evaluate [--db file] [--tiers] [--recent N] [--benchmark label]
//!       the offline test of the recommendations: the hidden franchise test (reads only)
//!   rinrikun timing <database>
//!       the time of each stage of the engine (reads only)
//!
//! The code is in layers. A file uses its own layer and the layers after it in this list (the
//! tests of layers.rs check it):
//!
//!   commands, controllers   the commands of the program, and the HTTP handlers of the server
//!   app                     what the handlers share while the server runs
//!   views                   the JSON shapes of the answers
//!   models, services        the data and the formulas, and the other servers
//!   support                 small tools without knowledge of the app
//!
//! One request of the API goes through three files: the handler in controllers/, the shape of
//! the answer in views/, the data and the formulas in models/.

mod app;
mod commands;
mod controllers;
#[cfg(test)]
mod golden;
#[cfg(test)]
mod layers;
mod models;
mod services;
mod support;
mod views;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("serve") => commands::serve::run(&args[1..]),
        Some("build") => commands::build::run(&args[1..]),
        Some("build-check") => commands::build::check(&args[1..]),
        Some("evaluate") => commands::evaluate::run(&args[1..]),
        Some("timing") => commands::timing::run(&args[1..]),
        _ => {
            eprintln!(
                "usage: rinrikun serve <database> [--listen address]... [--root folder] [--web address] [--read-only]
       rinrikun build [--root folder] [--db file] [--refresh-anilist] [--pool-only]
       rinrikun build-check <database> [--embed N] [--tsne]
       rinrikun evaluate [--db file] [--tiers] [--recent N] [--benchmark label]
       rinrikun timing <database>"
            );
            std::process::exit(2);
        }
    };
    if let Err(error) = result {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}
