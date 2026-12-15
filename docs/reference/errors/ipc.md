# Error codes: IPC

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

## `ipc.`

Every `ipc.*` code is a constant of `lapis-ipc-types` (`crates/lapis-ipc-types/src/codes.rs`).

### ipc.appIdMismatch

- **Since:** 0.1.0-beta.7
- **Meaning:** A `userIdentity` gave an `appId` that is not the key of the game's canonical id, on the canonical id's own platform. The request still succeeds.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event), level `warning`
- **Notes:** At most once a run; the message names both ids. Source: `lapis-engine/src/ipc_identity.rs`.

### ipc.flushFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A `saveFlush` snapshot failed.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** Source: `lapis-engine/src/ipc_flush.rs` (also for `takeSnapshot`).

### ipc.flushSkipped

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A `saveFlush` was not recorded during the run (config or overlay file in a save location).
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** Logged once per run. Source: `lapis-engine/src/ipc_flush.rs` (also for `takeSnapshot`).

### ipc.invalidParams

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Missing, mistyped or out-of-bounds parameters.
- **Returned by:** IPC, answered as JSON-RPC `-32602`
- **Notes:** Never sent as `data.code`. Source: `lapis-rpc/src/protocol.rs`.

### ipc.platformUnknown

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** `userIdentity` for a platform the game has nothing to do with.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** Source: `lapis-engine/src/ipc_identity.rs`.

### ipc.rateLimited

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Too many requests; try again shortly.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** A notification over the limit is dropped. Source: `lapis-rpc/src/connection.rs`.

### ipc.runOver

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The run has ended; the connection closes.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** Also `sessionInfo` when the game has no open play session. Source: `lapis-rpc/src/protocol.rs`, `lapis-engine/src/ipc_query.rs`.

### ipc.tooManyAchievements

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Over 10000 different `apiName`s in one run.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** Source: `lapis-engine/src/ipc.rs`.

### ipc.tooManyStats

- **Since:** 0.1.0-beta.7
- **Meaning:** A `statsUpdated` would give the game more than 10000 different stat names on the platform.
- **Returned by:** IPC `-32000` errors, `data.code`; also a warning `diagnostic` log entry for the game when stats held back by the once-a-second limit are refused by the store once their second is over (the message names the platform and how many were dropped)
- **Notes:** Counted over what the run used and what is stored; nothing of the call is stored. Source: `lapis-engine/src/ipc_stats.rs`, `lapis-store` (`StoreError::TooManyStats`, mapped in `lapis-engine/src/error.rs`).

### ipc.tooManyConnections

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The run already has 4 connections; the connection closes.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** Source: `lapis-rpc/src/connection.rs`.

### ipc.unavailable

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The IPC endpoint could not be opened; games run without IPC.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** Logged at open. Source: `lapis-engine/src/open.rs`.
