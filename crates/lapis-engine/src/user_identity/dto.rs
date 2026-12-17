//! What the identity calls report (`docs/reference/dtos.md`).

use chrono::{DateTime, Utc};
use lapis_domain::UserId;
use serde::{Deserialize, Serialize};

/// Whether this device has a user identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum IdentityState {
    /// No identity here.
    None,
    Ready {
        user_id: UserId,
        /// The first four characters of the UserID, upper case.
        fingerprint: String,
        created_at: DateTime<Utc>,
        device_id: String,
    },
}

impl IdentityState {
    pub(crate) fn kind(&self) -> IdentityStateKind {
        match self {
            Self::None => IdentityStateKind::None,
            Self::Ready { .. } => IdentityStateKind::Ready,
        }
    }
}

/// The state without its detail, as `identityChanged` carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IdentityStateKind {
    None,
    Ready,
}
