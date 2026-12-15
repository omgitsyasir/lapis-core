# Error codes: Transfers

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

## `transfer.`

### transfer.active

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Transfer … is active.
- **Returned by:** `relink_game`, `set_install_dir`
- **Notes:** From `StoreError::TransferActive`. Source: `lapis-engine/src/error.rs`.

### transfer.adoptedInstall

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** '…' holds files that were added by hand, which a transfer won't write over.
- **Returned by:** TODO
- **Notes:** From `StoreError::InstallAdopted`. Source: `lapis-engine/src/error.rs`.

### transfer.destinationTaken

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The folder '…' belongs to another game or transfer.
- **Returned by:** TODO
- **Notes:** From `StoreError::DestinationTaken`. Source: `lapis-engine/src/error.rs`.

### transfer.failed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A transfer failed without a code of its own.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** The log entry otherwise carries the job's own code. Source: `lapis-engine/src/forward.rs`.

### transfer.halfApplied

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Transfer … stopped while swapping files in: resume or discard it first; transfer … left a half-applied install; resume or discard it first.
- **Returned by:** TODO
- **Notes:** From `StoreError::HalfApplied`, `ManagerError::HalfApplied`. Source: `lapis-engine/src/error.rs`.

### transfer.installElsewhere

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The game is already installed in '…'.
- **Returned by:** TODO
- **Notes:** From `StoreError::InstallElsewhere`. Source: `lapis-engine/src/error.rs`.

### transfer.invalidDestination

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Can't install into '…'.
- **Returned by:** TODO
- **Notes:** From `ManagerError::InvalidDestination`. Source: `lapis-engine/src/error.rs`.

### transfer.invalidState

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A transfer that is … can't become ….
- **Returned by:** TODO
- **Notes:** From `CoreError::InvalidTransferTransition`. Source: `lapis-engine/src/error.rs`.

### transfer.notFound

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** No transfer with id ….
- **Returned by:** TODO
- **Notes:** From `ManagerError::NotFound`. Source: `lapis-engine/src/error.rs`.

### transfer.notPausable

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Transfer … can't be paused now.
- **Returned by:** TODO
- **Notes:** From `ManagerError::NotPausable`. Source: `lapis-engine/src/error.rs`.

### transfer.notResumable

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Transfer … can't be resumed.
- **Returned by:** TODO
- **Notes:** From `StoreError::NotResumable`. Source: `lapis-engine/src/error.rs`.

### transfer.tooLateToCancel

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Transfer … is too far along to cancel.
- **Returned by:** TODO
- **Notes:** From `ManagerError::TooLateToCancel`. Source: `lapis-engine/src/error.rs`.

### transfer.unknownProvider

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** No provider for '…'.
- **Returned by:** TODO
- **Notes:** From `ManagerError::UnknownProvider`. Source: `lapis-engine/src/error.rs`.

## `commit.`

### commit.half_applied

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The transfer stopped while swapping files into the install.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Retryable: resume the transfer. Snake_case for historical reasons; calls use `transfer.halfApplied`. Source: `lapis-transfers/src/commit.rs`.

## `delivery.`

### delivery.invalidAction

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The delivered files do not contain what a launch action names.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Not retryable. Source: `lapis-transfers/src/finalize.rs`.

## `destination.`

### destination.occupied

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The destination holds files that do not belong to this game, so they are not replaced.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Not retryable. Source: `lapis-transfers/src/commit.rs`.

## `finalize.`

### finalize.io

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** An I/O error while finishing an install.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Retryable. Source: `lapis-transfers/src/finalize.rs`.

## `install.`

### install.busy

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The old install could not be moved aside (files in use).
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Retryable. Source: `lapis-transfers/src/commit.rs`.

## `job.`

### job.invalid

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The job has no game id.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Not retryable. Source: `lapis-transfers/src/download.rs`.

## `provider.`

### provider.missing

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** No acquisition provider is registered for the job's driver key.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Retryable. Source: `lapis-transfers/src/download.rs`.

### provider.panic

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The acquisition provider panicked.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Source: `lapis-transfers/src/download.rs`.

## `staging.`

### staging.empty

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Nothing arrived in the staging folder.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Retryable; the download is repeated. Source: `lapis-transfers/src/finalize.rs`.

### staging.io

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The staging folder could not be created.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Retryable. Source: `lapis-transfers/src/download.rs`.

### staging.reserved

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The delivery holds a `.lapis-vanilla` of its own.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Not retryable. Source: `lapis-transfers/src/finalize.rs`.

## `tree.`

### tree.mismatch

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The delivered files hash to another `lapis-tree-v1` root than expected.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** The download is repeated. See [tree-hash.md](../tree-hash.md). Source: `lapis-transfers/src/finalize.rs`.

### tree.unhashable

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The delivered folder cannot be hashed (for example a link inside it).
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Not retryable. Source: `lapis-transfers/src/finalize.rs`.
