//! Opening, in the order that keeps a second engine and an unrecovered run out.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use lapis_domain::{ConnectivityState, ExtensionLoadError};
use lapis_extensions::{ExtensionManager, ExtensionProviders, SidecarHost};
use lapis_launch::{GameLauncher, LauncherConfig};
use lapis_saves::HostEnv;
use lapis_store::{EngineLock, Store, StoreError};
use lapis_transfers::{LayeredProviders, StaticProviders, TransferManager};
use tokio::sync::{broadcast, mpsc, watch};
use uuid::Uuid;

use crate::forward::Forwarder;
use crate::{EngineConfig, EngineEvent, Result, StartupReport};

const DATABASE: &str = "records.db";
const DEVICE_ID_KEY: &str = "engine.deviceId";
const EXTENSIONS_FOLDER: &str = "extensions";

/// The parts of an open engine.
#[derive(Debug)]
pub(crate) struct Parts {
    pub store: Arc<Store>,
    pub manager: Arc<ExtensionManager>,
    pub transfers: TransferManager,
    pub launcher: GameLauncher,
    pub connectivity: watch::Sender<ConnectivityState>,
    pub data_dir: PathBuf,
    pub host: HostEnv,
    pub edits: mpsc::UnboundedSender<Uuid>,
    pub forwarder: Forwarder,
    pub lock: EngineLock,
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
}

fn prepare(config: EngineConfig) -> Result<Prepared> {
    let lock = EngineLock::acquire(&config.data_dir)?;
    let store = Arc::new(Store::open(lock.data_dir().join(DATABASE))?);
    let device_id = device_id(&store, config.device_id.as_deref())?;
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
    let manager = Arc::new(ExtensionManager::new(Arc::clone(&store), roots, host.os));
    manager.reload(Utc::now())?;
    let extension_errors = manager.errors()?;
    Ok(Prepared {
        config,
        lock,
        store,
        device_id,
        host,
        manager,
        extension_errors,
    })
}

fn device_id(store: &Store, configured: Option<&str>) -> Result<String> {
    if let Some(id) = configured {
        return Ok(id.to_owned());
    }
    if let Some(id) = store.setting(DEVICE_ID_KEY)? {
        return Ok(id);
    }
    let id = Uuid::new_v4().to_string();
    store.set_setting(DEVICE_ID_KEY, &id)?;
    Ok(id)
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
    } = tokio::task::spawn_blocking(move || prepare(config)).await??;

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
        Arc::new(ExtensionProviders::new(sidecars)),
    ]));
    let (transfers, transfer_report) =
        TransferManager::open(Arc::clone(&store), providers, config.transfer, &lock).await?;
    let launcher_config = LauncherConfig {
        device_id: device_id.clone(),
        host: host.clone(),
        hook_timeout: config.hook_timeout,
        orphan_poll: config.orphan_poll,
    };
    let (launcher, launch_report) = GameLauncher::open(
        Arc::clone(&store),
        config.process_runner,
        launcher_config,
        &lock,
    )
    .await?;
    let (edits, edited) = mpsc::unbounded_channel();
    let forwarder = Forwarder::start(
        Arc::clone(&store),
        events,
        transfers.subscribe(),
        launcher.subscribe(),
        edited,
    )
    .await;

    let report = StartupReport {
        device_id,
        transfers: transfer_report.into(),
        launches: launch_report.into(),
        extension_errors,
    };
    let parts = Parts {
        store,
        manager,
        transfers,
        launcher,
        connectivity,
        data_dir: lock.data_dir().to_path_buf(),
        host,
        edits,
        forwarder,
        lock,
    };
    Ok((parts, report))
}
