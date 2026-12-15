//! `.lapis/extension-config.json` in an extension's data folder: its effective config,
//! written before each start and read-only for the extension. The rest of the data folder,
//! `config.json` included, belongs to the extension; `.lapis/` is the engine's.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_fs::write_atomic;

use crate::{ExtensionManager, Result};

/// The engine's folder inside an extension's data folder.
pub const ENGINE_FOLDER: &str = ".lapis";
/// The file in [`ENGINE_FOLDER`] that holds the extension's config.
pub const CONFIG_FILE: &str = "extension-config.json";
/// The variable that tells a sidecar or companion where its config file is.
pub const CONFIG_VARIABLE: &str = "LAPIS_EXTENSION_CONFIG";

/// `<data_dir>/.lapis/extension-config.json`.
pub fn config_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join(ENGINE_FOLDER).join(CONFIG_FILE)
}

impl ExtensionManager {
    /// Writes the effective config of `id` (secrets stripped, defaults filled; `{}` without
    /// a schema or anything stored) to [`config_file_path`], read-only, and returns its path.
    /// Nothing else in `data_dir` is touched.
    pub fn write_config_file(&self, id: &str, data_dir: &Path) -> Result<PathBuf> {
        let record = self.record(id)?;
        let schema = self.config_schema(&record.id);
        let value = self.effective_config(&record.id, schema.as_ref())?;
        let bytes = serde_json::to_vec_pretty(&value)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let path = config_file_path(data_dir);
        fs::create_dir_all(data_dir.join(ENGINE_FOLDER))?;
        // Replacing a read-only file is refused on Windows; write_atomic clears the flag.
        write_atomic(&path, &bytes)?;
        let mut permissions = fs::metadata(&path)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions)?;
        Ok(path)
    }
}

#[cfg(test)]
#[path = "config_file_tests.rs"]
mod tests;
