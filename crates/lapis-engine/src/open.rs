//! Opening, in the order that keeps a second engine and an unrecovered run out.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use lapis_domain::{
    ConnectivityState, DiagnosticLevel, DiagnosticSource, ExtensionLoadError, ipc_endpoint_key,
};
use lapis_extensions::{ExtensionManager, ExtensionProviders, ReleaseSource, SidecarHost};
use lapis_launch::{GameLauncher, LauncherConfig};
use lapis_rpc::Bound;
use lapis_saves::HostEnv;
use lapis_store::{EngineLock, MergeReport, Store, StoreError};
use lapis_transfers::{LayeredProviders, StaticProviders, TransferManager};
use tokio::sync::{broadcast, mpsc, watch};
use uuid::Uuid;

use crate::blob_open::{merge_received, prepare_blobs, publish_all_profiles};
use crate::companion::Companions;
use crate::diagnostics::{Log, entry, startup_entries};
use crate::extension_notices::LogNotices;
use crate::forward::Forwarder;
use crate::overlays::ManagerOverlays;
use crate::post_exit_sync::{EnginePostExit, Late};
use crate::probe::{SaveManifest, Suggesters};
use crate::refresh::STAGING_FOLDER;
use crate::sync_devices::ensure_own_device;
use crate::user_identity::UserIdentity;
use crate::{BundledReport, EngineConfig, EngineEvent, Result, StartupReport};

const DATABASE: &str = "records.db";
const EXTENSIONS_FOLDER: &str = "extensions";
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
}

/// What has to be done on a blocking thread before the async parts.
struct Prepared {
    config: EngineConfig,
    lock: EngineLock,
    store: Arc<Store>,
    device_id: String,
    host: HostEnv,
    manager: Arc<ExtensionManager>,
    extension_errors: Vec<ExtensionLoadError>,
    bundled: BundledReport,
    endpoint_name: String,
}

fn prepare(config: EngineConfig) -> Result<Prepared> {
    let lock = EngineLock::acquire(&config.data_dir)?;
    // What a crash left of a metadata refresh. Nothing else reads it, so a failure only
    // leaves it for next time.
    let _ = fs::remove_dir_all(lock.data_dir().join(STAGING_FOLDER));
    let store = Arc::new(Store::open_as(
        lock.data_dir().join(DATABASE),
        config.device_id.as_deref(),
    )?);
    let device_id = device_id(&store, config.device_id.as_deref())?;
    prepare_blobs(&store, lock.data_dir())?;
    ensure_own_device(&store);
    let host = match &config.host {
        Some(host) => host.clone(),
        None => HostEnv::from_process()?,
    };
    let mut roots = config.extension_roots.clone();
    if roots.is_empty() {
        let root = lock.data_dir().join(EXTENSIONS_FOLDER);
        fs::create_dir_all(&root).map_err(StoreError::from)?;
        roots.push(root);
    }
    let manager = ExtensionManager::new(Arc::clone(&store), roots, host.os)
        .with_secret_store(Arc::clone(&config.secret_store));
    let manager = Arc::new(manager);
    // What a download left behind. Discovery skips it, so failing only leaves it there.
    let _ = manager.clean_incoming();
    manager.reload(Utc::now())?;
    // Never a reason not to open: what failed is in the report.
    let bundled = match &config.bundled_extensions_dir {
        Some(dir) => manager.install_bundled(dir, Utc::now()).into(),
        None => BundledReport::default(),
    };
    let extension_errors = manager.errors()?;
    let endpoint_name = endpoint_name(&store)?;
    Ok(Prepared {
        config,
        lock,
        store,
        device_id,
        host,
        manager,
        extension_errors,
        bundled,
        endpoint_name,
    })
}

/// The configured id wins and is not kept; else the store's own.
fn device_id(store: &Store, configured: Option<&str>) -> Result<String> {
    match configured {
        Some(id) => Ok(id.to_owned()),
        None => Ok(store.device_id()?),
    }
}

/// Kept, so that a running game finds the next engine of this data folder.
fn endpoint_name(store: &Store) -> Result<String> {
    if let Some(name) = store.setting(&ipc_endpoint_key())? {
        return Ok(name);
    }
    let name = Uuid::new_v4().simple().to_string();
    store.set_setting(&ipc_endpoint_key(), &name)?;
    Ok(name)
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
        identity: UserIdentity::new(&config.secret_store, &config.clock, config.kit_kdf),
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
