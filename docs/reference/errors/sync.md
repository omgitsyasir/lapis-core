# Error codes: Sync

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

`sync.` codes come from the sync API of `protocol/v1/lapis-sync.md` §5.4 and the merges behind it;
the ones logged by a merge are `diagnostic` entries with source `engine`. `launch.actionPending`
is in [launch.md](launch.md#launchactionpending). A sync instance's own codes (`remote.*`, such as
`remote.auth-required` or `remote.cursor-expired`) are the instance's: the engine passes them on in
reports, events and `data.code` of `sync.remoteFailed` without change.

## `sync.`

### sync.actionNotPending

- **Since:** 0.1.0-beta.9
- **Meaning:** accept_actions or reject_actions named an action that is not pending.
- **Returned by:** `accept_actions`, `reject_actions`
- **Notes:** From `StoreError::NotFound` of a pending action; nothing was written. Source: `lapis-engine/src/error.rs`.

### sync.actionsPending

- **Since:** 0.1.0-beta.9
- **Meaning:** Launch actions that came from another device wait for approval on this one.
- **Returned by:** a `diagnostic` log entry (warning) for the game
- **Notes:** Logged once for the actions a merge made pending. See `launch.actionPending`. Source: `lapis-engine/src/sync_effects.rs`.

### sync.blobTooLarge

- **Since:** 0.1.0-beta.9
- **Meaning:** A blob is over the size a sync instance takes (its `maxBlobBytes`, at most 256 MiB, or the limit the sidecar named with `remote.too-large`); it is not sent to that instance again.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** Logged once for each blob and instance, when it is marked unpushable (`sync_remote_unpushable`). The ops that refer to the blob are still pushed, and other instances still get the blob. Source: `lapis-engine/src/sync_push.rs`, `remote_codes.rs`.

### sync.blobCorrupt

- **Since:** 0.1.0-beta.9
- **Meaning:** A received blob did not hash to its name and was discarded.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** The pass goes on; the blob is asked for again by the next one. Source: `lapis-engine/src/sync_blobs.rs`.

### sync.blobMissing

- **Since:** 0.1.0-beta.9
- **Meaning:** A restore, resolution or fetch needs a blob that no sync instance delivered.
- **Returned by:** `fetch_save`, `restore_saves`, `resolve_conflict`
- **Notes:** `data.retryable` is true when an instance answered `remote.blob-unavailable` (it may have it later). From `SavesError::MissingBlob`, which carries `retryable: false`. Source: `lapis-engine/src/sync_codes.rs`, `error.rs`.

### sync.clockSkew

- **Since:** 0.1.0-beta.9
- **Meaning:** A device's clock is far ahead of this one; the local clock was held back.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** Logged at most once a day for each source. Source: `lapis-engine/src/sync_effects.rs`.

### sync.conflictNotFound

- **Since:** 0.1.0-beta.9
- **Meaning:** No open save conflict has that id; it may be resolved already.
- **Returned by:** `resolve_conflict`
- **Notes:** Source: `lapis-engine/src/sync_codes.rs`.

### sync.deleteKept

- **Since:** 0.1.0-beta.9
- **Meaning:** A delete received from another device was not applied: the game has files on this device.
- **Returned by:** a `diagnostic` log entry (warning) for the game
- **Notes:** The game is announced as changed. Source: `lapis-engine/src/sync_effects.rs`.

### sync.invalidBatch

- **Since:** 0.1.0-beta.9
- **Meaning:** The batch has another schema, more than 2000 ops or 4 MiB of them, or an op that is not a valid op.
- **Returned by:** `apply_changes`
- **Notes:** The whole batch is refused and nothing is stored. Source: `lapis-engine/src/sync_codes.rs`.

### sync.invalidDeviceName

- **Since:** 0.1.0-beta.9
- **Meaning:** A device name must be 1 to 128 bytes with no control characters.
- **Returned by:** `set_device_name`
- **Notes:** Source: `lapis-engine/src/sync_codes.rs`.

### sync.invalidOp

- **Since:** 0.1.0-beta.9
- **Meaning:** Received ops that can never be applied here: malformed, a field their kind does not allow, a writer who may not write them.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** One entry for each batch, naming the first op ids. The ops stay in the log. Source: `lapis-engine/src/sync_effects.rs`.

