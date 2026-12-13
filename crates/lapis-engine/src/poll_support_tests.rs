//! Polling for what happens on the engine's own tasks, instead of sleeping and hoping.

use std::future::Future;
use std::time::Duration;

use lapis_domain::DiagnosticFilter;
use uuid::Uuid;

use crate::LapisEngine;
use crate::test_ipc::Rig;

/// How long `eventually` waits; generous, so a loaded machine doesn't fail a test.
pub(crate) const EVENTUALLY: Duration = Duration::from_secs(10);

const POLL: Duration = Duration::from_millis(25);

/// Polls `check` every 25 ms until it is true; panics with `what` after `EVENTUALLY`.
pub(crate) async fn eventually<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let waiting = async {
        while !check().await {
            tokio::time::sleep(POLL).await;
        }
    };
    if tokio::time::timeout(EVENTUALLY, waiting).await.is_err() {
        panic!("timed out waiting for {what}");
    }
}

/// Whether the game has exactly `n` entries in its save history.
pub(crate) async fn saved(rig: &Rig, engine: &LapisEngine, game: Uuid, n: usize) -> bool {
    rig.saves(engine, game).await.len() == n
}

/// Whether the engine's diagnostics hold an entry with `code`.
pub(crate) async fn has_code(engine: &LapisEngine, code: &str) -> bool {
    let logged = engine.diagnostics(DiagnosticFilter::default()).await;
    logged.unwrap().iter().any(|d| d.code == code)
}
