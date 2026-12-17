//! The error of the pure identity formats (`protocol/v1/lapis-identity.md`). Its text never
//! holds key bytes, a passphrase or a code.

/// Why a UserID, an envelope, a kit or a join record can't be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdentityFormatError {
    #[error("not valid Base32")]
    BadBase32,

    #[error("not valid base64url")]
    BadBase64,

    #[error("not a valid UserID")]
    BadUserId,

    #[error("invalid transport ids: {reason}")]
    BadTransportIds { reason: String },

    #[error("invalid envelope: {reason}")]
    BadEnvelope { reason: String },

    #[error("the document is {bytes} bytes, over the limit")]
    TooLarge { bytes: usize },

    #[error("not a valid recovery kit")]
    BadKit,

    #[error("invalid join record: {reason}")]
    BadJoinRecord { reason: String },
}
