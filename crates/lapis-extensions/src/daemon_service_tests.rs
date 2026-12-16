//! A daemon of kind `Service`: its environment, `initialize`, no calls after it, the backoff
//! of `Remote` unchanged, and calls with an explicit limit.

use std::ffi::OsString;
use std::time::Duration;

use lapis_domain::{ConnectivityState, ServiceStart};
use serde_json::json;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, advance, timeout};

use super::support::*;
use super::*;
use crate::daemon_request::SidecarRequest;
use crate::service_support::service_listed;
use crate::test_support::{Fixture, LISTED_FILES, Remote, install};
use crate::{SidecarConfig, SidecarHost};

/// `Hooks` of the Remote tests, except that nothing is sent after `initialize`.
#[derive(Debug, Default)]
struct ServiceHooks(Hooks, Mutex<Option<Value>>);

impl DaemonHooks for ServiceHooks {
    fn init_params(&self) -> InitParams {
        self.0.init_params()
    }

    fn on_ready(&self, _handle: DaemonHandle) -> BoxFuture<'_, Result<(), CallError>> {
        Box::pin(async move {
            self.0.events.lock().unwrap().push("ready".into());
            Ok(())
        })
    }

    fn on_state(&self, state: DaemonState, restarts: u32, reason: Option<DaemonReason>) {
        self.0.on_state(state, restarts, reason);
    }

    fn on_notification(&self, method: String, params: Value) {
        self.0.on_notification(method, params);
    }

    fn on_log(&self, line: String) {
        self.0.on_log(line);
    }

    fn on_request(&self, request: SidecarRequest) {
        // The default of the trait, unless a result is set.
        match self.1.lock().unwrap().clone() {
            Some(result) => request.answer(result),
            None => request.not_found(),
        }
    }
}

struct ServiceBed {
    daemon: Arc<SidecarDaemon>,
    hooks: Arc<ServiceHooks>,
    runner: Arc<Runner>,
    remotes: mpsc::UnboundedReceiver<Remote>,
    _fixture: Fixture,
    _connectivity: watch::Sender<ConnectivityState>,
}

const SECRET: &str = "sentinel-service-secret";

fn service_bed(with_secret: bool) -> ServiceBed {
    let fixture = Fixture::new();
    let mut manifest = service_listed("Svc", ServiceStart::Open);
    manifest.config_schema = Some(json!({"type": "object", "properties": {
        "apiKey": {"type": "string", "format": "secret"}}}));
    install(&fixture.root, &manifest, LISTED_FILES);
    fixture.reload();
    fixture.enable("Svc");
    if with_secret {
        let config = json!({"apiKey": SECRET});
        fixture
            .manager
            .set_extension_config("svc", &config)
            .unwrap();
    }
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
    let hooks = Arc::new(ServiceHooks::default());
    *hooks.0.init.lock().unwrap() = InitParams {
        device_id: "dev".into(),
        engine_version: "0.1.0".into(),
        remote_ids: None,
        host_params: serde_json::from_value(json!({"k": "v"})).unwrap(),
    };
    let daemon = SidecarDaemon::start(host, "Svc", DaemonKind::Service, hooks.clone());
    ServiceBed {
        daemon: Arc::new(daemon),
        hooks,
        runner,
        remotes,
        _fixture: fixture,
        _connectivity: connectivity,
    }
}

/// Answers `initialize` and waits for `Running`.
async fn up(bed: &mut ServiceBed) -> Remote {
    let mut remote = bed.remotes.recv().await.unwrap();
    let init = remote.read().await.unwrap();
    assert_eq!(init["method"], "initialize");
    remote
        .send(&answer(&init["id"], json!({"protocolVersion": 1})))
        .await;
    until(&bed.daemon, DaemonState::Running).await;
    remote
}

