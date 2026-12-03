//! The command `rinrikun build-check`: a check of a database that the build made.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use rusqlite::Connection;

use super::{embed, layout, tsne};
use crate::models::engine::Engine;
use crate::models::store::Store;

/// `rinrikun build-check <database> [--embed N] [--tsne]`: compare the text hashes of the rows
/// with the hashes that the database keeps, and compute the layout signature. It reads only.
///
/// --embed N  embed N rows again and compare the vectors with the vectors of the database
/// --tsne     compute a new map and compare its quality with the map of the database: the part of
///            the 10 nearest neighbours of each show that are also its neighbours on the map
pub fn check(args: &[String]) -> Result<()> {
    let usage = "usage: rinrikun build-check <database> [--embed N] [--tsne]";
    let db = PathBuf::from(args.first().context(usage)?);
    let mut embed_count = 0usize;
    let mut with_tsne = false;
    let mut rest = args[1..].iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--embed" => embed_count = rest.next().context(usage)?.parse()?,
            "--tsne" => with_tsne = true,
            _ => bail!("{usage}"),
        }
    }
    let store = Store::open_read_only(&db)?;
    let rows = store.load_rows()?;
    let con = Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut statement = con.prepare("SELECT id, text_hash FROM shows")?;
    let kept: HashMap<String, Option<String>> = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let differ: Vec<&str> = rows.iter().filter(|r| kept.get(&r.id).cloned().flatten().as_deref() != Some(embed::text_hash(&r.data).as_str())).map(|r| r.id.as_str()).collect();
    println!("rows: {}, text hashes that differ: {} {:?}", rows.len(), differ.len(), &differ[..differ.len().min(5)]);
    let engine = Engine::load(&store)?;
    let raw = store.embeddings()?;
    let unique = engine.unique_rows();
    let ids: Vec<&str> = unique.iter().map(|&i| engine.rows[i].id.as_str()).collect();
    let vectors: Vec<&[f32]> = unique.iter().map(|&i| raw[&engine.rows[engine.tag_source(i)].id].as_slice()).collect();
    println!("layout signature: {}", layout::signature(&ids, &vectors));

    if embed_count > 0 {
        let root = db.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut embedder = embed::Embedder::load(&root)?;
        let step = (rows.len() / embed_count).max(1);
        let sample: Vec<&crate::models::store::Row> = rows.iter().step_by(step).take(embed_count).filter(|r| raw.contains_key(&r.id)).collect();
        let texts: Vec<String> = sample.iter().map(|r| embed::build_text(&r.data)).collect();
        let started = Instant::now();
        let vectors = embedder.embed(&texts)?;
        let elapsed = started.elapsed();
        let cosines: Vec<f64> = sample
            .iter()
            .zip(&vectors)
            .map(|(r, v)| {
                let kept = &raw[&r.id];
                let dot: f64 = v.iter().zip(kept).map(|(a, b)| *a as f64 * *b as f64).sum();
                let norm = |x: &[f32]| x.iter().map(|a| (*a as f64).powi(2)).sum::<f64>().sqrt();
                dot / (norm(v) * norm(kept)).max(1e-12)
            })
            .collect();
        let min = cosines.iter().copied().fold(f64::INFINITY, f64::min);
        let mean = cosines.iter().sum::<f64>() / cosines.len().max(1) as f64;
        println!("embeddings of {} rows: cosine to the kept vectors min {min:.6}, mean {mean:.6}, {:.2?} for each text", sample.len(), elapsed / sample.len().max(1) as u32);
    }

    if with_tsne {
        let x: Vec<f32> = unique.iter().flat_map(|&i| engine.eff_row(i).iter().copied()).collect();
        let n = unique.len();
        let kept: Vec<[f32; 2]> = unique.iter().map(|&i| [engine.coords[i].0, engine.coords[i].1]).collect();
        println!("map of the database: {:.1}% of the 10 nearest neighbours kept", 100.0 * tsne::neighbour_overlap(&x, n, engine.dim, &kept, 10));
        let started = Instant::now();
        let map = layout::fit_unit_square(&tsne::tsne(&x, n, engine.dim));
        println!("new Rust map ({:.1?}): {:.1}% of the 10 nearest neighbours kept", started.elapsed(), 100.0 * tsne::neighbour_overlap(&x, n, engine.dim, &map, 10));
    }
    Ok(())
}
