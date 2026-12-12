//! Who the player is on a store, for save paths that name the account.

use serde::{Deserialize, Serialize};

const MAX_ID: usize = 128;

/// What every setting holding a [`StoreIdentity`] starts with.
pub const STORE_IDENTITY_PREFIX: &str = "launch.storeIdentity.";

/// The setting holding the [`StoreIdentity`] on `platform`. One each, so two writers can't
/// lose each other's.
pub fn store_identity_key(platform: &str) -> String {
    format!("{STORE_IDENTITY_PREFIX}{}", platform.to_lowercase())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoreIdentity {
    /// A canonical id namespace, like `steam`.
    pub platform: String,
    /// Fills `{StoreUserId}`.
    pub user_id: String,
    /// Fills `{StoreAccountId}`, where the store has a second id.
    pub account_id: Option<String>,
    /// For people only; never part of a path.
    pub display_name: Option<String>,
}

/// Whether `id` can stand inside a path without changing where the path leads.
pub fn is_store_id(id: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"-_.@".contains(&b);
    (1..=MAX_ID).contains(&id.len())
        && id.bytes().all(allowed)
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !id.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_are_store_ids() {
        for good in ["76561198000000000", "a.b-c_d@e", &"a".repeat(128)] {
            assert!(is_store_id(good), "{good}");
        }
        let long = "a".repeat(129);
        for bad in [
            "", "..", ".", ".a", "a.", "a..b", "a/b", "a\\b", "C:", "~", "%X%", "{x}", "é", &long,
        ] {
            assert!(!is_store_id(bad), "{bad}");
        }
    }
}
