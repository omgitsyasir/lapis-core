//! The supervisor of one daemon: spawn, handshake, watch, restart with backoff, stop.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep, timeout};

use crate::SidecarHost;
use crate::daemon::{
    Command, DaemonHandle, DaemonHooks, DaemonKind, DaemonReason, SHUTDOWN_GRACE, Shared,
};
use crate::daemon_channel::{CallError, ChannelEnd, DaemonChannel};
use crate::daemon_state::{DaemonState, Next, Restarts};
use crate::process::SidecarProcess;
use crate::remote_wire::{initialize_params_for, initialize_result, time_limit};

/// How long a killed tree is waited for.
const REAP: Duration = Duration::from_secs(5);

/// How one run of the process ended.
enum Ended {
    /// It went away by itself (or was killed for breaking the protocol): start again.
    Exited(DaemonReason, Instant),
    /// Not to be started again until reset.
    Failed(DaemonReason),
    /// Asked to start again.
    Restart,
    Stop(oneshot::Sender<()>),
}

pub(crate) async fn supervise(
    shared: Arc<Shared>,
    host: Arc<SidecarHost>,
    id: String,
    kind: DaemonKind,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let mut restarts = Restarts::default();
    loop {
        let total = restarts.total();
        shared.publish(DaemonState::Starting, total, None, None);
        let ended = run_once(&shared, &host, &id, kind, &mut commands).await;
        let waited = match ended {
            Ended::Stop(done) => return stopped(&shared, &restarts, done),
            Ended::Restart => {
                restarts.on_requested();
                continue;
            }
            Ended::Failed(reason) => failed(&shared, &restarts, reason, &mut commands).await,
            Ended::Exited(reason, started) => match restarts.on_exit(started, Instant::now()) {
                Next::GiveUp => {
                    let last = reason.to_string();
                    let reason = DaemonReason::CrashLoop(last);
                    failed(&shared, &restarts, reason, &mut commands).await
                }
                Next::Restart(delay) => {
                    backoff(&shared, &restarts, reason, delay, &mut commands).await
                }
            },
        };
        match waited {
            Waited::Again => {}
            Waited::Reset => restarts.reset(),
            Waited::Stop(done) => return stopped(&shared, &restarts, done),
            Waited::Gone => return,
        }
    }
}

fn stopped(shared: &Shared, restarts: &Restarts, done: oneshot::Sender<()>) {
    shared.publish(DaemonState::Stopped, restarts.total(), None, None);
    // The stopper may have given up waiting.
    let _ = done.send(());
}

enum Waited {
    Again,
    /// Start again, forgetting the exits.
    Reset,
    Stop(oneshot::Sender<()>),
    /// The daemon was dropped.
    Gone,
}

async fn backoff(
    shared: &Shared,
    restarts: &Restarts,
    reason: DaemonReason,
    delay: Duration,
    commands: &mut mpsc::UnboundedReceiver<Command>,
) -> Waited {
    // The restart that follows is counted when it starts.
    shared.publish(DaemonState::Backoff, restarts.total(), None, Some(reason));
    tokio::select! {
        () = sleep(delay) => Waited::Again,
        command = commands.recv() => match command {
            Some(Command::Restart) => Waited::Again,
            Some(Command::Stop(done)) => Waited::Stop(done),
            None => Waited::Gone,
        },
    }
}

async fn failed(
    shared: &Shared,
    restarts: &Restarts,
    reason: DaemonReason,
    commands: &mut mpsc::UnboundedReceiver<Command>,
) -> Waited {
    shared.publish(DaemonState::Failed, restarts.total(), None, Some(reason));
    match commands.recv().await {
        Some(Command::Restart) => Waited::Reset,
        Some(Command::Stop(done)) => Waited::Stop(done),
        None => Waited::Gone,
    }
}

