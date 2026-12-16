//! The executable processor: runs a user's tool on a copy of a game's executable, caches
//! the result by the SHA-256 of the original, and (see `mount`) lays it over the game for
//! the length of a launch. The game folder is never touched by a run.

mod cache;
mod mount;
mod output;
mod run;

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};

use chrono::Utc;
use lapis_domain::{
    GameEntity, GameState, ProcessorRecord, ProcessorSettings, ProcessorStatus, ProcessorTool,
    default_processor_exe, processor_settings_key,
};
use lapis_store::StoreError;
use serde::Serialize;
use uuid::Uuid;

pub use cache::clear_exe_cache;
pub(crate) use mount::{before_launch, mount};
pub(crate) use run::clear_stale_runs;

use crate::launcher::Engine;
use crate::{GameLauncher, LaunchError, LaunchEvent, Result};
use output::ToolOutcome;
use run::{ToolRun, run_tool};

/// The hash a record carries when there was no executable to hash.
const NO_SHA: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// What asked for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProcessorTrigger {
    /// The game was set up or changed; the run is in the background.
    Auto,
    /// A launch found the executable changed or its result missing.
    Launch,
    /// The player asked, so the cache is ignored.
    Rerun,
}

/// What a trigger found to do.
enum Plan {
    /// Nothing to run: the record that stands, if any.
    Skip(Option<ProcessorRecord>),
    /// A record was stored without running anything.
    Stored(ProcessorRecord),
    Run(Job),
}

struct Job {
    tool: ProcessorTool,
    exe: PathBuf,
    exe_name: String,
    sha: String,
    cache_dir: PathBuf,
}

impl Engine {
    fn processor_lock(&self, game_id: Uuid) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self
            .processing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Arc::clone(locks.entry(game_id).or_default())
    }
}

impl GameLauncher {
    /// Runs the game's processor tool if `trigger` calls for it and returns the record that
    /// stands afterwards. `Ok(None)`: it is off. A rerun of one that is off is
    /// [`LaunchError::ProcessorNotConfigured`]; a game that is running or not installed
    /// here is refused unless the launch itself asks. Runs of one game queue up.
    pub async fn run_processor(
        &self,
        game_id: Uuid,
        trigger: ProcessorTrigger,
    ) -> Result<Option<ProcessorRecord>> {
        let _permit = self.engine.enter()?;
        run(&self.engine, game_id, trigger).await
    }
}

pub(crate) async fn run(
    engine: &Arc<Engine>,
    game_id: Uuid,
    trigger: ProcessorTrigger,
) -> Result<Option<ProcessorRecord>> {
    let lock = engine.processor_lock(game_id);
    let _one_at_a_time = lock.lock().await;
    let planned = engine.blocking(move |e| plan(e, game_id, trigger)).await?;
    let job = match planned {
        Plan::Skip(record) => return Ok(record),
        Plan::Stored(record) => {
            engine.emit(LaunchEvent::ProcessorFinished {
                game_id,
                record: record.clone(),
            });
            return Ok(Some(record));
        }
        Plan::Run(job) => job,
    };
    let tool_id = job.tool.id.clone();
    engine.emit(LaunchEvent::ProcessorStarted {
        game_id,
        tool_id: tool_id.clone(),
        trigger,
    });
    engine
        .blocking(move |e| {
            let pending = |g: &mut GameEntity| {
                g.processor.status = ProcessorStatus::Pending;
                Ok(())
            };
            Ok(e.store.edit_game(game_id, pending).map(drop)?)
        })
        .await?;

    let outcome = run_tool(ToolRun {
        runner: &engine.tool_runner,
        data_dir: &engine.data_dir,
        tool: &job.tool,
        exe_name: &job.exe_name,
        source: &job.exe,
        source_sha: &job.sha,
        cache_dir: &job.cache_dir,
    })
    .await;
    let record = record_of(&tool_id, &job.sha, outcome);
    let stored = record.clone();
    engine
        .blocking(move |e| {
            if stored.status != ProcessorStatus::Applied {
                // A result of an earlier run must not outlive a run that found none.
                let _ = clear_exe_cache(&e.data_dir, &stored.source_sha256, &stored.tool_id);
            }
            store_record(e, game_id, stored)
        })
        .await?;
    engine.emit(LaunchEvent::ProcessorFinished {
        game_id,
        record: record.clone(),
    });
    Ok(Some(record))
}

