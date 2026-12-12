//! Starting processes, behind a trait so tests can fake them. Arguments stay separate all
//! the way: nothing goes through a shell.

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Stdio;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessSpec {
    pub program: String,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    /// Added to the inherited environment.
    pub env: BTreeMap<String, String>,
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
}

pub trait RunningProcess: Send {
    fn id(&self) -> Option<u32>;
    /// The exit code; `None` when a signal ended it.
    fn wait(&mut self) -> ProcessFuture<'_, Option<i32>>;
    fn kill(&mut self) -> ProcessFuture<'_, ()>;
}

/// Real processes. They outlive the engine, and nothing reads their output.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokioRunner;

impl ProcessRunner for TokioRunner {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        let child = tokio::process::Command::new(&spec.program)
            .args(&spec.args)
            .current_dir(&spec.working_dir)
            .envs(&spec.env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(false)
            .spawn()?;
        Ok(Box::new(TokioProcess(child)))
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
