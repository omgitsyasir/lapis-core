# Error codes: IPC

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

## `ipc.`

### ipc.flushFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A `saveFlush` snapshot failed.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** Source: `lapis-engine/src/ipc_flush.rs`.

### ipc.flushSkipped

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A `saveFlush` was not recorded during the run (config or overlay file in a save location).
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** Logged once per run. Source: `lapis-engine/src/ipc_flush.rs`.

### ipc.invalidParams

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Missing, mistyped or out-of-bounds parameters.
- **Returned by:** IPC, answered as JSON-RPC `-32602`
- **Notes:** Source: `lapis-rpc/src/protocol.rs`.

### ipc.platformUnknown

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** `userIdentity` for a platform the game has nothing to do with.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** Source: `lapis-engine/src/ipc.rs`.

### ipc.rateLimited

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Too many requests; try again shortly.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** A notification over the limit is dropped. Source: `lapis-rpc/src/connection.rs`.

### ipc.runOver

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The run has ended; the connection closes.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** Source: `lapis-rpc/src/protocol.rs`.

### ipc.tooManyAchievements

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Over 10000 different `apiName`s in one run.
- **Returned by:** IPC `-32000` errors, `data.code`
- **Notes:** Source: `lapis-engine/src/ipc.rs`.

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
