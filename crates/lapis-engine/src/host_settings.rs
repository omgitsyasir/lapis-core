//! Settings of a host application (a launcher, a server), stored as synced ops under the
//! host's name (`protocol/v1/lapis-sync.md` §3.8).

use std::collections::BTreeMap;

use lapis_domain::{check_host_name, check_host_settings};
use serde_json::{Map, Value};

use crate::{EngineError, EngineEvent, LapisEngine, Result};

impl LapisEngine {
    /// The settings of `host`, `{}` initially. Which keys sync, and the toggle that turns
    /// syncing of them on, stay with the host: core never reads them. `host` is 1 to 64
    /// bytes of `a-z`, `0-9`, `.` and `-`, starting with a letter, else `settings.invalid`
    /// with `data.paths` `["/host"]`.
    pub async fn host_settings(&self, host: &str) -> Result<Map<String, Value>> {
        let host = host.to_owned();
        self.blocking(move |inner| {
            check_name(&host)?;
            Ok(inner.store.host_settings(&host)?)
        })
        .await
    }

    /// Changes the settings of `host` and returns the whole map: `None` removes a key,
    /// `Some` sets it (`null` is a value). Only keys that change write ops. Emits
    /// `hostSettingsChanged` when something was written. Errors: `settings.invalid` (host,
    /// or an empty, over-long or control-character key), `settings.tooLarge` (more than 256
    /// keys, or a value over 16 KiB; `data.paths` names them); nothing is written then.
    pub async fn set_host_settings(
        &self,
        host: &str,
        changes: BTreeMap<String, Option<Value>>,
    ) -> Result<Map<String, Value>> {
        let host = host.to_owned();
        self.blocking(move |inner| {
            check_name(&host)?;
            let mut result = inner.store.host_settings(&host)?;
            for (key, change) in &changes {
                match change {
                    Some(value) => result.insert(key.clone(), value.clone()),
                    None => result.remove(key),
                };
            }
            check_host_settings(&host, &result)?;
            let write = inner.store.set_host_settings(&host, &changes)?;
            if write.changed {
                inner.publish(EngineEvent::HostSettingsChanged { host });
            }
            Ok(write.values)
        })
        .await
    }
}

fn check_name(host: &str) -> Result<()> {
    check_host_name(host).map_err(|why| EngineError::settings_invalid(&["/host".to_owned()], why))
}

#[cfg(test)]
#[path = "host_settings_tests.rs"]
mod tests;
