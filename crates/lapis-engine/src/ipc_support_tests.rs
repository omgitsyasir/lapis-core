//! A runner whose games exit one by one and can be suspended, and a game's end of the IPC.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::SaveLineageEntry;
use lapis_launch::{
    ProcessFuture, ProcessMark, ProcessRunner, ProcessSpec, RunningProcess, SuspendJournal,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::sync::watch;
use tokio::time::timeout;
use uuid::Uuid;

use crate::test_support::{Bed, request};
use crate::{EngineConfig, LapisEngine};

const PATIENCE: Duration = Duration::from_secs(20);

#[cfg(windows)]
type Stream = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(unix)]
type Stream = tokio::net::UnixStream;

#[cfg(windows)]
async fn open(endpoint: &str) -> Stream {
    use tokio::net::windows::named_pipe::ClientOptions;
    let waiting = async {
        loop {
            match ClientOptions::new().open(endpoint) {
                Ok(stream) => break stream,
                Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    };
    timeout(PATIENCE, waiting).await.expect("no pipe")
}

#[cfg(unix)]
async fn open(endpoint: &str) -> Stream {
    Stream::connect(endpoint).await.unwrap()
}

#[derive(Default)]
pub(crate) struct Runner {
    specs: Mutex<Vec<ProcessSpec>>,
    running: Mutex<HashMap<PathBuf, watch::Sender<bool>>>,
    companions: Mutex<Vec<ProcessSpec>>,
}

/// Holds nothing to show, like a real runner: the specs name the token.
impl fmt::Debug for Runner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Runner")
    }
}

impl Runner {
    /// Ends the game running in `folder`.
    pub(crate) fn exit(&self, folder: PathBuf) {
        self.running.lock().unwrap()[&folder].send_replace(true);
    }

    pub(crate) fn specs(&self) -> Vec<ProcessSpec> {
        self.specs.lock().unwrap().clone()
    }

    pub(crate) fn companions(&self) -> Vec<ProcessSpec> {
        self.companions.lock().unwrap().clone()
    }
}

impl ProcessRunner for Runner {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        self.specs.lock().unwrap().push(spec.clone());
        let (exit, exited) = watch::channel(false);
        let mut running = self.running.lock().unwrap();
        running.insert(spec.working_dir.clone(), exit);
        Ok(Box::new(Process(exited)))
    }

    fn spawn_companion(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        self.companions.lock().unwrap().push(spec.clone());
        let (exit, exited) = watch::channel(false);
        let mut running = self.running.lock().unwrap();
        running.insert(spec.working_dir.clone(), exit);
        Ok(Box::new(Process(exited)))
    }

    fn kill_tree(&self, _pid: u32) -> io::Result<()> {
        Ok(())
    }

    fn suspend_tree(
        &self,
        pid: u32,
        mark: u64,
        journal: &mut SuspendJournal<'_>,
    ) -> io::Result<()> {
        journal(&[ProcessMark { pid, mark }])
    }

    fn resume_tree(&self, _processes: &[ProcessMark]) -> io::Result<()> {
        Ok(())
    }
}

struct Process(watch::Receiver<bool>);

impl RunningProcess for Process {
    /// This test process, which is certainly alive.
    fn id(&self) -> Option<u32> {
        Some(std::process::id())
    }

    fn wait(&mut self) -> ProcessFuture<'_, Option<i32>> {
        Box::pin(async move {
            let exited = self.0.wait_for(|exited| *exited).await;
            exited.map(|_| Some(0)).map_err(io::Error::other)
        })
    }

    fn kill(&mut self) -> ProcessFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

/// What a launched game was told.
#[derive(Debug, Clone)]
pub(crate) struct Told {
    pub endpoint: String,
    pub token: String,
}

pub(crate) struct Rig {
    pub bed: Bed,
    pub runner: Arc<Runner>,
}

impl Rig {
    pub(crate) fn new() -> Self {
        Self {
            bed: Bed::new(),
            runner: Arc::default(),
        }
    }

    pub(crate) fn config(&self) -> EngineConfig {
        let mut config = self.bed.config();
        config.process_runner = self.runner.clone();
        config.flush_delay = Duration::from_millis(100);
        config
    }

