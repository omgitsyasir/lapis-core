//! Recording the saves of a game while it runs.

use std::sync::Arc;

use chrono::Utc;
use lapis_saves::{SaveSession, swapped_files};
use uuid::Uuid;

use crate::estimate::run_context;
use crate::launcher::Engine;
use crate::postexit::{RunRecord, run_record_key};
use crate::prelaunch::resolve_saves;
use crate::{GameLauncher, Result};

/// What a flush came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlushOutcome {
    /// Recorded as a new state, with this id.
    Saved(String),
    /// The latest recorded state is what is there.
    Unchanged,
    /// Nothing was looked at or recorded.
    Skipped(FlushSkip),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlushSkip {
    /// The game has no live, recorded run.
    NotRunning,
    PrefixNotInitialised,
    /// A save location holds a file of the config profile swapped in for the run.
    ConfigSwapped,
    /// A save location holds a file an overlay put there.
    Overlaid,
}

impl GameLauncher {
    /// Snapshots the saves of a running or suspended game and records them if they changed.
    /// Never records a state holding what Lapis put there itself. Dropping the returned
    /// future leaves the work to finish.
    pub async fn flush_saves(&self, game_id: Uuid) -> Result<FlushOutcome> {
        let permit = self.engine.enter()?;
        let engine = Arc::clone(&self.engine);
        tokio::spawn(async move {
            let _permit = permit;
            let _saving = engine.saving.lock().await;
            engine.blocking(move |e| flush(e, game_id)).await
        })
        .await?
    }
}

fn flush(engine: &Engine, game_id: Uuid) -> Result<FlushOutcome> {
    let not_running = || Ok(FlushOutcome::Skipped(FlushSkip::NotRunning));
    let Some(game) = engine.store.game(game_id)? else {
        return not_running();
    };
    let record: Option<RunRecord> = engine.store.setting(&run_record_key(game_id))?;
    let Some(mut record) = record.filter(|_| game.state.is_running()) else {
        return not_running();
    };
    let open = engine.store.list_open_sessions()?;
    if !open.iter().any(|s| s.id == record.session_id) {
        return not_running();
    }
    let Some((context, _)) = run_context(&engine.config.host, &game, record.clone()) else {
        return not_running();
    };
    let Some(resolution) = resolve_saves(&context, &game, &engine.data_dir)? else {
        return Ok(FlushOutcome::Skipped(FlushSkip::PrefixNotInitialised));
    };
    let session = SaveSession::new(
        &engine.store,
        &engine.snapshot_dir(),
        game_id,
        &engine.config.device_id,
        resolution.locations,
    );
    let swapped = swapped_files(&engine.data_dir, game_id)?;
    if swapped.iter().any(|file| session.selects(file)) {
        return Ok(FlushOutcome::Skipped(FlushSkip::ConfigSwapped));
    }
    let layers = game.overlay.layers.iter();
    let mut overlaid = layers.flat_map(|layer| &layer.files);
    if overlaid.any(|f| session.selects(&context.install_dir.join(&f.relative_path))) {
        return Ok(FlushOutcome::Skipped(FlushSkip::Overlaid));
    }
    let Some(save_id) = session.flush(Utc::now())? else {
        return Ok(FlushOutcome::Unchanged);
    };
    // What the saves are compared with at exit: going back to how they were before the
    // run is then a change too.
    record.fingerprint = Some(save_id.clone());
    engine
        .store
        .set_setting(&run_record_key(game_id), &record)?;
    Ok(FlushOutcome::Saved(save_id))
}

#[cfg(test)]
#[path = "flush_tests.rs"]
mod tests;
