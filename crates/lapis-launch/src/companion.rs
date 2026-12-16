//! A program that runs beside a game, such as its HUD: started once the game has spawned,
//! told the run's endpoint and token, and stopped when the run ends. Nothing it does, or
//! fails to do, touches the launch.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;

use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::ipc::{ENDPOINT_VARIABLE, TOKEN_VARIABLE};
use crate::launcher::Engine;
use crate::{IpcToken, LaunchEvent, ProcessSpec, RunningProcess};

/// Where the launcher gets its companion from. Both calls block.
pub trait CompanionSource: Send + Sync + fmt::Debug {
    /// Whether there is one to run; cheaper than [`resolve`](Self::resolve).
    fn installed(&self) -> bool;
    /// What to start now, checked right before; `None` when there is nothing.
    fn resolve(&self) -> Result<Option<CompanionProgram>, String>;
}

#[derive(Clone, PartialEq, Eq)]
pub struct CompanionProgram {
    pub extension_id: String,
    pub program: PathBuf,
    /// Its own folder for data, and its working folder.
    pub data_dir: PathBuf,
    /// Its `.lapis/extension-config.json`, written before the start; passed as
    /// `LAPIS_EXTENSION_CONFIG`.
    pub config_file: PathBuf,
    /// Its secrets as a JSON object of pointer to value; passed as
    /// `LAPIS_EXTENSION_SECRETS` only when `Some`. Never shown by `Debug`.
    pub secrets: Option<String>,
}

impl fmt::Debug for CompanionProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompanionProgram")
            .field("extension_id", &self.extension_id)
            .field("program", &self.program)
            .field("data_dir", &self.data_dir)
            .field("config_file", &self.config_file)
            .field("secrets", &self.secrets.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// The variable that holds a companion's secrets.
pub(crate) const SECRETS_VARIABLE: &str = "LAPIS_EXTENSION_SECRETS";

/// The host variables a program needs to run and to draw on the desktop.
#[cfg(windows)]
pub(crate) const PASSED: &[&str] = &[
    "PATH",
    "SystemRoot",
    "SystemDrive",
    "windir",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
];
#[cfg(not(windows))]
pub(crate) const PASSED: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_RUNTIME_DIR",
    "XDG_SESSION_TYPE",
    "XDG_CURRENT_DESKTOP",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_DATA_DIRS",
    "DBUS_SESSION_BUS_ADDRESS",
];

