//! A static, offline look at a game folder. Reads bytes, never runs anything.

mod exclude;
mod hints;
mod launchers;
mod pe_header;
mod pe_version;
mod rank;
mod scan;
mod sdk_table;
mod steam_offline;
mod steamworks;
mod walk;

#[cfg(test)]
mod test_pe;

#[cfg(test)]
#[path = "hints_tests.rs"]
mod hints_tests;
#[cfg(test)]
#[path = "pe_tests.rs"]
mod pe_tests;
#[cfg(test)]
#[path = "probe_tests.rs"]
mod probe_tests;
#[cfg(test)]
#[path = "rank_tests.rs"]
mod rank_tests;
#[cfg(test)]
#[path = "steamworks_tests.rs"]
mod steamworks_tests;

use std::path::{Path, PathBuf};

use lapis_domain::GameProbe;

pub use hints::{FolderHints, FormatMarker, MarkerKind, near_exe};

use crate::Result;
use crate::probe::pe_version::read_meta;
use crate::probe::rank::{RankInput, rank};

/// Bounds on one probe.
#[derive(Debug, Clone)]
pub struct ProbeLimits {
    /// Folder levels below the root that are entered.
    pub max_depth: usize,
    pub max_entries: usize,
    pub max_exes: usize,
    pub scan_bytes_per_file: u64,
    pub scan_bytes_total: u64,
}

impl Default for ProbeLimits {
    fn default() -> Self {
        Self {
            max_depth: 6,
            max_entries: 20_000,
            max_exes: 256,
            scan_bytes_per_file: 32 * 1024 * 1024,
            scan_bytes_total: 128 * 1024 * 1024,
        }
    }
}

/// Probes the folder `root`. `title` guides executable ranking. The result has
/// `will_use_emu: false`, no `probed_at` and no suggestions; the caller fills them.
pub fn probe_folder(root: &Path, title: &str, limits: &ProbeLimits) -> Result<GameProbe> {
    probe_folder_hints(root, title, limits).map(|(probe, _)| probe)
}

/// [`probe_folder`], plus the format markers and config files the same walk noticed.
pub fn probe_folder_hints(
    root: &Path,
    title: &str,
    limits: &ProbeLimits,
) -> Result<(GameProbe, FolderHints)> {
    let walked = walk::walk(root, limits)?;
    let inputs: Vec<RankInput> = walked
        .exes
        .iter()
        .filter_map(|exe| {
            // A file that can't be opened is skipped.
            let meta = read_meta(&exe.path).ok()?;
            Some(RankInput {
                path: exe.rel.clone(),
                size: exe.size,
                depth: exe.depth,
                data_dir: exe.data_dir,
                subsystem: meta.subsystem,
                product_name: meta.product_name.or(meta.file_description),
                file_version: meta.file_version,
            })
        })
        .collect();
    let exe_candidates = rank(inputs, title);
    let top: Option<PathBuf> = exe_candidates.first().map(|c| root.join(&c.path));
    let offline = steam_offline::analyze(root, top.as_deref());
    let mut budget = limits.scan_bytes_total;
    let steamworks = steamworks::analyze(&walked, top, limits, &mut budget);
    let top_exe = exe_candidates.first().map(|c| c.path.as_str());
    let folder = FolderHints {
        config_files: hints::near_config_files(&walked.configs, top_exe),
        markers: walked.markers.clone(),
    };
    let probe = GameProbe {
        anti_cheat: walked.anti_cheat.iter().map(|s| (*s).to_owned()).collect(),
        launchers: walked.launchers.iter().map(|s| (*s).to_owned()).collect(),
        exe_candidates,
        steamworks,
        detected_app_id: offline.detected_app_id,
        app_id_source: offline.app_id_source,
        build_id: offline.build_id,
        variant: offline.variant,
        detected_dlc_ids: offline.detected_dlc_ids,
        architecture: offline.architecture,
        engine: offline.engine,
        ..Default::default()
    };
    Ok((probe, folder))
}
