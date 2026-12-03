//! The background work after a change of the data.

use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::app::state::{Shared, compute};

/// After a change, the server waits this time without a new change, then it computes the match
/// and the tier guess again. Thus a fast series of changes does not wait for these computations.
const WARM_QUIET: Duration = Duration::from_millis(400);

/// Compute the match, the tier guess and the last list without a seed again in the background,
/// when no new change comes in WARM_QUIET. Almost each answer needs the match, and the
/// computations take some hundred milliseconds: the next request of the page then finds them
/// ready. A new change starts its own wait.
pub fn warm_later(app: &Shared) {
    let app = app.clone();
    let seen = app.changes.load(Ordering::SeqCst);
    tokio::spawn(async move {
        tokio::time::sleep(WARM_QUIET).await;
        if app.changes.load(Ordering::SeqCst) != seen {
            return;
        }
        let last = *app.last_list.lock().unwrap();
        let shared = app.clone();
        compute(&app, move |engine| {
            engine.match_percent();
            engine.tier_guess();
            if let Some(key) = last {
                let _ = shared.answers.list(engine, &key.options());
            }
        })
        .await;
    });
}
