//! What applying received ops did (`protocol/v1/lapis-sync.md` §3), for the caller to act on:
//! events to raise, work to schedule, values to tell the user were refused.

use std::collections::BTreeSet;

use lapis_domain::UserId;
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
    /// A `userKey`, `deviceCertificate` or `deviceRevocation` op was applied.
    pub identity_changed: bool,
    /// A `joinRequest` or `joinGrant` op was applied.
    pub join_mailbox_changed: bool,
    /// Users whose friend record a received `friend` op changed.
    pub friends_changed: BTreeSet<UserId>,
    /// A `friendToken`, `invite` or `revokedTokens` op was applied.
    pub friend_signed_changed: bool,
    /// Game and lowercased extension id whose settings changed by a received op that won.
    pub game_settings_changed: BTreeSet<(Uuid, String)>,
    /// Lowercased ids of extensions whose stored config changed.
    pub extension_configs_changed: BTreeSet<String>,
    /// Hosts whose settings changed by a received op that won.
    pub host_settings_changed: BTreeSet<String>,
}

impl MergeReport {
    /// Adds what `more` found to this report.
    pub fn absorb(&mut self, more: MergeReport) {
        self.applied += more.applied;
        self.deferred += more.deferred;
        self.invalid.extend(more.invalid);
        self.dropped.extend(more.dropped);
        self.changed_games.extend(more.changed_games);
        self.removed_games.extend(more.removed_games);
        self.waiting_games.extend(more.waiting_games);
        self.kept_deletes.extend(more.kept_deletes);
        self.aliased.extend(more.aliased);
        self.conflicts_detected.extend(more.conflicts_detected);
        self.conflicts_cleared.extend(more.conflicts_cleared);
        self.fast_forwards.extend(more.fast_forwards);
        self.profiles_changed.extend(more.profiles_changed);
        self.media_changed.extend(more.media_changed);
        self.devices_changed |= more.devices_changed;
        self.identity_changed |= more.identity_changed;
        self.join_mailbox_changed |= more.join_mailbox_changed;
        self.friends_changed.extend(more.friends_changed);
        self.friend_signed_changed |= more.friend_signed_changed;
        self.game_settings_changed
            .extend(more.game_settings_changed);
        self.extension_configs_changed
            .extend(more.extension_configs_changed);
        self.host_settings_changed
            .extend(more.host_settings_changed);
    }
}

#[cfg(test)]
#[path = "merge_report_tests.rs"]
mod tests;
