//! Offline check of an install against a saved [`TreeManifest`]. Never writes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use lapis_domain::{TreeHash, TreeManifest};

use crate::paths::{entry_metadata, reject_links};
use crate::tree::{hash_of_scan, scan};
use crate::vanilla::backups;
use crate::{Result, hash_file};

/// Every list holds relative paths, sorted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyReport {
    pub expected: TreeHash,
    pub actual: TreeHash,
    pub missing: Vec<String>,
    pub modified: Vec<String>,
    pub added: Vec<String>,
    /// Changed or missing, but declared as saves or config.
    pub mutable_changed: Vec<String>,
    /// Overlay files that no longer match what the overlay wrote.
    pub overlay_drift: Vec<String>,
}

impl VerifyReport {
    /// Whether the base install is complete and unchanged.
    pub fn is_ok(&self) -> bool {
        self.missing.is_empty() && self.modified.is_empty()
    }
}

/// `mutable` holds relative files or folders that the game is expected to change.
pub fn verify_tree_hash(
    root: &Path,
    expected: &TreeManifest,
    mutable: &[String],
) -> Result<VerifyReport> {
    let scan = scan(root)?;
    let actual = hash_of_scan(&scan)?;
    let mutable: Vec<String> = mutable
        .iter()
        .map(|m| m.replace('\\', "/").trim_matches('/').to_lowercase())
        .filter(|m| !m.is_empty())
        .collect();
    let is_mutable = |path: &str| {
        let path = path.to_lowercase();
        mutable.iter().any(|m| {
            path.strip_prefix(m.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    };

    let wanted: BTreeMap<&str, _> = expected
        .files
        .iter()
        .map(|e| (e.path.as_str(), e))
        .collect();
    let mut missing = BTreeSet::new();
    let mut modified = BTreeSet::new();
    let mut mutable_changed = BTreeSet::new();
    for (&path, &entry) in &wanted {
        let list = match scan.base.get(path) {
            Some(found) if found == entry => continue,
            Some(_) => &mut modified,
            None => &mut missing,
        };
        if is_mutable(path) {
            mutable_changed.insert(path.to_owned());
        } else {
            list.insert(path.to_owned());
        }
    }
    let added = scan
        .base
        .keys()
        .filter(|path| !wanted.contains_key(path.as_str()))
        .cloned()
        .collect();

    let mut drift = BTreeSet::new();
    for record in scan.manifests.iter().flat_map(|m| &m.files) {
        if !matches(root, &record.path, &record.blake3)? {
            drift.insert(record.path.clone());
        }
        // The hash trusts the manifest for replaced files, so the kept original must exist.
        if let Some(original) = record
            .original_blake3
            .as_deref()
            .filter(|_| record.replaced)
            && !matches(&backups(root), &record.path, original)?
        {
            modified.insert(record.path.clone());
        }
    }

    Ok(VerifyReport {
        expected: expected.root.clone(),
        actual,
        missing: missing.into_iter().collect(),
        modified: modified.into_iter().collect(),
        added,
        mutable_changed: mutable_changed.into_iter().collect(),
        overlay_drift: drift.into_iter().collect(),
    })
}

/// Whether the file at `base/relative` exists, unlinked, with this hash.
fn matches(base: &Path, relative: &str, blake3: &str) -> Result<bool> {
    reject_links(base, relative)?;
    let path = base.join(relative);
    if !entry_metadata(&path)?.is_some_and(|m| m.is_file()) {
        return Ok(false);
    }
    Ok(hash_file(&path)?.1 == blake3)
}

#[cfg(test)]
#[path = "verify_tests.rs"]
mod tests;
