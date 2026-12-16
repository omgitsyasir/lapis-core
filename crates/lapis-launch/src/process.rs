//! Starting processes, behind a trait so tests can fake them. Arguments stay separate all
//! the way: nothing goes through a shell.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Stdio;

use serde::{Deserialize, Serialize};

use crate::companion::SECRETS_VARIABLE;
use crate::ipc::TOKEN_VARIABLE;

/// Its `Debug` shows everything but the run's IPC token and an extension's secrets.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProcessSpec {
    pub program: String,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    /// Added to the inherited environment.
    pub env: BTreeMap<String, String>,
    /// Where `spawn` writes the process's output; `None` discards it.
    pub capture: Option<OutputCapture>,
}

/// Files that take a process's standard output and error, created (emptied) when it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputCapture {
    pub stdout: PathBuf,
    pub stderr: PathBuf,
}

impl fmt::Debug for ProcessSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Named one by one, so that a new field can't be left out unnoticed.
        let Self {
            program,
            args,
            working_dir,
            env,
            capture,
        } = self;
        let shown = env.iter().map(|(name, value)| {
            let secret = name.eq_ignore_ascii_case(TOKEN_VARIABLE)
                || name.eq_ignore_ascii_case(SECRETS_VARIABLE);
            let value = if secret { "<redacted>" } else { value };
            (name.as_str(), value)
        });
        f.debug_struct("ProcessSpec")
            .field("program", program)
            .field("args", args)
            .field("working_dir", working_dir)
            .field("env", &shown.collect::<BTreeMap<_, _>>())
            .field("capture", capture)
            .finish()
    }
}

/// A process named so that a later holder of its PID is never taken for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessMark {
    pub pid: u32,
    /// When the process started; only good for comparing.
    pub mark: u64,
}

/// Stores the processes that may be frozen, replacing what it stored before. An empty set
/// means nothing is.
pub type SuspendJournal<'a> = dyn FnMut(&[ProcessMark]) -> io::Result<()> + 'a;

pub type ProcessFuture<'a, T> = Pin<Box<dyn Future<Output = io::Result<T>> + Send + 'a>>;

pub trait ProcessRunner: Send + Sync + fmt::Debug {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>>;
    /// Starts a program that runs beside a game. Unlike [`spawn`](Self::spawn), `spec.env`
    /// is the WHOLE environment: nothing of the host's is inherited. Dropping the process
    /// kills it. A runner that can't answers [`io::ErrorKind::Unsupported`].
    fn spawn_companion(&self, _spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Kills `pid` and everything it started. The process need not be one this runner
    /// spawned. Blocking.
    fn kill_tree(&self, pid: u32) -> io::Result<()>;
    /// Freezes the process `pid` with the start mark `mark`, and everything it started.
    /// Blocking. A runner that can't answers [`io::ErrorKind::Unsupported`], and a root
    /// that isn't there [`io::ErrorKind::NotFound`].
    ///
    /// `journal` is called before each batch is frozen, with every process that may then
    /// be. On failure the runner has resumed, newest first, what it froze, and calls
    /// `journal` once more with whatever it could not resume, which is normally nothing.
    fn suspend_tree(
        &self,
        _pid: u32,
        _mark: u64,
        _journal: &mut SuspendJournal<'_>,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Resumes what a journal names; one that is gone counts as resumed. Every entry is
    /// tried. Blocking.
    fn resume_tree(&self, _processes: &[ProcessMark]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// The live processes of the tree of `pid`: `pid` first, then what it started, parents
    /// before children, at most 4096. With a `mark`, a root that does not have it is not
    /// the process meant. Blocking. A runner that can't answers [`io::ErrorKind::Unsupported`],
    /// and a root that isn't there (or has another mark) [`io::ErrorKind::NotFound`].
    /// Since 0.1.0-beta.10.
    fn tree_pids(&self, _pid: u32, _mark: Option<u64>) -> io::Result<Vec<u32>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub trait RunningProcess: Send {
    fn id(&self) -> Option<u32>;
    /// The exit code; `None` when a signal ended it.
    fn wait(&mut self) -> ProcessFuture<'_, Option<i32>>;
    fn kill(&mut self) -> ProcessFuture<'_, ()>;
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Real processes. Games outlive the engine and their output is discarded; a script's is
/// captured when its spec asks.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokioRunner;

impl ProcessRunner for TokioRunner {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        let (stdout, stderr) = match &spec.capture {
            Some(capture) => (
                Stdio::from(File::create(&capture.stdout)?),
                Stdio::from(File::create(&capture.stderr)?),
            ),
            None => (Stdio::null(), Stdio::null()),
        };
        let mut command = tokio::process::Command::new(&spec.program);
        command
            .args(&spec.args)
            .current_dir(&spec.working_dir)
            .envs(&spec.env)
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr)
            .kill_on_drop(false);
        // A script is a console program: without this it opens a window under a GUI host.
        #[cfg(windows)]
        if spec.capture.is_some() {
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let child = command.spawn()?;
        Ok(Box::new(TokioProcess(child)))
    }

    fn spawn_companion(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        let mut command = tokio::process::Command::new(&spec.program);
        command
            .args(&spec.args)
            .current_dir(&spec.working_dir)
            .env_clear()
            .envs(&spec.env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        // A console companion gets a console without a window, even under a GUI host.
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        Ok(Box::new(TokioProcess(command.spawn()?)))
    }

    fn kill_tree(&self, pid: u32) -> io::Result<()> {
        crate::kill_tree::kill_tree(pid)
    }

    fn suspend_tree(
        &self,
        pid: u32,
        mark: u64,
        journal: &mut SuspendJournal<'_>,
    ) -> io::Result<()> {
        crate::suspend_tree::suspend_tree(pid, mark, journal)
    }

    fn resume_tree(&self, processes: &[ProcessMark]) -> io::Result<()> {
        crate::suspend_tree::resume_tree(processes)
    }

    fn tree_pids(&self, pid: u32, mark: Option<u64>) -> io::Result<Vec<u32>> {
        crate::process_tree::tree_pids(pid, mark)
    }
}

#[derive(Debug)]
struct TokioProcess(tokio::process::Child);

impl RunningProcess for TokioProcess {
    fn id(&self) -> Option<u32> {
        self.0.id()
    }

    fn wait(&mut self) -> ProcessFuture<'_, Option<i32>> {
        Box::pin(async { Ok(self.0.wait().await?.code()) })
    }

    fn kill(&mut self) -> ProcessFuture<'_, ()> {
        Box::pin(self.0.kill())
    }
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
