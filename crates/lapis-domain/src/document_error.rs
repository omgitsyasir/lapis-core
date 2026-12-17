//! The error of the pure document formats (`protocol/v1/lapis-identity.md` §9 to §14). Its
//! text never holds document content, only sizes and JSON Pointers.

use crate::IdentityFormatError;

/// Why an avatar is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AvatarProblem {
    #[error("not a PNG or WebP file")]
    BadMagic,

    #[error("the avatar is over 256 KiB")]
    TooLarge,

    #[error("the avatar is empty or over 512 by 512 pixels")]
    Dimensions,

    #[error("the avatar file is cut short or its sizes disagree")]
    Truncated,

    #[error("an animated or unknown WebP encoding")]
    Unsupported,

    #[error("the bytes do not match the hash")]
    HashMismatch,
}

impl AvatarProblem {
    /// The stable `data.reason` of `avatar.invalid`.
    pub fn reason(self) -> &'static str {
        match self {
            Self::BadMagic => "badMagic",
            Self::TooLarge => "tooLarge",
            Self::Dimensions => "dimensions",
            Self::Truncated => "truncated",
            Self::Unsupported => "unsupported",
            Self::HashMismatch => "hashMismatch",
        }
    }
}

/// Why a document, a wire message or an avatar can't be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DocumentFormatError {
    /// `paths` are RFC 6901 JSON Pointers to every member at fault; `""` is the whole document.
    #[error("the document is invalid at {}", .paths.join(", "))]
    Invalid { paths: Vec<String> },

    #[error("the message is {bytes} bytes, over the limit")]
    TooLarge { bytes: usize },

    #[error("invalid avatar: {0}")]
    Avatar(AvatarProblem),
}

impl DocumentFormatError {
    /// An error naming one path.
    pub fn at(path: &str) -> Self {
        Self::Invalid {
            paths: vec![path.to_owned()],
        }
    }

    /// An error for a document that does not parse at all.
    pub fn whole() -> Self {
        Self::at("")
    }
}

impl From<IdentityFormatError> for DocumentFormatError {
    fn from(error: IdentityFormatError) -> Self {
        match error {
            IdentityFormatError::TooLarge { bytes } => Self::TooLarge { bytes },
            _ => Self::whole(),
        }
    }
}

impl From<AvatarProblem> for DocumentFormatError {
    fn from(problem: AvatarProblem) -> Self {
        Self::Avatar(problem)
    }
}
