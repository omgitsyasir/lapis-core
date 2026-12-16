//! Filesystem rules for installs: the `lapis-tree-v1` hash and offline verify, the protection
//! guard, `.lapis-vanilla/` overlay layering and POSIX executable bits. Every call blocks.

mod atomic;
mod blob;
mod blob_sweep;
mod error;
mod exec_bits;
mod hash;
mod inspect;
mod journal;
mod machine;
mod markers;
mod overlay;
mod paths;
mod pe;
mod probe;
mod sha256;
mod strip;
mod tree;
mod vanilla;
mod verify;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

/// Where tests can make an overlay change fail, or "crash" and leave its journal behind.
/// Does nothing outside tests.
mod fault_point {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Point {
        BackedUp,
        Swapped(usize),
        Committed,
        /// Between dropping the retired backups and the journal.
        Cleanup,
        Stripped(usize),
    }

    #[cfg(test)]
    thread_local! {
        static PLANNED: std::cell::Cell<Option<(Point, bool)>> =
            const { std::cell::Cell::new(None) };
    }

    #[cfg(test)]
    pub(crate) fn plan(point: Point, crash: bool) {
        PLANNED.set(Some((point, crash)));
    }

    #[cfg(test)]
    pub(crate) fn reached(point: Point) -> crate::Result<()> {
        match PLANNED.get() {
            Some((planned, crash)) if planned == point => {
                PLANNED.set(None);
                Err(crate::FsError::Injected { crash })
            }
            _ => Ok(()),
        }
    }

    #[cfg(not(test))]
    pub(crate) fn reached(_point: Point) -> crate::Result<()> {
        Ok(())
    }
}

pub use atomic::{copy_atomic, remove_file_if_exists, write_atomic};
pub use blob::{BlobStore, is_blob_hex};
pub use blob_sweep::{BLOB_GC_MIN_AGE, SweepReport};
pub use error::{FsError, Result};
pub use exec_bits::{qualifies, restore as restore_exec_bits};
pub use hash::{hash_bytes, hash_file};
pub use inspect::inspect_protection;
pub use machine::read_machine;
pub use overlay::{OverlayFile, OverlayRequest, OverlaySource, apply_overlay};
pub use paths::{safe_overlay_path, safe_relative_path};
pub use probe::{
    FolderHints, FormatMarker, MarkerKind, ProbeLimits, near_exe, probe_folder, probe_folder_hints,
};
pub use sha256::sha256_file;
pub use strip::{
    enforce_overlay_guard, overlay_tree_hash, recover_overlay, strip_all, strip_overlay,
};
pub use tree::{hash_tree, load_tree_manifest, save_tree_manifest};
pub use verify::{VerifyReport, verify_tree_hash};
