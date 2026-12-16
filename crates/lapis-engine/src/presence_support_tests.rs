//! Metadata providers that only exist in memory and answer `presenceText` as a test says,
//! and an engine that has two of them and a game.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::{CanonicalId, ExtensionKind, GameEntity};
use lapis_extensions::{MANIFEST_NAME, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use uuid::Uuid;

use crate::LapisEngine;
use crate::test_sidecar::{Remote, VERSION, fake_process, install_package};
use crate::test_support::Bed;

/// The provider of namespace `example`, and that of `other`.
pub(crate) const ATLAS: &str = "Atlas";
pub(crate) const BOREALIS: &str = "Borealis";
pub(crate) const GAME: Uuid = Uuid::from_u128(0x70);

/// How a provider answers `presenceText`.
#[derive(Debug, Clone)]
pub(crate) enum Answer {
    Result(Value),
    /// Says nothing for the time, then this.
    After(Duration, Value),
    /// -32601, as a provider without the method does.
    Unsupported,
    Fails,
}

/// A good answer with one token.
pub(crate) fn tokens(language: &str, text: &str) -> Value {
    json!({"format": "template", "language": language, "tokens": {"title": text},
           "fetchedAtMs": 1_700_000_000_000_i64, "maxAgeSeconds": 3600})
}

#[derive(Debug, Default)]
pub(crate) struct Providers {
    answers: Mutex<HashMap<String, Answer>>,
    starts: Mutex<HashMap<String, usize>>,
    /// The `params` of each request read, by provider.
    pub asked: Arc<Mutex<Vec<(String, Value)>>>,
    killed: Arc<AtomicBool>,
}

impl Providers {
    pub(crate) fn set(&self, name: &str, answer: Answer) {
        self.answers.lock().unwrap().insert(name.to_owned(), answer);
    }

    /// How many times the process of `name` was started.
    pub(crate) fn spawns(&self, name: &str) -> usize {
        self.starts.lock().unwrap().get(name).copied().unwrap_or(0)
    }
}

impl SidecarRunner for Providers {
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        let path = spec.program.to_string_lossy().into_owned();
        let name = [ATLAS, BOREALIS].into_iter().find(|n| path.contains(n));
        let name = name.unwrap_or_default().to_owned();
        *self.starts.lock().unwrap().entry(name.clone()).or_default() += 1;
        let answer = self.answers.lock().unwrap().get(&name).cloned();
        let (process, remote) = fake_process(Arc::clone(&self.killed));
        tokio::spawn(serve(remote, name, answer, Arc::clone(&self.asked)));
        Ok(process)
    }
}

async fn serve(
    remote: Remote,
    name: String,
    answer: Option<Answer>,
    asked: Arc<Mutex<Vec<(String, Value)>>>,
) {
    let Remote {
        stdin,
        mut stdout,
        exit,
        ..
    } = remote;
    let mut lines = BufReader::new(stdin).lines();
    let Ok(Some(line)) = lines.next_line().await else {
        return;
    };
    let request: Value = serde_json::from_str(&line).unwrap_or_default();
    let id = request["id"].clone();
    asked
        .lock()
        .unwrap()
        .push((name, request["params"].clone()));
    let line = match answer {
        None | Some(Answer::Fails) => failure(&id, -32000),
        Some(Answer::Unsupported) => failure(&id, -32601),
        Some(Answer::Result(result)) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Some(Answer::After(wait, result)) => {
            tokio::time::sleep(wait).await;
            json!({"jsonrpc": "2.0", "id": id, "result": result})
        }
    };
    let _ = stdout.write_all(format!("{line}\n").as_bytes()).await;
    exit.send_replace(true);
}

fn failure(id: &Value, code: i64) -> Value {
    let error = json!({"code": code, "message": "no"});
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

pub(crate) struct Lab {
    pub _bed: Bed,
    pub engine: LapisEngine,
    pub providers: Arc<Providers>,
}

/// An engine with both providers enabled and game [`GAME`] of namespace `example`.
pub(crate) async fn lab() -> Lab {
    lab_with(|_| {}).await
}

/// [`lab`], with `edit` changing the manifest of `Atlas` first.
pub(crate) async fn lab_with(edit: impl FnOnce(&mut Value)) -> Lab {
    let bed = Bed::new();
    let mut game = GameEntity::new(CanonicalId::parse("example:70").unwrap(), "Atlas Quest");
    game.id = GAME;
    bed.store().upsert_game(&game).unwrap();
    install_package(
        &bed,
        ATLAS,
        ExtensionKind::MetadataProvider,
        "metadata:example",
    );
    install_package(
        &bed,
        BOREALIS,
        ExtensionKind::MetadataProvider,
        "metadata:other",
    );
    let path = bed.path(&format!(
        "data/extensions/{ATLAS}/{VERSION}/{MANIFEST_NAME}"
    ));
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut manifest);
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let providers = Arc::new(Providers::default());
    let mut config = bed.config();
    config.sidecar_runner = providers.clone();
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    engine.reload().await.unwrap();
    engine.set_enabled(ATLAS, true).await.unwrap();
    engine.set_enabled(BOREALIS, true).await.unwrap();
    Lab {
        _bed: bed,
        engine,
        providers,
    }
}
