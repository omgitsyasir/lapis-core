//! The UserID: Base32 of the SHA-256 of the user's public key (`protocol/v1/lapis-identity.md` §3).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

use crate::{Base32Case, IdentityFormatError, base32_encode};

/// The length of a UserID in characters.
pub const USER_ID_CHARS: usize = 52;

/// A UserID: 52 lower-case Base32 characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserId(String);

impl UserId {
    /// The UserID of an Ed25519 public key.
    pub fn from_public_key(public_key: &[u8; 32]) -> Self {
        let digest = Sha256::digest(public_key);
        Self(base32_encode(&digest, Base32Case::Lower))
    }

    /// Exactly 52 characters of `[a-z2-7]`.
    pub fn parse(text: &str) -> Result<Self, IdentityFormatError> {
        let valid = text.len() == USER_ID_CHARS
            && text
                .bytes()
                .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b));
        if valid {
            Ok(Self(text.to_owned()))
        } else {
            Err(IdentityFormatError::BadUserId)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first 4 characters in upper case, for people to compare.
    pub fn fingerprint(&self) -> String {
        self.0[..4].to_ascii_uppercase()
    }
}

impl fmt::Display for UserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for UserId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for UserId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[path = "identity_user_id_tests.rs"]
mod tests;