    pub(crate) async fn open(&self) -> LapisEngine {
        LapisEngine::open(self.config()).await.unwrap().0
    }

    /// Launches, and returns what the game was told.
    pub(crate) async fn launch(&self, engine: &LapisEngine, game: Uuid) -> Told {
        engine.launch(request(game)).await.unwrap();
        let spec = self.runner.specs().pop().unwrap();
        Told {
            endpoint: spec.env["LAPIS_IPC_ENDPOINT"].clone(),
            token: spec.env["LAPIS_IPC_TOKEN"].clone(),
        }
    }

    pub(crate) fn exit(&self, app_id: u64) {
        self.runner.exit(self.bed.path(&format!("games/{app_id}")));
    }

    /// Oldest first.
    pub(crate) async fn saves(&self, engine: &LapisEngine, game: Uuid) -> Vec<SaveLineageEntry> {
        let mut history = engine.save_history(game, 20).await.unwrap();
        history.reverse();
        history
    }
}

pub(crate) struct Client {
    reader: BufReader<ReadHalf<Stream>>,
    writer: WriteHalf<Stream>,
    /// Notifications that came while an answer was waited for.
    told: Vec<Value>,
    last: u64,
}

impl Client {
    pub(crate) async fn connect(endpoint: &str) -> Self {
        let (reader, writer) = tokio::io::split(open(endpoint).await);
        Self {
            reader: BufReader::new(reader),
            writer,
            told: Vec::new(),
            last: 0,
        }
    }

    /// Connected and through the handshake.
    pub(crate) async fn hello(run: &Told) -> Self {
        let mut client = Self::connect(&run.endpoint).await;
        let answer = client.call("hello", json!({"token": run.token})).await;
        assert!(answer["result"]["gameId"].is_string(), "{answer}");
        client
    }

    pub(crate) async fn send(&mut self, method: &str, params: Value) -> u64 {
        self.last += 1;
        let line = json!({"jsonrpc": "2.0", "id": self.last, "method": method, "params": params});
        let line = format!("{line}\n");
        let sent = timeout(PATIENCE, self.writer.write_all(line.as_bytes())).await;
        // A closed connection shows when the answer is read.
        let _ = sent.expect("the write stalled");
        self.last
    }

    pub(crate) async fn receive(&mut self) -> Option<Value> {
        let mut line = String::new();
        let read = timeout(PATIENCE, self.reader.read_line(&mut line)).await;
        match read.expect("nothing came") {
            Ok(read) if read > 0 => Some(serde_json::from_str(&line).unwrap()),
            _ => None,
        }
    }

    pub(crate) async fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params).await;
        loop {
            let line = self.receive().await.expect("closed");
            if line["id"] == id {
                return line;
            }
            self.told.push(line);
        }
    }

    /// The next notification of `method`.
    pub(crate) async fn told(&mut self, method: &str) -> Value {
        loop {
            if let Some(at) = self.told.iter().position(|t| t["method"] == method) {
                return self.told.remove(at);
            }
            let line = self.receive().await.expect("closed");
            self.told.push(line);
        }
    }

    /// Every byte still to come, once the connection is closed.
    pub(crate) async fn rest(&mut self) -> Vec<u8> {
        let mut all = Vec::new();
        let read = timeout(PATIENCE, self.reader.read_to_end(&mut all)).await;
        let _ = read.expect("not closed");
        all
    }
}

/// Keeps others from reading the file until dropped.
pub(crate) struct Locked {
    #[cfg(windows)]
    _held: std::fs::File,
    #[cfg(unix)]
    path: PathBuf,
}

impl Locked {
    pub(crate) fn new(path: PathBuf) -> Self {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = std::fs::File::options()
                .read(true)
                .share_mode(0)
                .open(path)
                .unwrap();
            Self { _held: held }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let none = std::fs::Permissions::from_mode(0o000);
            std::fs::set_permissions(&path, none).unwrap();
            Self { path }
        }
    }
}

#[cfg(unix)]
impl Drop for Locked {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let readable = std::fs::Permissions::from_mode(0o600);
        let _ = std::fs::set_permissions(&self.path, readable);
    }
}
