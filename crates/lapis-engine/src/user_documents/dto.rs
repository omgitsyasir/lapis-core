//! What the document calls take and report (`docs/reference/dtos.md`, "Other types"). Since
//! 0.1.0-beta.11.

use lapis_domain::{AvatarFormat, PresencePayload, ProfilePayload, StatsPayload};
use serde::{Deserialize, Serialize};

/// The own profile as published: the signed payload, without the signature.
pub type ProfileDto = ProfilePayload;

/// What `set_profile` changes. The avatar, the store ids and the relay settings are kept.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInput {
    /// 1 to 64 bytes after trimming.
    pub display_name: String,
    /// At most 140 characters; absent clears it.
    #[serde(default)]
    pub status_text: Option<String>,
    /// `#rrggbb`; absent clears it.
    #[serde(default)]
    pub accent: Option<String>,
}

/// An avatar that was set: what was read from its header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarDto {
    /// BLAKE3 of the bytes, 64 lower-case hex digits.
    pub hash: String,
    pub format: AvatarFormat,
    pub size: u32,
    pub width: u32,
    pub height: u32,
}

/// What this user publishes about themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MyDocuments {
    /// Absent until `set_profile`.
    pub profile: Option<ProfileDto>,
    /// Absent until the first presence is published.
    pub presence: Option<PresencePayload>,
    /// The last published, else computed now.
    pub stats: StatsPayload,
    /// When the newest published presence or stats was made; absent when none was.
    pub published_at_ms: Option<i64>,
}
