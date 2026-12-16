//! What kind of files a snapshot location holds: saves, snapshotted config, emulator saves.

use std::path::Path;

use lapis_domain::GameEntity;
pub use lapis_domain::SnapshotCategory;

use crate::{FileFilter, Resolution, ResolveContext, Result, SaveLocation, resolve_rules};

/// The rule of the per-game emulator save folder.
pub const EMULATOR_RULE: &str = "{EmulatorSaves}";

/// Every location a snapshot of the game covers: its save rules, its config rules with
/// `snapshot` set, then the emulator save folder at `emulator_dir`.
pub fn resolve_snapshot_locations(
    ctx: &ResolveContext,
    game: &GameEntity,
    emulator_dir: &Path,
) -> Result<Resolution> {
    let mut resolution = resolve_rules(ctx, &game.save_paths)?;
    let config: Vec<_> = game
        .config_paths
        .iter()
        .filter(|rule| rule.snapshot)
        .map(|rule| rule.snapshot_rule())
        .collect();
    if !config.is_empty() {
        let found = resolve_rules(ctx, &config)?;
        resolution
            .locations
            .extend(found.locations.into_iter().map(|location| SaveLocation {
                category: SnapshotCategory::Config,
                ..location
            }));
        resolution.skipped.extend(found.skipped);
    }
    resolution.locations.push(SaveLocation {
        rule: EMULATOR_RULE.to_owned(),
        path: emulator_dir.to_path_buf(),
        broad: false,
        ignore_case: false,
        filter: FileFilter::Tree,
        category: SnapshotCategory::Emulator,
    });
    Ok(resolution)
}

#[cfg(test)]
#[path = "category_tests.rs"]
pub(crate) mod tests;
