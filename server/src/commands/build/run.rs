//! The command `rinrikun build`: the steps of the weekly rebuild (see mod.rs).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result, bail};

use super::writer::Writer;
use super::{ShowRow, embed, idmap, jellyfin, layout, matching, pool};
use crate::models::engine::Engine;
use crate::models::store::Store;

/// The options of the command
struct Options {
    root: PathBuf,
    db: PathBuf,
    refresh_anilist: bool,
    pool_only: bool,
}

fn options(args: &[String]) -> Result<Options> {
    let mut root: Option<PathBuf> = None;
    let mut db: Option<PathBuf> = None;
    let (mut refresh_anilist, mut pool_only) = (false, false);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--root" => root = Some(PathBuf::from(rest.next().context("--root needs a folder")?)),
            "--db" => db = Some(PathBuf::from(rest.next().context("--db needs a file")?)),
            "--refresh-anilist" => refresh_anilist = true,
            "--pool-only" => pool_only = true,
            other => bail!("unknown argument {other}\nusage: rinrikun build [--root folder] [--db file] [--refresh-anilist] [--pool-only]"),
        }
    }
    let root = root.map(Ok).unwrap_or_else(std::env::current_dir)?;
    let db = db.unwrap_or_else(|| root.join("anime_vec.db"));
    Ok(Options { root, db, refresh_anilist, pool_only })
}

pub fn run(args: &[String]) -> Result<()> {
    let options = options(args)?;
    let started = Instant::now();
    let mut writer = Writer::open(&options.db)?;
    let cache = options.root.join("anilist_cache");

    let lib_rows = jellyfin::fetch_library(&options.root)?;
    println!("library rows: {}", lib_rows.len());
    if !lib_rows.is_empty() {
        // Two Jellyfin items of one show are one row: the row keeps the tier of the other item
        for lib in &lib_rows {
            for other in &lib.merged_ids {
                writer.copy_weight(other, &lib.id)?;
            }
        }
        let keep: HashSet<&str> = lib_rows.iter().map(|r| r.id.as_str()).collect();
        let removed = writer.delete_library_rows_except(&keep)?;
        if removed > 0 {
            println!("library rows that Jellyfin does not have now, removed: {removed}");
        }
    }
    let mut pool_rows = pool::fetch_pool(&cache, options.refresh_anilist)?;
    println!("anilist pool rows: {}", pool_rows.len());

    let idmap = match idmap::load_entries(&options.root.join("idmap_cache"), false) {
        Ok(entries) => Some(idmap::IdMap::new(&entries)),
        Err(error) => {
            println!("WARNING no id map ({error:#}): the match uses only titles");
            None
        }
    };
    if !options.pool_only {
        // AniList gives only the 5000 most popular anime for one query. The id map lists all
        // anime that the other anime databases know, thus the build asks for these by id. It
        // also asks for the anime that the catalog points to.
        let wanted = idmap.as_ref().map(|m| m.all_ids.clone()).unwrap_or_default();
        let extra = pool::fetch_extras(&cache, &pool_rows, &wanted, options.refresh_anilist)?;
        println!("anilist rows outside the pool: {}", extra.len());
        pool_rows.extend(extra);
    }

    let links = matching::link_library(&lib_rows, &mut pool_rows, idmap.as_ref());
    println!("pool rows matched to library: {} by id, {} by title", links.by_id, links.by_title);
    println!("library rows without a pool row: {}", links.unlinked_library_rows);
    println!("AniList entries of the library that are not in the pool: {}", links.missing_ids);

    let manual = writer.manual_watched_ids()?;
    for r in pool_rows.iter_mut() {
        if manual.contains(&r.id) {
            r.owned = 1;
        }
    }
    let all: Vec<&ShowRow> = lib_rows.iter().chain(pool_rows.iter()).collect();
    writer.upsert_rows(&all)?;

    // The embeddings of the rows whose text changed
    let store = Store::open_read_only(&options.db)?;
    let rows = store.load_rows()?;
    let hashes = writer.hashes()?;
    let todo: Vec<(&crate::models::store::Row, String)> = rows
        .iter()
        .map(|r| (r, embed::text_hash(&r.data)))
        .filter(|(r, hash)| hashes.get(&r.id).is_none_or(|(kept, has)| kept.as_deref() != Some(hash.as_str()) || !has))
        .collect();
    println!("embedding {} rows (skipped {} unchanged)", todo.len(), rows.len() - todo.len());
    let missing: Vec<&str> = rows.iter().filter(|r| !r.data.get("overview").is_some_and(crate::models::store::truthy)).map(|r| r.data["title"].as_str().unwrap_or("")).collect();
    if !missing.is_empty() {
        println!("WARNING rows without overview: {} e.g. {:?}", missing.len(), &missing[..missing.len().min(5)]);
    }
    if !todo.is_empty() {
        let mut embedder = embed::Embedder::load(&options.root)?;
        for (start, batch) in todo.chunks(64).enumerate().map(|(k, b)| (k * 64, b)) {
            let texts: Vec<String> = batch.iter().map(|(r, _)| embed::build_text(&r.data)).collect();
            let vectors = embedder.embed(&texts)?;
            let items: Vec<(&str, &[f32], String)> = batch.iter().zip(&vectors).map(|((r, hash), v)| (r.id.as_str(), v.as_slice(), hash.clone())).collect();
            writer.save_embeddings(&items)?;
            println!("  {}/{}", (start + 64).min(todo.len()), todo.len());
        }
    }

    // The map layout: the server reads it from the database
    println!("computing the map layout");
    let store = Store::open_read_only(&options.db)?;
    let engine = Engine::load(&store)?;
    let raw = store.embeddings()?;
    let unique = engine.unique_rows();
    let ids: Vec<&str> = unique.iter().map(|&i| engine.rows[i].id.as_str()).collect();
    let vectors: Vec<&[f32]> = unique.iter().map(|&i| raw[&engine.rows[engine.tag_source(i)].id].as_slice()).collect();
    let signature = layout::signature(&ids, &vectors);
    let (kept, kept_cell) = writer.kept_layout(&signature)?.map(|(k, c)| (Some(k), Some(c))).unwrap_or((None, None));
    let map = layout::compute(&engine, &raw, kept, kept_cell);
    writer.save_layout(&map)?;
    println!("done -> {} in {:.1?}", options.db.display(), started.elapsed());
    Ok(())
}
