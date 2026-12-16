//! A `Service` sidecar that lives in memory and answers as a test scripts it, plus an engine
//! opened with it.

use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lapis_extensions::{MANIFEST_NAME, MemorySecretStore, SpawnError, SpawnSpec};
use lapis_extensions::{SidecarProcess, SidecarRunner};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, watch};

use crate::test_sidecar::{Remote, fake_process, install_package};
use crate::test_support::Bed;
use crate::{ExtensionKind, LapisEngine};

pub(crate) const SVC: &str = "Relay";
pub(crate) const SECRET: &str = "sentinel-service-secret";

/// How the sidecar answers a method.
#[derive(Debug, Clone)]
pub(crate) enum Reply {
    Result(Value),
    /// The params, back as `{"echo": ..}`.
    Echo,
    /// A `progress` notification of the call, then the echo.
    ProgressThenEcho,
    Error {
        code: i64,
        message: String,
        data: Option<Value>,
    },
    /// No answer, ever.
    Silent,
}

/// What a sidecar answers and which protocol version `initialize` names.
type Script = (Arc<Mutex<HashMap<String, Reply>>>, Arc<AtomicU64>);

type Live = (mpsc::UnboundedSender<(bool, String)>, watch::Sender<bool>);

#[derive(Debug)]
pub(crate) struct FakeServiceSidecar {
    pub spawns: AtomicUsize,
    pub specs: Mutex<Vec<SpawnSpec>>,
    pub killed: Arc<AtomicBool>,
    /// `initialize` answers this protocol version.
    pub protocol: Arc<AtomicU64>,
    /// Ignores `shutdown`, so only a kill ends the process.
    pub deaf: Arc<AtomicBool>,
    /// Every request and notification received, in order.
    lines: Arc<Mutex<Vec<Value>>>,
    replies: Arc<Mutex<HashMap<String, Reply>>>,
    current: Mutex<Option<Live>>,
}

impl Default for FakeServiceSidecar {
    fn default() -> Self {
        Self {
            spawns: AtomicUsize::new(0),
            specs: Mutex::default(),
            killed: Arc::default(),
            protocol: Arc::new(AtomicU64::new(1)),
            deaf: Arc::default(),
            lines: Arc::default(),
            replies: Arc::default(),
            current: Mutex::default(),
        }
    }
}

impl FakeServiceSidecar {
    pub(crate) fn reply(&self, method: &str, reply: Reply) {
        self.replies
            .lock()
            .unwrap()
            .insert(method.to_owned(), reply);
    }

    pub(crate) fn spawned(&self) -> usize {
        self.spawns.load(Ordering::SeqCst)
    }

    /// Every line received.
    pub(crate) fn lines(&self) -> Vec<Value> {
        self.lines.lock().unwrap().clone()
    }

    pub(crate) fn methods(&self) -> Vec<String> {
        let method = |l: &Value| l["method"].as_str().unwrap_or_default().to_owned();
        self.lines().iter().map(method).collect()
    }

    pub(crate) fn params_of(&self, method: &str) -> Vec<Value> {
        let all = self.lines();
        let of = all.iter().filter(|l| l["method"] == method);
        of.map(|l| l["params"].clone()).collect()
    }

    /// A raw line on the newest process's stdout (`false`) or stderr (`true`).
    pub(crate) fn send(&self, to_stderr: bool, line: &str) {
        if let Some((tx, _)) = &*self.current.lock().unwrap() {
            let _ = tx.send((to_stderr, line.to_owned()));
        }
    }

    pub(crate) fn say(&self, method: &str, params: Value) {
        let line = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.send(false, &line.to_string());
    }

    /// A request of the service to the engine.
    pub(crate) fn ask(&self, id: &str, method: &str, params: Value) {
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send(false, &line.to_string());
    }

    /// The engine's answer to the request `id`, once it came.
    pub(crate) fn answer_of(&self, id: &str) -> Option<Value> {
        let answered = |l: &Value| l["id"] == id && l.get("method").is_none();
        self.lines().into_iter().find(answered)
    }

    pub(crate) fn crash(&self) {
        if let Some((_, exit)) = &*self.current.lock().unwrap() {
            exit.send_replace(true);
        }
    }

    pub(crate) fn exited(&self) -> bool {
        let current = self.current.lock().unwrap();
        current.as_ref().is_some_and(|(_, exit)| *exit.borrow())
    }
}

