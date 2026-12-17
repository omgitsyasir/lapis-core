//! A data folder with games in it, fake processes and a scripted built-in provider.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::{
    CanonicalId, ConfigFileSwap, ConfigProfile, ConfigTarget, DeliveredContent, GameEntity,
    GameSource, GameSourceKind, GameState, LaunchAction, Os, SavePathRule, TransferKind,
};
use lapis_launch::{ProcessFuture, ProcessRunner, ProcessSpec, RunningProcess};
use lapis_saves::HostEnv;
use lapis_store::Store;
use lapis_transfers::{
    AcquisitionContext, AcquisitionProvider, Delivery, ProviderError, ProviderFuture,
};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

use crate::{
    EngineConfig, EngineEvent, LapisEngine, LaunchRequestDto, MemorySecretStore, StartupReport,
    TransferRequestDto,
};

/// `game.exe` runs until [`FakeRunner::exit`]; every other program exits with 0 at once.
#[derive(Debug)]
pub(crate) struct FakeRunner {
    specs: Mutex<Vec<ProcessSpec>>,
    exit: watch::Sender<Option<i32>>,
    killed_trees: Mutex<Vec<u32>>,
    killed: Arc<AtomicUsize>,
}

impl FakeRunner {
    pub(crate) fn exit(&self, code: i32) {
        self.exit.send_replace(Some(code));
    }

    pub(crate) fn specs(&self) -> Vec<ProcessSpec> {
        self.specs.lock().unwrap().clone()
    }

    pub(crate) fn killed_trees(&self) -> Vec<u32> {
        self.killed_trees.lock().unwrap().clone()
    }

    /// Processes killed through their own handle.
    pub(crate) fn killed(&self) -> usize {
        self.killed.load(Ordering::SeqCst)
    }
}

impl ProcessRunner for FakeRunner {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        self.specs.lock().unwrap().push(spec.clone());
        Ok(Box::new(FakeProcess {
            manual: spec.program.ends_with("game.exe"),
            exit: self.exit.subscribe(),
            killed: Arc::clone(&self.killed),
        }))
    }

    /// Only records: the PID it hands out is this test process's own.
    fn kill_tree(&self, pid: u32) -> io::Result<()> {
        self.killed_trees.lock().unwrap().push(pid);
        Ok(())
    }
}

struct FakeProcess {
    manual: bool,
    exit: watch::Receiver<Option<i32>>,
    killed: Arc<AtomicUsize>,
}

impl RunningProcess for FakeProcess {
    /// This test process, which is certainly alive.
    fn id(&self) -> Option<u32> {
        Some(std::process::id())
    }

    fn wait(&mut self) -> ProcessFuture<'_, Option<i32>> {
        Box::pin(async move {
            if !self.manual {
                return Ok(Some(0));
            }
            let code = self.exit.wait_for(Option::is_some).await;
            code.map(|c| *c).map_err(io::Error::other)
        })
    }

    fn kill(&mut self) -> ProcessFuture<'_, ()> {
        self.killed.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }
}

/// A built-in provider that delivers `game.exe`, or waits to be told to stop.
#[derive(Debug)]
pub(crate) struct Builtin {
    pub key: &'static str,
    pub hangs: bool,
    pub calls: AtomicUsize,
}

impl Builtin {
    pub(crate) fn new(key: &'static str, hangs: bool) -> Arc<Self> {
        Arc::new(Self {
            key,
            hangs,
            calls: AtomicUsize::new(0),
        })
    }
}

impl AcquisitionProvider for Builtin {
    fn key(&self) -> &str {
        self.key
    }

    fn acquire(&self, mut context: AcquisitionContext) -> ProviderFuture<'_> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if self.hangs {
                context.cancel.cancelled().await;
                return Err(ProviderError {
                    code: "test.stopped".to_owned(),
                    message: "told to stop".to_owned(),
                    retryable: true,
                    action: None,
                });
            }
            fs::write(context.staging_dir.join("game.exe"), "MZ").unwrap();
            Ok(Delivery {
                expected_tree_hash: None,
                content: DeliveredContent {
                    actions: vec![LaunchAction::primary("Play", "game.exe")],
                    ..Default::default()
                },
            })
        })
    }
}

pub(crate) struct Bed {
    pub dir: tempfile::TempDir,
    pub runner: Arc<FakeRunner>,
}

