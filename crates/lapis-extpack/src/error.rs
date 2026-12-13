//! Everything the tool can fail at. Messages never hold key material.

use std::io;
use std::path::Path;

use lapis_extensions::ExtensionError;

pub type Result<T, E = PackError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    /// The command line is wrong; exits with 2.
    #[error("{0}")]
    Usage(String),

    #[error("{0}")]
    Key(String),

    #[error("{0}")]
    Tree(String),

    #[error("{0}")]
    Manifest(String),

    #[error("{0}")]
    Verify(String),

    #[error("{path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },

    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error(transparent)]
    Extension(#[from] ExtensionError),
}

impl PackError {
    pub fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    /// Wraps an I/O error with the path it happened at.
    pub fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = path.display().to_string();
        move |source| Self::Io { path, source }
    }

    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            _ => 1,
        }
    }
}
