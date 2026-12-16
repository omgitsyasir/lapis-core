//! What an overlay pack's `prepare` runs and which game folders it may write into.

use std::collections::BTreeSet;
use std::path::{Path, absolute};

use crate::overlay::matches;
use crate::overlay_arch::Rules;
use crate::target::resolve_entry;
use crate::{ExtensionError, ExtensionManager, Result, SidecarTarget};

/// A pack's `prepare`, ready to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparePlan {
    /// The package's `entryPoints[0]`, checked like any sidecar's.
    pub target: SidecarTarget,
    /// The manifest's `prepareOptional`: a failure only warns.
    pub optional: bool,
    /// Relative, `/`-separated, sorted and unique: the folders of the game files its replace
    /// rules match; `""` is the game folder itself.
    pub target_dirs: Vec<String>,
}

impl ExtensionManager {
    /// What the pack of `extension_id` runs before a launch of the game in `game_root`;
    /// `None` when its overlay has no `prepare`. The pack must be enabled and sound.
    pub fn prepare_plan(
        &self,
        extension_id: &str,
        game_root: &Path,
    ) -> Result<Option<PreparePlan>> {
        let mut state = self.lock();
        let record = self.record(extension_id)?;
        if !record.enabled {
            return Err(ExtensionError::Disabled(record.id));
        }
        let package = self.require_sound(state.as_mut(), &record.id)?;
        let manifest = &package.manifest;
        let Some(overlay) = manifest.overlay.as_ref().filter(|o| o.prepare) else {
            return Ok(None);
        };
        let optional = overlay.prepare_optional;
        let Some(entry) = manifest.entry_points.first() else {
            return Err(ExtensionError::NotRunnable(record.id));
        };
        let program =
            resolve_entry(&package.folder, entry).map_err(|reason| ExtensionError::NotUsable {
                id: record.id.clone(),
                reason,
            })?;

        let rules = Rules::of(&package)?;
        let (replaced, _) = matches(game_root, &rules)?;
        let target_dirs: BTreeSet<String> = replaced
            .iter()
            .map(|(path, _)| match path.rsplit_once('/') {
                Some((dir, _)) => dir.to_owned(),
                None => String::new(),
            })
            .collect();
        Ok(Some(PreparePlan {
            target: SidecarTarget {
                extension_id: record.id,
                version: manifest.version.clone(),
                // A pack provides its overlay capability; nothing is looked up by it here.
                capability_key: manifest.provides.first().cloned().unwrap_or_default(),
                program,
                package_folder: absolute(&package.folder)?,
            },
            optional,
            target_dirs: target_dirs.into_iter().collect(),
        }))
    }
}
