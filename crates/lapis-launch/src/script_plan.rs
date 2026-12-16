//! Which scripts run around a launch, in which order, and with what environment.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use lapis_domain::{GameEntity, GameScripts, ScriptHook, ScriptsSettings, scripts_settings_key};
use lapis_store::Store;
use serde::{Deserialize, Serialize};

use crate::launcher::Engine;
use crate::scripts::{ScriptRun, run_hook};
use crate::{Hook, LaunchError, LaunchNotice, Result};

/// Whose script it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScriptScope {
    Global,
    Game,
}

impl fmt::Display for ScriptScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.env_name())
    }
}

impl ScriptScope {
    fn env_name(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Game => "game",
        }
    }
}

pub(crate) type Step = (ScriptScope, ScriptHook);

/// The scripts of one launch, global before the game's, fixed when it starts.
#[derive(Debug, Clone, Default)]
pub(crate) struct ScriptPlan {
    /// Scripts exist but are switched off.
    pub skipped: bool,
    steps: [Vec<Step>; 3],
}

impl ScriptPlan {
    pub(crate) fn steps(&self, hook: Hook) -> &[Step] {
        &self.steps[slot(hook)]
    }
}

fn slot(hook: Hook) -> usize {
    match hook {
        Hook::PreLaunch => 0,
        Hook::PostLaunch => 1,
        Hook::PostExit => 2,
    }
}

const HOOKS: [Hook; 3] = [Hook::PreLaunch, Hook::PostLaunch, Hook::PostExit];

/// Reads the settings and plans `game`'s scripts. Without `scripts.enabled` nothing is
/// planned.
pub(crate) fn plan(store: &Store, game: &GameEntity) -> Result<ScriptPlan> {
    let settings: ScriptsSettings = store.setting(&scripts_settings_key())?.unwrap_or_default();
    let mut plan = ScriptPlan {
        skipped: !settings.enabled && would_run(&settings, game),
        steps: Default::default(),
    };
    if !settings.enabled {
        return Ok(plan);
    }
    for hook in HOOKS {
        let own = pick(&game.scripts, hook).filter(|h| !h.is_empty());
        let global = pick(&settings.global, hook).filter(|h| !h.is_empty());
        let wanted = pick(&game.scripts, hook).is_none_or(|h| h.run_global);
        let steps = &mut plan.steps[slot(hook)];
        if let Some(global) = global.filter(|_| wanted) {
            steps.push((ScriptScope::Global, global.clone()));
        }
        if let Some(own) = own {
            steps.push((ScriptScope::Game, own.clone()));
        }
    }
    Ok(plan)
}

fn pick(scripts: &GameScripts, hook: Hook) -> Option<&ScriptHook> {
    scripts.hook(hook.into())
}

/// Whether any script, global or the game's, is set.
pub(crate) fn would_run(settings: &ScriptsSettings, game: &GameEntity) -> bool {
    HOOKS.iter().any(|&hook| {
        [&settings.global, &game.scripts]
            .into_iter()
            .any(|scripts| pick(scripts, hook).is_some_and(|h| !h.is_empty()))
    })
}

/// What a script is told. Never the run's IPC token.
pub(crate) fn script_env(
    game: &GameEntity,
    install_dir: &Path,
    hook: Hook,
    scope: ScriptScope,
    ipc_endpoint: Option<&str>,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    let mut put = |name: &str, value: String| env.insert(name.to_owned(), value);
    put("LAPIS_GAME_ID", game.id.to_string());
    put("LAPIS_GAME_CANONICAL_ID", game.canonical_id.to_string());
    put("LAPIS_GAME_TITLE", game.title.clone());
    put(
        "LAPIS_INSTALL_DIR",
        install_dir.to_string_lossy().into_owned(),
    );
    put("LAPIS_HOOK", hook.env_name().to_owned());
    put("LAPIS_SCRIPT_SCOPE", scope.env_name().to_owned());
    if let Some(endpoint) = ipc_endpoint {
        put(crate::ipc::ENDPOINT_VARIABLE, endpoint.to_owned());
    }
    env
}

/// A step that failed.
pub(crate) struct Failed {
    pub scope: ScriptScope,
    pub continue_on_error: bool,
    pub error: LaunchError,
}

impl Failed {
    pub(crate) fn notice(&self, hook: Hook) -> LaunchNotice {
        notice(hook, self.scope, &self.error)
    }
}

/// How a failed script is told to the player.
pub(crate) fn notice(hook: Hook, scope: ScriptScope, error: &LaunchError) -> LaunchNotice {
    let (code, exit_code, timed_out, tail) = match error {
        LaunchError::ScriptFailed { report, .. } => (
            "script.failed",
            report.exit_code,
            false,
            report.stderr_tail.clone(),
        ),
        LaunchError::ScriptTimedOut { report, .. } => {
            ("script.timedOut", None, true, report.stderr_tail.clone())
        }
        _ => ("script.failed", None, false, String::new()),
    };
    LaunchNotice::ScriptFailed {
        hook,
        scope,
        code: code.to_owned(),
        exit_code,
        timed_out,
        reason: error.to_string(),
        stderr_tail: tail,
    }
}

/// Runs the plan's steps for `hook` in order. With `stop`, a failure without
/// `continue_on_error` ends the run; the failures are returned either way.
pub(crate) async fn run_steps(
    engine: &Engine,
    plan: &ScriptPlan,
    hook: Hook,
    game: &GameEntity,
    install_dir: &Path,
    stop: bool,
) -> Vec<Failed> {
    let mut failures = Vec::new();
    for (scope, script) in plan.steps(hook) {
        let env = script_env(
            game,
            install_dir,
            hook,
            *scope,
            engine.config.ipc_endpoint.as_deref(),
        );
        let run = ScriptRun {
            runner: &engine.runner,
            data_dir: &engine.data_dir,
            os: engine.config.host.os,
            hook,
            script,
            working_dir: install_dir,
            env,
            default_timeout: engine.config.hook_timeout,
        };
        if let Err(error) = run_hook(run).await {
            let continue_on_error = script.continue_on_error;
            failures.push(Failed {
                scope: *scope,
                continue_on_error,
                error,
            });
            if stop && !continue_on_error {
                break;
            }
        }
    }
    failures
}

/// The pre-launch scripts. A failure that may be ignored becomes a notice; any other ends
/// the run and is returned.
pub(crate) async fn run_pre_launch(
    engine: &Engine,
    plan: &ScriptPlan,
    game: &GameEntity,
    install_dir: &Path,
    notices: &mut Vec<LaunchNotice>,
) -> Result<()> {
    let failures = run_steps(engine, plan, Hook::PreLaunch, game, install_dir, true).await;
    for failure in failures {
        if failure.continue_on_error {
            notices.push(failure.notice(Hook::PreLaunch));
        } else {
            return Err(failure.error);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "script_plan_tests.rs"]
mod tests;
