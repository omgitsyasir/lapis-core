//! Running a [`ScriptHook`] with a time limit and its output captured.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lapis_domain::{MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS, Os, ScriptHook, ScriptShell};
use serde::{Deserialize, Serialize};

use crate::command::resolve_path;
use crate::script_file::{ScriptFile, inline_spec};
use crate::{Hook, LaunchError, ProcessRunner, ProcessSpec, Result};

/// What one script run did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptReport {
    pub hook: Hook,
    /// `None` when a signal ended it, it timed out or it never started.
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
    /// The last 4 KiB of what it wrote.
    pub stdout_tail: String,
    pub stderr_tail: String,
}

impl ScriptReport {
    fn new(hook: Hook) -> Self {
        Self {
            hook,
            exit_code: None,
            timed_out: false,
            duration_ms: 0,
            stdout_tail: String::new(),
            stderr_tail: String::new(),
        }
    }
}

/// The program and leading arguments that run the file at `path`: `.ps1` and `.sh` get
/// their interpreter; anything else runs directly.
pub(crate) fn interpreted(path: &Path) -> (String, Vec<String>) {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let file = path.to_string_lossy().into_owned();
    match extension.as_deref() {
        Some("ps1") => {
            let flags = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"];
            let mut args: Vec<String> = flags.map(str::to_owned).to_vec();
            args.push(file);
            ("pwsh".to_owned(), args)
        }
        Some("sh") => ("sh".to_owned(), vec![file]),
        _ => (file, Vec::new()),
    }
}

pub(crate) fn script_spec(script: &ScriptHook, install_dir: &Path) -> Result<ProcessSpec> {
    let path = resolve_path(install_dir, &script.path)?;
    let (program, mut args) = interpreted(&path);
    args.extend_from_slice(&script.arguments);
    Ok(ProcessSpec {
        program,
        args,
        working_dir: install_dir.to_path_buf(),
        ..Default::default()
    })
}

/// Everything one run needs.
pub(crate) struct ScriptRun<'a> {
    pub runner: &'a Arc<dyn ProcessRunner>,
    pub data_dir: &'a Path,
    pub os: Os,
    pub hook: Hook,
    pub script: &'a ScriptHook,
    pub working_dir: &'a Path,
    pub env: BTreeMap<String, String>,
    pub default_timeout: Duration,
}

/// Runs the script and reports what happened. Only a script that can't be started is an
/// error: a non-zero exit and a timeout are in the report. A timeout kills the whole tree.
pub(crate) async fn run_script(run: ScriptRun<'_>) -> Result<ScriptReport> {
    let ScriptRun {
        runner,
        data_dir,
        os,
        hook,
        script,
        working_dir,
        env,
        default_timeout,
    } = run;
    let failed = |reason: String| LaunchError::ScriptFailed {
        hook,
        reason,
        report: Box::new(ScriptReport::new(hook)),
    };
    let shell = script.shell.unwrap_or_else(|| ScriptShell::default_for(os));
    let inline = script
        .script
        .as_deref()
        .filter(|_| script.is_inline())
        .map(|text| (text, shell));
    let files = ScriptFile::create(data_dir, hook, inline).map_err(|e| failed(e.to_string()))?;
    let mut spec = match files.script() {
        Some(file) => inline_spec(file, shell, &script.arguments),
        None => script_spec(script, working_dir)?,
    };
    spec.working_dir = working_dir.to_path_buf();
    spec.env = env;
    spec.capture = Some(files.capture());

    let limit = time_limit(script, default_timeout);
    let started = Instant::now();
    let mut process = runner.spawn(&spec).map_err(|e| failed(e.to_string()))?;
    let waited = tokio::time::timeout(limit, process.wait()).await;
    let mut report = ScriptReport::new(hook);
    match waited {
        Ok(Ok(code)) => report.exit_code = code,
        Ok(Err(error)) => return Err(failed(error.to_string())),
        Err(_) => {
            report.timed_out = true;
            if let Some(pid) = process.id() {
                let runner = Arc::clone(runner);
                // The script may have started others: they all go. Best effort.
                let _ = tokio::task::spawn_blocking(move || runner.kill_tree(pid)).await;
            }
            // It may have exited just now; either way the script has timed out.
            let _ = process.kill().await;
        }
    }
    report.duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    (report.stdout_tail, report.stderr_tail) = files.tails();
    Ok(report)
}

/// Fails on a spawn error, a non-zero exit or running too long (which kills it).
pub(crate) async fn run_hook(run: ScriptRun<'_>) -> Result<ScriptReport> {
    let (hook, limit) = (run.hook, time_limit(run.script, run.default_timeout));
    let report = run_script(run).await?;
    let failed = |reason: String, report: ScriptReport| LaunchError::ScriptFailed {
        hook,
        reason,
        report: Box::new(report),
    };
    if report.timed_out {
        return Err(LaunchError::ScriptTimedOut {
            hook,
            seconds: limit.as_secs(),
            report: Box::new(report),
        });
    }
    match report.exit_code {
        Some(0) => Ok(report),
        Some(code) => Err(failed(format!("exited with code {code}"), report)),
        None => Err(failed("ended by a signal".to_owned(), report)),
    }
}

/// The script's own limit, kept within bounds, else `default`.
fn time_limit(script: &ScriptHook, default: Duration) -> Duration {
    let seconds = script
        .timeout_seconds
        .map(|s| s.clamp(MIN_TIMEOUT_SECONDS, MAX_TIMEOUT_SECONDS));
    seconds.map_or(default, |s| Duration::from_secs(s.into()))
}

#[cfg(test)]
#[path = "script_run_tests.rs"]
mod run_tests;