fn env_of(bed: &ServiceBed, name: &str) -> Option<OsString> {
    let specs = bed.runner.specs.lock().unwrap();
    specs[0]
        .env
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

#[tokio::test(start_paused = true)]
async fn the_spawn_env_names_the_kind_and_holds_secrets_only_when_stored() {
    let mut bed = service_bed(false);
    let _remote = up(&mut bed).await;
    assert_eq!(
        env_of(&bed, "LAPIS_EXTENSION_KIND"),
        Some(OsString::from("Service"))
    );
    assert_eq!(env_of(&bed, "LAPIS_EXTENSION_SECRETS"), None);

    let mut bed = service_bed(true);
    let _remote = up(&mut bed).await;
    let secrets = env_of(&bed, "LAPIS_EXTENSION_SECRETS").unwrap();
    assert!(secrets.to_string_lossy().contains(SECRET));
}

#[tokio::test(start_paused = true)]
async fn initialize_has_no_remote_ids_and_nothing_follows_it() {
    let mut bed = service_bed(false);
    let mut remote = bed.remotes.recv().await.unwrap();

    let init = remote.read().await.unwrap();
    assert_eq!(
        init["params"],
        json!({"protocolVersion": 1, "kind": "Service", "deviceId": "dev",
               "engineVersion": "0.1.0", "hostParams": {"k": "v"}})
    );
    assert!(init["params"].get("remoteIds").is_none());
    remote
        .send(&answer(&init["id"], json!({"protocolVersion": 1})))
        .await;
    until(&bed.daemon, DaemonState::Running).await;

    let next = timeout(Duration::from_secs(5), remote.read()).await;
    assert!(next.is_err(), "the host sent {next:?}");
    let events = bed.hooks.0.events.lock().unwrap().clone();
    assert_eq!(events, ["Starting:0", "ready", "Running:0"]);
}

#[tokio::test(start_paused = true)]
async fn a_crash_backs_off_one_second_then_starts_again() {
    let mut bed = service_bed(false);
    let first = up(&mut bed).await;
    crash(&first);
    until(&bed.daemon, DaemonState::Backoff).await;
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 1);

    advance(Duration::from_millis(900)).await;
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 1);
    let second = up(&mut bed).await;
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 2);
    assert_eq!(bed.daemon.restarts(), 1);
    drop(second);
}

#[tokio::test(start_paused = true)]
async fn another_protocol_fails_for_good() {
    let mut bed = service_bed(false);
    let mut remote = bed.remotes.recv().await.unwrap();
    let init = remote.read().await.unwrap();
    remote
        .send(&answer(&init["id"], json!({"protocolVersion": 2})))
        .await;
    until(&bed.daemon, DaemonState::Failed).await;
    assert_eq!(
        bed.hooks.0.reasons.lock().unwrap().last(),
        Some(&DaemonReason::ProtocolMismatch { found: 2 })
    );
}

#[tokio::test(start_paused = true)]
async fn a_call_with_a_limit_times_out_at_it_and_cancels_the_request() {
    let mut bed = service_bed(false);
    let mut remote = up(&mut bed).await;
    let daemon = Arc::clone(&bed.daemon);
    let started = Instant::now();
    let call = tokio::spawn(async move {
        let limit = Duration::from_secs(60);
        let result = daemon
            .call_with_limit("x.slow", json!({"a": 1}), limit)
            .await;
        (result, started.elapsed())
    });

    let request = remote.read().await.unwrap();
    assert_eq!(request["method"], "x.slow");
    assert_eq!(request["params"], json!({"a": 1}));
    let (result, waited) = call.await.unwrap();
    assert_eq!(result, Err(CallError::Timeout));
    assert!(
        waited >= Duration::from_secs(60) && waited < Duration::from_secs(61),
        "{waited:?}"
    );
    let cancel = remote.read().await.unwrap();
    assert_eq!(
        cancel,
        json!({"jsonrpc": "2.0", "method": "$/cancel", "params": {"id": request["id"]}})
    );
}

#[tokio::test(start_paused = true)]
async fn the_limit_of_a_call_is_its_own_not_the_methods() {
    let mut bed = service_bed(false);
    let mut remote = up(&mut bed).await;
    let daemon = Arc::clone(&bed.daemon);
    let started = Instant::now();
    let call = tokio::spawn(async move {
        let limit = Duration::from_secs(5);
        let result = daemon.call_with_limit("putBlob", json!({}), limit).await;
        (result, started.elapsed())
    });
    remote.read().await.unwrap();
    let (result, waited) = call.await.unwrap();
    assert_eq!(result, Err(CallError::Timeout));
    assert!(waited < Duration::from_secs(6), "{waited:?}");
}

#[tokio::test(start_paused = true)]
async fn request_default_and_answered() {
    let mut bed = service_bed(false);
    let mut remote = up(&mut bed).await;
    let ask = r#"{"jsonrpc":"2.0","id":"q1","method":"x.ask","params":{"a":1}}"#;

    remote.send(ask).await;
    assert_eq!(
        remote.read().await.unwrap(),
        json!({"jsonrpc": "2.0", "id": "q1", "error": {"code": -32601, "message": "method not found"}})
    );

    *bed.hooks.1.lock().unwrap() = Some(json!({"ok": true}));
    remote.send(ask).await;
    assert_eq!(
        remote.read().await.unwrap(),
        json!({"jsonrpc": "2.0", "id": "q1", "result": {"ok": true}})
    );
    assert_eq!(bed.daemon.state(), DaemonState::Running);
}
