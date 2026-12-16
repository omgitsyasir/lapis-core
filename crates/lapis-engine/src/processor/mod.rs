//! The executable processor: the tools a player sets up, the choice per game, and running
//! and clearing it. Lapis ships no tools. A run works on a copy of the game's executable
//! (see `lapis-launch`), so nothing here changes the game folder.

mod trigger;

use std::path::Path;

use lapis_domain::{
    GameEntity, GameState, ProcessorError, ProcessorRecord, ProcessorSettings,
    processor_settings_key,
};
use lapis_launch::{LaunchError, ProcessorTrigger, clear_exe_cache};
use lapis_store::StoreError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::LibraryError;
use crate::library_error::game_not_found;
use crate::{LapisEngine, Result};

#[cfg(test)]
mod processor_tests;
#[cfg(test)]
mod schema_tests;

/// A game's processor choice, as a client sets it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameProcessorConfig {
    pub enabled: bool,
    /// One of the settings' tools; needed while `enabled`.
    pub tool_id: Option<String>,
    /// Relative to the install folder; `None` is the game's primary executable.
    pub exe: Option<String>,
}

impl LapisEngine {
    /// The tools the player set up; a new data folder has none.
    pub async fn processor_settings(&self) -> Result<ProcessorSettings> {
        self.blocking(|inner| {
            let stored = inner.store.setting(&processor_settings_key())?;
            Ok(stored.unwrap_or_default())
        })
        .await
    }

    /// Replaces the tools. At most 32; each needs a unique lowercase id, a name, an absolute
    /// path to an existing file, arguments that parse (quotes group, `{input}` `{output}`
    /// `{dir}` `{exeName}` are the placeholders), a relative output pattern and a timeout of
    /// 1 to 600 seconds; otherwise `processor.invalidTool` and nothing is stored.
    pub async fn set_processor_settings(&self, settings: ProcessorSettings) -> Result<()> {
        self.blocking(move |inner| {
            for tool in &settings.tools {
                let invalid = |reason: String| LibraryError::InvalidProcessorTool {
                    id: tool.id.clone(),
                    reason,
                };
                tool.check().map_err(|e| invalid(e.to_string()))?;
                let path = Path::new(&tool.path);
                if !(path.is_absolute() && path.is_file()) {
                    let reason = "the path must be an absolute path to an existing file";
                    return Err(invalid(reason.to_owned()).into());
                }
            }
            settings
                .check()
                .map_err(|e| LibraryError::InvalidProcessorTool {
                    id: String::new(),
                    reason: e.to_string(),
                })?;
            Ok(inner
                .store
                .set_setting(&processor_settings_key(), &settings)?)
        })
        .await
    }

    /// Chooses the game's tool and executable and switches the processor on or off. The
    /// tool must exist (`processor.invalidConfig`), and an executable that is given must be
    /// a relative path to a file in the game's folder when it is installed here. The record
    /// of the last run is kept only if the tool and executable are the same. Refused while
    /// the game runs. When on, a run follows in the background.
    pub async fn set_game_processor(
        &self,
        id: Uuid,
        config: GameProcessorConfig,
    ) -> Result<GameEntity> {
        let game = self
            .blocking(move |inner| {
                let settings: ProcessorSettings = inner
                    .store
                    .setting(&processor_settings_key())?
                    .unwrap_or_default();
                let known = inner.store.game(id)?.ok_or_else(|| game_not_found(id))?;
                refuse_running(&known)?;
                let GameProcessorConfig {
                    enabled,
                    tool_id,
                    exe,
                } = config;
                let candidate = lapis_domain::GameProcessor {
                    enabled,
                    tool_id: tool_id.clone(),
                    exe: exe.clone(),
                    ..Default::default()
                };
                let invalid =
                    |e: ProcessorError| LibraryError::InvalidProcessorConfig(e.to_string());
                candidate.check_config(&settings).map_err(invalid)?;
                check_exe(&known, exe.as_deref())?;
                let ((dropped, ()), game) = inner.store.edit_game(id, move |game| {
                    let same = game.processor.tool_id == tool_id && game.processor.exe == exe;
                    let dropped = if same {
                        None
                    } else {
                        game.processor.record.take()
                    };
                    game.processor.enabled = enabled;
                    game.processor.tool_id = tool_id;
                    game.processor.exe = exe;
                    game.processor.refresh_status();
                    Ok((dropped, ()))
                })?;
                if let Some(record) = dropped {
                    // What the old choice made is of no use to this one.
                    let _ =
                        clear_exe_cache(&inner.data_dir, &record.source_sha256, &record.tool_id);
                }
                inner.changed(id);
                Ok(inner.viewed(game))
            })
            .await?;
        self.auto_process(id);
        Ok(game)
    }

    /// Runs the game's tool now, whatever is cached, and returns what it stored. Waits for
    /// it. `game.running` while the game runs, `game.notInstalled` if it isn't installed
    /// here and `processor.notConfigured` if the processor is off.
    pub async fn rerun_processor(&self, id: Uuid) -> Result<ProcessorRecord> {
        self.run(move |inner| async move {
            let done = inner
                .launcher
                .run_processor(id, ProcessorTrigger::Rerun)
                .await?;
            done.ok_or_else(|| LaunchError::ProcessorNotConfigured(id).into())
        })
        .await
    }

    /// Deletes what the game's last run cached, and only that (the folder of the recorded
    /// executable hash and tool), and drops the record: the status becomes `pending` if the
    /// processor is on, else `off`. Nothing to delete is fine. Refused while the game runs.
    pub async fn clear_processor_cache(&self, id: Uuid) -> Result<GameEntity> {
        self.blocking(move |inner| {
            let known = inner.store.game(id)?.ok_or_else(|| game_not_found(id))?;
            refuse_running(&known)?;
            if let Some(record) = &known.processor.record {
                let (sha, tool) = (&record.source_sha256, &record.tool_id);
                clear_exe_cache(&inner.data_dir, sha, tool).map_err(StoreError::from)?;
            }
            let ((), game) = inner.store.edit_game(id, |game| {
                game.processor.record = None;
                game.processor.refresh_status();
                Ok(())
            })?;
            inner.changed(id);
            Ok(inner.viewed(game))
        })
        .await
    }
}

fn refuse_running(game: &GameEntity) -> Result<()> {
    match game.state {
        GameState::Running | GameState::Suspended => {
            Err(StoreError::AlreadyRunning(game.id).into())
        }
        _ => Ok(()),
    }
}

/// An executable that is given must be in the folder, when there is one.
fn check_exe(game: &GameEntity, exe: Option<&str>) -> Result<()> {
    let (Some(exe), Some(dir)) = (exe, game.install_dir.as_deref()) else {
        return Ok(());
    };
    if !game.is_installed_here() {
        return Ok(());
    }
    let invalid = |reason: String| LibraryError::InvalidProcessorConfig(reason);
    let relative = lapis_fs::safe_relative_path(exe).map_err(|e| invalid(e.to_string()))?;
    if dir.join(relative).is_file() {
        Ok(())
    } else {
        Err(invalid(format!("'{exe}' is not a file in the game folder")).into())
    }
}
