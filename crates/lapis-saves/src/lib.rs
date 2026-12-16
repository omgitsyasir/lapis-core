//! Native saves and configs: where they are (Wine/Proton prefixes included), snapshots tied to
//! the save lineage, and per-client config swapping. Every call blocks.

pub mod achievements;
mod broad;
mod category;
mod coverage;
mod env;
mod error;
mod filter;
mod identity;
mod lifecycle;
mod ludusavi;
mod network;
mod pcgw;
mod prefix;
mod profile;
mod profile_journal;
mod resolve;
mod restore;
mod snapshot;

#[cfg(test)]
#[path = "rules_tests.rs"]
mod rules_tests;

pub use achievements::{
    AchievementFileParser, FileUnlock, LocateError, ParseError, achievement_parser,
    achievement_parsers, match_source_files,
};
pub use broad::is_shared_folder;
pub use category::{EMULATOR_RULE, SnapshotCategory, resolve_snapshot_locations};
pub use env::HostEnv;
pub use error::{Result, SavesError};
pub use filter::{FileFilter, Pattern};
pub use identity::StoreUsers;
pub use lifecycle::{LOCAL_PROVIDER, LaunchChange, PreLaunch, SaveSession};
pub use ludusavi::{ludusavi_os, ludusavi_rule};
pub use pcgw::{PcgwSkip, pcgw_rule, split_pcgw_cell};
pub use profile::{
    SkippedSession, apply_profile, recover_profiles, restore_profile, swapped_files,
};
pub use resolve::{
    Resolution, ResolveContext, SaveLocation, SkipReason, SkippedRule, resolve_rules,
};
pub use restore::RestoreReport;
pub use snapshot::{
    Captured, Snapshot, SnapshotFile, SnapshotStore, capture, list_files, newest_write,
};