### sync.notAnAlias

- **Since:** 0.1.0-beta.9
- **Meaning:** The game is not merged into another.
- **Returned by:** `split_alias`
- **Notes:** From `StoreError::NotFound` of an alias. Source: `lapis-engine/src/error.rs`.

### sync.notARemote

- **Since:** 0.1.0-beta.9
- **Meaning:** The extension is not of kind `Remote`.
- **Returned by:** the calls that name a `Remote` extension (`add_remote`)
- **Notes:** From `ExtensionError::NotARemote`, which `ExtensionManager::remote_info` and `daemon_target` return for any other kind. The same code is used when the extension is disabled or has as many instances as its `maxInstances` (`protocol/v1/lapis-sync.md` §5.4). Source: `lapis-engine/src/error.rs`.

### sync.invalidRemoteConfig

- **Since:** 0.1.0-beta.9
- **Meaning:** A config, name or dataset list for an instance, or a host param name, was refused.
- **Returned by:** `add_remote`, `update_remote`, `rename_remote`, `set_remote_datasets`, `set_extension_host_params`
- **Notes:** `data.paths` lists the JSON pointers at fault (`/bucket`, `/name`, `/datasets`, `/remoteId`); from the instance schema or the sidecar's `remote.invalid-config`. Source: `lapis-engine/src/remote_codes.rs`.

### sync.remoteFailed

- **Since:** 0.1.0-beta.9
- **Meaning:** The pass of the instance that `sync_now` named failed.
- **Returned by:** `sync_now`
- **Notes:** `data.code` is the remote's own code, unchanged (`remote.offline`, `remote.auth-required`, ...). With no instance named, failures are in the pass report. Source: `lapis-engine/src/sync_codes.rs`.

### sync.remoteNotFound

- **Since:** 0.1.0-beta.9
- **Meaning:** No sync instance has that id.
- **Returned by:** `sync_now`
- **Notes:** Source: `lapis-engine/src/sync_codes.rs`.

### sync.thisDevice

- **Since:** 0.1.0-beta.9
- **Meaning:** `forget_device` named this device.
- **Returned by:** `forget_device`
- **Notes:** From `StoreError::ThisDevice`. Source: `lapis-engine/src/error.rs`.

### sync.unsafeValueDropped

- **Since:** 0.1.0-beta.9
- **Meaning:** A received field value was refused by validation; the local value stays.
- **Returned by:** a `diagnostic` log entry (warning) for the game
- **Notes:** One entry for each value. Source: `lapis-engine/src/sync_effects.rs`.

## `remote.`

### remote.error

- **Since:** 0.1.0-beta.9
- **Meaning:** The instance reported an error and its pass did not run.
- **Returned by:** `SyncPassReport` and `syncStateChanged` (`error.code`)
- **Notes:** The code a sync instance reports when its status is `error` and it names none. Sync instances report their own `remote.*` codes, which the engine passes on unchanged; this one and the next two are the ones it makes up. Source: `lapis-engine/src/sync_pass.rs`.

### remote.failed

- **Since:** 0.1.0-beta.9
- **Meaning:** A `Remote` sidecar answered a call with an error that names no valid `data.code`.
- **Returned by:** `CallFailure.code` of a call to a long-lived sidecar (`lapis-extensions`); passed on in reports and `sync.remoteFailed` (`data.code`)
- **Notes:** `-32601` (the method is not implemented) is `sidecar.unsupported` instead. A sidecar that sends a valid `data.code` has it passed on unchanged. Source: `lapis-extensions/src/daemon_wire.rs`.

### remote.locked

- **Since:** 0.1.0-beta.9
- **Meaning:** The instance is locked: it needs its passphrase.
- **Returned by:** `SyncPassReport` and `syncStateChanged` (`error.code`)
- **Notes:** Used when the status is `locked` and names no code. Source: `lapis-engine/src/sync_pass.rs`.

### remote.offline

- **Since:** 0.1.0-beta.9
- **Meaning:** The instance could not be reached.
- **Returned by:** `SyncPassReport` and `syncStateChanged` (`error.code`), `sync.remoteFailed` (`data.code`)
- **Notes:** A pass that fails with it is reported as `offline` rather than `error`. Source: `lapis-engine/src/sync_transport.rs`.
