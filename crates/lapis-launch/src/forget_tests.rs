use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use chrono::{TimeDelta, Utc};
use lapis_domain::{GameState, Os, select_profile};
use lapis_saves::{HostEnv, ResolveContext, apply_profile};

use super::*;
use crate::overlays::tests::FakeOverlays;
use crate::postexit::RunRecord;
use crate::test_support::{Fixture, wait_until};
use crate::{
    LauncherConfig, ProcessMark, ProcessRunner, ProcessSpec, RunningProcess, SuspendJournal,
    liveness,
};

/// What an engine that stopped mid-run leaves behind, its game being this test process.
fn orphaned(f: &Fixture) {
    let game = f.store.claim_running(f.game).unwrap();
    let ctx = ResolveContext {
        env: HostEnv::new(Os::Windows, f.path("home")),
        runtime: lapis_domain::Runtime::Native,
        install_dir: f.path("game"),
        prefix: None,
        users: Default::default(),
    };
    let profile = select_profile(&game.config_profiles, "pc", None).unwrap();
    apply_profile(&ctx, &f.path("data"), f.game, profile).unwrap();
    let pid = std::process::id();
    let started = Utc::now() - TimeDelta::seconds(90);
    let session = f.store.start_session(f.game, "pc", started).unwrap();
    f.store
        .set_session_process(session.id, pid, liveness::start_mark(pid))
        .unwrap();
}

fn not_running(result: Result<()>) -> bool {
    matches!(result, Err(LaunchError::NotRunning(_)))
}

#[tokio::test]
async fn a_forgotten_orphan_is_released_without_being_touched() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.post_exit = f.hook("post"));
    orphaned(&f);
    let (launcher, report) = f.open_on(Os::Windows).await;
    assert_eq!(report.still_running, [f.game]);
    let mut events = launcher.subscribe();
    let session = f.store.list_open_sessions().unwrap().remove(0);
    wait_until(|| f.store.list_open_sessions().unwrap()[0].last_seen > session.last_seen).await;

    launcher.forget_run(f.game).await.unwrap();

    let forgotten = LaunchEvent::Forgotten { game_id: f.game };
    assert_eq!(events.try_recv().unwrap(), forgotten);
    assert_eq!(f.state(), GameState::Installed);
    assert_eq!(f.read("game/video.ini"), "host video");
    assert!(f.store.list_open_sessions().unwrap().is_empty());
    let session = &f.store.sessions(f.game).unwrap()[0];
    assert!(session.estimated);
    assert_eq!(f.entity().playtime.session_count(), 1);
    assert!(f.runner.started().is_empty());
    assert!(f.runner.killed_trees().is_empty());
    assert!(not_running(launcher.forget_run(f.game).await));
    // Several polls of the fixture's 20 ms: the watcher is gone.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn a_run_that_cannot_be_counted_is_not_forgotten() {
    let f = Fixture::new();
    // A total with no room left: adding the session to it fails.
    f.edit(|g| {
        let total = g.playtime.devices.entry("pc".to_owned()).or_default();
        total.seconds = i64::MAX as u64;
    });
    orphaned(&f);
    let (launcher, _) = f.open_on(Os::Windows).await;
    let mut events = launcher.subscribe();
    let session = f.store.list_open_sessions().unwrap().remove(0);
    wait_until(|| f.store.list_open_sessions().unwrap()[0].last_seen > session.last_seen).await;
    let record = RunRecord {
        session_id: session.id,
        runtime: lapis_domain::Runtime::Native,
        prefix: None,
        fingerprint: None,
        users: Default::default(),
        ipc_token: None,
    };
    let key = run_record_key(f.game);
    f.store.set_setting(&key, &record).unwrap();

    let failed = launcher.forget_run(f.game).await;

    assert!(matches!(failed, Err(LaunchError::ForgetFailed { .. })));
    assert_eq!(f.state(), GameState::Running);
    assert_eq!(f.store.list_open_sessions().unwrap().len(), 1);
    let kept: Option<RunRecord> = f.store.setting(&key).unwrap();
    assert!(kept.is_some());
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn only_an_orphan_or_a_stale_session_can_be_forgotten() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    assert!(not_running(launcher.forget_run(f.game).await));
    // A save operation's claim: `Running` with nothing behind it.
    f.store.claim_running(f.game).unwrap();
    assert!(not_running(launcher.forget_run(f.game).await));
    assert_eq!(f.state(), GameState::Running);
    f.store.release_running(f.game).unwrap();

    let handle = launcher.launch(f.request()).await.unwrap();
    let refused = launcher.forget_run(f.game).await;
    assert!(matches!(refused, Err(LaunchError::Watched(_))));
    assert_eq!(f.state(), GameState::Running);
    f.runner.exit(0);
    handle.wait().await;
    assert!(not_running(launcher.forget_run(f.game).await));
}

