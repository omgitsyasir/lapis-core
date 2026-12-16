//! Shared harness of the daemon tests: a fake runner, recording hooks and a started daemon.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::ConnectivityState;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::time::sleep;

use super::*;
use crate::test_support::{Fixture, LISTED_FILES, Remote, fake_sidecar, install, listed};
use crate::{SidecarConfig, SidecarHost, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec};

#[derive(Debug)]
pub(super) struct Runner {
    pub(super) specs: Mutex<Vec<SpawnSpec>>,
    pub(super) remotes: mpsc::UnboundedSender<Remote>,
}

impl SidecarRunner for Runner {
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        let (process, remote) = fake_sidecar();
        self.specs.lock().unwrap().push(spec);
        let _ = self.remotes.send(remote);
        Ok(Box::new(process))
    }
}

#[derive(Debug, Default)]
pub(super) struct Hooks {
    pub(super) events: Mutex<Vec<String>>,
    pub(super) reasons: Mutex<Vec<DaemonReason>>,
    pub(super) notes: Mutex<Vec<(String, Value)>>,
    pub(super) log: Mutex<Vec<String>>,
    pub(super) init: Mutex<InitParams>,
    pub(super) fail_ready: AtomicBool,
}

impl DaemonHooks for Hooks {
    fn init_params(&self) -> InitParams {
        self.init.lock().unwrap().clone()
    }

    fn on_ready(&self, handle: DaemonHandle) -> BoxFuture<'_, Result<(), CallError>> {
        Box::pin(async move {
            self.events.lock().unwrap().push("ready".into());
            let answer = handle.call("configure", json!({"remoteId": "r1"})).await;
            if self.fail_ready.load(Ordering::SeqCst) {
                return Err(CallError::NotRunning);
            }
            answer.map(drop)
        })
    }

    fn on_state(&self, state: DaemonState, restarts: u32, reason: Option<DaemonReason>) {
        self.events
            .lock()
            .unwrap()
            .push(format!("{state:?}:{restarts}"));
        self.reasons.lock().unwrap().extend(reason);
    }

    fn on_notification(&self, method: String, params: Value) {
        self.notes.lock().unwrap().push((method, params));
    }

    fn on_log(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }
}

pub(super) struct Bed {
    pub(super) daemon: Arc<SidecarDaemon>,
    pub(super) hooks: Arc<Hooks>,
    pub(super) runner: Arc<Runner>,
    pub(super) remotes: mpsc::UnboundedReceiver<Remote>,
    pub(super) host: Arc<SidecarHost>,
    _fixture: Fixture,
    _connectivity: watch::Sender<ConnectivityState>,
}

pub(super) fn bed() -> Bed {
    let fixture = Fixture::new();
    install(&fixture.root, &listed("Far"), LISTED_FILES);
    fixture.reload();
    fixture.enable("Far");
    let (sender, remotes) = mpsc::unbounded_channel();
    let runner = Arc::new(Runner {
        specs: Mutex::default(),
        remotes: sender,
    });
    let connectivity = watch::Sender::new(ConnectivityState::default());
    let host = Arc::new(SidecarHost::new(
        Arc::clone(&fixture.manager),
        runner.clone(),
        fixture.dir.path().join("data"),
        connectivity.subscribe(),
        SidecarConfig::default(),
    ));
    let hooks = Arc::new(Hooks::default());
    *hooks.init.lock().unwrap() = InitParams {
        device_id: "dev".into(),
        engine_version: "0.1.0".into(),
        remote_ids: Some(vec!["r1".into()]),
        host_params: serde_json::from_value(json!({"k": "sentinel-host-value"})).unwrap(),
    };
    let daemon = SidecarDaemon::start(Arc::clone(&host), "Far", DaemonKind::Remote, hooks.clone());
    Bed {
        daemon: Arc::new(daemon),
        hooks,
        runner,
        remotes,
        host,
        _fixture: fixture,
        _connectivity: connectivity,
    }
}

pub(super) fn answer(id: &Value, result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

/// Reads `initialize` and `configure` and answers both.
pub(super) async fn accept(remote: &mut Remote) -> Value {
    let init = remote.read().await.unwrap();
    assert_eq!(init["method"], "initialize");
    remote
        .send(&answer(&init["id"], json!({"protocolVersion": 1})))
        .await;
    let configure = remote.read().await.unwrap();
    assert_eq!(configure["method"], "configure");
    remote.send(&answer(&configure["id"], json!({}))).await;
    init
}

pub(super) async fn until(daemon: &SidecarDaemon, state: DaemonState) {
    for _ in 0..10_000 {
        if daemon.state() == state {
            return;
        }
        sleep(Duration::from_millis(1)).await;
    }
    panic!("{:?} is not {state:?}", daemon.state());
}

pub(super) async fn running(bed: &mut Bed) -> Remote {
    let mut remote = bed.remotes.recv().await.unwrap();
    accept(&mut remote).await;
    until(&bed.daemon, DaemonState::Running).await;
    remote
}

pub(super) fn crash(remote: &Remote) {
    remote.exit.send_replace(true);
}

pub(super) fn events(bed: &Bed) -> Vec<String> {
    bed.hooks.events.lock().unwrap().clone()
}
