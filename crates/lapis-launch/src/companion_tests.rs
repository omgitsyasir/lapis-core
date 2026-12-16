//! A fake companion beside a fake game. Nothing here sleeps to let another task catch up:
//! each test waits for what it expects.

use std::collections::BTreeSet;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::Os;
use lapis_saves::HostEnv;
use lapis_store::Store;
use tokio::sync::watch;

use super::*;
use crate::overlays::tests::FakeOverlays;
use crate::test_support::{Behavior, FakeRunner, Fixture, wait_until};
use crate::{GameLauncher, LauncherConfig, ProcessFuture, ProcessRunner};

const ENDPOINT: &str = "the-endpoint";
/// A grace no test waits out.
const FOREVER: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Plays {
    /// Runs until the test or a kill ends it.
    #[default]
    Stays,
    Exits,
    SpawnError,
    Unsupported,
}

/// Starts games like the [`FakeRunner`], and keeps account of the companion.
#[derive(Debug)]
pub(crate) struct Runner {
    inner: Arc<FakeRunner>,
    plays: Plays,
    specs: Mutex<Vec<ProcessSpec>>,
    pub(crate) exit: watch::Sender<bool>,
    /// Killed through its handle, and so reaped.
    reaped: Arc<AtomicUsize>,
}

impl ProcessRunner for Runner {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        self.inner.spawn(spec)
    }

    fn spawn_companion(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        self.specs.lock().unwrap().push(spec.clone());
        match self.plays {
            Plays::SpawnError => Err(io::Error::other("cannot start")),
            Plays::Unsupported => Err(io::ErrorKind::Unsupported.into()),
            Plays::Exits | Plays::Stays => {
                if self.plays == Plays::Exits {
                    self.exit.send_replace(true);
                }
                Ok(Box::new(Child {
                    exit: self.exit.subscribe(),
                    reaped: Arc::clone(&self.reaped),
                }))
            }
        }
    }

    fn kill_tree(&self, pid: u32) -> io::Result<()> {
        self.inner.kill_tree(pid)
    }
}

struct Child {
    exit: watch::Receiver<bool>,
    reaped: Arc<AtomicUsize>,
}

impl RunningProcess for Child {
    fn id(&self) -> Option<u32> {
        Some(4321)
    }

    fn wait(&mut self) -> ProcessFuture<'_, Option<i32>> {
        Box::pin(async {
            let exited = self.exit.wait_for(|exited| *exited).await;
            exited.map(|_| Some(0)).map_err(io::Error::other)
        })
    }

    fn kill(&mut self) -> ProcessFuture<'_, ()> {
        self.reaped.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }
}

#[derive(Debug)]
pub(crate) struct Source {
    pub(crate) installed: bool,
    answer: Result<Option<CompanionProgram>, String>,
    /// Holds `resolve` back until the test sends.
    held: Mutex<Option<Receiver<()>>>,
    asked: AtomicBool,
    answered: AtomicBool,
}

impl CompanionSource for Source {
    fn installed(&self) -> bool {
        self.installed
    }

    fn resolve(&self) -> Result<Option<CompanionProgram>, String> {
        self.asked.store(true, Ordering::SeqCst);
        if let Some(held) = self.held.lock().unwrap().take() {
            let _ = held.recv_timeout(Duration::from_secs(20));
        }
        self.answered.store(true, Ordering::SeqCst);
        self.answer.clone()
    }
}

pub(crate) fn source(f: &Fixture) -> Source {
    Source {
        installed: true,
        answer: Ok(Some(CompanionProgram {
            extension_id: "hud".to_owned(),
            program: f.path("hud/hud.exe"),
            data_dir: f.path("hud-data"),
            config_file: f.path("hud-data").join(".lapis/extension-config.json"),
            secrets: None,
        })),
        held: Mutex::default(),
        asked: AtomicBool::new(false),
        answered: AtomicBool::new(false),
    }
}

pub(crate) struct Bed {
    pub(crate) f: Fixture,
    pub(crate) runner: Arc<Runner>,
    pub(crate) source: Arc<Source>,
    pub(crate) launcher: GameLauncher,
}

