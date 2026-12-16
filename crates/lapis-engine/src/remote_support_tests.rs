//! A `Remote` sidecar that lives in memory and speaks `protocol/v1/lapis-sync.md` §6 over one
//! shared store, plus an engine opened with it.

use std::collections::HashSet;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lapis_extensions::{MANIFEST_NAME, MemorySecretStore, SpawnError, SpawnSpec};
use lapis_extensions::{SidecarProcess, SidecarRunner};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, watch};

use crate::test_remote_store::{FakeRemoteStore, answer};
use crate::test_sidecar::{Remote, fake_process, install_package};
use crate::test_support::Bed;
use crate::{ExtensionKind, LapisEngine};

pub(crate) const EXT: &str = "Vault";
pub(crate) const SECRET: &str = "sentinel-secret-value";
pub(crate) const SERVICE: &str = "lapis-extension/vault";

/// What one instance of `Vault` is configured with.
pub(crate) fn instance_schema() -> Value {
    json!({"type": "object", "required": ["bucket"], "properties": {
        "bucket": {"type": "string"},
        "token": {"type": "string", "format": "secret"}
    }})
}

/// Starts a process per spawn; each answers from the shared store.
/// Lines to write to a process (`true`: to stderr), and how to make it exit.
type Live = (mpsc::UnboundedSender<(bool, String)>, watch::Sender<bool>);

#[derive(Debug, Default)]
pub(crate) struct FakeRemoteSidecar {
    pub store: Arc<FakeRemoteStore>,
    pub spawns: AtomicUsize,
    pub specs: Mutex<Vec<SpawnSpec>>,
    pub killed: Arc<AtomicBool>,
    current: Mutex<Option<Live>>,
}

impl FakeRemoteSidecar {
    /// A sidecar whose processes all answer from `store`.
    pub(crate) fn over(store: &Arc<FakeRemoteStore>) -> Arc<Self> {
        Arc::new(Self {
            store: Arc::clone(store),
            ..Self::default()
        })
    }

    /// Writes a raw line to the newest process's stdout: a notification, or noise.
    pub(crate) fn say(&self, line: &str) {
        if let Some((tx, _)) = &*self.current.lock().unwrap() {
            let _ = tx.send((false, line.to_owned()));
        }
    }

    /// Writes a line to the newest process's stderr.
    pub(crate) fn say_err(&self, line: &str) {
        if let Some((tx, _)) = &*self.current.lock().unwrap() {
            let _ = tx.send((true, line.to_owned()));
        }
    }

    /// Whether the newest process has exited.
    pub(crate) fn exited(&self) -> bool {
        self.current
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(_, exit)| *exit.borrow())
    }

    /// The newest process exits.
    pub(crate) fn crash(&self) {
        if let Some((_, exit)) = &*self.current.lock().unwrap() {
            exit.send_replace(true);
        }
    }
}

impl SidecarRunner for FakeRemoteSidecar {
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        self.spawns.fetch_add(1, Ordering::SeqCst);
        self.specs.lock().unwrap().push(spec);
        let (process, remote) = fake_process(Arc::clone(&self.killed));
        let Remote {
            stdin,
            mut stdout,
            stderr,
            exit,
        } = remote;
        let (tx, mut notes) = mpsc::unbounded_channel::<(bool, String)>();
        *self.current.lock().unwrap() = Some((tx, exit.clone()));
        let store = Arc::clone(&self.store);
        tokio::spawn(async move {
            let mut stderr = stderr;
            let mut lines = BufReader::new(stdin).lines();
            let mut configured = HashSet::new();
            let mut gone = exit.subscribe();
            loop {
                let reply = tokio::select! {
                    line = lines.next_line() => match line {
                        Ok(Some(line)) => line,
                        _ => return,
                    },
                    Some((to_stderr, text)) = notes.recv() => {
                        let line = format!("{text}\n");
                        let _ = match to_stderr {
                            true => stderr.write_all(line.as_bytes()).await,
                            false => stdout.write_all(line.as_bytes()).await,
                        };
                        continue;
                    }
                    _ = async { let _ = gone.wait_for(|e| *e).await; } => return,
                };
                let Ok(message) = serde_json::from_str::<Value>(&reply) else {
                    continue;
                };
                let method = message["method"].as_str().unwrap_or_default().to_owned();
                if method == "shutdown" {
                    exit.send_replace(true);
                    return;
                }
                if message.get("id").is_none() {
                    let params = message["params"].clone();
                    store.state().notes.push((method, params));
                    continue;
                }
                let outcome = {
                    let mut state = store.state();
                    if state.crash_on.as_deref() == Some(method.as_str()) {
                        state.requests.push((method, message["params"].clone()));
                        exit.send_replace(true);
                        return;
                    }
                    answer(&mut state, &mut configured, &method, &message["params"])
                };
                let line = match outcome {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
                    Err(error) => json!({"jsonrpc": "2.0", "id": message["id"], "error": error}),
                };
                let _ = stdout.write_all(format!("{line}\n").as_bytes()).await;
            }
        });
        Ok(process)
    }
}

