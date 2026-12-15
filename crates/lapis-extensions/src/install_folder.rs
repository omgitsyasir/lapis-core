//! Installing an unpacked package folder, such as one a developer is working on. Only the
//! manifest and the files it lists are copied, and the copy is checked like any package.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use lapis_domain::{ExtensionManifest, ExtensionSource};

use crate::install::Fetched;
use crate::install_file::copy_limited;
use crate::load::{self, MANIFEST_NAME};
use crate::unpack::{Staging, make_executable};
use crate::verify::{Problem, check_files};
use crate::{ExtensionError, ExtensionManager, Result};

fn integrity(manifest: &ExtensionManifest, reason: String) -> ExtensionError {
    Problem::Integrity(reason).into_error(&manifest.id)
}

impl ExtensionManager {
    /// Copies a package folder (one holding a `lapis-extension.json`) into staging and checks
    /// it. Nothing that is installed is read or changed. Links anywhere in it are refused.
    pub fn fetch_folder(&self, path: &Path) -> Result<Fetched> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_dir() {
            return Err(ExtensionError::BadArchive("not a folder".into()));
        }
        let manifest_path = path.join(MANIFEST_NAME);
        match fs::symlink_metadata(&manifest_path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(ExtensionError::InvalidManifest(format!(
                    "no {MANIFEST_NAME}"
                )));
            }
            Err(e) => return Err(e.into()),
            Ok(meta) if !meta.is_file() => {
                return Err(ExtensionError::Integrity {
                    id: path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                    reason: format!("{MANIFEST_NAME} is a link or special file"),
                });
            }
            Ok(_) => {}
        }
        let bytes = load::read_manifest(&manifest_path).map_err(|p| p.into_error(""))?;
        let manifest = ExtensionManifest::from_json(&bytes)?;
        manifest
            .validate()
            .map_err(|e| ExtensionError::InvalidManifest(e.to_string()))?;
        let refuse = |problem: Problem| problem.into_error(&manifest.id);
        load::check_platform(&manifest, self.os).map_err(refuse)?;
        load::check_size(&manifest).map_err(refuse)?;
        if manifest
            .files
            .iter()
            .any(|f| f.path.eq_ignore_ascii_case(MANIFEST_NAME))
        {
            return Err(ExtensionError::BadArchive(
                "the manifest lists itself".into(),
            ));
        }
        // Exactly the listed files, no links: what is copied is then all there is.
        check_files(path, &manifest).map_err(|reason| integrity(&manifest, reason))?;

        let staging = Staging::new(self.install_root()?)?;
        let folder = staging
            .path()
            .join("package")
            .join(&manifest.id)
            .join(&manifest.version);
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(MANIFEST_NAME), &bytes)?;
        copy_listed(path, &folder, &manifest)?;

        load::load(&folder, self.os).map_err(|(_, problem)| refuse(problem))?;
        // Again on the copy: the folder may have changed while it was read.
        check_files(&folder, &manifest).map_err(|reason| integrity(&manifest, reason))?;
        Ok(Fetched {
            folder,
            manifest,
            origin: None,
            source: ExtensionSource::Folder,
            _staging: staging,
        })
    }
}

/// Each listed file, never past its listed size; entry points are made executable.
fn copy_listed(from: &Path, to: &Path, manifest: &ExtensionManifest) -> Result<()> {
    for file in &manifest.files {
        let name = &file.path;
        let source = from.join(name);
        if !fs::symlink_metadata(&source)?.is_file() {
            return Err(integrity(
                manifest,
                format!("'{name}' is a link or special file"),
            ));
        }
        let dest = to.join(name);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create_new(&dest)?;
        copy_limited(&mut File::open(&source)?, &mut out, file.size).map_err(|e| match e {
            ExtensionError::TooLarge(_) => {
                integrity(manifest, format!("'{name}' is larger than listed"))
            }
            other => other,
        })?;
        if manifest.entry_points.contains(name) {
            make_executable(&dest)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "install_folder_tests.rs"]
mod tests;
