//! One run of a tool on a copy of the executable, in a work folder of its own. The game
//! folder is never touched: the tool sees the copy and nothing else.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lapis_domain::{ArgValues, ProcessorTool, expand_args, expand_pattern, split_args};
use uuid::Uuid;

use super::cache;
use super::output::{Exit, ToolOutcome, candidates, failure};
use crate::scripts::interpreted;
use crate::{OutputCapture, ProcessRunner, ProcessSpec};

/// Everything one run needs.
pub(crate) struct ToolRun<'a> {
    pub runner: &'a Arc<dyn ProcessRunner>,
    pub data_dir: &'a Path,
    pub tool: &'a ProcessorTool,
    /// The file name of the executable.
    pub exe_name: &'a str,
    /// The original, which is only read.
    pub source: &'a Path,
    pub source_sha: &'a str,
    /// Where an applied result is kept.
    pub cache_dir: &'a Path,
}

/// The folder runs work in, under the data folder.
pub(crate) fn runs_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("exe-processor").join("runs")
}

/// Removes what runs that were cut off left behind. Best effort.
pub(crate) fn clear_stale_runs(data_dir: &Path) {
    let _ = fs::remove_dir_all(runs_dir(data_dir));
}

/// A run's folder, removed when it is dropped.
struct RunDir(PathBuf);

impl Drop for RunDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs the tool and says what came of it. Never fails: every problem is an outcome.
pub(crate) async fn run_tool(run: ToolRun<'_>) -> ToolOutcome {
    let root = runs_dir(run.data_dir).join(Uuid::new_v4().simple().to_string());
    let guard = RunDir(root.clone());
    let (work, out) = (root.join("work"), root.join("work").join("out"));
    let input = work.join(run.exe_name);
    let prepared = fs::create_dir_all(&out).and_then(|()| copy_source(run.source, &input));
    if let Err(error) = prepared {
        return ToolOutcome::Failed(format!("could not prepare the work folder: {error}"));
    }
    let values = ArgValues {
        input: path_text(&input),
        output: path_text(&out.join(run.exe_name)),
        dir: path_text(&work),
        exe_name: run.exe_name.to_owned(),
    };
    let capture = OutputCapture {
        stdout: root.join("stdout.log"),
        stderr: root.join("stderr.log"),
    };
    let exit = execute(&run, &work, &values, &capture).await;
    let outcome = match failure(&exit, &capture.stderr) {
        Some(message) => ToolOutcome::Failed(message),
        None => classify(&run, &work),
    };
    drop(guard);
    outcome
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A plain copy: the original is opened for reading and nothing of it, such as a read-only
/// flag, carries over.
fn copy_source(source: &Path, target: &Path) -> io::Result<()> {
    let mut from = File::open(source)?;
    let mut to = File::create(target)?;
    io::copy(&mut from, &mut to).map(drop)
}

async fn execute(
    run: &ToolRun<'_>,
    work: &Path,
    values: &ArgValues,
    capture: &OutputCapture,
) -> Exit {
    let tokens = match split_args(&run.tool.args) {
        Ok(tokens) => tokens,
        Err(error) => return Exit::CouldNotStart(error.to_string()),
    };
    let (program, mut args) = interpreted(Path::new(&run.tool.path));
    args.extend(expand_args(&tokens, values));
    let spec = ProcessSpec {
        program,
        args,
        working_dir: work.to_path_buf(),
        env: Default::default(),
        capture: Some(capture.clone()),
    };
    let seconds = run.tool.timeout_sec.clamp(1, 600);
    let mut process = match run.runner.spawn(&spec) {
        Ok(process) => process,
        Err(error) => return Exit::CouldNotStart(error.to_string()),
    };
    match tokio::time::timeout(Duration::from_secs(seconds.into()), process.wait()).await {
        Ok(Ok(Some(code))) => Exit::Code(code),
        Ok(Ok(None)) => Exit::Signal,
        Ok(Err(error)) => Exit::Wait(error.to_string()),
        Err(_) => {
            if let Some(pid) = process.id() {
                let runner = Arc::clone(run.runner);
                // The tool may have started others: they all go. Best effort.
                let _ = tokio::task::spawn_blocking(move || runner.kill_tree(pid)).await;
            }
            // It may have exited just now; either way it has run out of time.
            let _ = process.kill().await;
            Exit::TimedOut(u64::from(seconds))
        }
    }
}

/// Reads what a tool that exited cleanly left in the work folder.
fn classify(run: &ToolRun<'_>, work: &Path) -> ToolOutcome {
    let pattern = expand_pattern(&run.tool.output_pattern, run.exe_name);
    let mut found = candidates(work, &pattern, run.source_sha);
    match found.len() {
        0 => ToolOutcome::NotNeeded("the tool left the executable as it was".to_owned()),
        1 => match cache::store(run.cache_dir, run.exe_name, &found.remove(0)) {
            Ok(path) => ToolOutcome::Applied(path),
            Err(error) => ToolOutcome::Failed(format!("could not cache the result: {error}")),
        },
        n => ToolOutcome::Failed(format!("ambiguous output: {n} files match")),
    }
}
