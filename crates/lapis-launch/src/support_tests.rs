//! A fake process runner and an installed game in a temporary folder.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::{
    CanonicalId, ConfigFileSwap, ConfigProfile, ConfigTarget, GameEntity, GameState, LaunchAction,
    Os, SavePathRule, ScriptHook,
};
use lapis_saves::HostEnv;
use lapis_store::{EngineLock, Store};
use tokio::sync::watch;
use uuid::Uuid;

use crate::overlays::tests::FakeOverlays;
use crate::{
    GameLauncher, LaunchRequest, LauncherConfig, OverlayApplier, ProcessFuture, ProcessRunner,
    ProcessSpec, RecoveryReport, RunningProcess,
};

/// What a program does, by its file name. Unlisted programs exit with 0 at once.
#[derive(Clone, Copy)]
pub(crate) enum Behavior {
    Exit(i32),
    Hang,
    SpawnError,
    /// Runs until the test calls [`FakeRunner::exit`].
    Manual,
}

type OnRun = Arc<dyn Fn(&ProcessSpec) + Send + Sync>;

pub(crate) struct FakeRunner {
    specs: Mutex<Vec<ProcessSpec>>,
    behaviors: Mutex<BTreeMap<String, Behavior>>,
    on_run: Mutex<BTreeMap<String, OnRun>>,
    killed: Arc<Mutex<Vec<String>>>,
    exit: watch::Sender<Option<i32>>,
    killed_trees: Mutex<Vec<u32>>,
    /// What `tree_pids` answers; `None` is `Unsupported`.
    tree: Mutex<Option<Result<Vec<u32>, io::ErrorKind>>>,
}

impl fmt::Debug for FakeRunner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeRunner").finish_non_exhaustive()
    }
}

fn name(program: &str) -> String {
    let file = program.rsplit(['/', '\\']).next();
    file.unwrap_or(program).to_owned()
}

impl FakeRunner {
    fn new() -> Self {
        let runner = Self {
            specs: Mutex::default(),
            behaviors: Mutex::default(),
            on_run: Mutex::default(),
            killed: Arc::default(),
            exit: watch::Sender::new(None),
            killed_trees: Mutex::default(),
            tree: Mutex::default(),
        };
        runner.set("game.exe", Behavior::Manual);
        runner
    }

    pub(crate) fn set(&self, program: &str, behavior: Behavior) {
        self.behaviors
            .lock()
            .unwrap()
            .insert(program.to_owned(), behavior);
    }

    pub(crate) fn on_run(
        &self,
        program: &str,
        work: impl Fn(&ProcessSpec) + Send + Sync + 'static,
    ) {
        self.on_run
            .lock()
            .unwrap()
            .insert(program.to_owned(), Arc::new(work));
    }

    /// Scripts the answer of `tree_pids`: the PIDs, or the kind of error.
    pub(crate) fn set_tree(&self, answer: Result<Vec<u32>, io::ErrorKind>) {
        *self.tree.lock().unwrap() = Some(answer);
    }

    pub(crate) fn exit(&self, code: i32) {
        self.exit.send_replace(Some(code));
    }

    pub(crate) fn specs(&self) -> Vec<ProcessSpec> {
        self.specs.lock().unwrap().clone()
    }

    /// The file names of the programs started, in order.
    pub(crate) fn started(&self) -> Vec<String> {
        self.specs().iter().map(|s| name(&s.program)).collect()
    }

    pub(crate) fn killed(&self) -> Vec<String> {
        self.killed.lock().unwrap().clone()
    }

    /// The PIDs given to `kill_tree`.
    pub(crate) fn killed_trees(&self) -> Vec<u32> {
        self.killed_trees.lock().unwrap().clone()
    }
}

impl ProcessRunner for FakeRunner {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        let program = name(&spec.program);
        self.specs.lock().unwrap().push(spec.clone());
        let on_run = self.on_run.lock().unwrap().get(&program).cloned();
        if let Some(work) = on_run {
            work(spec);
        }
        let behavior = self.behaviors.lock().unwrap().get(&program).copied();
        let behavior = behavior.unwrap_or(Behavior::Exit(0));
        if matches!(behavior, Behavior::SpawnError) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "cannot start"));
        }
        Ok(Box::new(FakeProcess {
            program,
            behavior,
            exit: self.exit.subscribe(),
            killed: Arc::clone(&self.killed),
        }))
    }

    /// Only records: the PID it hands out is this test process's own.
    fn kill_tree(&self, pid: u32) -> io::Result<()> {
        self.killed_trees.lock().unwrap().push(pid);
        Ok(())
    }

    fn tree_pids(&self, _pid: u32, _mark: Option<u64>) -> io::Result<Vec<u32>> {
        match self.tree.lock().unwrap().clone() {
            Some(answer) => answer.map_err(io::Error::from),
            None => Err(io::ErrorKind::Unsupported.into()),
        }
    }
}

struct FakeProcess {
    program: String,
    behavior: Behavior,
    exit: watch::Receiver<Option<i32>>,
    killed: Arc<Mutex<Vec<String>>>,
}

impl RunningProcess for FakeProcess {
    /// This test process, which is certainly alive.
    fn id(&self) -> Option<u32> {
        Some(std::process::id())
    }

