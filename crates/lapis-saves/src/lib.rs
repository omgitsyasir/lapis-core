//! Native saves and configs: where they are (Wine/Proton prefixes included), snapshots tied to
//! the save lineage, and per-client config swapping. Every call blocks.

mod env;
mod error;
mod lifecycle;
mod prefix;
mod profile;
mod profile_journal;
mod resolve;
mod restore;
mod snapshot;

pub use env::HostEnv;
pub use error::{Result, SavesError};
pub use lifecycle::{LaunchChange, PreLaunch, SaveSession};
pub use profile::{SkippedSession, apply_profile, recover_profiles, restore_profile};
pub use resolve::{
    Resolution, ResolveContext, SaveLocation, SkipReason, SkippedRule, resolve_rules,
};
pub use restore::RestoreReport;
pub use snapshot::{Captured, Snapshot, SnapshotFile, SnapshotStore, capture};