pub(crate) async fn open(
    f: Fixture,
    plays: Plays,
    source: Source,
    host: Os,
    grace: Duration,
) -> Bed {
    open_tuned(f, plays, source, host, |config| {
        config.companion_grace = grace
    })
    .await
}

pub(crate) async fn open_tuned(
    f: Fixture,
    plays: Plays,
    source: Source,
    host: Os,
    tune: impl FnOnce(&mut LauncherConfig),
) -> Bed {
    let runner = Arc::new(Runner {
        inner: Arc::clone(&f.runner),
        plays,
        specs: Mutex::default(),
        exit: watch::Sender::new(false),
        reaped: Arc::default(),
    });
    let source = Arc::new(source);
    let mut config = LauncherConfig {
        device_id: "pc".to_owned(),
        host: HostEnv::new(host, f.path("home")),
        hook_timeout: Duration::from_millis(100),
        orphan_poll: Duration::from_millis(20),
        heartbeat: Duration::from_millis(20),
        ipc_endpoint: Some(ENDPOINT.to_owned()),
        companions: Some(source.clone()),
        companion_grace: Duration::ZERO,
        post_exit_sync: None,
        post_exit_sync_cap: Duration::from_secs(10),
        companion_cap: Duration::from_secs(15),
        tool_runner: None,
    };
    tune(&mut config);
    let store: Arc<Store> = Arc::clone(&f.store);
    let (launcher, _) = GameLauncher::open(
        store,
        runner.clone(),
        Arc::new(FakeOverlays),
        config,
        &f.lock,
    )
    .await
    .unwrap();
    Bed {
        f,
        runner,
        source,
        launcher,
    }
}

pub(crate) async fn native(plays: Plays, grace: Duration) -> Bed {
    let f = Fixture::new();
    let source = source(&f);
    open(f, plays, source, Os::Windows, grace).await
}

impl Bed {
    pub(crate) fn companions(&self) -> Vec<ProcessSpec> {
        self.runner.specs.lock().unwrap().clone()
    }

    pub(crate) async fn started(&self) {
        wait_until(|| !self.companions().is_empty()).await;
    }

    pub(crate) fn reaped(&self) -> usize {
        self.runner.reaped.load(Ordering::SeqCst)
    }
}

#[tokio::test]
async fn a_companion_gets_the_runs_token_and_little_else() {
    let bed = native(Plays::Stays, Duration::ZERO).await;
    let handle = bed.launcher.launch(bed.f.request()).await.unwrap();
    bed.started().await;

    let game = &bed.f.runner.specs()[0];
    let hud = &bed.companions()[0];
    let token = game.env[TOKEN_VARIABLE].as_str();
    assert_eq!(hud.env[TOKEN_VARIABLE], token);
    assert_eq!(hud.env[ENDPOINT_VARIABLE], ENDPOINT);
    assert_eq!(hud.env["LAPIS_EXTENSION_ID"], "hud");
    let data = bed.f.path("hud-data");
    assert_eq!(hud.env["LAPIS_EXTENSION_DATA_DIR"], data.to_str().unwrap());
    assert_eq!(hud.working_dir, data);
    assert!(hud.program.ends_with("hud.exe") && hud.args.is_empty());
    let shown = format!("{hud:?}");
    assert!(!shown.contains(token) && shown.contains("<redacted>"));

    let ours: BTreeSet<&str> = hud.env.keys().map(String::as_str).collect();
    let lapis = [
        ENDPOINT_VARIABLE,
        TOKEN_VARIABLE,
        "LAPIS_EXTENSION_ID",
        "LAPIS_EXTENSION_DATA_DIR",
        "LAPIS_EXTENSION_CONFIG",
    ];
    assert!(ours.iter().all(|n| PASSED.contains(n) || lapis.contains(n)));

    bed.f.runner.exit(0);
    handle.wait().await;
    bed.launcher.shutdown().await;
}

