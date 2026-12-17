//! Which `userKey` records count (`protocol/v1/lapis-identity.md` §5). Nothing signs such a
//! record. One that came through an instance not carrying `identity` is stored unvetted, and
//! counts only while this device's keychain holds its key and the log has no vetted record of
//! that UserID. Since 0.1.0-beta.12.

use lapis_domain::{OpKind, UserId, UserKeyRecord};
use lapis_extensions::SecretStore;
use lapis_store::{Store, StoreError};

use super::codes::IdentityError;
use super::keys::{UserKey, load_user_key};

/// A well formed record with its public key.
pub(crate) type KeyRecord = (UserKeyRecord, [u8; 32]);

/// Every `userKey` record of the log that is well formed.
#[derive(Debug, Default)]
pub(crate) struct KeyRecords {
    /// All of them. A signed statement names its key by UserID, so any of them serves to check
    /// one, whether or not it counts.
    pub all: Vec<KeyRecord>,
    /// For each of `all`, whether it is unvetted.
    unvetted: Vec<bool>,
    /// How many ops were not well formed.
    pub skipped: usize,
}

impl KeyRecords {
    /// Reads every `userKey` op, whatever its age. Ops that are not well formed are skipped,
    /// so a newer bad one never hides a good one.
    pub(crate) fn read(store: &Store) -> Result<Self, StoreError> {
        let mut found = Self::default();
        for row in store.identity_all_versions(OpKind::UserKey)? {
            let Some(value) = row.value else { continue };
            let record = serde_json::from_value::<UserKeyRecord>(value).ok();
            let checked = record.and_then(|r| Some((r.checked_public_key().ok()?, r)));
            match checked {
                Some((key, record)) if record.user_id.as_str() == row.entity => {
                    found.all.push((record, key));
                    found.unvetted.push(row.unvetted);
                }
                _ => found.skipped += 1,
            }
        }
        Ok(found)
    }

    /// The records that say who the user is, on a device whose keychain holds `held`.
    pub(crate) fn counted(&self, held: Option<&UserKey>) -> Vec<&KeyRecord> {
        let vetted = || {
            let both = self.all.iter().zip(&self.unvetted);
            both.filter(|(_, unvetted)| !**unvetted)
                .map(|(found, _)| found)
        };
        let held = held.map(UserKey::public);
        self.all
            .iter()
            .zip(&self.unvetted)
            .filter(|((record, key), unvetted)| {
                !**unvetted
                    || held == Some(*key) && !vetted().any(|(v, _)| v.user_id == record.user_id)
            })
            .map(|(found, _)| found)
            .collect()
    }
}

/// Whether the log names the key of `user` by a record that counts. The keychain is read only
/// when every record of `user` is unvetted.
pub(crate) fn names_user(
    store: &Store,
    secrets: &dyn SecretStore,
    user: &UserId,
) -> Result<bool, IdentityError> {
    let versions = store.identity_op_versions(OpKind::UserKey, user.as_str())?;
    if versions.iter().any(|version| !version.unvetted) {
        return Ok(true);
    }
    if versions.is_empty() {
        return Ok(false);
    }
    Ok(load_user_key(secrets)?.is_some_and(|key| key.user_id() == *user))
}