impl SidecarRunner for FakeServiceSidecar {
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
        let (tx, mut said) = mpsc::unbounded_channel::<(bool, String)>();
        *self.current.lock().unwrap() = Some((tx, exit.clone()));
        let lines = Arc::clone(&self.lines);
        let deaf = Arc::clone(&self.deaf);
        let script = (Arc::clone(&self.replies), Arc::clone(&self.protocol));
        tokio::spawn(async move {
            let mut stderr = stderr;
            let mut input = BufReader::new(stdin).lines();
            let mut gone = exit.subscribe();
            loop {
                let line = tokio::select! {
                    line = input.next_line() => match line {
                        Ok(Some(line)) => line,
                        _ => return,
                    },
                    Some((to_stderr, text)) = said.recv() => {
                        let text = format!("{text}\n");
                        let _ = match to_stderr {
                            true => stderr.write_all(text.as_bytes()).await,
                            false => stdout.write_all(text.as_bytes()).await,
                        };
                        continue;
                    }
                    _ = async { let _ = gone.wait_for(|e| *e).await; } => return,
                };
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                lines.lock().unwrap().push(message.clone());
                let method = message["method"].as_str().unwrap_or_default();
                if method == "shutdown" && !deaf.load(Ordering::SeqCst) {
                    exit.send_replace(true);
                    return;
                }
                // A line without a method answers a request of the service.
                let Some(id) = message
                    .get("id")
                    .filter(|_| message.get("method").is_some())
                else {
                    continue;
                };
                for out in answer(&script, method, id, &message["params"]) {
                    let _ = stdout.write_all(format!("{out}\n").as_bytes()).await;
                }
            }
        });
        Ok(process)
    }
}

fn answer((replies, protocol): &Script, method: &str, id: &Value, params: &Value) -> Vec<Value> {
    let scripted = replies.lock().unwrap().get(method).cloned();
    let ok = |result: Value| json!({"jsonrpc": "2.0", "id": id, "result": result});
    match (method, scripted) {
        ("initialize", None) => {
            vec![ok(
                json!({"protocolVersion": protocol.load(Ordering::SeqCst)}),
            )]
        }
        (_, Some(Reply::Silent)) => Vec::new(),
        (_, Some(Reply::Result(value))) => vec![ok(value)],
        (
            _,
            Some(Reply::Error {
                code,
                message,
                data,
            }),
        ) => {
            let mut error = json!({"code": code, "message": message});
            if let Some(data) = data {
                error["data"] = data;
            }
            vec![json!({"jsonrpc": "2.0", "id": id, "error": error})]
        }
        (_, Some(Reply::ProgressThenEcho)) => {
            let progress = json!({"jsonrpc": "2.0", "method": "progress",
                "params": {"requestId": id, "bytesDone": 1}});
            vec![progress, ok(json!({"echo": params}))]
        }
        (_, Some(Reply::Echo)) => vec![ok(json!({"echo": params}))],
        (_, None) => vec![ok(json!({}))],
    }
}

/// Puts a `Relay` package of kind `Service` in `bed`; `edit` may change its manifest.
pub(crate) fn install_service(bed: &Bed, edit: impl FnOnce(&mut Value)) {
    install_package(bed, SVC, ExtensionKind::Service, "service:relay");
    let path = bed.path(&format!("data/extensions/{SVC}/1.0.0/{MANIFEST_NAME}"));
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    edit(&mut manifest);
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

/// An engine over a data folder with the `Relay` package enabled and a fake sidecar.
pub(crate) struct Rig {
    pub bed: Bed,
    pub engine: LapisEngine,
    pub sidecar: Arc<FakeServiceSidecar>,
    pub secrets: Arc<MemorySecretStore>,
}

impl Rig {
    /// A service that starts at open.
    pub(crate) async fn new() -> Self {
        Self::with(|_| {}).await
    }

    pub(crate) async fn demand() -> Self {
        Self::with(|m| m["service"] = json!({"start": "demand"})).await
    }

    pub(crate) async fn with(edit: impl FnOnce(&mut Value)) -> Self {
        Self::seeded(|_| {}, edit).await
    }

    /// A service that holds the `library` permission, with `prepare` run on the data folder
    /// before the engine opens.
    pub(crate) async fn library(prepare: impl FnOnce(&Bed)) -> Self {
        Self::seeded(prepare, |m| m["permissions"] = json!(["library"])).await
    }

    pub(crate) async fn seeded(prepare: impl FnOnce(&Bed), edit: impl FnOnce(&mut Value)) -> Self {
        let bed = Bed::new();
        prepare(&bed);
        install_service(&bed, edit);
        let sidecar = Arc::new(FakeServiceSidecar::default());
        let secrets = Arc::new(MemorySecretStore::default());
        let engine = Self::open(&bed, &sidecar, &secrets).await;
        engine.set_enabled(SVC, true).await.unwrap();
        Self {
            bed,
            engine,
            sidecar,
            secrets,
        }
    }

    pub(crate) async fn open(
        bed: &Bed,
        sidecar: &Arc<FakeServiceSidecar>,
        secrets: &Arc<MemorySecretStore>,
    ) -> LapisEngine {
        let mut config = bed.config();
        config.sidecar_runner = sidecar.clone();
        config.secret_store = secrets.clone();
        LapisEngine::open(config).await.unwrap().0
    }

    /// Whether the process is up and past `initialize`.
    pub(crate) fn running(&self) -> bool {
        let daemon = self.engine.shared().services.daemon(SVC);
        daemon.is_some_and(|d| d.state() == crate::DaemonState::Running)
    }

    /// Calls `method` of `Relay`.
    pub(crate) async fn call(&self, method: &str, params: Value) -> crate::Result<Value> {
        self.engine.extension_call(SVC, method, params).await
    }
}