/// Puts an enabled-able `Vault` package in `bed`; `edit` may change its manifest.
pub(crate) fn install_vault(bed: &Bed, edit: impl FnOnce(&mut Value)) {
    install_package(bed, EXT, ExtensionKind::Remote, "remote:vault");
    let path = bed.path(&format!("data/extensions/{EXT}/1.0.0/{MANIFEST_NAME}"));
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["remote"]["instanceSchema"] = instance_schema();
    edit(&mut manifest);
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

/// An engine over a data folder with the `Vault` package enabled and a fake sidecar.
pub(crate) struct Rig {
    pub bed: Bed,
    pub engine: LapisEngine,
    pub sidecar: Arc<FakeRemoteSidecar>,
    pub secrets: Arc<MemorySecretStore>,
}

impl Rig {
    pub(crate) async fn new() -> Self {
        Self::with(|_| {}).await
    }

    pub(crate) async fn with(edit: impl FnOnce(&mut Value)) -> Self {
        Self::build(|_| {}, edit).await
    }

    /// `prepare` may seed the data folder before the engine opens.
    pub(crate) async fn build(prepare: impl FnOnce(&Bed), edit: impl FnOnce(&mut Value)) -> Self {
        let bed = Bed::new();
        prepare(&bed);
        install_vault(&bed, edit);
        let sidecar = Arc::new(FakeRemoteSidecar::default());
        let secrets = Arc::new(MemorySecretStore::default());
        let engine = Self::open(&bed, &sidecar, &secrets).await;
        engine.set_enabled(EXT, true).await.unwrap();
        Self {
            bed,
            engine,
            sidecar,
            secrets,
        }
    }

    pub(crate) async fn open(
        bed: &Bed,
        sidecar: &Arc<FakeRemoteSidecar>,
        secrets: &Arc<MemorySecretStore>,
    ) -> LapisEngine {
        let mut config = bed.config();
        config.sidecar_runner = sidecar.clone();
        config.secret_store = secrets.clone();
        LapisEngine::open(config).await.unwrap().0
    }

    /// Adds an instance with `bucket` and the secret `token`.
    pub(crate) async fn add(&self, bucket: &str) -> crate::RemoteDto {
        let config = json!({"bucket": bucket, "token": SECRET});
        self.engine.add_remote(EXT, config, None).await.unwrap()
    }
}

/// Waits, in real time, until no blocking work is running and the engine's tasks have had
/// several turns without any starting: under paused time nothing else says when work that
/// runs on other threads (the store, the files) is done. Bounded, so a hang is a failure.
pub(crate) async fn settle() {
    let busy = crate::blocking_count::in_flight;
    let give_up = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut quiet = 0;
    while quiet < 8 {
        tokio::task::yield_now().await;
        match busy() {
            0 => quiet += 1,
            _ => {
                quiet = 0;
                assert!(
                    std::time::Instant::now() < give_up,
                    "blocking work never ended"
                );
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }
}

/// One step of paused time, taken only once the runtime is idle.
///
/// A paused clock auto-advances only when no task can run and no `spawn_blocking` work of
/// this runtime is in flight, whichever crate started it (`lapis-extensions` and others do
/// not count theirs in [`crate::blocking_count`]). `tokio::time::advance` ignores both, so a
/// loop of advances could burn its whole span while one slow blocking call was still running.
async fn step() {
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
}

/// Lets `span` of paused time pass in steps, letting the engine's work finish after each.
pub(crate) async fn run_for(span: std::time::Duration) {
    let end = tokio::time::Instant::now() + span;
    while tokio::time::Instant::now() < end {
        step().await;
        settle().await;
    }
}

/// Like [`run_for`], but stops as soon as `done` holds; false when `span` ran out first.
pub(crate) async fn run_until<F, Fut>(span: std::time::Duration, mut done: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let end = tokio::time::Instant::now() + span;
    loop {
        settle().await;
        if done().await {
            return true;
        }
        if tokio::time::Instant::now() >= end {
            return false;
        }
        step().await;
    }
}

/// Starts the sidecar of the package named `Relay` from one fake and every other from another.
#[derive(Debug)]
pub(crate) struct Router {
    pub vault: Arc<FakeRemoteSidecar>,
    pub relay: Arc<FakeRemoteSidecar>,
}

impl SidecarRunner for Router {
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        match spec.program.to_string_lossy().contains("Relay") {
            true => self.relay.spawn(spec),
            false => self.vault.spawn(spec),
        }
    }
}
