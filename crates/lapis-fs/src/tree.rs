//! `lapis-tree-v1`. The normative description is `protocol/v1/lapis-tree-v1.md`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use lapis_domain::{OverlayManifest, TreeEntry, TreeHash, TreeManifest};

use crate::atomic::write_atomic;
use crate::error::at;
use crate::paths::{entry_metadata, is_excluded_root, read_dir, require_root};
use crate::vanilla::{self, invalid, load_manifests};
use crate::{FsError, Result, hash_file};

const HEADER: &str = "lapis-tree-v1\n";

/// The root over `header` and one line per entry, in the bytewise order of their paths.
pub(crate) fn stream_root<'a>(
    header: &str,
    entries: impl Iterator<Item = &'a TreeEntry>,
) -> String {
    let mut sorted: Vec<&TreeEntry> = entries.collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut hasher = blake3::Hasher::new();
    hasher.update(header.as_bytes());
    for entry in sorted {
        let line = format!("file\t{}\t{}\t{}\n", entry.size, entry.blake3, entry.path);
        hasher.update(line.as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

fn tree_root<'a>(entries: impl Iterator<Item = &'a TreeEntry>) -> Result<TreeHash> {
    let hex = stream_root(HEADER, entries);
    TreeHash::from_hex(&hex).ok_or(FsError::InvalidPath {
        path: hex,
        reason: "not a BLAKE3 hash",
    })
}

/// The files of the install as they are on disk, keyed by relative path.
fn disk_files(root: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        for entry in read_dir(&dir)? {
            let Some(name) = entry.name.to_str() else {
                return Err(FsError::NonUtf8Name(entry.path));
            };
            if prefix.is_empty() && is_excluded_root(name) {
                continue;
            }
            if name.chars().any(|c| c.is_control() || c == '\\') {
                return Err(FsError::ForbiddenName(entry.path));
            }
            let relative = format!("{prefix}{name}");
            if let Some(first) = seen.insert(relative.to_lowercase(), relative.clone()) {
                return Err(FsError::CaseCollision {
                    first,
                    second: relative,
                });
            }
            let kind = entry.metadata.file_type();
            if kind.is_symlink() {
                return Err(FsError::Symlink(entry.path));
            } else if kind.is_dir() {
                pending.push((entry.path, format!("{relative}/")));
            } else if kind.is_file() {
                files.insert(relative, entry.path);
            } else {
                return Err(FsError::NotRegularFile(entry.path));
            }
        }
    }
    Ok(files)
}

pub(crate) struct Scan {
    /// The base install by path: what the overlays replaced, not what they wrote.
    pub base: BTreeMap<String, TreeEntry>,
    pub manifests: Vec<OverlayManifest>,
}

pub(crate) fn scan(root: &Path) -> Result<Scan> {
    require_root(root)?;
    let journal = vanilla::journal_path(root);
    if entry_metadata(&journal)?.is_some() {
        return Err(FsError::RecoveryRequired(journal));
    }
    let manifests = load_manifests(root)?;
    let mut files = disk_files(root)?;

    let mut base = BTreeMap::new();
    for record in manifests.iter().flat_map(|m| &m.files) {
        let wanted = record.path.to_lowercase();
        files.retain(|path, _| path.to_lowercase() != wanted);
        if let (true, Some(size), Some(blake3)) = (
            record.replaced,
            record.original_size,
            &record.original_blake3,
        ) {
            let entry = TreeEntry {
                path: record.path.clone(),
                size,
                blake3: blake3.clone(),
            };
            base.insert(record.path.clone(), entry);
        }
    }
    for (relative, path) in files {
        let (size, blake3) = hash_file(&path)?;
        let entry = TreeEntry {
            path: relative.clone(),
            size,
            blake3,
        };
        base.insert(relative, entry);
    }
    Ok(Scan { base, manifests })
}

pub(crate) fn hash_of_scan(scan: &Scan) -> Result<TreeHash> {
    tree_root(scan.base.values())
}

/// Hashes the base install under `root`, looking through any overlays.
pub fn hash_tree(root: &Path) -> Result<TreeManifest> {
    let files: Vec<TreeEntry> = scan(root)?.base.into_values().collect();
    Ok(TreeManifest {
        format: TreeManifest::FORMAT.to_owned(),
        root: tree_root(files.iter())?,
        files,
    })
}

/// Writes `.lapis-vanilla/tree.json`.
pub fn save_tree_manifest(root: &Path, manifest: &TreeManifest) -> Result<()> {
    vanilla::ensure_dir(root)?;
    let path = vanilla::tree_path(root);
    let json = serde_json::to_vec_pretty(manifest).map_err(|e| invalid(&path, e.to_string()))?;
    write_atomic(&path, &json)
}

/// The saved manifest, if there is one. One whose files don't hash to its root is an error.
pub fn load_tree_manifest(root: &Path) -> Result<Option<TreeManifest>> {
    let path = vanilla::tree_path(root);
    if entry_metadata(&path)?.is_none() {
        return Ok(None);
    }
    let bytes = std::fs::read(&path).map_err(at(&path))?;
    let manifest: TreeManifest =
        serde_json::from_slice(&bytes).map_err(|e| invalid(&path, e.to_string()))?;
    if manifest.format != TreeManifest::FORMAT {
        return Err(invalid(&path, format!("format {}", manifest.format)));
    }
    if tree_root(manifest.files.iter())? != manifest.root {
        return Err(invalid(&path, "files do not hash to the root".to_owned()));
    }
    Ok(Some(manifest))
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
