//! The protection guard's look at what is actually installed. It fails closed: anything that
//! can't be read is an error, never "nothing found".

use std::collections::BTreeSet;
use std::path::Path;

use lapis_domain::ProtectionInfo;

use crate::Result;
use crate::markers::{Kind, match_name, match_section};
use crate::paths::{read_dir, require_root};
use crate::pe::section_names;

/// Searches the whole install, the kept originals included. Links are not followed.
pub fn inspect_protection(root: &Path) -> Result<ProtectionInfo> {
    require_root(root)?;
    let mut drm = BTreeSet::new();
    let mut anti_cheat = BTreeSet::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in read_dir(&dir)? {
            let name = entry.name.to_string_lossy();
            let kind = entry.metadata.file_type();
            match match_name(&name, !kind.is_dir()) {
                Some((vendor, Kind::AntiCheat)) => anti_cheat.insert(vendor),
                Some((vendor, Kind::Drm)) => drm.insert(vendor),
                None => false,
            };
            if kind.is_dir() {
                pending.push(entry.path);
            } else if kind.is_file() && is_binary(&name) {
                for section in section_names(&entry.path)? {
                    drm.extend(match_section(&section));
                }
            }
        }
    }
    let owned = |set: BTreeSet<&str>| set.into_iter().map(str::to_owned).collect();
    Ok(ProtectionInfo {
        drm: owned(drm),
        anti_cheat: owned(anti_cheat),
        ..Default::default()
    })
}

fn is_binary(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".exe") || name.ends_with(".dll")
}

#[cfg(test)]
#[path = "inspect_tests.rs"]
mod tests;
