//! The load of the engine, and the watch of the database: when a different program (the weekly
//! build) changes the database, the server loads the data again.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;

use crate::app::answers::make_fixed_map;
use crate::app::prepared::Prepared;
use crate::app::state::{App, Shared};
use crate::models::engine::Engine;
use crate::models::store::Store;

/// The time and the size of the database files: a change of them is a change of the data
pub fn stamp(db: &Path) -> Vec<Option<(SystemTime, u64)>> {
    ["", "-wal", "-journal"]
        .iter()
        .map(|end| {
            let mut name = db.as_os_str().to_owned();
            name.push(end);
            std::fs::metadata(PathBuf::from(name)).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
        })
        .collect()
}

/// A loaded engine, and the fixed part of its map
pub struct Loaded {
    pub engine: Engine,
    pub fixed_map: Arc<Prepared>,
}

/// Load the engine, and compute the match, the tier guess and the fixed part of the map: the
/// first requests do not wait for them
pub fn load(db: &Path) -> Result<Loaded> {
    let store = Store::open_read_only(db)?;
    let engine = Engine::load(&store)?;
    engine.match_percent();
    engine.tier_guess();
    // The fixed part of the map takes about 0.4 s to make: the first visit of the Profile tab does not wait for it
    let fixed_map = make_fixed_map(&engine);
    Ok(Loaded { engine, fixed_map })
}

/// Put a loaded engine in place of the engine of now, together with the fixed part of its map:
/// no request sees the new engine without its map
pub fn replace_engine(app: &App, loaded: Loaded) {
    let mut engine = app.engine.write().unwrap();
    app.answers.set_fixed_map(&loaded.engine, loaded.fixed_map);
    *engine = loaded.engine;
}

/// Load the data again a short time after a change of the database
pub fn watch(app: Shared) {
    std::thread::spawn(move || {
        let mut seen = stamp(&app.db);
        loop {
            std::thread::sleep(Duration::from_secs(3));
            let now = stamp(&app.db);
            if now == seen {
                continue;
            }
            if now == *app.own_stamp.lock().unwrap() {
                // A change of this server: the engine has it already
                seen = now;
                continue;
            }
            // Wait until the other program ends its writes
            std::thread::sleep(Duration::from_secs(1));
            if stamp(&app.db) != now {
                continue;
            }
            let started = std::time::Instant::now();
            match load(&app.db) {
                Ok(loaded) => {
                    replace_engine(&app, loaded);
                    eprintln!("the database changed: data loaded again in {:.2?}", started.elapsed());
                }
                Err(error) => eprintln!("the database changed, but the load failed: {error:#}"),
            }
            seen = now;
        }
    });
}
