//! Filling the account tokens of a save path.

use std::borrow::Cow;

use lapis_domain::{StoreIdentity, is_store_id};
use serde::{Deserialize, Serialize};

const USER_ID: &str = "{StoreUserId}";
const ACCOUNT_ID: &str = "{StoreAccountId}";

/// Who the player is on the stores a game's rules name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoreUsers {
    /// For rules without a `store`: the namespace of the game's canonical id.
    pub default_store: String,
    pub identities: Vec<StoreIdentity>,
}

impl StoreUsers {
    /// `text` with its tokens replaced by the player's ids on `store`; `None` if one of them
    /// isn't known or can't be part of a path.
    pub(crate) fn expand<'a>(&self, text: &'a str, store: Option<&str>) -> Option<Cow<'a, str>> {
        let store = store.unwrap_or(&self.default_store).to_lowercase();
        let identity = || {
            let of_store = |i: &&StoreIdentity| i.platform.to_lowercase() == store;
            self.identities.iter().find(of_store)
        };
        let mut out = Cow::Borrowed(text);
        for token in [USER_ID, ACCOUNT_ID] {
            if !out.contains(token) {
                continue;
            }
            let identity = identity()?;
            let id = if token == USER_ID {
                Some(identity.user_id.as_str())
            } else {
                identity.account_id.as_deref()
            };
            // Checked here too: settings are data.
            let id = id.filter(|id| is_store_id(id))?;
            out = Cow::Owned(out.replace(token, id));
        }
        Some(out)
    }
}
