//! Opening, in the order that keeps a second engine and an unrecovered run out.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use lapis_domain::{ConnectivityState, DiagnosticLevel, DiagnosticSource};
use lapis_extensions::{ExtensionManager, ExtensionProviders, ReleaseSource, SidecarHost};
use lapis_launch::{GameLauncher, LauncherConfig};
use lapis_rpc::Bound;
use lapis_saves::HostEnv;
use lapis_store::{EngineLock, MergeReport, Store};
use lapis_transfers::{LayeredProviders, StaticProviders, TransferManager};
use tokio::sync::{broadcast, mpsc, watch};
use uuid::Uuid;

use crate::blob_open::{merge_received, publish_all_profiles};
use crate::companion::Companions;
use crate::diagnostics::{Log, entry, startup_entries};
use crate::extension_notices::LogNotices;
use crate::forward::Forwarder;
use crate::open_prepare::{Prepared, prepare};
use crate::overlays::ManagerOverlays;
use crate::post_exit_sync::{EnginePostExit, Late};
use crate::probe::{SaveManifest, Suggesters};
use crate::user_documents::Documents;
use crate::user_identity::UserIdentity;
use crate::{EngineConfig, EngineEvent, Result, StartupReport};

/// How often a running game is noted as seen.
const HEARTBEAT: Duration = Duration::from_secs(60);
/// How long a companion has to exit after its game.
const COMPANION_GRACE: Duration = Duration::from_secs(5);
/// What the clean-up after a run waits for the post-exit sync, from the game's exit.
const POST_EXIT_SYNC_CAP: Duration = Duration::from_secs(10);
/// The latest a companion lives after the game's exit.
const COMPANION_CAP: Duration = Duration::from_secs(15);

/// The parts of an open engine.
#[derive(Debug)]
pub(crate) struct Parts {
    pub store: Arc<Store>,
    pub manager: Arc<ExtensionManager>,
    pub sidecars: Arc<SidecarHost>,
    pub releases: Arc<dyn ReleaseSource>,
    pub suggesters: Suggesters,
    pub transfers: TransferManager,
    pub launcher: GameLauncher,
    pub connectivity: watch::Sender<ConnectivityState>,
    pub data_dir: PathBuf,
    pub host: HostEnv,
    pub device_id: String,
    pub edits: mpsc::UnboundedSender<Uuid>,
    pub forwarder: Forwarder,
    pub log: Arc<Log>,
    /// The IPC endpoint, not yet served.
    pub ipc: Option<Bound>,
    pub flush_delay: Duration,
    pub achievement_poll: Duration,
    pub lock: EngineLock,
    /// Reaches the engine once it is assembled.
    pub late: Arc<Late>,
    /// What applying the ops that waited at open found.
    pub opened_merge: Option<MergeReport>,
    pub identity: UserIdentity,
    pub documents: Documents,
}

