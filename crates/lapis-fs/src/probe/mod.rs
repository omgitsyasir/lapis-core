//! A static, offline look at a game folder. Reads bytes, never runs anything.

mod exclude;
mod launchers;
mod pe_header;
mod pe_version;
mod rank;
mod scan;
mod sdk_table;
mod steamworks;
mod walk;

#[cfg(test)]
mod test_pe;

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
/// `will_use_emu: false` and no `probed_at`; the caller fills both.
pub fn probe_folder(root: &Path, title: &str, limits: &ProbeLimits) -> Result<GameProbe> {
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
    let mut budget = limits.scan_bytes_total;
    let steamworks = steamworks::analyze(&walked, top, limits, &mut budget);
    Ok(GameProbe {
        exe_candidates,
        steamworks,
        anti_cheat: walked.anti_cheat.iter().map(|s| (*s).to_owned()).collect(),
        launchers: walked.launchers.iter().map(|s| (*s).to_owned()).collect(),
        will_use_emu: false,
        probed_at: None,
    })
}
