//! What a daemon is told and what it tells the engine: its kind, `initialize` inputs, the
//! reasons it is down and [`DaemonHooks`].

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use serde_json::{Map, Value};

use crate::daemon_channel::{CallError, DaemonChannel};
use crate::daemon_request::SidecarRequest;
use crate::daemon_state::DaemonState;
use crate::remote_wire::time_limit;

/// A boxed future, for the methods of [`DaemonHooks`].
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What kind of extension a daemon serves; decides `LAPIS_EXTENSION_KIND` and `initialize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonKind {
    Remote,
    /// A program reached through `extension_call` (`protocol/v1/lapis-sync.md` §7).
    Service,
}

impl DaemonKind {
    /// The manifest's spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::Remote => "Remote",
            Self::Service => "Service",
        }
    }
}

/// What `initialize` tells the sidecar. Asked of the hooks at every start, so that a restart
/// sees the instances and host params of the moment.
#[derive(Clone, Default)]
pub struct InitParams {
    pub device_id: String,
    pub engine_version: String,
    /// The instances of a `Remote`, always `Some` for one; a `Service` has none, so its
    /// `initialize` never carries `remoteIds` whatever is set here.
    pub remote_ids: Option<Vec<String>>,
    /// `hostParams`; may hold secrets, so `Debug` hides it.
    pub host_params: Map<String, Value>,
}

impl fmt::Debug for InitParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InitParams")
            .field("device_id", &self.device_id)
            .field("engine_version", &self.engine_version)
            .field("remote_ids", &self.remote_ids)
            .field("host_params", &"<redacted>")
            .finish()
    }
}

/// Why a process is not running, for people. Never holds a call's params.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonReason {
    /// The package can't be used (disabled, changed on disk); not started again by itself.
    Unusable(String),
    SpawnFailed(String),
    /// The process exited, or closed its output.
    Exited(String),
    /// A line, response or request broke the protocol; the process was killed.
    ProtocolBroken(String),
    InitializeFailed(String),
    /// `initialize` answered with another protocol version; not started again.
    ProtocolMismatch {
        found: u32,
    },
    /// The engine's calls after `initialize` failed.
    NotReady(String),
    /// Five exits within ten minutes; the last reason is attached.
    CrashLoop(String),
}

impl fmt::Display for DaemonReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unusable(text) => write!(f, "unusable: {text}"),
            Self::SpawnFailed(text) => write!(f, "could not be started: {text}"),
            Self::Exited(text) => write!(f, "exited: {text}"),
            Self::ProtocolBroken(text) => write!(f, "broke the protocol: {text}"),
            Self::InitializeFailed(text) => write!(f, "initialize failed: {text}"),
            Self::ProtocolMismatch { found } => write!(f, "speaks protocol {found}, not 1"),
            Self::NotReady(text) => write!(f, "could not be set up: {text}"),
            Self::CrashLoop(last) => write!(f, "exited too often; last: {last}"),
        }
    }
}

/// The engine's side of a daemon's life.
pub trait DaemonHooks: Send + Sync + fmt::Debug {
    /// What `initialize` carries; asked at every start.
    fn init_params(&self) -> InitParams;

    /// After `initialize`: the engine sends every `configure` here, through `handle`, which
    /// works before the daemon is `Running` (other calls wait for it). An error starts the
    /// process over with backoff.
    fn on_ready(&self, handle: DaemonHandle) -> BoxFuture<'_, Result<(), CallError>>;

    /// A new state; `restarts` counts the starts after the first. `reason` is set for
    /// `Backoff` and `Failed`.
    fn on_state(&self, state: DaemonState, restarts: u32, reason: Option<DaemonReason>);

    /// A notification of the sidecar that is not meant for a call (any method).
    fn on_notification(&self, method: String, params: Value);

    /// A line of the sidecar's stderr, cut to 8 KiB.
    fn on_log(&self, line: String);

    /// A request of the sidecar to the engine (Since 0.1.0-beta.10). It must not block: an
    /// implementation spawns. The default answers "method not found", as beta.9 did.
    fn on_request(&self, request: SidecarRequest) {
        request.not_found();
    }
}

/// The channel of the process being started, for [`DaemonHooks::on_ready`].
#[derive(Clone, Debug)]
pub struct DaemonHandle {
    pub(crate) channel: DaemonChannel,
}

impl DaemonHandle {
    /// Calls `method` with its time limit.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, CallError> {
        self.channel.call(method, params, time_limit(method)).await
    }

    /// Sends a notification.
    pub fn notify(&self, method: &str, params: &Value) {
        self.channel.notify(method, params);
    }
}
