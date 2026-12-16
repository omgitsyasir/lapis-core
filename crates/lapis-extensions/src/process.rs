//! Starting a sidecar so that it and everything it starts can be killed: a job object on
//! Windows, a process group on Unix.

use std::ffi::OsString;
use std::fmt;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};

#[cfg(unix)]
use process_wrap::tokio::ProcessGroup;
use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
#[cfg(windows)]
use process_wrap::tokio::{CreationFlags, JobObject};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::wire::PROTOCOL_VERSION;
use crate::{CONFIG_VARIABLE, SECRETS_VARIABLE};

/// The variable that tells a long-lived sidecar which kind of extension it is.
pub(crate) const KIND_VARIABLE: &str = "LAPIS_EXTENSION_KIND";

pub type ExitFuture<'a> = Pin<Box<dyn Future<Output = io::Result<ExitStatus>> + Send + 'a>>;

/// The host's ends of a sidecar's standard streams.
pub struct SidecarPipes {
    pub stdin: Box<dyn AsyncWrite + Send + Unpin>,
    pub stdout: Box<dyn AsyncRead + Send + Unpin>,
    pub stderr: Box<dyn AsyncRead + Send + Unpin>,
}

impl fmt::Debug for SidecarPipes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SidecarPipes").finish_non_exhaustive()
    }
}

/// A running sidecar. Dropping it must kill its whole process tree.
pub trait SidecarProcess: fmt::Debug + Send {
    /// `None` after the first call.
    fn take_pipes(&mut self) -> Option<SidecarPipes>;

    /// Resolves when the spawned process itself exits; what it started may live on.
    /// Cancel-safe.
    fn wait(&mut self) -> ExitFuture<'_>;

    /// Kills the process and everything it started, without waiting.
    fn kill_tree(&mut self) -> io::Result<()>;

    /// After [`kill_tree`](Self::kill_tree), resolves once the tree is gone.
    fn wait_tree(&mut self) -> ExitFuture<'_>;
}

pub trait SidecarRunner: fmt::Debug + Send + Sync {
    /// Called inside a tokio runtime.
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError>;
}

#[derive(Clone)]
pub struct SpawnSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    /// The whole environment; nothing is inherited.
    pub env: Vec<(OsString, OsString)>,
}

impl fmt::Debug for SpawnSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted = OsString::from("<redacted>");
        let env: Vec<_> = self
            .env
            .iter()
            .map(|(name, value)| match name == SECRETS_VARIABLE {
                true => (name, &redacted),
                false => (name, value),
            })
            .collect();
        f.debug_struct("SpawnSpec")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("cwd", &self.cwd)
            .field("env", &env)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
#[error("can't start the sidecar: {0}")]
pub struct SpawnError(#[from] pub io::Error);

/// The few host variables a program needs to run, and the ones that tell it who it is,
/// where its config is and, when any are stored, its secrets (a JSON object). `kind` is the
/// extension's kind for a long-lived sidecar (`LAPIS_EXTENSION_KIND`), `None` for a one-shot one.
pub(crate) fn sidecar_env(
    extension_id: &str,
    data_dir: &Path,
    config_file: &Path,
    secrets: Option<&str>,
    kind: Option<&str>,
    host: impl Fn(&str) -> Option<OsString>,
) -> Vec<(OsString, OsString)> {
    let passed: &[&str] = if cfg!(windows) {
        &["PATH", "SystemRoot", "TEMP", "TMP"]
    } else {
        &["PATH", "HOME", "TMPDIR"]
    };
    let mut env: Vec<(OsString, OsString)> = passed
        .iter()
        .filter_map(|name| host(name).map(|value| ((*name).into(), value)))
        .collect();
    env.push(("LAPIS_EXTENSION_ID".into(), extension_id.into()));
    env.push(("LAPIS_EXTENSION_DATA_DIR".into(), data_dir.into()));
    env.push((CONFIG_VARIABLE.into(), config_file.into()));
    if let Some(secrets) = secrets {
        env.push((SECRETS_VARIABLE.into(), secrets.into()));
    }
    if let Some(kind) = kind {
        env.push((KIND_VARIABLE.into(), kind.into()));
    }
    let version = PROTOCOL_VERSION.to_string();
    env.push(("LAPIS_PROTOCOL_VERSION".into(), version.into()));
    env
}

/// Gives a console sidecar a console without a window, even under a GUI host.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Starts real processes.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsRunner;

impl SidecarRunner for OsRunner {
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        // Tokio panics without one.
        tokio::runtime::Handle::try_current().map_err(io::Error::other)?;
        let mut command = CommandWrap::with_new(&spec.program, |command| {
            command
                .args(&spec.args)
                .current_dir(&spec.cwd)
                .env_clear()
                .envs(spec.env.iter().map(|(name, value)| (name, value)))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        });
        command.wrap(KillOnDrop);
        // Has to be the wrapper: `JobObject` overwrites flags set on the command itself.
        #[cfg(windows)]
        command.wrap(CreationFlags(CREATE_NO_WINDOW));
        #[cfg(windows)]
        command.wrap(JobObject);
        #[cfg(unix)]
        command.wrap(ProcessGroup::leader());
        let child = command.spawn()?;
        Ok(Box::new(OsProcess { child }))
    }
}

#[derive(Debug)]
struct OsProcess {
    child: Box<dyn ChildWrapper>,
}

impl SidecarProcess for OsProcess {
    fn take_pipes(&mut self) -> Option<SidecarPipes> {
        Some(SidecarPipes {
            stdin: Box::new(self.child.stdin().take()?),
            stdout: Box::new(self.child.stdout().take()?),
            stderr: Box::new(self.child.stderr().take()?),
        })
    }

    fn wait(&mut self) -> ExitFuture<'_> {
        // The layer below the tree wrapper is the process itself.
        self.child.inner_mut().wait()
    }

    fn kill_tree(&mut self) -> io::Result<()> {
        self.child.start_kill()
    }

    fn wait_tree(&mut self) -> ExitFuture<'_> {
        self.child.wait()
    }
}

impl Drop for OsProcess {
    fn drop(&mut self) {
        // Tokio's kill-on-drop reaches only the first process on Unix. An empty tree is an
        // error here, and there is nothing to do about any other.
        let _ = self.child.start_kill();
    }
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