    fn wait(&mut self) -> ProcessFuture<'_, Option<i32>> {
        Box::pin(async move {
            match self.behavior {
                Behavior::Exit(code) => Ok(Some(code)),
                Behavior::Manual => {
                    let code = self.exit.wait_for(Option::is_some).await;
                    code.map(|c| *c).map_err(io::Error::other)
                }
                Behavior::Hang | Behavior::SpawnError => std::future::pending().await,
            }
        })
    }

    fn kill(&mut self) -> ProcessFuture<'_, ()> {
        self.killed.lock().unwrap().push(self.program.clone());
        Box::pin(async { Ok(()) })
    }
}

/// An installed game with `game.exe`, a save and a config file that a profile replaces.
pub(crate) struct Fixture {
    pub dir: tempfile::TempDir,
    pub store: Arc<Store>,
    pub runner: Arc<FakeRunner>,
    pub game: Uuid,
    pub lock: EngineLock,
    /// Given to the launcher; `None` unless a test sets it.
    pub ipc_endpoint: Option<String>,
    /// Runs the processor's tools; `None` is the fake game runner.
    pub tool_runner: Option<Arc<dyn ProcessRunner>>,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let lock = EngineLock::acquire(dir.path().join("data")).unwrap();
        let store = Arc::new(Store::open_in_memory().unwrap());

        let mut game = GameEntity::new(CanonicalId::steam(70), "Game");
        game.state = GameState::Installed;
        game.install_dir = Some(dir.path().join("game"));
        game.actions = vec![LaunchAction::primary("Play", "game.exe")];
        game.save_paths = vec![SavePathRule::file("{InstallDir}/save", vec![])];
        let mut profile = ConfigProfile::new("tv", ConfigTarget::Default);
        profile.files = vec![ConfigFileSwap {
            live_path: "video.ini".to_owned(),
            stored_path: "video.ini".to_owned(),
        }];
        game.config_profiles = vec![profile];
        let id = store.upsert_game(&game).unwrap();

        let f = Self {
            dir,
            store,
            runner: Arc::new(FakeRunner::new()),
            game: id,
            lock,
            ipc_endpoint: None,
            tool_runner: None,
        };
        f.put("game/game.exe", "MZ");
        f.put("game/save/slot", "before");
        f.put("game/video.ini", "host video");
        f.put(&f.stored_config(), "tv video");
        f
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

    pub(crate) fn stored_config(&self) -> String {
        format!("data/config-profiles/{}/video.ini", self.game)
    }

    pub(crate) fn entity(&self) -> GameEntity {
        self.store.game(self.game).unwrap().unwrap()
    }

    pub(crate) fn state(&self) -> GameState {
        self.entity().state
    }

    pub(crate) fn edit(&self, change: impl FnOnce(&mut GameEntity)) {
        let mut game = self.entity();
        change(&mut game);
        self.store.upsert_game(&game).unwrap();
    }

    /// A hook run directly, so the fake knows it by its file name. Asking for one switches
    /// scripts on, as a player who sets one up has.
    pub(crate) fn hook(&self, file: &str) -> Option<ScriptHook> {
        self.scripts_enabled(true);
        Some(ScriptHook::new(format!("hooks/{file}")))
    }

    pub(crate) fn request(&self) -> LaunchRequest {
        LaunchRequest {
            game_id: self.game,
            ..Default::default()
        }
    }

    pub(crate) async fn open_on(&self, host: Os) -> (GameLauncher, RecoveryReport) {
        self.open_with(host, Arc::new(FakeOverlays)).await
    }

    pub(crate) async fn open_with(
        &self,
        host: Os,
        overlays: Arc<dyn OverlayApplier>,
    ) -> (GameLauncher, RecoveryReport) {
        self.open_tuned(host, overlays, |_| ()).await
    }

    /// Like [`open_with`](Self::open_with), with the config changed by `tune` first.
    pub(crate) async fn open_tuned(
        &self,
        host: Os,
        overlays: Arc<dyn OverlayApplier>,
        tune: impl FnOnce(&mut LauncherConfig),
    ) -> (GameLauncher, RecoveryReport) {
        let mut config = LauncherConfig {
            device_id: "pc".to_owned(),
            host: HostEnv::new(host, self.path("home")),
            hook_timeout: Duration::from_millis(100),
            orphan_poll: Duration::from_millis(20),
            heartbeat: Duration::from_millis(20),
            ipc_endpoint: self.ipc_endpoint.clone(),
            companions: None,
            companion_grace: Duration::ZERO,
            post_exit_sync: None,
            post_exit_sync_cap: Duration::from_secs(10),
            companion_cap: Duration::from_secs(15),
            tool_runner: self.tool_runner.clone(),
        };
        tune(&mut config);
        let runner: Arc<dyn ProcessRunner> = self.runner.clone();
        let store = Arc::clone(&self.store);
        GameLauncher::open(store, runner, overlays, config, &self.lock)
            .await
            .unwrap()
    }

    /// A launcher that is this store's own device, as the engine's is, so that its saves
    /// become nodes of the shared history.
    pub(crate) async fn synced_launcher(&self) -> GameLauncher {
        let own = self.store.op_device_id().unwrap();
        let tune = move |config: &mut LauncherConfig| config.device_id = own;
        self.open_tuned(Os::Windows, Arc::new(FakeOverlays), tune)
            .await
            .0
    }

    pub(crate) async fn launcher(&self) -> GameLauncher {
        self.open_on(Os::Windows).await.0
    }
}

/// Polls until `done`, for what happens on the launcher's own task.
pub(crate) async fn wait_until(done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting");
}
