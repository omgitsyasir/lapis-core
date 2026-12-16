//! Achievement files that games (or layers applied to them) write: one parser per file layout,
//! and the files a source pattern names. Nothing here touches the records.

mod gse;
mod ini;
mod ini_formats;
mod locate;
mod registry;

use chrono::{DateTime, Utc};

pub use locate::{LocateError, MAX_MATCHED_FILES, MAX_READ_ENTRIES, match_source_files};
pub use registry::{achievement_parser, achievement_parsers};

/// Larger files are refused before parsing.
pub const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;
/// More entries in one file is a shape error.
pub const MAX_SOURCE_ENTRIES: usize = 10_000;
/// Longer api names are skipped.
pub const MAX_API_NAME_BYTES: usize = 256;

/// One file layout. Implementations are pure: they get the bytes, never a path.
pub trait AchievementFileParser: Send + Sync {
    /// The id rules name in `format`.
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    /// Where the layout usually lives, as source patterns.
    fn default_paths(&self) -> &'static [&'static str];
    /// Every achievement the file names, locked ones included.
    fn parse(&self, bytes: &[u8]) -> Result<Vec<FileUnlock>, ParseError>;
}

/// One achievement as a file states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileUnlock {
    pub api_name: String,
    pub unlocked: bool,
    /// As written; a time in the future is the caller's to clamp.
    pub unlocked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("the file is not UTF-8 text")]
    NotUtf8,
    #[error("not JSON: {0}")]
    Json(String),
    #[error("line {line}: {reason}")]
    Ini { line: usize, reason: &'static str },
    #[error("unexpected layout: {0}")]
    Shape(&'static str),
    #[error("the file is larger than {MAX_SOURCE_BYTES} bytes")]
    TooLarge,
}

pub(crate) fn check_size(bytes: &[u8]) -> Result<(), ParseError> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(ParseError::TooLarge);
    }
    Ok(())
}

/// Whether the name can stand for an achievement.
pub(crate) fn usable_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_API_NAME_BYTES
}

/// Unix seconds; zero and negative mean "no time".
pub(crate) fn unix_time(seconds: i64) -> Option<DateTime<Utc>> {
    (seconds > 0)
        .then(|| DateTime::from_timestamp(seconds, 0))
        .flatten()
}

pub(crate) fn too_many(count: usize) -> Result<(), ParseError> {
    if count > MAX_SOURCE_ENTRIES {
        return Err(ParseError::Shape("more than 10000 entries"));
    }
    Ok(())
}
