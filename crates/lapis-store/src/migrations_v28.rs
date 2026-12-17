//! Schema version 28: whether a sync instance's pull cursor or push position may have moved
//! while it carried no private datasets (Since 0.1.0-beta.12, `protocol/v1/lapis-sync.md`
//! §6.8). When it carries them, both start over once.
//!
//! What an instance carried before was never stored, so every instance that was not opted in
//! is marked. One that carries the private datasets exchanges everything once more; one that
//! does not is unaffected.

pub(crate) const V28: &str = "
ALTER TABLE sync_remote_state ADD COLUMN private_skipped INTEGER NOT NULL DEFAULT 0;
INSERT OR IGNORE INTO sync_remote_state (remote_id)
SELECT remote_id FROM sync_remotes WHERE sync_private = 0;
UPDATE sync_remote_state SET private_skipped = 1
WHERE remote_id IN (SELECT remote_id FROM sync_remotes WHERE sync_private = 0);
";

#[cfg(test)]
#[path = "migrations_v28_tests.rs"]
mod tests;
