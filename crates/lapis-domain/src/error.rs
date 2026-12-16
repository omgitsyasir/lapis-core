use crate::{GameState, TransferState};

/// Why a domain rule was broken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    #[error("not a canonical game id: '{0}'")]
    InvalidCanonicalId(String),

    #[error("a game that is {from:?} can't become {to:?}")]
    InvalidStateTransition { from: GameState, to: GameState },

    #[error("a transfer that is {from:?} can't become {to:?}")]
    InvalidTransferTransition {
        from: TransferState,
        to: TransferState,
    },

    #[error("invalid extension manifest: {0}")]
    InvalidManifest(String),

    /// A kind only schema version 1 had; nothing runs it.
    #[error("unsupported kind '{0}'")]
    UnsupportedKind(String),

    /// Not a BCP 47 language tag of the accepted shape.
    #[error("not a language tag: '{0}'")]
    InvalidLanguageTag(String),
}
