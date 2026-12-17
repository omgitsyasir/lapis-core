//! Schema version 27: which `userKey` ops are not vetted (Since 0.1.0-beta.12,
//! `protocol/v1/lapis-identity.md` §5, `lapis-sync.md` §6.8). Nothing signs a `userKey`
//! record, and 0.1.0-beta.11 took one from an instance that carried no private datasets.
//!
//! Whether an instance encrypts was never stored, so every instance that was not opted in is
//! suspect here, deleted and end-to-end ones included. Their pull cursors are forgotten: a
//! pull from an instance that does carry `identity` brings the record again and vets it.

pub(crate) const V27: &str = "
ALTER TABLE sync_ops ADD COLUMN unvetted INTEGER NOT NULL DEFAULT 0;
UPDATE sync_ops SET unvetted = 1
WHERE kind = 'userKey' AND from_remote = 1 AND remote_id IS NOT NULL
  AND remote_id NOT IN (SELECT remote_id FROM sync_remotes WHERE sync_private = 1);
UPDATE sync_remote_state SET cursor = NULL
WHERE remote_id IN (SELECT remote_id FROM sync_ops WHERE unvetted = 1);
";

#[cfg(test)]
#[path = "migrations_v27_tests.rs"]
mod tests;