impl Bed {
    pub(crate) fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            runner: Arc::new(FakeRunner {
                specs: Mutex::default(),
                exit: watch::Sender::new(None),
                killed_trees: Mutex::default(),
                killed: Arc::default(),
            }),
        }
    }

    pub(crate) fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    pub(crate) fn put(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub(crate) fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap()
    }

    pub(crate) fn host(&self) -> HostEnv {
        HostEnv::new(Os::Windows, self.path("home"))
    }

    /// The records, for seeding before an engine is opened or looking after it is shut down.
    pub(crate) fn store(&self) -> Store {
        fs::create_dir_all(self.path("data")).unwrap();
        Store::open(self.path("data/records.db")).unwrap()
    }

    pub(crate) fn config(&self) -> EngineConfig {
        let mut config = EngineConfig::new(self.path("data"));
        config.host = Some(self.host());
        config.process_runner = self.runner.clone();
        config.hook_timeout = Duration::from_secs(1);
        config.orphan_poll = Duration::from_millis(20);
        config.transfer.event_interval = Duration::from_millis(5);
        config.transfer.progress_save_interval = Duration::from_millis(10);
        config.transfer.cancel_grace = Duration::from_secs(5);
        config.sidecar.cancel_grace = Duration::from_millis(50);
        // No test touches the OS keychain, nor the network (no wiki page, no save manifest).
        config.secret_store = Arc::new(MemorySecretStore::default());
        // The least Argon2 allows, so exporting a kit costs a test nothing.
        config.kit_kdf = lapis_domain::KdfParams {
            m_kib: 8,
            t: 1,
            p: 1,
        };
        config.wiki = Arc::new(crate::FixtureWiki::new());
        config.manifest_fetcher = Arc::new(crate::FixtureManifest::unavailable());
        config
    }

    pub(crate) async fn open(&self) -> (LapisEngine, StartupReport) {
        LapisEngine::open(self.config()).await.unwrap()
    }

    /// An installed game in `games/{app_id}` with a save and a config file that its default
    /// profile replaces.
    pub(crate) fn game(&self, app_id: u64) -> Uuid {
        self.seed(app_id, |_| {})
    }

    pub(crate) fn seed(&self, app_id: u64, edit: impl FnOnce(&mut GameEntity)) -> Uuid {
        let mut game = GameEntity::new(CanonicalId::steam(app_id), format!("Game {app_id}"));
        game.state = GameState::Installed;
        game.install_dir = Some(self.path(&format!("games/{app_id}")));
        game.actions = vec![LaunchAction::primary("Play", "game.exe")];
        game.save_paths = vec![SavePathRule::file("{InstallDir}/save", vec![])];
        game.config_profiles = vec![profile()];
        edit(&mut game);
        let id = self.store().upsert_game(&game).unwrap();
        self.put(&format!("games/{app_id}/game.exe"), "MZ");
        self.put(&format!("games/{app_id}/save/slot"), "before");
        self.put(&format!("games/{app_id}/video.ini"), "host video");
        self.put(&format!("data/config-profiles/{id}/video.ini"), "tv video");
        id
    }

    /// A transfer into `games/{app_id}` by `driver_key`.
    pub(crate) fn transfer(&self, app_id: u64, driver_key: &str) -> TransferRequestDto {
        TransferRequestDto {
            canonical_id: CanonicalId::steam(app_id),
            title: format!("Game {app_id}"),
            source: GameSource::new(GameSourceKind::Depot, driver_key, app_id.to_string()),
            driver_key: driver_key.to_owned(),
            kind: TransferKind::Depot,
            destination: self.path(&format!("games/{app_id}")),
            expected_tree_hash: None,
            driver_state: None,
            metadata: Default::default(),
        }
    }
}

pub(crate) fn profile() -> ConfigProfile {
    let mut profile = ConfigProfile::new("tv", ConfigTarget::Default);
    profile.files = vec![ConfigFileSwap {
        live_path: "video.ini".to_owned(),
        stored_path: "video.ini".to_owned(),
    }];
    profile
}

pub(crate) fn request(game_id: Uuid) -> LaunchRequestDto {
    LaunchRequestDto {
        game_id,
        ..Default::default()
    }
}

/// Every event up to and including the first that `done` accepts. Log entries are left out,
/// unless it is one that is waited for.
pub(crate) async fn until(
    events: &mut broadcast::Receiver<EngineEvent>,
    done: impl Fn(&EngineEvent) -> bool,
) -> Vec<EngineEvent> {
    let mut seen = Vec::new();
    let waiting = async {
        loop {
            let event = events.recv().await.unwrap();
            let last = done(&event);
            if last || !matches!(event, EngineEvent::Diagnostic { .. }) {
                seen.push(event);
            }
            if last {
                break;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(20), waiting)
        .await
        .expect("no such event");
    seen
}

/// Polls until `done`, for what happens on the engine's own tasks.
pub(crate) async fn wait_until(mut done: impl FnMut() -> bool) {
    let waiting = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), waiting)
        .await
        .expect("timed out");
}