pub(crate) async fn open(
    config: EngineConfig,
    events: broadcast::Sender<EngineEvent>,
) -> Result<(Parts, StartupReport)> {
    let Prepared {
        config,
        lock,
        store,
        device_id,
        host,
        manager,
        extension_errors,
        bundled,
        endpoint_name,
    } = crate::blocking_count::spawn(move || prepare(config)).await??;

    let connectivity = watch::Sender::new(ConnectivityState::default());
    let sidecars = Arc::new(SidecarHost::new(
        Arc::clone(&manager),
        config.sidecar_runner,
        lock.data_dir().to_path_buf(),
        connectivity.subscribe(),
        config.sidecar,
    ));
    let providers = Arc::new(LayeredProviders(vec![
        Arc::new(StaticProviders::new(config.providers)),
        Arc::new(ExtensionProviders::new(Arc::clone(&sidecars))),
    ]));
    let (transfers, transfer_report) =
        TransferManager::open(Arc::clone(&store), providers, config.transfer, &lock).await?;
    // Before the launcher, which tells games the endpoint. Without it the engine works as
    // it would with `ipc` off.
    let (ipc, unavailable) = match config.ipc {
        false => (None, None),
        true => match lapis_rpc::bind(&endpoint_name).await {
            Ok(bound) => (Some(bound), None),
            Err(error) => (None, Some(error)),
        },
    };
    let late = Arc::new(Late::default());
    let launcher_config = LauncherConfig {
        device_id: device_id.clone(),
        host: host.clone(),
        hook_timeout: config.hook_timeout,
        orphan_poll: config.orphan_poll,
        heartbeat: HEARTBEAT,
        ipc_endpoint: ipc.as_ref().map(|bound| bound.endpoint().to_owned()),
        companions: Some(Arc::new(Companions {
            manager: Arc::clone(&manager),
            connectivity: connectivity.subscribe(),
            data_dir: lock.data_dir().to_path_buf(),
        })),
        companion_grace: COMPANION_GRACE,
        post_exit_sync: Some(Arc::new(EnginePostExit(Arc::clone(&late)))),
        post_exit_sync_cap: POST_EXIT_SYNC_CAP,
        companion_cap: COMPANION_CAP,
        tool_runner: config.tool_runner,
    };
    let (launcher, launch_report) = GameLauncher::open(
        Arc::clone(&store),
        config.process_runner,
        Arc::new(ManagerOverlays {
            manager: Arc::clone(&manager),
            sidecars: Arc::clone(&sidecars),
            store: Arc::clone(&store),
            data_dir: lock.data_dir().to_path_buf(),
        }),
        launcher_config,
        &lock,
    )
    .await?;
    // After the launcher, which put back what a crashed session had swapped in.
    let (records, folder) = (Arc::clone(&store), lock.data_dir().to_path_buf());
    let opened_merge = crate::blocking_count::spawn(move || {
        publish_all_profiles(&records, &folder);
        merge_received(&records, &folder)
    })
    .await
    .ok()
    .flatten();
    let (edits, edited) = mpsc::unbounded_channel();
    let log = Arc::new(Log::new(Arc::clone(&store), events.clone(), &host));
    manager.set_notices(Arc::new(LogNotices(Arc::clone(&log))));
    let forwarder = Forwarder::start(
        Arc::clone(&store),
        Arc::clone(&log),
        events,
        transfers.subscribe(),
        launcher.subscribe(),
        edited,
        Arc::clone(&late),
    )
    .await;

    let report = StartupReport {
        device_id: device_id.clone(),
        run_id: log.run_id,
        transfers: transfer_report.into(),
        launches: launch_report.into(),
        extension_errors,
        bundled,
    };
    let (noted, records, writer) = (report.clone(), Arc::clone(&store), Arc::clone(&log));
    // The log is no reason not to open.
    let _ = crate::blocking_count::spawn(move || {
        let mut entries = startup_entries(&noted, &records);
        entries.extend(unavailable.map(|error| {
            let level = DiagnosticLevel::Warning;
            let message = format!("running games can't reach the engine: {error}");
            entry(
                level,
                DiagnosticSource::Engine,
                "ipc.unavailable",
                message,
                None,
            )
        }));
        writer.write(entries);
    })
    .await;
    let parts = Parts {
        identity: UserIdentity::new(&config.secret_store, &config.clock, &store, &device_id),
        documents: Documents::new(&config.clock),
        store,
        manager,
        sidecars,
        releases: config.release_source,
        suggesters: Suggesters {
            wiki: config.wiki,
            manifest: SaveManifest::new(
                lock.data_dir(),
                config.save_manifest,
                config.manifest_fetcher,
                config.clock,
            ),
        },
        transfers,
        launcher,
        connectivity,
        data_dir: lock.data_dir().to_path_buf(),
        host,
        device_id,
        edits,
        forwarder,
        log,
        ipc,
        flush_delay: config.flush_delay,
        achievement_poll: config.achievement_poll,
        lock,
        late,
        opened_merge,
    };
    Ok((parts, report))
}