#[tokio::test]
async fn one_that_exits_within_the_grace_is_not_killed() {
    let bed = native(Plays::Stays, FOREVER).await;
    let handle = bed.launcher.launch(bed.f.request()).await.unwrap();
    bed.started().await;

    bed.f.runner.exit(0);
    // With the companion still running and its grace an hour long.
    handle.wait().await;
    assert_eq!(bed.reaped(), 0);
    bed.runner.exit.send_replace(true);
    wait_until(|| bed.runner.exit.receiver_count() == 0).await;
    assert_eq!(bed.reaped(), 0);
    assert!(bed.f.runner.killed_trees().is_empty());
    bed.launcher.shutdown().await;
}

#[tokio::test]
async fn one_that_outstays_the_grace_is_killed_with_its_tree() {
    let bed = native(Plays::Stays, Duration::from_millis(10)).await;
    let handle = bed.launcher.launch(bed.f.request()).await.unwrap();
    bed.started().await;

    bed.f.runner.exit(0);
    handle.wait().await;
    wait_until(|| bed.reaped() == 1).await;
    assert_eq!(bed.f.runner.killed_trees(), [4321]);
    bed.launcher.shutdown().await;
}

#[tokio::test]
async fn shutdown_kills_it_at_once_and_leaves_the_game() {
    let bed = native(Plays::Stays, FOREVER).await;
    let handle = bed.launcher.launch(bed.f.request()).await.unwrap();
    bed.started().await;

    bed.launcher.shutdown().await;

    assert_eq!(bed.reaped(), 1);
    assert_eq!(bed.f.runner.killed_trees(), [4321]);
    assert!(bed.f.runner.killed().is_empty());
    assert!(handle.wait().await.detached);
}

#[tokio::test]
async fn a_companion_that_fails_leaves_the_run_alone() {
    let answers = [
        (Plays::Stays, true),
        (Plays::SpawnError, false),
        (Plays::Unsupported, false),
        (Plays::Exits, false),
    ];
    for (plays, unresolved) in answers {
        let f = Fixture::new();
        let mut source = source(&f);
        if unresolved {
            source.answer = Err("not usable".to_owned());
        }
        let bed = open(f, plays, source, Os::Windows, FOREVER).await;
        let mut events = bed.launcher.subscribe();
        let handle = bed.launcher.launch(bed.f.request()).await.unwrap();
        assert!(handle.notices.is_empty(), "{plays:?}");
        wait_until(|| bed.source.answered.load(Ordering::SeqCst)).await;
        if !unresolved {
            bed.started().await;
        }
        bed.f.runner.exit(0);
        let summary = handle.wait().await;
        assert!(summary.errors.is_empty() && summary.notices.is_empty());
        let token = bed.f.runner.specs()[0].env[TOKEN_VARIABLE].clone();
        // Returns once the companion task is over.
        bed.launcher.shutdown().await;

        let failures: Vec<String> = std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|event| match event {
                LaunchEvent::CompanionFailed { reason, .. } => Some(reason),
                _ => None,
            })
            .collect();
        let expected = usize::from(plays != Plays::Exits);
        assert_eq!(failures.len(), expected, "{plays:?} {failures:?}");
        assert!(failures.iter().all(|reason| !reason.contains(&token)));
        assert_eq!(bed.reaped(), 0);
    }
}

#[tokio::test]
async fn a_slow_resolve_delays_no_launch_and_a_finished_game_gets_none() {
    let f = Fixture::new();
    f.runner.set("game.exe", Behavior::Exit(0));
    let mut source = source(&f);
    let (release, held) = channel();
    source.held = Mutex::new(Some(held));
    let bed = open(f, Plays::Stays, source, Os::Windows, FOREVER).await;

    // Both return while `resolve` is still held.
    let handle = bed.launcher.launch(bed.f.request()).await.unwrap();
    handle.wait().await;
    assert!(!bed.source.answered.load(Ordering::SeqCst));

    release.send(()).unwrap();
    wait_until(|| bed.source.answered.load(Ordering::SeqCst)).await;
    bed.launcher.shutdown().await;
    assert!(bed.companions().is_empty());
}
