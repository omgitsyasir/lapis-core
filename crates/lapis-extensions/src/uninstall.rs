//! Removing an installed extension. Its data folder is kept.

use std::fs;
use std::io;
use std::path::Path;

use chrono::{DateTime, Utc};
use lapis_domain::ExtensionSource;

use crate::install::REPLACED;
use crate::{ExtensionError, ExtensionManager, Result};

impl ExtensionManager {
    /// Removes the package folder and the record (with its release origin) of `id`. A bundled
    /// extension can't be uninstalled, only disabled; nor can a package outside the install
    /// folder (the first root), which the host did not put there.
    pub fn uninstall(&self, id: &str, now: DateTime<Utc>) -> Result<()> {
        let mut state = self.lock();
        let record = self.record(id)?;
        if record.source == ExtensionSource::Bundled {
            return Err(ExtensionError::Bundled(record.id));
        }
        let root = self.install_root()?;
        let id_folder = Path::new(&record.folder).parent();
        let Some(id_folder) = id_folder.filter(|f| f.parent() == Some(root)) else {
            return Err(ExtensionError::NotUsable {
                id: record.id,
                reason: "it is not in the install folder".into(),
            });
        };

        let replaced = root.join(REPLACED);
        let moved = match id_folder.file_name() {
            Some(name) if id_folder.exists() => Some(replaced.join(name)),
            _ => None,
        };
        if let Some(moved) = &moved {
            let out_of_the_way = clear(moved)
                .and_then(|()| fs::create_dir_all(&replaced))
                .and_then(|()| fs::rename(id_folder, moved));
            if out_of_the_way.is_err() {
                return Err(ExtensionError::InUse(record.id));
            }
        }

        self.store.set_installed(&record.id, None, None)?;
        self.reload_locked(&mut state, now)?;
        if let Some(moved) = moved {
            // What can't be removed now stays in `.replaced` until the next install of it.
            let _ = fs::remove_dir_all(moved);
        }
        Ok(())
    }
}

/// Removes what an earlier replacement left at `path`.
fn clear(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "uninstall_tests.rs"]
mod tests;
