//! A launch action's identity for the accept/reject decision (`protocol/v1/lapis-sync.md`
//! §8): any change to what it runs gives it a new fingerprint.

use serde_json::Value;

use crate::{LaunchAction, canonical_json};

/// BLAKE3 (hex) of the canonical JSON of the action with `pending` cleared, so the flag never
/// changes a fingerprint.
pub fn action_fingerprint(action: &LaunchAction) -> String {
    let mut plain = action.clone();
    plain.pending = false;
    let value = serde_json::to_value(&plain).unwrap_or(Value::Null);
    blake3::hash(canonical_json(&value).as_bytes())
        .to_hex()
        .to_string()
}

#[cfg(test)]
#[path = "action_fingerprint_tests.rs"]
mod tests;
