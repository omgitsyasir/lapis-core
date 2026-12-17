//! What opening does on a blocking thread, before any async part: the lock, the store, the
//! device id and the extensions.

use std::fs;
use std::sync::Arc;

use chrono::Utc;
use lapis_domain::{ExtensionLoadError, ipc_endpoint_key};
use lapis_extensions::ExtensionManager;
use lapis_saves::HostEnv;
use lapis_store::{EngineLock, Store, StoreError};
use uuid::Uuid;

use crate::blob_open::prepare_blobs;
use crate::refresh::STAGING_FOLDER;
use crate::sync_devices::ensure_own_device;
use crate::{BundledReport, EngineConfig, Result};

const DATABASE: &str = "records.db";
const EXTENSIONS_FOLDER: &str = "extensions";

/// What has to be done on a blocking thread before the async parts.
pub(super) struct Prepared {
    pub(super) config: EngineConfig,
    pub(super) lock: EngineLock,
    pub(super) store: Arc<Store>,
    pub(super) device_id: String,
    pub(super) host: HostEnv,
    pub(super) manager: Arc<ExtensionManager>,
    pub(super) extension_errors: Vec<ExtensionLoadError>,
    pub(super) bundled: BundledReport,
    pub(super) endpoint_name: String,
}

pub(super) fn prepare(config: EngineConfig) -> Result<Prepared> {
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
