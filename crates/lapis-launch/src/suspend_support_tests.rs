//! A runner that only records what it was asked to freeze, and a game launched with it.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::Os;
use lapis_saves::HostEnv;
use lapis_store::Store;
use tokio::sync::broadcast::Receiver;

use super::journal_key;
use crate::overlays::tests::FakeOverlays;
use crate::test_support::{FakeRunner, Fixture};
use crate::{
    GameLauncher, LaunchEvent, LaunchHandle, LauncherConfig, ProcessMark, ProcessRunner,
    ProcessSpec, RecoveryReport, RunningProcess, SuspendJournal, liveness,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fail {
    #[default]
    Nothing,
    /// Freezing fails and everything is resumed again.
    Suspend,
    /// Freezing fails and something stays frozen.
    Rollback,
    Resume,
}

/// Spawns like the [`FakeRunner`] and keeps account of freezing.
#[derive(Debug)]
pub(crate) struct Freezer {
    inner: Arc<FakeRunner>,
    store: Arc<Store>,
    key: lapis_domain::SettingKey<Vec<ProcessMark>>,
    fail: Mutex<Fail>,
    /// What the store held just after each call of the journal, before anything froze.
    pub(crate) journaled: Mutex<Vec<Option<Vec<ProcessMark>>>>,
    pub(crate) resumed: Mutex<Vec<Vec<ProcessMark>>>,
}

impl Freezer {
    pub(crate) fn fails(&self) -> Fail {
        *self.fail.lock().unwrap()
    }

    pub(crate) fn fail(&self, what: Fail) {
        *self.fail.lock().unwrap() = what;
    }

    pub(crate) fn suspensions(&self) -> usize {
        self.journaled.lock().unwrap().len()
    }

    pub(crate) fn resumptions(&self) -> usize {
        self.resumed.lock().unwrap().len()
    }
}

impl ProcessRunner for Freezer {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        self.inner.spawn(spec)
    }

    fn kill_tree(&self, pid: u32) -> io::Result<()> {
        self.inner.kill_tree(pid)
    }

    fn suspend_tree(
        &self,
        pid: u32,
        mark: u64,
        journal: &mut SuspendJournal<'_>,
    ) -> io::Result<()> {
        journal(&[ProcessMark { pid, mark }])?;
        let stored = self.store.setting(&self.key).unwrap();
        self.journaled.lock().unwrap().push(stored);
        match self.fails() {
            Fail::Suspend => {
                journal(&[])?;
                Err(io::Error::other("cannot freeze"))
            }
            Fail::Rollback => Err(io::Error::other("cannot freeze")),
            _ => Ok(()),
        }
    }

    fn resume_tree(&self, processes: &[ProcessMark]) -> io::Result<()> {
        if self.fails() == Fail::Resume {
            return Err(io::Error::other("cannot resume"));
        }
        self.resumed.lock().unwrap().push(processes.to_vec());
        Ok(())
    }
}

pub(crate) fn freezer(f: &Fixture) -> Arc<Freezer> {
    Arc::new(Freezer {
        inner: Arc::clone(&f.runner),
        store: Arc::clone(&f.store),
        key: journal_key(f.game),
        fail: Mutex::default(),
        journaled: Mutex::default(),
        resumed: Mutex::default(),
    })
}

pub(crate) async fn open(f: &Fixture, runner: &Arc<Freezer>) -> (GameLauncher, RecoveryReport) {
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
    let runner: Arc<dyn ProcessRunner> = runner.clone();
    let store = Arc::clone(&f.store);
    GameLauncher::open(store, runner, Arc::new(FakeOverlays), config, &f.lock)
        .await
        .unwrap()
}

/// A launched game, with its events from the start.
pub(crate) struct Running {
    pub(crate) launcher: GameLauncher,
    pub(crate) runner: Arc<Freezer>,
    pub(crate) handle: LaunchHandle,
    pub(crate) events: Receiver<LaunchEvent>,
}

pub(crate) async fn running(f: &Fixture) -> Running {
    let runner = freezer(f);
    let (launcher, _) = open(f, &runner).await;
    let mut events = launcher.subscribe();
    let handle = launcher.launch(f.request()).await.unwrap();
    assert!(matches!(events.try_recv(), Ok(LaunchEvent::Started { .. })));
    Running {
        launcher,
        runner,
        handle,
        events,
    }
}

pub(crate) fn journal(f: &Fixture) -> Option<Vec<ProcessMark>> {
    f.store.setting(&journal_key(f.game)).unwrap()
}

pub(crate) fn drain(events: &mut Receiver<LaunchEvent>) -> Vec<LaunchEvent> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

pub(crate) fn own_mark() -> ProcessMark {
    let pid = std::process::id();
    let mark = liveness::start_mark(pid).unwrap();
    ProcessMark { pid, mark }
}
