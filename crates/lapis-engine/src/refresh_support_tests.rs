//! A metadata provider that only exists in memory, and an engine that has it.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lapis_domain::{ExtensionKind, GameEntity, GameState};
use lapis_extensions::{SidecarProcess, SidecarRunner, SpawnError, SpawnSpec};
use lapis_store::NEEDS_ACTION;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use uuid::Uuid;

use crate::LapisEngine;
use crate::test_sidecar::{Remote, VERSION, fake_process, install_package, publisher_key};
use crate::test_support::Bed;

pub(crate) const PROVIDER: &str = "Atlas";
pub(crate) const FILES: &[&str] = &["art/poster.png", "dlc.png", "icon.png"];
/// An installed game with no details and nothing to run.
pub(crate) fn bare(game: &mut GameEntity) {
    game.actions.clear();
    game.save_paths.clear();
    game.state = GameState::Staged;
    game.state_detail = Some(NEEDS_ACTION.to_owned());
}

pub(crate) fn full_answer() -> Value {
    json!({
        "metadata": {"description": "Theirs", "storeUrl": "HTTPS://example.invalid/70"},
        "artwork": [
            {"kind": "Poster", "file": "art/poster.png"},
            {"kind": "Hero", "remoteUrl": "https://example.invalid/hero.jpg"},
        ],
        "actions": [{"name": "Play", "executable": "./game.exe", "workingDir": "."}],
        "savePaths": [{"path": "%APPDATA%/Game"}, {"path": "%APPDATA%"}],
        "availableVersion": {"label": "2.0"},
        "dlc": [{"canonicalId": "steam:71", "name": "More",
                 "header": {"kind": "Header", "file": "dlc.png"}}],
        "achievements": [{"apiName": "A", "name": "First",
                          "icon": {"kind": "Icon", "file": "icon.png"}}],
    })
}

/// What the next sidecar does with its request.
#[derive(Debug, Clone, Default)]
pub(crate) struct Script {
    /// The response's `result`, or its `error` if `fails`.
    pub result: Value,
    pub fails: bool,
    /// Image files written into the staging folder first.
    pub files: Vec<&'static str>,
    /// A link to make in the staging folder, and where it leads.
    #[cfg(unix)]
    pub link: Option<(&'static str, PathBuf)>,
    /// Says nothing until told to cancel, and nothing then unless `answers_cancel`.
    pub hangs: bool,
    pub answers_cancel: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Describers {
    script: Mutex<Script>,
    pub spawns: AtomicUsize,
    /// The `params` of the requests read.
    pub requests: Arc<Mutex<Vec<Value>>>,
    /// The method of each request read, in step with `requests`.
    pub methods: Arc<Mutex<Vec<String>>>,
    pub killed: Arc<AtomicBool>,
}

impl Describers {
    pub(crate) fn set(&self, script: Script) {
        *self.script.lock().unwrap() = script;
    }

    pub(crate) fn answer(&self, result: Value, files: &[&'static str]) {
        self.set(Script {
            result,
            files: files.to_vec(),
            ..Script::default()
        });
    }

    fn log(&self) -> Log {
        Log {
            requests: Arc::clone(&self.requests),
            methods: Arc::clone(&self.methods),
        }
    }

    pub(crate) fn asked(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

impl SidecarRunner for Describers {
    fn spawn(&self, _spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        self.spawns.fetch_add(1, Ordering::SeqCst);
        let (process, remote) = fake_process(Arc::clone(&self.killed));
        let script = self.script.lock().unwrap().clone();
        tokio::spawn(serve(remote, script, self.log()));
        Ok(process)
    }
}

/// Where a served request is written down.
struct Log {
    requests: Arc<Mutex<Vec<Value>>>,
    methods: Arc<Mutex<Vec<String>>>,
}

async fn serve(remote: Remote, script: Script, log: Log) {
    let Remote {
        stdin,
        mut stdout,
        stderr: _stderr,
        exit,
    } = remote;
    let mut lines = BufReader::new(stdin).lines();
    let line = lines.next_line().await.unwrap().unwrap();
    let request: Value = serde_json::from_str(&line).unwrap();
    // Only a `describe` has a folder to put files in.
    if let Some(staging) = request["params"]["stagingDir"].as_str().map(PathBuf::from) {
        for file in &script.files {
            let path = staging.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        #[cfg(unix)]
        if let Some((name, target)) = &script.link {
            std::os::unix::fs::symlink(target, staging.join(name)).unwrap();
        }
    }
    let method = request["method"].as_str().unwrap().to_owned();
    log.methods.lock().unwrap().push(method);
    log.requests.lock().unwrap().push(request["params"].clone());

    if script.hangs {
        // A kill ends this too.
        let mut exited = exit.subscribe();
        tokio::select! {
            _ = lines.next_line() => {}
            _ = exited.wait_for(|e| *e) => return,
        }
        if !script.answers_cancel {
            let _ = exited.wait_for(|e| *e).await;
            return;
        }
    }
    let member = if script.fails { "error" } else { "result" };
    let mut response = json!({"jsonrpc": "2.0", "id": 1});
    response[member] = script.result;
    let line = format!("{response}\n");
    stdout.write_all(line.as_bytes()).await.unwrap();
    exit.send_replace(true);
}

/// An engine with the provider of `metadata:steam` installed, approved and enabled.
pub(crate) async fn open(bed: &Bed, sidecars: &Arc<Describers>) -> LapisEngine {
    install_package(
        bed,
        PROVIDER,
        ExtensionKind::MetadataProvider,
        "metadata:steam",
    );
    let mut config = bed.config();
    config.sidecar_runner = sidecars.clone();
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    let key = publisher_key();
    engine.trust_publisher(&key, "Tester").await.unwrap();
    engine.reload().await.unwrap();
    engine.approve(PROVIDER, VERSION).await.unwrap();
    engine.set_enabled(PROVIDER, true).await.unwrap();
    engine
}

pub(crate) async fn game(engine: &LapisEngine, id: Uuid) -> GameEntity {
    engine.game(id).await.unwrap().unwrap()
}

pub(crate) fn staged(bed: &Bed, id: Uuid) -> bool {
    bed.path(&format!("data/metadata-staging/{id}")).exists()
}