/// Freezes nothing, and can be told to fail to resume.
#[derive(Debug, Default)]
struct Thawer {
    stuck: AtomicBool,
    resumed: AtomicUsize,
}

impl ProcessRunner for Thawer {
    fn spawn(&self, _spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        Err(io::ErrorKind::Unsupported.into())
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
        if self.stuck.load(Ordering::SeqCst) {
            return Err(io::Error::other("cannot resume"));
        }
        self.resumed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test]
async fn a_suspended_orphan_is_resumed_first() {
    let f = Fixture::new();
    orphaned(&f);
    let runner = Arc::new(Thawer::default());
    let config = LauncherConfig {
        device_id: "pc".to_owned(),
        host: HostEnv::new(Os::Windows, f.path("home")),
        hook_timeout: Duration::from_millis(100),
        orphan_poll: Duration::from_millis(20),
        heartbeat: Duration::from_millis(20),
        ipc_endpoint: None,
        companions: None,
        companion_grace: Duration::ZERO,
        post_exit_sync: None,
        post_exit_sync_cap: Duration::from_secs(10),
        companion_cap: Duration::from_secs(15),
        tool_runner: None,
    };
    let store = Arc::clone(&f.store);
    let overlays = Arc::new(FakeOverlays);
    let (launcher, _) = GameLauncher::open(store, runner.clone(), overlays, config, &f.lock)
        .await
        .unwrap();
    launcher.suspend(f.game).await.unwrap();

    runner.stuck.store(true, Ordering::SeqCst);
    let failed = launcher.forget_run(f.game).await;
    assert!(matches!(failed, Err(LaunchError::SuspendFailed { .. })));
    assert_eq!(f.state(), GameState::Suspended);
    assert_eq!(f.store.list_open_sessions().unwrap().len(), 1);

    runner.stuck.store(false, Ordering::SeqCst);
    launcher.forget_run(f.game).await.unwrap();
    assert_eq!(runner.resumed.load(Ordering::SeqCst), 1);
    assert_eq!(f.state(), GameState::Installed);
    wait_until(|| f.store.list_open_sessions().unwrap().is_empty()).await;
}

#[tokio::test]
async fn forgetting_waits_for_a_flush_in_progress() {
    // With a watcher, which an orphan found at the start has, and without one.
    for watched in [true, false] {
        let f = Fixture::new();
        if watched {
            orphaned(&f);
        }
        let launcher = f.launcher().await;
        if !watched {
            orphaned(&f);
        }
        let flushing = launcher.engine.saving.lock().await;
        let (other, game_id) = (launcher.clone(), f.game);
        let forgetting = tokio::spawn(async move { other.forget_run(game_id).await });

        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!forgetting.is_finished(), "watched: {watched}");
        assert_eq!(f.state(), GameState::Running);

        drop(flushing);
        forgetting.await.unwrap().unwrap();
        assert_eq!(f.state(), GameState::Installed);
        launcher.shutdown().await;
    }
}
