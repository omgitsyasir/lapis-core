use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::CoreError;

const MAX_LENGTH: usize = 160;
const TREE_V1: &str = "lapis-tree-v1";

/// A game's cross-source identity, `{namespace}:{key}`: `steam:123`, `gog:456`, `local:some-slug`
/// or `lapis-tree-v1:{blake3 hex}`. It may change over a game's life; the record's `Uuid` never does.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CanonicalId {
    namespace: String,
    key: String,
}

impl CanonicalId {
    /// Parses `namespace:key`. The namespace (and a tree hash) is lowercased; other keys are kept as written.
    pub fn parse(value: &str) -> Result<Self, CoreError> {
        let invalid = || CoreError::InvalidCanonicalId(value.to_owned());

        if value.len() > MAX_LENGTH {
            return Err(invalid());
        }

        let (namespace, key) = value.split_once(':').ok_or_else(invalid)?;
        let namespace = namespace.to_ascii_lowercase();
        let namespace_ok = !namespace.is_empty()
            && namespace
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let key_ok = !key.is_empty() && !key.chars().any(|c| c.is_whitespace() || c.is_control());

        if !namespace_ok || !key_ok {
            return Err(invalid());
        }

        let key = match namespace.as_str() {
            "steam" | "gog" if !key.bytes().all(|b| b.is_ascii_digit()) => return Err(invalid()),
            TREE_V1 if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) => {
                return Err(invalid());
            }
            TREE_V1 => key.to_ascii_lowercase(),
            _ => key.to_owned(),
        };

        Ok(Self { namespace, key })
    }

    pub fn steam(app_id: u64) -> Self {
        Self {
            namespace: "steam".to_owned(),
            key: app_id.to_string(),
        }
    }

    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn is_store(&self) -> bool {
        matches!(self.namespace.as_str(), "steam" | "gog")
    }
}

impl fmt::Display for CanonicalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.namespace, self.key)
    }
}

impl FromStr for CanonicalId {
    type Err = CoreError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl TryFrom<String> for CanonicalId {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<CanonicalId> for String {
    fn from(id: CanonicalId) -> Self {
        id.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes() {
        let id = CanonicalId::parse("Steam:70").unwrap();
        assert_eq!(id, CanonicalId::steam(70));
        assert_eq!(id.to_string(), "steam:70");

        let hash = "AB".repeat(32);
        let tree = CanonicalId::parse(&format!("lapis-tree-v1:{hash}")).unwrap();
        assert_eq!(tree.key(), hash.to_ascii_lowercase());
        assert!(!tree.is_store());
    }

    #[test]
    fn rejects_malformed_ids() {
        for bad in [
            "",
            "steam",
            "steam:",
            ":1",
            "steam:abc",
            "local:has space",
            "UPPER_case:1",
            "lapis-tree-v1:abc",
        ] {
            assert!(CanonicalId::parse(bad).is_err(), "{bad} should be rejected");
        }
        assert!(CanonicalId::parse(&format!("local:{}", "a".repeat(200))).is_err());
    }

    #[test]
    fn serializes_as_a_string() {
        let id = CanonicalId::steam(70);
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"steam:70\"");
        assert_eq!(
            serde_json::from_str::<CanonicalId>("\"steam:70\"").unwrap(),
            id
        );
        assert!(serde_json::from_str::<CanonicalId>("\"nope\"").is_err());
    }
}
