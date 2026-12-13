//! Running one script now, for the player to try it.

use std::collections::BTreeMap;
use std::fs;

use lapis_domain::ScriptHook;
use lapis_store::StoreError;
use uuid::Uuid;

use crate::script_file::tmp_dir;
use crate::script_plan::{ScriptScope, script_env};
use crate::scripts::{ScriptRun, run_script};
use crate::{GameLauncher, Hook, LaunchError, Result, ScriptReport};

impl GameLauncher {
    /// Runs `script` once as `hook` and reports what it did. A non-zero exit and a timeout
    /// are in the report, not errors.
    ///
    /// With a `game` it runs in the game's install folder with the game's environment, and
    /// the game must be installed here. Without one it runs in a new folder under the data
    /// folder, removed afterwards, with only `LAPIS_HOOK` and `LAPIS_SCRIPT_SCOPE` set.
    ///
    /// This is something the player asked for, so it runs whether or not `scripts.enabled`
    /// is on. It doesn't claim the game.
    pub async fn test_script(
        &self,
        game: Option<Uuid>,
        hook: Hook,
        script: ScriptHook,
    ) -> Result<ScriptReport> {
        let _permit = self.engine.enter()?;
        let engine = &self.engine;
        let scope = ScriptScope::Game;
        let (dir, env, temp) = match game {
            Some(id) => {
                let found = engine
                    .blocking(move |e| Ok(e.store.game(id)?))
                    .await?
                    .ok_or_else(|| StoreError::NotFound {
                        entity: "game",
                        id: id.to_string(),
                    })?;
                let dir = found
                    .install_dir
                    .clone()
                    .filter(|d| found.is_installed_here() && d.is_dir());
                let dir = dir.ok_or(LaunchError::NotInstalled(id))?;
                let ipc = engine.config.ipc_endpoint.as_deref();
                (
                    dir.clone(),
                    script_env(&found, &dir, hook, scope, ipc),
                    false,
                )
            }
            None => {
                let dir = tmp_dir(&engine.data_dir).join(format!("test-{}", Uuid::new_v4()));
                fs::create_dir_all(&dir).map_err(LaunchError::Io)?;
                let mut env = BTreeMap::new();
                env.insert("LAPIS_HOOK".to_owned(), hook.env_name().to_owned());
                env.insert("LAPIS_SCRIPT_SCOPE".to_owned(), "game".to_owned());
                (dir, env, true)
            }
        };
        let run = ScriptRun {
            runner: &engine.runner,
            data_dir: &engine.data_dir,
            os: engine.config.host.os,
            hook,
            script: &script,
            working_dir: &dir,
            env,
            default_timeout: engine.config.hook_timeout,
        };
        let report = run_script(run).await;
        if temp {
            let _ = fs::remove_dir_all(&dir);
        }
        report
    }
}
