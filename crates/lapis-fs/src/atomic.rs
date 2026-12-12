//! Writes that leave either the old file or the new one, never half of one.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::Result;
use crate::error::at;
use crate::paths::entry_metadata;

fn temp_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".lapis-tmp");
    target.with_file_name(name)
}

pub(crate) fn create_parent(path: &Path) -> Result<()> {
    match path.parent() {
        Some(parent) => fs::create_dir_all(parent).map_err(at(parent)),
        None => Ok(()),
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    create_parent(path)?;
    let temp = temp_path(path);
    remove_file_if_exists(&temp)?;
    let mut file = File::create(&temp).map_err(at(&temp))?;
    file.write_all(bytes).map_err(at(&temp))?;
    file.sync_all().map_err(at(&temp))?;
    drop(file);
    rename_over(&temp, path)
}

/// Copies the contents and the permissions.
pub fn copy_atomic(from: &Path, to: &Path) -> Result<()> {
    create_parent(to)?;
    let temp = temp_path(to);
    remove_file_if_exists(&temp)?;
    let mut source = File::open(from).map_err(at(from))?;
    let permissions = source.metadata().map_err(at(from))?.permissions();
    let mut file = File::create(&temp).map_err(at(&temp))?;
    io::copy(&mut source, &mut file).map_err(at(&temp))?;
    file.sync_all().map_err(at(&temp))?;
    drop(file);
    fs::set_permissions(&temp, permissions).map_err(at(&temp))?;
    rename_over(&temp, to)
}

/// Renames `from` onto `to`, replacing it.
pub(crate) fn rename_over(from: &Path, to: &Path) -> Result<()> {
    create_parent(to)?;
    clear_readonly(to)?;
    fs::rename(from, to).map_err(at(to))?;
    sync_parent(to)
}

pub fn remove_file_if_exists(path: &Path) -> Result<()> {
    clear_readonly(path)?;
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(at(path)(e)),
        _ => Ok(()),
    }
}

pub(crate) fn remove_dir_if_exists(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(at(path)(e)),
        _ => Ok(()),
    }
}

/// Windows refuses to replace or delete a read-only file.
#[cfg(windows)]
// This only builds on Windows, where it clears one attribute.
#[allow(clippy::permissions_set_readonly_false)]
fn clear_readonly(path: &Path) -> Result<()> {
    if let Some(metadata) = entry_metadata(path)?
        && metadata.is_file()
        && metadata.permissions().readonly()
    {
        let mut permissions = metadata.permissions();
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions).map_err(at(path))?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn clear_readonly(path: &Path) -> Result<()> {
    entry_metadata(path).map(drop)
}

/// A rename is durable once its folder is flushed; only Unix can do that.
#[cfg(unix)]
fn sync_parent(path: &Path) -> Result<()> {
    match path.parent() {
        Some(parent) => File::open(parent)
            .and_then(|dir| dir.sync_all())
            .map_err(at(parent)),
        None => Ok(()),
    }
}

#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> Result<()> {
    Ok(())
}
