//! The load of the engine, and the watch of the database: when a different program (the weekly
//! build) changes the database, the server loads the data again.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::Result;

use crate::app::answers;
use crate::app::state::Shared;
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

/// Load the engine, and compute the match, the tier guess and the fixed part of the map: the
/// first requests do not wait for them
pub fn load(db: &Path) -> Result<Engine> {
    let store = Store::open_read_only(db)?;
    let engine = Engine::load(&store)?;
    engine.match_percent();
    engine.tier_guess();
    // The fixed part of the map takes about 0.4 s to make: the first visit of the Profile tab does not wait for it
    answers::fixed_map(&engine);
    Ok(engine)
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
                Ok(engine) => {
                    *app.engine.write().unwrap() = engine;
                    eprintln!("the database changed: data loaded again in {:.2?}", started.elapsed());
                }
                Err(error) => eprintln!("the database changed, but the load failed: {error:#}"),
            }
            seen = now;
        }
    });
}
