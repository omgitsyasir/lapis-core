//! What applying received ops did (`protocol/v1/lapis-sync.md` §3), for the caller to act on:
//! events to raise, work to schedule, values to tell the user were refused.

use std::collections::BTreeSet;

use uuid::Uuid;

/// An op that can never be applied here, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidOp {
    pub op_id: String,
    pub reason: String,
}

/// A received field value that was refused (§8); the local value stays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedValue {
    pub game_id: Uuid,
    pub field: String,
    pub reason: String,
}

/// A save history that moved on another device and can be followed here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastForward {
    pub game_id: Uuid,
    pub node: String,
    pub own_head: Option<String>,
}

/// The outcome of one apply pass. Counts and lists cover this pass only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeReport {
    /// Ops marked applied.
    pub applied: u32,
    /// Ops left unapplied for now: a newer schema, an unknown kind, or a record, ancestry or
    /// finished game they wait for.
    pub deferred: u32,
    /// Ops that can never apply: a field their kind doesn't allow, a malformed value, a writer
    /// who may not write it.
    pub invalid: Vec<InvalidOp>,
    /// Received field values refused by validation.
    pub dropped: Vec<DroppedValue>,
    /// Games whose stored rows changed.
    pub changed_games: BTreeSet<Uuid>,
    /// Games removed by a received delete.
    pub removed_games: BTreeSet<Uuid>,
    /// Records that lack a valid `canonicalId` or `title` and wait for the op that brings it.
    pub waiting_games: BTreeSet<Uuid>,
    /// Received deletes of a game with files here, answered by a new create.
    pub kept_deletes: Vec<Uuid>,
    /// Alias, and the record it now follows (`None`: no longer aliased).
    pub aliased: Vec<(Uuid, Option<Uuid>)>,
    /// Ids of save conflicts found.
    pub conflicts_detected: Vec<String>,
    /// Ids of save conflicts that no longer exist.
    pub conflicts_cleared: Vec<String>,
    /// Save histories another device moved on.
    pub fast_forwards: Vec<FastForward>,
    /// Games whose config profiles changed; their files may need materialising.
    pub profiles_changed: BTreeSet<Uuid>,
    /// Games whose media overrides changed; their files may need materialising.
    pub media_changed: BTreeSet<Uuid>,
    /// A `device` op was applied.
    pub devices_changed: bool,
}