async fn run_once(
    shared: &Arc<Shared>,
    host: &SidecarHost,
    id: &str,
    kind: DaemonKind,
    commands: &mut mpsc::UnboundedReceiver<Command>,
) -> Ended {
    let started = Instant::now();
    let exited = |reason| Ended::Exited(reason, started);
    let (target, data_dir, secrets) = match host.prepare_daemon(id).await {
        Ok(prepared) => prepared,
        Err(error) if error.retryable => return exited(DaemonReason::SpawnFailed(error.message)),
        Err(error) => return Ended::Failed(DaemonReason::Unusable(error.message)),
    };
    shared.set_data_dir(data_dir.clone());
    let mut process = match host.spawn_as(target, data_dir, secrets, Some(kind.name())) {
        Ok(process) => process,
        Err(error) => return exited(DaemonReason::SpawnFailed(error.message)),
    };
    let Some(pipes) = process.take_pipes() else {
        terminate(&mut process, None, false).await;
        return exited(DaemonReason::SpawnFailed("it has no pipes".into()));
    };
    let hooks = Arc::clone(&shared.hooks);
    let log = Arc::clone(&hooks);
    let (channel, mut inbox, mut requests) =
        DaemonChannel::start(pipes, Arc::new(move |line| log.on_log(line)));

    let handshake = handshake(&channel, &shared.hooks, kind);
    tokio::pin!(handshake);
    let mut up_since = started;
    let mut ready = false;
    let (ended, graceful) = loop {
        tokio::select! {
            outcome = &mut handshake, if !ready => match outcome {
                Ok(()) => {
                    ready = true;
                    up_since = Instant::now();
                    let restarts = shared.status.borrow().restarts;
                    shared.publish(DaemonState::Running, restarts, Some(channel.clone()), None);
                }
                Err(reason @ DaemonReason::ProtocolMismatch { .. }) => {
                    break (Ended::Failed(reason), false);
                }
                Err(reason) => break (Ended::Exited(reason, started), false),
            },
            status = process.wait() => {
                let text = match status {
                    Ok(status) => status.to_string(),
                    Err(error) => error.to_string(),
                };
                break (Ended::Exited(DaemonReason::Exited(text), up_since), false);
            }
            end = channel.ended() => {
                let reason = match end {
                    ChannelEnd::Closed => DaemonReason::Exited("it closed its output".into()),
                    ChannelEnd::ProtocolBroken(why) => DaemonReason::ProtocolBroken(why),
                };
                break (Ended::Exited(reason, up_since), false);
            }
            Some((method, params)) = inbox.recv() => hooks.on_notification(method, params),
            Some(request) = requests.recv() => hooks.on_request(request),
            command = commands.recv() => match command {
                Some(Command::Restart) => break (Ended::Restart, true),
                Some(Command::Stop(done)) => break (Ended::Stop(done), true),
                // The daemon was dropped; its task is being aborted.
                None => break (Ended::Restart, false),
            },
        }
    };
    terminate(&mut process, Some(&channel), graceful).await;
    ended
}

/// `initialize`, then the hooks' calls. A protocol other than 1 fails for good.
async fn handshake(
    channel: &DaemonChannel,
    hooks: &Arc<dyn DaemonHooks>,
    kind: DaemonKind,
) -> Result<(), DaemonReason> {
    let init = hooks.init_params();
    let remote_ids = match kind {
        DaemonKind::Remote => Some(init.remote_ids.unwrap_or_default()),
        DaemonKind::Service => None,
    };
    let params = initialize_params_for(
        kind.name(),
        &init.device_id,
        &init.engine_version,
        remote_ids.as_deref(),
        &init.host_params,
    );
    let answer = channel
        .call("initialize", params, time_limit("initialize"))
        .await
        .map_err(|error| DaemonReason::InitializeFailed(error.to_string()))?;
    let found = initialize_result(&answer).map_err(DaemonReason::InitializeFailed)?;
    if found != lapis_domain::REMOTE_PROTOCOL {
        return Err(DaemonReason::ProtocolMismatch { found });
    }
    let handle = DaemonHandle {
        channel: channel.clone(),
    };
    hooks
        .on_ready(handle)
        .await
        .map_err(|error: CallError| DaemonReason::NotReady(error.to_string()))
}

/// Gets rid of the process: with `graceful`, `shutdown` and up to 10 s to leave; then its
/// whole tree is killed. Calls in flight fail.
async fn terminate(
    process: &mut Box<dyn SidecarProcess>,
    channel: Option<&DaemonChannel>,
    graceful: bool,
) {
    if let Some(channel) = channel.filter(|_| graceful) {
        channel.send_shutdown();
        // Whether it left or not, the tree is killed next.
        let _ = timeout(SHUTDOWN_GRACE, process.wait()).await;
    }
    // An empty tree is an error here, and there is nothing to do about any other.
    let _ = process.kill_tree();
    let _ = timeout(REAP, process.wait_tree()).await;
    if let Some(channel) = channel {
        channel.close();
    }
}
