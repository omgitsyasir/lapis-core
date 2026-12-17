//! The first full pull of each dataset (`protocol/v1/lapis-sync.md` §5.1): remembered per
//! device in `sync.initialPull`, told once ever as `initialSyncComplete`.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};

use lapis_domain::{Dataset, SYNC_INITIAL_PULL_KEY, SettingKey};
use lapis_store::Store;

use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::{EngineEvent, Result};

fn key() -> SettingKey<Vec<String>> {
    SettingKey::fixed(&SYNC_INITIAL_PULL_KEY)
}

/// Every dataset, and whether its first full pull is done on this device.
pub(crate) fn done(store: &Store) -> Result<BTreeMap<Dataset, bool>> {
    let held = store.setting(&key())?.unwrap_or_default();
    Ok(Dataset::ALL
        .into_iter()
        .filter(|d| d.is_synced())
        .map(|d| (d, held.iter().any(|name| name == d.as_str())))
        .collect())
}

/// A pull that ended Ok in a full pass carried `datasets`; the ones not yet marked are marked
/// and announced. A setting that can't be written marks nothing, for the next pass.
pub(crate) async fn pulled(inner: &Arc<Inner>, datasets: &[Dataset]) {
    let carried = datasets.to_vec();
    let added = blocking(inner, move |inner| mark(inner, &carried)).await;
    for dataset in added.unwrap_or_default() {
        inner.publish(EngineEvent::InitialSyncComplete { dataset });
    }
}

/// Held through `inner.sync.initial_pull` while the list is read and written, so two passes
/// of one engine can't both announce a dataset.
fn mark(inner: &Inner, carried: &[Dataset]) -> Result<Vec<Dataset>> {
    let store = &inner.store;
    let _one = inner
        .sync
        .initial_pull
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut held = store.setting(&key())?.unwrap_or_default();
    let added: Vec<Dataset> = Dataset::ALL
        .into_iter()
        .filter(|d| carried.contains(d) && !held.iter().any(|name| name == d.as_str()))
        .collect();
    if added.is_empty() {
        return Ok(added);
    }
    held.extend(added.iter().map(|d| d.as_str().to_owned()));
    store.set_setting(&key(), &held)?;
    Ok(added)
}

#[cfg(test)]
#[path = "sync_initial_tests.rs"]
mod tests;
