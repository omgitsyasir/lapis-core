//! Why the endpoint could not be had.

use std::io;
use std::path::PathBuf;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("an endpoint name is 1 to 64 hex digits")]
    InvalidName,

    #[error("the endpoint is in use")]
    InUse,

    /// The socket's folder is not a private folder of this user.
    #[error("not a private folder: {}", .0.display())]
    UnsafeDirectory(PathBuf),

    #[error("could not open the endpoint: {0}")]
    Io(#[from] io::Error),
}
