//! The public profile (`protocol/v1/lapis-identity.md` §9.1).

use serde::{Deserialize, Serialize};

use crate::document_kind::{has_bad_char, is_hex};
use crate::{AVATAR_MAX_BYTES, DocMeta, DocumentFormatError, Hlc, RelaySettings};

/// The most store ids a profile carries.
pub const MAX_STORE_IDS: usize = 16;
/// The longest display name, in bytes.
pub const MAX_DISPLAY_NAME_BYTES: usize = 64;
/// The longest status text, in characters.
pub const MAX_STATUS_CHARS: usize = 140;
/// The longest status text, in bytes.
pub const MAX_STATUS_BYTES: usize = 560;
/// The longest store id, in bytes.
pub const MAX_STORE_ID_BYTES: usize = 128;

/// The image formats of an avatar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AvatarFormat {
    Png,
    Webp,
}

/// The avatar a profile names. The bytes travel as `avatarChunk` messages and sync as a blob,
/// never inside the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarRef {
    /// BLAKE3 of the bytes, 64 lower-case hex digits.
    pub hash: String,
    pub format: AvatarFormat,
    pub size: u32,
}

/// A user's id in one store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreIdRef {
    /// `^[a-z][a-z0-9.-]{0,31}$`.
    pub namespace: String,
    /// 1 to 128 bytes.
    pub id: String,
}

/// The payload of a `profile` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePayload {
    pub version: String,
    pub issued_at_ms: i64,
    pub display_name: String,
    #[serde(default)]
    pub status_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<AvatarRef>,
    /// `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default)]
    pub store_ids: Vec<StoreIdRef>,
    #[serde(default)]
    pub relay: RelaySettings,
}

fn namespace_ok(text: &str) -> bool {
    text.len() <= 32
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

/// Whether `text` is `#rrggbb`, in either case.
pub fn is_accent(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

impl ProfilePayload {
    /// A profile with only a name, at `version`.
    pub fn new(version: Hlc, issued_at_ms: i64, display_name: &str) -> Self {
        Self {
            version: version.to_string(),
            issued_at_ms,
            display_name: display_name.to_owned(),
            status_text: String::new(),
            avatar: None,
            accent: None,
            store_ids: Vec::new(),
            relay: RelaySettings::default(),
        }
    }

    pub fn meta(&self) -> DocMeta {
        DocMeta {
            version: self.version.clone(),
            issued_at_ms: self.issued_at_ms,
        }
    }

    /// Trims the name and lower-cases the accent, the forms that are stored and published.
    pub fn normalize(&mut self) {
        self.display_name = self.display_name.trim().to_owned();
        self.status_text = self.status_text.trim().to_owned();
        if let Some(accent) = &mut self.accent {
            accent.make_ascii_lowercase();
        }
    }

    /// Every member at fault, as JSON Pointers; refuses control and bidirectional characters
    /// rather than stripping them.
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        let name = self.display_name.trim();
        if name.is_empty() || name.len() > MAX_DISPLAY_NAME_BYTES || has_bad_char(name) {
            paths.push("/displayName".to_owned());
        }
        let status = &self.status_text;
        let long = status.chars().count() > MAX_STATUS_CHARS || status.len() > MAX_STATUS_BYTES;
        if long || has_bad_char(status) {
            paths.push("/statusText".to_owned());
        }
        if let Some(avatar) = &self.avatar {
            if !is_hex(&avatar.hash, 64) {
                paths.push("/avatar/hash".to_owned());
            }
            if avatar.size == 0 || avatar.size as usize > AVATAR_MAX_BYTES {
                paths.push("/avatar/size".to_owned());
            }
        }
        if self.accent.as_deref().is_some_and(|a| !is_accent(a)) {
            paths.push("/accent".to_owned());
        }
        if self.store_ids.len() > MAX_STORE_IDS {
            paths.push("/storeIds".to_owned());
        }
        for (i, store) in self.store_ids.iter().enumerate().take(MAX_STORE_IDS) {
            if !namespace_ok(&store.namespace) {
                paths.push(format!("/storeIds/{i}/namespace"));
            }
            if store.id.is_empty() || store.id.len() > MAX_STORE_ID_BYTES {
                paths.push(format!("/storeIds/{i}/id"));
            }
        }
        if self.version.parse::<Hlc>().is_err() {
            paths.push("/version".to_owned());
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }

    /// The JSON bytes that are signed.
    pub fn to_payload(&self) -> Result<Vec<u8>, DocumentFormatError> {
        serde_json::to_vec(self).map_err(|_| DocumentFormatError::whole())
    }

    /// Reads a signed payload and checks it; unknown members are dropped.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, DocumentFormatError> {
        let payload: Self =
            serde_json::from_slice(bytes).map_err(|_| DocumentFormatError::whole())?;
        payload.check()?;
        Ok(payload)
    }
}

#[cfg(test)]
#[path = "document_profile_tests.rs"]
mod tests;
