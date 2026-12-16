//! This device's identity: the one id its ops and playtime are written under.

use lapis_domain::device_id_key;
use uuid::Uuid;

use crate::{Result, Store};

impl Store {
    /// `engine.deviceId`: stored on first use as a lowercase hyphenated UUID v4, and the same
    /// value ever after.
    pub fn device_id(&self) -> Result<String> {
        if let Some(id) = self.setting(&device_id_key())? {
            return Ok(id);
        }
        let id = Uuid::new_v4().to_string();
        self.set_setting(&device_id_key(), &id)?;
        Ok(id)
    }
}

#[cfg(test)]
#[path = "device_tests.rs"]
mod tests;
