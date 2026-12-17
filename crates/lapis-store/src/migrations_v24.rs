//! Schema version 24: whether an instance may carry the private datasets (Since 0.1.0-beta.11,
//! `protocol/v1/lapis-sync.md` §6.8). Existing instances stay off. Each instance's push position also gets a generation, which a restart
//! of the push increments, so a pass that began before the restart can't move the position. There is no identity table:
//! identity ops live in the op log and no secret is ever in `records.db`.

pub(crate) const V24: &str = "
ALTER TABLE sync_remotes ADD COLUMN sync_private INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_remote_state ADD COLUMN push_generation INTEGER NOT NULL DEFAULT 0;
";

#[cfg(test)]
#[path = "migrations_v24_tests.rs"]
mod tests;
