//! Reading a signed identity op as the newest version that verifies: a garbled, forged or
//! mislabelled newer op never hides a good older one, and a tombstone is never a result.

use lapis_domain::{OpKind, SignedEnvelope};
use lapis_store::{IdentityOpRow, Store, StoreError};

/// The newest op of `entity` whose envelope `verify` accepts, with what `verify` made of it.
pub(crate) fn newest_verifying<T>(
    store: &Store,
    kind: OpKind,
    entity: &str,
    verify: impl Fn(&SignedEnvelope) -> Option<T>,
) -> Result<Option<(T, IdentityOpRow)>, StoreError> {
    let versions = store.identity_op_versions(kind, entity)?;
    for row in versions.into_iter().rev() {
        let Some(value) = row.value.clone() else {
            continue;
        };
        let Ok(envelope) = serde_json::from_value::<SignedEnvelope>(value) else {
            continue;
        };
        if let Some(found) = verify(&envelope) {
            return Ok(Some((found, row)));
        }
    }
    Ok(None)
}
