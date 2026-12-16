# Error codes: Saves, uninstall and overlays

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

## `saves.`

### saves.blocked

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Symlink or junction in the way; a folder is where a file belongs.
- **Returned by:** TODO
- **Notes:** From `SavesError::SymlinkInPath`, `SavesError::TargetIsDirectory`. Source: `lapis-engine/src/error.rs`.

### saves.changed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The file changed while it was being saved.
- **Returned by:** TODO
- **Notes:** From `SavesError::SaveChanged`. Source: `lapis-engine/src/error.rs`.

### saves.configInUse

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A config profile is already applied to this game; … is swapped by game ….
- **Returned by:** TODO
- **Notes:** From `SavesError::SessionActive`, `SavesError::LiveFileInUse`. Source: `lapis-engine/src/error.rs`.

### saves.invalidIdentity

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The store identity can't be used.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidIdentity`. Source: `lapis-engine/src/library_error.rs`.

### saves.invalidLabel

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A save label has at most 200 characters.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidLabel`. Source: `lapis-engine/src/library_error.rs`.

### saves.invalidProfile

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Invalid profile path '…'; two profile files go to ….
- **Returned by:** TODO
- **Notes:** From `SavesError::InvalidProfilePath`, `SavesError::DuplicateLivePath`. Source: `lapis-engine/src/error.rs`.

### saves.invalidReason

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A snapshot reason is a lowercase letter, then up to 31 letters and digits.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidReason`. Source: `lapis-engine/src/library_error.rs`.

### saves.prefixMissing

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A game run through Wine or Proton needs its prefix; no drive_c in the prefix ….
- **Returned by:** TODO
- **Notes:** From `SavesError::PrefixRequired`, `SavesError::PrefixNotFound`. Source: `lapis-engine/src/error.rs`.

### saves.restorePending

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Game … has an unfinished save restore.
- **Returned by:** TODO
- **Notes:** From `LibraryError::RestorePending`. Source: `lapis-engine/src/library_error.rs`, `lapis-launch/src/uninstall_plan.rs`.

### saves.snapshotDamaged

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Snapshot '…' is damaged; missing or damaged saved file ….
- **Returned by:** TODO
- **Notes:** From `SavesError::CorruptSnapshot`, `SavesError::CorruptBlob`. Source: `lapis-engine/src/error.rs`.

### saves.snapshotMissing

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** No snapshot '…'.
- **Returned by:** TODO
- **Notes:** From `SavesError::MissingSnapshot`. Source: `lapis-engine/src/error.rs`.

### saves.unresolvedRule

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The snapshot's rule '…' has no location on this device.
- **Returned by:** TODO
- **Notes:** From `SavesError::UnresolvedRule`. Source: `lapis-engine/src/error.rs`.

## `uninstall.`

### uninstall.adoptedInstall

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The install was added by hand; it is not deleted.
- **Returned by:** `uninstall_plan`, `uninstall_game`
- **Notes:** Source: `lapis-launch/src/uninstall_plan.rs`.

### uninstall.incomplete

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The uninstall stopped part-way; the journal finishes it at the next open.
- **Returned by:** `uninstall_game`
- **Notes:** Source: `lapis-launch/src/uninstall_run.rs`.

### uninstall.savesUnresolved

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A save location cannot be found, so the saves can't be kept safe.
- **Returned by:** `uninstall_plan`, `uninstall_game`
- **Notes:** Source: `lapis-launch/src/uninstall_plan.rs`.

### uninstall.savesWouldBeLost

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The saves are in a folder that goes, and so would their history.
- **Returned by:** `uninstall_plan`, `uninstall_game`
- **Notes:** Source: `lapis-launch/src/uninstall_plan.rs`.

### uninstall.unsafePath

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A path to delete is outside what the game owns.
- **Returned by:** `uninstall_plan`, `uninstall_game`
- **Notes:** Source: `lapis-launch/src/uninstall_guard.rs`.

## `overlay.`

### overlay.archMismatch

- **Since:** 0.1.0-beta.8
- **Meaning:** No overlay rule fits '…', built for … (or an unreadable machine): the pack's replace rules for that file name carry `arch`, and none is the file's PE, ELF or Mach-O machine.
- **Returned by:** `launch` (the launch fails, nothing is applied; an Error diagnostic with this code is logged)
- **Notes:** Not retryable. From `ExtensionError::ArchMismatch`. Source: `lapis-engine/src/error.rs`, `lapis-extensions/src/overlay_arch.rs`.

### overlay.blocked

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Symlink or junction; a folder or file is in the way; a different backup already exists; the original of '…' is missing or damaged; invalid path '…'.
- **Returned by:** TODO
- **Notes:** From `FsError::Symlink`, `FsError::TargetBlocked`, `FsError::OrphanBackup`, `FsError::BackupInvalid`, `FsError::InvalidPath`. Source: `lapis-engine/src/fs_codes.rs`.

### overlay.invalidBinding

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The overlay binding can't be used.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidBinding`. Source: `lapis-engine/src/library_error.rs`.

### overlay.needsConfirmation

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** This title has protection; the overlay needs confirmation.
- **Returned by:** TODO
- **Notes:** From `FsError::NeedsConfirmation`. Source: `lapis-engine/src/fs_codes.rs`.

### overlay.pathConflict

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** '…' already belongs to the … overlay; path is listed twice: '…'.
- **Returned by:** TODO
- **Notes:** From `FsError::PathOwned`, `FsError::DuplicatePath`. Source: `lapis-engine/src/fs_codes.rs`.

### overlay.prepareFailed

- **Since:** 0.1.0-beta.8
- **Meaning:** The overlay's prepare failed: an error response, an exit without a result, over 30 s, a result that doesn't read, or a returned path outside `targetDirs`, unsafe, absent from the staging folder, behind a link or listed twice.
- **Returned by:** `launch` (the launch fails before any pack goes on, the game is not started); with `overlay.prepareOptional` the launch goes on with the notice `overlayPrepareSkipped` carrying this code
- **Notes:** Not retryable. From `ExtensionError::PrepareFailed` and every failure of the `prepare` run. Source: `lapis-engine/src/error.rs`, `lapis-engine/src/overlay_prepare.rs`, `lapis-engine/src/overlay_prepare_params.rs`.

### overlay.prepareTooLarge

- **Since:** 0.1.0-beta.8
- **Meaning:** The overlay's prepare staged more than 1 GiB in total.
- **Returned by:** `launch`, as for `overlay.prepareFailed`; checked before anything is copied
- **Notes:** Not retryable. From `ExtensionError::PrepareTooLarge`. Source: `lapis-engine/src/error.rs`.

### overlay.protectedTitle

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** This title is protected.
- **Returned by:** TODO
- **Notes:** From `FsError::ProtectedTitle`. Source: `lapis-engine/src/fs_codes.rs`.

### overlay.stripIncomplete

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Originals are missing or damaged, so these stay overlaid.
- **Returned by:** TODO
- **Notes:** From `FsError::StripIncomplete`. Source: `lapis-engine/src/fs_codes.rs`.

### overlay.strip_incomplete

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Overlays on the old install could not be taken off before it was replaced.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Not retryable. Snake_case for historical reasons; launches use `overlay.stripIncomplete`. Source: `lapis-transfers/src/commit.rs`.
