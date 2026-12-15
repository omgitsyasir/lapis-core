//! `config.json` in an extension's data folder: its effective config, written before each
//! start and read-only for the extension.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_fs::write_atomic;

use crate::{ExtensionManager, Result};

/// The file in an extension's data folder that holds its config.
pub const CONFIG_FILE: &str = "config.json";
/// The variable that tells a sidecar or companion where [`CONFIG_FILE`] is.
pub const CONFIG_VARIABLE: &str = "LAPIS_EXTENSION_CONFIG";

impl ExtensionManager {
    /// Writes the effective config of `id` (secrets stripped, defaults filled; `{}` without
    /// a schema or anything stored) to `<data_dir>/config.json`, read-only, and returns its path.
    pub fn write_config_file(&self, id: &str, data_dir: &Path) -> Result<PathBuf> {
        let record = self.record(id)?;
        let schema = self.config_schema(&record.id);
        let value = self.effective_config(&record.id, schema.as_ref())?;
        let bytes = serde_json::to_vec_pretty(&value)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let path = data_dir.join(CONFIG_FILE);
        // Replacing a read-only file is refused on Windows; write_atomic clears the flag.
        write_atomic(&path, &bytes)?;
        let mut permissions = fs::metadata(&path)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions)?;
        Ok(path)
    }
}
