//! Running a [`ScriptHook`] with a time limit.

use std::path::Path;
use std::time::Duration;

use lapis_domain::ScriptHook;

use crate::command::resolve_path;
use crate::{Hook, LaunchError, ProcessRunner, ProcessSpec, Result};

/// `.ps1` and `.sh` get their interpreter; anything else runs directly.
pub(crate) fn script_spec(script: &ScriptHook, install_dir: &Path) -> Result<ProcessSpec> {
    let path = resolve_path(install_dir, &script.path)?;
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let file = path.to_string_lossy().into_owned();
    let (program, mut args) = match extension.as_deref() {
        Some("ps1") => {
            let flags = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"];
            let mut args: Vec<String> = flags.map(str::to_owned).to_vec();
            args.push(file);
            ("pwsh".to_owned(), args)
        }
        Some("sh") => ("sh".to_owned(), vec![file]),
        _ => (file, Vec::new()),
    };
    args.extend_from_slice(&script.arguments);
    Ok(ProcessSpec {
        program,
        args,
        working_dir: install_dir.to_path_buf(),
        ..Default::default()
    })
}

/// Fails on a spawn error, a non-zero exit or running too long (which kills it).
pub(crate) async fn run_hook(
    runner: &dyn ProcessRunner,
    hook: Hook,
    script: &ScriptHook,
    install_dir: &Path,
    default_timeout: Duration,
) -> Result<()> {
    let failed = |reason: String| LaunchError::ScriptFailed { hook, reason };
    let spec = script_spec(script, install_dir)?;
    let limit = script
        .timeout_seconds
        .map_or(default_timeout, |s| Duration::from_secs(s.into()));
    let mut process = runner.spawn(&spec).map_err(|e| failed(e.to_string()))?;
    let waited = tokio::time::timeout(limit, process.wait()).await;
    match waited {
        Ok(Ok(Some(0))) => Ok(()),
        Ok(Ok(Some(code))) => Err(failed(format!("exited with code {code}"))),
        Ok(Ok(None)) => Err(failed("ended by a signal".to_owned())),
        Ok(Err(error)) => Err(failed(error.to_string())),
        Err(_) => {
            // It may have exited just now; either way the hook has timed out.
            let _ = process.kill().await;
            Err(LaunchError::ScriptTimedOut {
                hook,
                seconds: limit.as_secs(),
            })
        }
    }
}
