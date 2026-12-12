//! `lapis-tree-v1`: the content hash of an install folder (`protocol/v1/lapis-tree-v1.md`).

use std::fmt;

use serde::{Deserialize, Serialize};

const PREFIX: &str = "tree:blake3:";

/// A tree root: 64 lowercase hex digits. Writes as `tree:blake3:{hex}`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TreeHash(String);

impl TreeHash {
    /// `None` unless `hex` is 64 lowercase hex digits.
    pub fn from_hex(hex: &str) -> Option<Self> {
        let valid = hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        valid.then(|| Self(hex.to_owned()))
    }

    pub fn hex(&self) -> &str {
        &self.0
    }

    /// The form used where the tree identifies a game.
    pub fn canonical_id(&self) -> String {
        format!("lapis-tree-v1:{}", self.0)
    }
}

impl fmt::Display for TreeHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{PREFIX}{}", self.0)
    }
}

impl TryFrom<String> for TreeHash {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.strip_prefix(PREFIX)
            .and_then(Self::from_hex)
            .ok_or_else(|| format!("not a tree hash: '{text}'"))
    }
}

impl From<TreeHash> for String {
    fn from(hash: TreeHash) -> Self {
        hash.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEntry {
    /// Relative to the root, `/`-separated.
    pub path: String,
    pub size: u64,
    pub blake3: String,
}

/// Every file of a tree and the root they hash to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeManifest {
    /// Always [`TreeManifest::FORMAT`].
    pub format: String,
    pub root: TreeHash,
    pub files: Vec<TreeEntry>,
}

impl TreeManifest {
    pub const FORMAT: &'static str = "lapis-tree-v1";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_have_two_string_forms() {
        let hex = "a".repeat(64);
        let hash = TreeHash::from_hex(&hex).unwrap();
        let json = serde_json::to_string(&hash).unwrap();

        assert_eq!(json, format!("\"tree:blake3:{hex}\""));
        assert_eq!(hash.canonical_id(), format!("lapis-tree-v1:{hex}"));
        assert_eq!(serde_json::from_str::<TreeHash>(&json).unwrap(), hash);
        assert!(TreeHash::from_hex(&"A".repeat(64)).is_none());
        assert!(serde_json::from_str::<TreeHash>(&format!("\"{hex}\"")).is_err());
    }
}
