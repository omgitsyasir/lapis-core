//! The schemas a manifest may declare: `configSchema` and `gameSettingsSchema`.

use crate::{CoreError, ExtensionManifest};

impl ExtensionManifest {
    /// Both schemas are schema version 2 and must pass their checks.
    pub(crate) fn check_schemas(&self) -> Result<(), CoreError> {
        if let Some(schema) = &self.config_schema {
            self.needs_v2("configSchema")?;
            crate::check_config_schema(schema).map_err(CoreError::InvalidManifest)?;
        }
        if let Some(schema) = &self.game_settings_schema {
            self.needs_v2("gameSettingsSchema")?;
            crate::check_game_settings_schema(schema).map_err(CoreError::InvalidManifest)?;
        }
        Ok(())
    }

    fn needs_v2(&self, name: &str) -> Result<(), CoreError> {
        if self.schema_version < 2 {
            return Err(CoreError::InvalidManifest(format!(
                "{name} needs schema version 2"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "extension_schemas_tests.rs"]
mod tests;
