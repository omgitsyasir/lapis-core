//! Scripts around a launch: the global settings, a game's own and trying one out.

use std::path::Path;

use lapis_domain::{
    GameEntity, GameScripts, Os, ScriptHook, ScriptHookKind, ScriptsSettings, scripts_settings_key,
};
use lapis_launch::{Hook, ScriptReport};
use uuid::Uuid;

use crate::error::LibraryError;
use crate::{EngineError, LapisEngine, Result};

impl LapisEngine {
    /// Whether scripts run, and the global ones. A new data folder has them off.
    pub async fn scripts_settings(&self) -> Result<ScriptsSettings> {
        self.blocking(|inner| {
            let stored = inner.store.setting(&scripts_settings_key())?;
            Ok(stored.unwrap_or_default())
        })
        .await
    }

    /// Replaces the global scripts and the switch. Every hook must be valid (see
    /// [`set_game_scripts`](Self::set_game_scripts)); `runGlobal` means nothing on a global
    /// hook and is stored as it came.
    pub async fn set_scripts_settings(&self, settings: ScriptsSettings) -> Result<()> {
        self.blocking(move |inner| {
            check_hooks(&settings.global, inner.host.os)?;
            Ok(inner
                .store
                .set_setting(&scripts_settings_key(), &settings)?)
        })
        .await
    }

    /// Replaces the game's scripts. A hook is a file (an absolute path to an existing file) or
    /// inline text with a shell that works on this OS, at most 64 KiB, with a timeout of 1 to
    /// 600 seconds if it has one; otherwise `script.invalid` and nothing is stored. They run
    /// only while `scripts.enabled` is on.
    pub async fn set_game_scripts(&self, id: Uuid, scripts: GameScripts) -> Result<GameEntity> {
        self.blocking(move |inner| {
            check_hooks(&scripts, inner.host.os)?;
            let ((), game) = inner.store.edit_game(id, move |game| {
                game.scripts = scripts;
                Ok(())
            })?;
            inner.changed(id);
            Ok(inner.viewed(game))
        })
        .await
    }

    /// Runs one hook now and reports its exit code, whether it timed out, how long it took
    /// and the end of what it wrote. A non-zero exit and a timeout are in the report, not
    /// errors. With a game it runs in the game's folder with the game's environment, and
    /// the game must be installed here; without one, in an empty folder that goes
    /// afterwards. It is the player's own request, so it runs while `scripts.enabled` is off.
    pub async fn test_script(
        &self,
        id: Option<Uuid>,
        hook: Hook,
        script: ScriptHook,
    ) -> Result<ScriptReport> {
        let os = self.inner().host.os;
        let checked = {
            let script = script.clone();
            self.blocking(move |_| {
                let kind = hook.into();
                if script.is_empty() {
                    let reason = "the script is empty".to_owned();
                    return Err(LibraryError::InvalidScript {
                        hook: name(kind),
                        reason,
                    }
                    .into());
                }
                Ok(check_hook(kind, &script, os)?)
            })
        };
        checked.await?;
        self.run(move |inner| async move {
            let tried = inner.launcher.test_script(id, hook, script).await;
            tried.map_err(EngineError::from)
        })
        .await
    }
}

fn name(kind: ScriptHookKind) -> &'static str {
    match kind {
        ScriptHookKind::PreLaunch => "preLaunch",
        ScriptHookKind::PostLaunch => "postLaunch",
        ScriptHookKind::PostExit => "postExit",
    }
}

/// Every hook of `scripts`.
pub(crate) fn check_hooks(scripts: &GameScripts, os: Os) -> Result<(), LibraryError> {
    use ScriptHookKind::{PostExit, PostLaunch, PreLaunch};
    for kind in [PreLaunch, PostLaunch, PostExit] {
        if let Some(hook) = scripts.hook(kind) {
            check_hook(kind, hook, os)?;
        }
    }
    Ok(())
}

/// A hook with something to run: valid by the domain rules, and a file that is absolute and
/// there.
fn check_hook(kind: ScriptHookKind, hook: &ScriptHook, os: Os) -> Result<(), LibraryError> {
    let invalid = |reason: String| LibraryError::InvalidScript {
        hook: name(kind),
        reason,
    };
    hook.check(os).map_err(|e| invalid(e.to_string()))?;
    let path = hook.path.trim();
    if !path.is_empty() {
        let path = Path::new(path);
        if !path.is_absolute() {
            return Err(invalid("the path is not absolute".to_owned()));
        }
        if !path.is_file() {
            return Err(invalid("there is no such file".to_owned()));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "scripts_tests.rs"]
mod tests;
