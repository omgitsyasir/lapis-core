//! A pack's rules, with their sources found among its files, and picking the replace rule
//! that fits a game file's machine.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lapis_domain::{ExtensionKind, MachineArch, Permission};

use crate::load::Package;
use crate::{ExtensionError, Result};

#[derive(Debug, Clone)]
pub(crate) struct Source {
    pub path: PathBuf,
    /// What the manifest says it holds.
    pub blake3: String,
}

/// The pack's rules, with their sources found among its files.
pub(crate) struct Rules {
    /// By lowercased target name: every rule for it, with the arch it is for.
    pub replace: HashMap<String, Vec<(Option<MachineArch>, Source)>>,
    /// Added at the path, whatever the game holds.
    pub at_root: Vec<(String, Source)>,
    /// By lowercased neighbour name.
    pub beside: HashMap<String, Vec<(String, Source)>>,
}

impl Rules {
    pub(crate) fn of(package: &Package) -> Result<Self> {
        let manifest = &package.manifest;
        let mut rules = Self {
            replace: HashMap::new(),
            at_root: Vec::new(),
            beside: HashMap::new(),
        };
        let allowed = manifest.kind == ExtensionKind::Overlay
            && manifest.permissions.contains(&Permission::GameFiles);
        let source = |named: &str| {
            let file = manifest.files.iter().find(|f| f.path == named)?;
            Some(Source {
                path: package.folder.join(&file.path),
                blake3: file.blake3.to_ascii_lowercase(),
            })
        };
        for overlay in manifest.overlay.iter().filter(|_| allowed) {
            for rule in &overlay.replace {
                if let Some(source) = source(&rule.source) {
                    let target = rules.replace.entry(rule.target.to_lowercase());
                    target.or_default().push((rule.arch, source));
                }
            }
            for rule in &overlay.add {
                let Some(source) = source(&rule.source) else {
                    continue;
                };
                let added = (rule.path.clone(), source);
                match &rule.beside {
                    Some(name) => {
                        let found = rules.beside.entry(name.to_lowercase()).or_default();
                        found.push(added);
                    }
                    None => rules.at_root.push(added),
                }
            }
        }
        if rules.replace.is_empty() && rules.at_root.is_empty() && rules.beside.is_empty() {
            return Err(ExtensionError::NotAnOverlay(manifest.id.clone()));
        }
        Ok(rules)
    }
}

/// The source that replaces the game file at `file` (`path` relative). Rules without `arch`
/// apply to every file; otherwise the file's machine picks one, and a file whose machine
/// can't be read or has no rule is an error, never skipped.
pub(crate) fn pick(
    file: &Path,
    path: &str,
    choices: &[(Option<MachineArch>, Source)],
) -> Result<Source> {
    if let Some((None, source)) = choices.first() {
        return Ok(source.clone());
    }
    let found = lapis_fs::read_machine(file)?;
    let chosen = choices
        .iter()
        .find(|(arch, _)| found.is_some() && *arch == found);
    match chosen {
        Some((_, source)) => Ok(source.clone()),
        None => Err(ExtensionError::ArchMismatch {
            path: path.to_owned(),
            found,
        }),
    }
}

#[cfg(test)]
#[path = "overlay_arch_tests.rs"]
mod tests;