/// The task looking after one run's companion.
pub(crate) struct Companion {
    /// Dropped to tell the task the game has exited, which starts the overall deadline.
    exited: Option<oneshot::Sender<()>>,
    /// Dropped to tell the task the run's clean-up is over, which starts the grace.
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl Companion {
    pub(crate) fn exited(&mut self) {
        self.exited = None;
    }

    pub(crate) fn stop(&mut self) {
        self.exited = None;
        self.stop = None;
    }

    /// Waits until the companion is gone.
    pub(crate) async fn finish(mut self) {
        self.stop();
        // It can only fail by panicking, and dropping the process then kills it.
        let _ = self.task.await;
    }
}

/// Starts looking for a companion, for a run that has a token. Returns at once.
pub(crate) fn start(engine: &Arc<Engine>, game_id: Uuid) -> Option<Companion> {
    let source = Arc::clone(engine.config.companions.as_ref()?);
    let endpoint = engine.config.ipc_endpoint.clone()?;
    let token = engine.tokens().get(&game_id).cloned().flatten()?;
    let (stop, stopped) = oneshot::channel();
    let (exited, exit_signal) = oneshot::channel();
    let run = Run {
        engine: Arc::clone(engine),
        game_id,
        endpoint,
        token,
    };
    let task = tokio::spawn(run.accompany(source, stopped, exit_signal));
    Some(Companion {
        exited: Some(exited),
        stop: Some(stop),
        task,
    })
}

struct Run {
    engine: Arc<Engine>,
    game_id: Uuid,
    endpoint: String,
    token: IpcToken,
}

impl Run {
    async fn accompany(
        self,
        source: Arc<dyn CompanionSource>,
        mut stopped: oneshot::Receiver<()>,
        exit_signal: oneshot::Receiver<()>,
    ) {
        // Waited for even if the run ends meanwhile: shutdown must not leave it reading.
        let resolved = tokio::task::spawn_blocking(move || source.resolve()).await;
        let program = match resolved.map_err(|error| error.to_string()) {
            Ok(Ok(Some(program))) => program,
            Ok(Ok(None)) => return,
            Ok(Err(reason)) | Err(reason) => return self.failed(reason),
        };
        let over = !matches!(stopped.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        if over || *self.engine.closing.borrow() {
            return;
        }
        let mut process = match self.spawn(&program) {
            Ok(process) => process,
            Err(error) => return self.failed(format!("can't start the companion: {error}")),
        };
        let pid = process.id();
        {
            let mut exit = process.wait();
            // Whatever the clean-up does, it ends this long after the game's exit.
            let cap = self.engine.config.companion_cap;
            let deadline = async {
                let _ = exit_signal.await;
                tokio::time::sleep(cap).await;
            };
            let mut deadline = pin!(deadline);
            tokio::select! {
                biased;
                _ = &mut exit => return,
                () = self.engine.closed() => {}
                () = &mut deadline => {}
                _ = &mut stopped => {
                    let grace = tokio::time::sleep(self.engine.config.companion_grace);
                    tokio::select! {
                        biased;
                        _ = &mut exit => return,
                        () = self.engine.closed() => {}
                        () = &mut deadline => {}
                        () = grace => {}
                    }
                }
            }
        }
        self.kill(pid, process.as_mut()).await;
    }

    fn spawn(&self, program: &CompanionProgram) -> io::Result<Box<dyn RunningProcess>> {
        let spec = spec(program, &self.endpoint, &self.token, |name| {
            std::env::var_os(name)
        })?;
        self.engine.runner.spawn_companion(&spec)
    }

    /// Kills its whole tree and reaps it. What fails here leaves nothing else to try.
    async fn kill(&self, pid: Option<u32>, process: &mut dyn RunningProcess) {
        if let Some(pid) = pid {
            let runner = Arc::clone(&self.engine.runner);
            let _ = tokio::task::spawn_blocking(move || runner.kill_tree(pid)).await;
        }
        let _ = process.kill().await;
    }

    fn failed(&self, reason: String) {
        self.engine.emit(LaunchEvent::CompanionFailed {
            game_id: self.game_id,
            reason,
        });
    }
}

/// The companion's process, with the whole of its environment.
pub(crate) fn spec(
    program: &CompanionProgram,
    endpoint: &str,
    token: &IpcToken,
    host: impl Fn(&str) -> Option<OsString>,
) -> io::Result<ProcessSpec> {
    let text = |path: &PathBuf| {
        let text = path.to_str().map(str::to_owned);
        text.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a path is not UTF-8"))
    };
    // A host value that isn't UTF-8 is left out.
    let mut env: BTreeMap<String, String> = PASSED
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), host(name)?.into_string().ok()?)))
        .collect();
    let ours = [
        (ENDPOINT_VARIABLE, endpoint.to_owned()),
        (TOKEN_VARIABLE, token.expose().to_owned()),
        ("LAPIS_EXTENSION_ID", program.extension_id.clone()),
        ("LAPIS_EXTENSION_DATA_DIR", text(&program.data_dir)?),
        ("LAPIS_EXTENSION_CONFIG", text(&program.config_file)?),
    ];
    env.extend(ours.map(|(name, value)| (name.to_owned(), value)));
    if let Some(secrets) = &program.secrets {
        env.insert(SECRETS_VARIABLE.to_owned(), secrets.clone());
    }
    Ok(ProcessSpec {
        program: text(&program.program)?,
        args: Vec::new(),
        working_dir: program.data_dir.clone(),
        env,
        capture: None,
    })
}

#[cfg(test)]
#[path = "companion_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "companion_env_tests.rs"]
mod env_tests;
