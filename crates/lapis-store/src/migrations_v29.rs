//! Schema version 29: received rows of the datasets that are not synced are deleted (Since
//! 0.1.0-beta.12). 0.1.0-beta.11 stored ops of kinds it did not know from any instance,
//! unapplied, and read identity ops whatever their origin. None of them may become an
//! identity, friend, block or token record.

pub(crate) const V29: &str = "
DELETE FROM sync_ops WHERE from_remote = 1 AND kind IN (
    'userKey', 'deviceCertificate', 'deviceRevocation', 'profile', 'identitySettings',
    'keyRotation', 'friend', 'friendToken', 'invite', 'revokedTokens', 'joinRequest',
    'joinGrant'
);
";

#[cfg(test)]
#[path = "migrations_v29_tests.rs"]
mod tests;
