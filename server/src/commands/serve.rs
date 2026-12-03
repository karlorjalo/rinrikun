//! The command `rinrikun serve`: the HTTP server of the app. It answers the API (/api/...), and it
//! passes each other request on to the page server, a Node server that renders the page (node
//! web/build). Thus the browser sees one address.
//!
//! The server changes the data of the user (tiers, watched marks, removed shows, answers). With
//! --read-only it only reads: a request that changes data gets the answer 405. When a different
//! program (the weekly build) changes the database, the server loads the data again.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::app::reload::{load, watch};
use crate::app::state::App;
use crate::controllers::router;
use crate::models::lists::Random;

pub fn run(args: &[String]) -> Result<()> {
    let mut db: Option<PathBuf> = None;
    let mut addresses: Vec<SocketAddr> = Vec::new();
    let mut root: Option<PathBuf> = None;
    let mut web: Option<String> = None;
    let mut write = true;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--listen" => addresses.push(rest.next().context("--listen needs an address")?.parse().context("the address is not valid")?),
            "--root" => root = Some(PathBuf::from(rest.next().context("--root needs a folder")?)),
            "--web" => web = Some(rest.next().context("--web needs an address")?.clone()),
            "--read-only" => write = false,
            other if db.is_none() && !other.starts_with("--") => db = Some(PathBuf::from(other)),
            other => bail!("unknown argument {other}"),
        }
    }
    let db = db.context("usage: rinrikun serve <database> [--listen address]... [--root folder] [--web address] [--read-only]")?;
    // The page server
    let web = web.or_else(|| std::env::var("RINRIKUN_WEB").ok()).unwrap_or_else(|| "http://127.0.0.1:8780".into());
    let db = std::fs::canonicalize(&db).with_context(|| format!("no database at {}", db.display()))?;
    if addresses.is_empty() {
        addresses.push("127.0.0.1:8775".parse()?);
    }
    // The folder of the project: it has anilist_cache/ (the pictures of the Discover deck). By default it is the folder of the database.
    let root = root.unwrap_or_else(|| db.parent().map(Path::to_path_buf).unwrap_or_default());
    let started = std::time::Instant::now();
    let loaded = load(&db)?;
    eprintln!("{} shows loaded in {:.2?}", loaded.engine.len(), started.elapsed());
    let app = App::new(loaded, db, root, web, write, Random::from_time())?;
    eprintln!("{}", if write { "this server changes the data" } else { "this server only reads" });
    watch(app.clone());
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(async move {
        let mut servers = Vec::new();
        for address in &addresses {
            let listener = tokio::net::TcpListener::bind(address).await.with_context(|| format!("cannot listen on {address}"))?;
            eprintln!("listening on http://{address}");
            servers.push(tokio::spawn(axum::serve(listener, router(app.clone())).into_future()));
        }
        for server in servers {
            server.await??;
        }
        Ok(())
    })
}