fn record_of(tool_id: &str, sha: &str, outcome: ToolOutcome) -> ProcessorRecord {
    let (status, output_path, message) = match outcome {
        ToolOutcome::Applied(path) => (ProcessorStatus::Applied, Some(path), None),
        ToolOutcome::NotNeeded(why) => (ProcessorStatus::NotNeeded, None, Some(why)),
        ToolOutcome::Failed(why) => (ProcessorStatus::Failed, None, Some(why)),
    };
    ProcessorRecord {
        status,
        source_sha256: sha.to_owned(),
        tool_id: tool_id.to_owned(),
        output_path,
        ran_at: Utc::now(),
        message,
    }
}

fn store_record(e: &Engine, game_id: Uuid, record: ProcessorRecord) -> Result<()> {
    let set = |g: &mut GameEntity| {
        g.processor.record = Some(record);
        g.processor.refresh_status();
        Ok(())
    };
    Ok(e.store.edit_game(game_id, set).map(drop)?)
}

/// Decides, off the async threads, what `trigger` has to do.
fn plan(e: &Engine, game_id: Uuid, trigger: ProcessorTrigger) -> Result<Plan> {
    let missing = || StoreError::NotFound {
        entity: "game",
        id: game_id.to_string(),
    };
    let game = e.store.game(game_id)?.ok_or_else(missing)?;
    let rerun = trigger == ProcessorTrigger::Rerun;
    let chosen = game
        .processor
        .tool_id
        .clone()
        .filter(|_| game.processor.enabled);
    let Some(tool_id) = chosen else {
        return if rerun {
            Err(LaunchError::ProcessorNotConfigured(game_id))
        } else {
            Ok(Plan::Skip(None))
        };
    };
    if trigger != ProcessorTrigger::Launch {
        if matches!(game.state, GameState::Running | GameState::Suspended) {
            return Err(LaunchError::AlreadyRunning(game_id));
        }
        if !game.is_installed_here() {
            return Err(LaunchError::NotInstalled(game_id));
        }
    }
    let install_dir = game
        .install_dir
        .clone()
        .ok_or(LaunchError::NotInstalled(game_id))?;
    let stored = |message: String, sha: &str| {
        let outcome = ToolOutcome::Failed(message);
        let record = record_of(&tool_id, sha, outcome);
        store_record(e, game_id, record.clone()).map(|()| Plan::Stored(record))
    };

    let Some(relative) = game
        .processor
        .exe
        .clone()
        .or_else(|| default_processor_exe(&game))
    else {
        return stored("the game has no executable to process".to_owned(), NO_SHA);
    };
    let exe = match lapis_fs::safe_relative_path(&relative) {
        Ok(safe) => install_dir.join(safe),
        Err(error) => return stored(format!("the executable is not usable: {error}"), NO_SHA),
    };
    let sha = match lapis_fs::sha256_file(&exe) {
        Ok(sha) if exe.is_file() => sha,
        _ => return stored(format!("'{relative}' is not in the game folder"), NO_SHA),
    };
    let settings: ProcessorSettings = e
        .store
        .setting(&processor_settings_key())?
        .unwrap_or_default();
    let Some(tool) = settings.tool(&tool_id).cloned() else {
        return stored(format!("the tool '{tool_id}' no longer exists"), &sha);
    };
    let Some(cache_dir) = cache::cache_dir(&e.data_dir, &sha, &tool_id) else {
        return stored("the tool id can't name a cache folder".to_owned(), &sha);
    };
    if !rerun {
        let current = game.processor.current_record();
        let missing_result = current.is_some_and(|r| {
            let cached = r.output_path.as_ref().is_some_and(|p| p.is_file());
            r.status == ProcessorStatus::Applied && !cached
        });
        if !game.processor.needs_run(&sha) && !missing_result {
            let record = current.cloned();
            let fix = |g: &mut GameEntity| {
                g.processor.refresh_status();
                Ok(())
            };
            let mut refreshed = game.processor.clone();
            refreshed.refresh_status();
            if refreshed.status != game.processor.status {
                e.store.edit_game(game_id, fix)?;
            }
            return Ok(Plan::Skip(record));
        }
    }
    let exe_name = exe
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(Plan::Run(Job {
        tool,
        exe,
        exe_name,
        sha,
        cache_dir,
    }))
}

#[cfg(test)]
mod launch_tests;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod tools_tests;
