//! A service with the `library` permission over an engine whose runs have a scripted tree of
//! processes: what the run feed tests start from.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_launch::{ProcessRunner, ProcessSpec, RunningProcess};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::test_remote::{run_for, run_until, settle};
use crate::test_service::{FakeServiceSidecar, Rig, SVC, install_service};
use crate::test_support::{Bed, FakeRunner, request};
use crate::{EngineEvent, LapisEngine, MemorySecretStore};

pub(crate) const GAME: Uuid = Uuid::from_u128(0x70);
pub(crate) const SECOND: Uuid = Uuid::from_u128(0x71);
pub(crate) const THIRD: Uuid = Uuid::from_u128(0x72);

/// Runs `FakeRunner`'s games, and answers what `tree_pids` is told to.
#[derive(Debug)]
pub(crate) struct Tree {
    runner: Arc<FakeRunner>,
    scripted: Mutex<Option<Vec<u32>>>,
}

impl Tree {
    /// The processes of every run from now on.
    pub(crate) fn script(&self, pids: &[u32]) {
        *self.scripted.lock().unwrap() = Some(pids.to_vec());
    }
}

impl ProcessRunner for Tree {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        self.runner.spawn(spec)
    }

    fn kill_tree(&self, pid: u32) -> io::Result<()> {
        self.runner.kill_tree(pid)
    }

    fn tree_pids(&self, pid: u32, _mark: Option<u64>) -> io::Result<Vec<u32>> {
        let scripted = self.scripted.lock().unwrap().clone();
        Ok(scripted.unwrap_or_else(|| vec![pid]))
    }
}

pub(crate) struct Feed {
    pub rig: Rig,
    pub tree: Arc<Tree>,
}

/// Every event name the engine sends.
pub(crate) const ALL: [&str; 9] = [
    "runStarted",
    "runEnded",
    "runPidsChanged",
    "runAttributesChanged",
    "richPresence",
    "achievementUnlocked",
    "statsUpdated",
    "gameChanged",
    "gameExtensionSettingsChanged",
];

/// Three installed games and the `Relay` service listing `events`, started at open or on
/// demand, with `library` or without; `prepare` runs on the data folder before it opens.
pub(crate) async fn feed(
    start: &str,
    events: &[&str],
    library: bool,
    prepare: impl FnOnce(&Bed),
) -> Feed {
    let bed = Bed::new();
    for (app, id) in [(70, GAME), (71, SECOND), (72, THIRD)] {
        bed.seed(app, |game| game.id = id);
    }
    prepare(&bed);
    install_service(&bed, |manifest| {
        if library {
            manifest["permissions"] = json!(["library"]);
        }
        manifest["service"] = json!({"start": start, "events": events});
    });
    let tree = Arc::new(Tree {
        runner: bed.runner.clone(),
        scripted: Mutex::default(),
    });
    let sidecar = Arc::new(FakeServiceSidecar::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let mut config = bed.config();
    config.process_runner = tree.clone();
    config.sidecar_runner = sidecar.clone();
    config.secret_store = secrets.clone();
    let engine = LapisEngine::open(config).await.unwrap().0;
    engine.set_enabled(SVC, true).await.unwrap();
    let rig = Rig {
        bed,
        engine,
        sidecar,
        secrets,
    };
    if start == "open" {
        run_until(Duration::from_secs(60), || async { rig.running() }).await;
    }
    Feed { rig, tree }
}

impl Feed {
    /// The params of every `event` the service has received, in order.
    pub(crate) fn events(&self) -> Vec<Value> {
        self.rig.sidecar.params_of("event")
    }

    pub(crate) fn of(&self, kind: &str) -> Vec<Value> {
        self.events()
            .into_iter()
            .filter(|e| e["type"] == kind)
            .collect()
    }

    /// Waits until the service has heard at least `count` events of `kind`.
    pub(crate) async fn wait_for(&self, kind: &str, count: usize) {
        let heard = run_until(Duration::from_secs(20), || async {
            self.of(kind).len() >= count
        })
        .await;
        assert!(heard, "{kind}: {:?}", self.events());
    }

    pub(crate) async fn launch(&self, game: Uuid) {
        self.rig.engine.launch(request(game)).await.unwrap();
        settle().await;
    }

    pub(crate) async fn publish(&self, event: EngineEvent) {
        self.rig.engine.shared().publish(event);
        settle().await;
    }

    /// Ends the games that run, and waits until the service has heard of `ended` ends.
    pub(crate) async fn finish(&self, ended: usize) {
        self.rig.bed.runner.exit(0);
        let heard = run_until(Duration::from_secs(20), || async {
            self.of("runEnded").len() >= ended
        })
        .await;
        assert!(heard, "{:?}", self.events());
        run_for(Duration::from_millis(500)).await;
    }

    pub(crate) fn run_id(&self, game: Uuid) -> Uuid {
        self.rig
            .engine
            .shared()
            .launcher
            .live_run(game)
            .unwrap()
            .run_id
    }
}
