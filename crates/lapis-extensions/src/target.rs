//! What may be run for a capability, decided at the moment of running it.

use std::fs;
use std::path::{Path, PathBuf, absolute};

use lapis_domain::{ConnectivityState, ExtensionKind};

use crate::{ExtensionError, ExtensionManager, Result};

/// A program that has just passed every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidecarTarget {
    pub extension_id: String,
    pub version: String,
    pub capability_key: String,
    /// The package's first entry point, as an absolute path.
    pub program: PathBuf,
    /// The package's version folder, as an absolute path.
    pub package_folder: PathBuf,
}

impl ExtensionManager {
    /// Verifies the integrity of the package that provides `capability_key` again, and
    /// returns what to start. Fails unless it may run right now.
    pub fn sidecar_target(
        &self,
        capability_key: &str,
        connectivity: &ConnectivityState,
    ) -> Result<SidecarTarget> {
        let mut state = self.lock();
        let extension_id = self
            .registry_locked(state.as_ref(), connectivity)?
            .find(capability_key)
            .map(|descriptor| descriptor.extension_id.clone())
            .ok_or_else(|| ExtensionError::NotFound(capability_key.to_owned()))?;
        if !self.record(&extension_id)?.enabled {
            return Err(ExtensionError::Disabled(extension_id));
        }
        let package = self.require_sound(state.as_mut(), &extension_id)?;

        let manifest = package.manifest;
        // An overlay is data; remote and service programs are long-lived (`daemon_target`).
        let not_run = matches!(
            manifest.kind,
            ExtensionKind::Overlay | ExtensionKind::Remote | ExtensionKind::Service
        );
        let Some(entry) = manifest.entry_points.first().filter(|_| !not_run) else {
            return Err(ExtensionError::NotRunnable(extension_id));
        };
        let program =
            resolve_entry(&package.folder, entry).map_err(|reason| ExtensionError::NotUsable {
                id: extension_id.clone(),
                reason,
            })?;
        Ok(SidecarTarget {
            extension_id,
            version: manifest.version,
            capability_key: capability_key.to_owned(),
            program,
            package_folder: absolute(&package.folder)?,
        })
    }
}

impl ExtensionManager {
    /// Like [`sidecar_target`](Self::sidecar_target), for the long-lived program of the
    /// `Remote` or `Service` extension `id` (any case). Fails unless the extension is of one
    /// of those kinds, enabled, sound and in the registry for `connectivity` (a `server`
    /// extension is not while offline). `capability_key` is the key it is listed under.
    pub fn daemon_target(
        &self,
        id: &str,
        connectivity: &ConnectivityState,
    ) -> Result<SidecarTarget> {
        let mut state = self.lock();
        let record = self.record(id)?;
        if !matches!(record.kind, ExtensionKind::Remote | ExtensionKind::Service) {
            return Err(ExtensionError::NotADaemon(record.id));
        }
        if !record.enabled {
            return Err(ExtensionError::Disabled(record.id));
        }
        let package = self.require_sound(state.as_mut(), &record.id)?;
        let registry = self.registry_locked(state.as_ref(), connectivity)?;
        let list = match record.kind {
            ExtensionKind::Service => &registry.service,
            _ => &registry.remote,
        };
        let Some(listed) = list
            .iter()
            .find(|d| d.extension_id.eq_ignore_ascii_case(&record.id))
        else {
            return Err(ExtensionError::NotUsable {
                id: record.id,
                reason: "it provides no capability that is available now".into(),
            });
        };
        let manifest = package.manifest;
        let Some(entry) = manifest.entry_points.first() else {
            return Err(ExtensionError::NotRunnable(record.id));
        };
        let program =
            resolve_entry(&package.folder, entry).map_err(|reason| ExtensionError::NotUsable {
                id: record.id.clone(),
                reason,
            })?;
        Ok(SidecarTarget {
            extension_id: record.id,
            version: manifest.version,
            capability_key: listed.key.clone(),
            program,
            package_folder: absolute(&package.folder)?,
        })
    }
}

/// `entry` inside `folder`: a regular file, not a link, that really is below the folder.
pub(crate) fn resolve_entry(folder: &Path, entry: &str) -> Result<PathBuf, String> {
    let unreadable = |e: std::io::Error| format!("can't read entry point '{entry}': {e}");
    let program = absolute(folder.join(entry)).map_err(unreadable)?;
    if !fs::symlink_metadata(&program)
        .map_err(unreadable)?
        .is_file()
    {
        return Err(format!("entry point '{entry}' is not a regular file"));
    }
    let root = fs::canonicalize(folder).map_err(unreadable)?;
    if !fs::canonicalize(&program)
        .map_err(unreadable)?
        .starts_with(root)
    {
        return Err(format!("entry point '{entry}' is outside the package"));
    }
    #[cfg(windows)]
    if runs_sibling_instead(&program) {
        return Err(format!(
            "entry point '{entry}' can't be started: Windows would run '{entry}.exe' instead"
        ));
    }
    Ok(program)
}

/// `Command` runs `<program>.exe` in place of a program not named `.exe`, if that exists.
#[cfg(windows)]
fn runs_sibling_instead(program: &Path) -> bool {
    let name = program.as_os_str();
    if name
        .as_encoded_bytes()
        .to_ascii_lowercase()
        .ends_with(b".exe")
    {
        return false;
    }
    let mut sibling = name.to_owned();
    sibling.push(".exe");
    fs::symlink_metadata(sibling).is_ok()
}
