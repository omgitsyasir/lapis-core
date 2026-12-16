# Error codes: Engine, game and store

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

## `engine.`

### engine.alreadyRunning

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Another engine is using this data folder.
- **Returned by:** `open`
- **Notes:** From `StoreError::AlreadyLocked`. Source: `lapis-engine/src/error.rs`.

### engine.invalidLanguageTag

- **Since:** 0.1.0-beta.8
- **Meaning:** The tag is not a BCP 47 language tag of the accepted shape (`^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$`).
- **Returned by:** `set_host_language`
- **Notes:** Nothing is stored. From `CoreError::InvalidLanguageTag`. Source: `lapis-domain/src/language_tag.rs`, `lapis-engine/src/error.rs`.

### engine.error

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The transfer worker hit an engine error while running the job.
- **Returned by:** `job.error.code` of a failed transfer (`transferChanged`)
- **Notes:** Retryable. Source: `lapis-transfers/src/worker.rs`.

### engine.shuttingDown

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** `shutdown` has begun; no new operation starts.
- **Returned by:** any call
- **Notes:** Source: `lapis-engine/src/error.rs`.

## `game.`

### game.busy

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Game … is being uninstalled.
- **Returned by:** `relink_game`, `set_install_dir`
- **Notes:** From `StoreError::Busy`. Source: `lapis-engine/src/error.rs`.

### game.exists

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Game … is already in the library.
- **Returned by:** TODO
- **Notes:** From `StoreError::GameExists`. Source: `lapis-engine/src/error.rs`.

### game.forgetFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Could not forget the run of game ….
- **Returned by:** TODO
- **Notes:** From `LaunchError::ForgetFailed`. Source: `lapis-engine/src/error.rs`.

### game.idInUse

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The id '…' already belongs to game ….
- **Returned by:** `add_catalog_game`, `relink_game`
- **Notes:** From `StoreError::CanonicalIdInUse`. Source: `lapis-engine/src/error.rs`.

### game.installDirTaken

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The folder '…' overlaps another game or transfer.
- **Returned by:** `set_install_dir`
- **Notes:** From `StoreError::InstallDirTaken`. Source: `lapis-engine/src/error.rs`.

### game.invalidDetails

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The user details cannot be used.
- **Returned by:** `set_user_details`
- **Notes:** Source: `lapis-engine/src/library_error.rs`.

### game.invalidId

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Not a canonical game id: '…'.
- **Returned by:** TODO
- **Notes:** From `CoreError::InvalidCanonicalId`. Source: `lapis-engine/src/error.rs`.

### game.invalidInstallDir

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** '…' can't be a game's folder.
- **Returned by:** `set_install_dir`
- **Notes:** From `LibraryError::InvalidInstallDir`. Source: `lapis-engine/src/library_error.rs`.

### game.invalidState

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A game that is … can't become ….
- **Returned by:** TODO
- **Notes:** From `CoreError::InvalidStateTransition`. Source: `lapis-engine/src/error.rs`.

### game.notFound

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** TODO
- **Returned by:** TODO
- **Notes:** Source: `lapis-engine/src/error.rs`.

### game.notInstalled

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Game … is not installed and ready; game … is not installed here.
- **Returned by:** `recalculate_install_size`, `rerun_processor`
- **Notes:** From `LaunchError::NotInstalled`, `LibraryError::NotInstalledHere`. Source: `lapis-engine/src/error.rs`, `lapis-engine/src/library_error.rs`, `lapis-engine/src/probe/mod.rs`.

### game.notRunning

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Game … is not running.
- **Returned by:** TODO
- **Notes:** From `LaunchError::NotRunning`. Source: `lapis-engine/src/error.rs`.

### game.running

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A game that is … can't become …; game … is already running; game … is already running; game … is being watched by this launcher: stop it instead.
- **Returned by:** `forget_run`, `relink_game`, `rerun_processor`, `set_install_dir`, `snapshot_before_update`
- **Notes:** From `CoreError::InvalidStateTransition`, `StoreError::AlreadyRunning`, `LaunchError::AlreadyRunning`, `LaunchError::Watched`. Source: `lapis-engine/src/error.rs`.

### game.stillStarting

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Game … is still starting.
- **Returned by:** TODO
- **Notes:** From `LaunchError::StillStarting`. Source: `lapis-engine/src/error.rs`.

### game.stopFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Could not stop game ….
- **Returned by:** TODO
- **Notes:** From `LaunchError::StopFailed`. Source: `lapis-engine/src/error.rs`.

### game.suspendFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Could not suspend or resume game ….
- **Returned by:** TODO
- **Notes:** From `LaunchError::SuspendFailed`. Source: `lapis-engine/src/error.rs`.

### game.suspendUnsupported

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Game … can't be suspended.
- **Returned by:** TODO
- **Notes:** From `LaunchError::SuspendUnsupported`. Source: `lapis-engine/src/error.rs`.

## `store.`

### store.notFound

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A record other than a game, transfer or save was not found.
- **Returned by:** TODO
- **Notes:** Source: `lapis-engine/src/error.rs`.

### store.unsupportedSchema

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Records.db is schema version …; this build supports up to ….
- **Returned by:** TODO
- **Notes:** From `StoreError::UnsupportedSchema`. Source: `lapis-engine/src/error.rs`.
