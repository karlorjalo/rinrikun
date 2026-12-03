//! The state of the server: what each handler shares. `compute` reads the engine, and `change`
//! changes the data of the user.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use anyhow::Result;

use crate::app::answers::{Answers, ListKey};
use crate::app::reload::{Loaded, stamp};
use crate::app::warm::warm_later;
use crate::models::engine::Engine;
use crate::models::lists::Random;
use crate::models::store::Store;

pub struct App {
    pub engine: RwLock<Engine>,
    /// The answers that the server keeps until the data changes
    pub answers: Answers,
    /// The database with the right to change it. With --read-only there is none.
    pub store: Option<Mutex<Store>>,
    /// The time and the size of the database files after the last change of this server. The
    /// watcher does not load the data again for a change of this server.
    pub own_stamp: Mutex<Vec<Option<(SystemTime, u64)>>>,
    /// The number of changes of this server (see app/warm.rs)
    pub changes: AtomicU64,
    /// The options of the last list without a seed: warm_later computes this list again after a change
    pub last_list: Mutex<Option<ListKey>>,
    pub random: Mutex<Random>,
    pub root: PathBuf,
    pub db: PathBuf,
    /// The page server, and the client for its requests
    pub web: String,
    pub client: ureq::Agent,
    /// The client for the posters of Jellyfin. It follows redirects, and an error status is an error.
    pub posters: ureq::Agent,
}

pub type Shared = Arc<App>;

impl App {
    /// What the handlers share, for a loaded engine. `write` opens the database with the right to
    /// change it. `random` gives the cards of the Discover deck: a test gives a fixed start.
    pub fn new(loaded: Loaded, db: PathBuf, root: PathBuf, web: String, write: bool, random: Random) -> Result<Shared> {
        let client: ureq::Agent = ureq::Agent::config_builder()
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        let store = if write { Some(Mutex::new(Store::open_write(&db)?)) } else { None };
        let own_stamp = Mutex::new(stamp(&db));
        let posters: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).build().into();
        let answers = Answers::default();
        answers.set_fixed_map(&loaded.engine, loaded.fixed_map);
        Ok(Arc::new(App {
            engine: RwLock::new(loaded.engine),
            answers,
            store,
            own_stamp,
            changes: AtomicU64::new(0),
            last_list: Mutex::new(None),
            random: Mutex::new(random),
            root,
            db,
            web,
            client,
            posters,
        }))
    }
}

/// Run work of the engine on a thread for blocking work: the computation of a list takes some time
pub async fn compute<T: Send + 'static>(app: &Shared, work: impl FnOnce(&Engine) -> T + Send + 'static) -> T {
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let engine = app.engine.read().unwrap();
        work(&engine)
    })
    .await
    .expect("the work of the engine stopped")
}

/// The error of a change of the data
#[derive(Debug)]
pub enum ChangeError {
    /// The server runs with --read-only
    ReadOnly,
    /// The model refused the change, or the database gave an error
    Failed(anyhow::Error),
}

/// Run a change of the data: one change at a time, while no request reads the engine. A server
/// with --read-only gives `ChangeError::ReadOnly`. After the change, the match is computed again
/// in the background.
pub async fn change<T: Send + 'static>(app: &Shared, work: impl FnOnce(&mut Engine, &mut Store) -> Result<T> + Send + 'static) -> Result<T, ChangeError> {
    let shared = app.clone();
    let answer = tokio::task::spawn_blocking(move || {
        let Some(store) = &shared.store else {
            return Err(ChangeError::ReadOnly);
        };
        let mut store = store.lock().unwrap();
        let mut engine = shared.engine.write().unwrap();
        let result = work(&mut engine, &mut store);
        *shared.own_stamp.lock().unwrap() = stamp(&shared.db);
        shared.changes.fetch_add(1, Ordering::SeqCst);
        result.map_err(ChangeError::Failed)
    })
    .await
    .expect("the change of the data stopped");
    warm_later(app);
    answer
}
