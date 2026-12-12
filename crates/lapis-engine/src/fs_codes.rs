//! The codes of what the filesystem rules refuse, which to a host is about overlays.

use lapis_fs::FsError;

pub(crate) fn fs_code(error: &FsError) -> &'static str {
    match error {
        FsError::ProtectedTitle { .. } => "overlay.protectedTitle",
        FsError::NeedsConfirmation => "overlay.needsConfirmation",
        FsError::PathOwned { .. } | FsError::DuplicatePath(_) => "overlay.pathConflict",
        FsError::Symlink(_)
        | FsError::TargetBlocked(_)
        | FsError::OrphanBackup(_)
        | FsError::BackupInvalid(_)
        | FsError::InvalidPath { .. } => "overlay.blocked",
        FsError::StripIncomplete { .. } => "overlay.stripIncomplete",
        _ => "internal",
    }
}
