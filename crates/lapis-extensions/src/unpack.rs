//! Taking a downloaded archive apart into a staging folder. Only the files the manifest
//! lists are written, to paths built from the manifest, and the result is checked like any
//! other package before anything else sees it.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};

use lapis_domain::{ExtensionManifest, Os};
use uuid::Uuid;
use zip::ZipArchive;

use crate::load::{self, MANIFEST_NAME, MAX_FILES, MAX_MANIFEST_BYTES};
use crate::verify::{Problem, check_files};
use crate::{ExtensionError, Result};

/// The most an archive may hold, as a release asset or a local file.
pub(crate) const MAX_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const STAGING: &str = ".incoming";
/// Room for every file, the manifest and as many folder entries.
const MAX_ENTRIES: usize = 2 * MAX_FILES + 1;

/// A folder of its own under `<root>/.incoming`, removed with everything in it when dropped.
#[derive(Debug)]
pub(crate) struct Staging(PathBuf);

impl Staging {
    pub fn new(root: &Path) -> io::Result<Self> {
        let folder = root.join(STAGING).join(Uuid::new_v4().to_string());
        fs::create_dir_all(&folder)?;
        Ok(Self(folder))
    }

    /// Everything a crash or an abandoned download left under `root`.
    pub fn clear(root: &Path) -> io::Result<()> {
        match fs::remove_dir_all(root.join(STAGING)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // What can't be removed now goes with the next open.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn bad(reason: impl Into<String>) -> ExtensionError {
    ExtensionError::BadArchive(reason.into())
}

fn too_large(reason: impl Into<String>) -> ExtensionError {
    ExtensionError::TooLarge(reason.into())
}

fn integrity(manifest: &ExtensionManifest, reason: String) -> ExtensionError {
    Problem::Integrity(reason).into_error(&manifest.id)
}

/// Extracts into `{staging}/package/{id}/{version}` and returns that folder.
pub(crate) fn unpack(
    archive: File,
    staging: &Staging,
    os: Os,
) -> Result<(PathBuf, ExtensionManifest)> {
    let mut archive = ZipArchive::new(archive).map_err(|e| bad(e.to_string()))?;
    if archive.len() > MAX_ENTRIES {
        return Err(too_large("too many entries"));
    }
    let (bytes, manifest) = read_manifest(&mut archive)?;
    check_entries(&mut archive, &manifest)?;

    let folder = staging
        .path()
        .join("package")
        .join(&manifest.id)
        .join(&manifest.version);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(MANIFEST_NAME), bytes)?;
    extract(&mut archive, &manifest, &folder)?;

    load::load(&folder, os).map_err(|(_, problem)| problem.into_error(&manifest.id))?;
    check_files(&folder, &manifest).map_err(|reason| integrity(&manifest, reason))?;
    Ok((folder, manifest))
}

fn read_manifest<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
) -> Result<(Vec<u8>, ExtensionManifest)> {
    let entry = archive
        .by_name(MANIFEST_NAME)
        .map_err(|e| bad(format!("no readable {MANIFEST_NAME} at its root: {e}")))?;
    let mut bytes = Vec::new();
    entry
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| bad(format!("{MANIFEST_NAME} can't be read: {e}")))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(too_large(format!("{MANIFEST_NAME} is larger than 4 MiB")));
    }
    let invalid = ExtensionError::InvalidManifest;
    let manifest: ExtensionManifest =
        serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
    manifest.validate().map_err(|e| invalid(e.to_string()))?;

    load::check_size(&manifest).map_err(|problem| problem.into_error(&manifest.id))?;
    if manifest
        .files
        .iter()
        .any(|f| f.path.eq_ignore_ascii_case(MANIFEST_NAME))
    {
        return Err(bad("the manifest lists itself"));
    }
    Ok((bytes, manifest))
}

/// No links, and no file beside the manifest and what it lists.
fn check_entries<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    manifest: &ExtensionManifest,
) -> Result<()> {
    let listed: HashSet<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|e| bad(e.to_string()))?;
        let name = entry.name();
        if entry.is_symlink() {
            return Err(bad(format!("'{}' is a link", name.escape_default())));
        }
        if !entry.is_dir() && name != MANIFEST_NAME && !listed.contains(name) {
            let name = name.escape_default();
            return Err(bad(format!("'{name}' is not listed in the manifest")));
        }
    }
    Ok(())
}

/// Each listed file, never past its listed size.
fn extract<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    manifest: &ExtensionManifest,
    folder: &Path,
) -> Result<()> {
    for file in &manifest.files {
        let name = &file.path;
        let entry = archive
            .by_name(name)
            .map_err(|e| integrity(manifest, format!("'{name}' can't be read: {e}")))?;
        let mode = entry.unix_mode().unwrap_or(0);
        let path = folder.join(name);
        let mut out = path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| File::create_new(&path))
            .map_err(|e| bad(format!("'{name}' can't be written: {}", e.kind())))?;
        let written = io::copy(&mut entry.take(file.size.saturating_add(1)), &mut out)
            .map_err(|e| bad(format!("'{name}' can't be extracted: {e}")))?;
        if written > file.size {
            return Err(integrity(
                manifest,
                format!("'{name}' is larger than listed"),
            ));
        }
        if mode & 0o111 != 0 || manifest.entry_points.contains(name) {
            make_executable(&path)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}
