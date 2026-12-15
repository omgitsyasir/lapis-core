# Local IPC

JSON-RPC 2.0 between a running game (or its companion) and the engine that started it, over a
named pipe or Unix socket (`crates/lapis-rpc`). The normative source is
[lapis-ipc.md](../../protocol/v1/lapis-ipc.md) with
[lapis-ipc.schema.json](../../protocol/v1/lapis-ipc.schema.json); this page is the per-item index.
Entry format: [README](README.md#doc-standard). `just docs-check` compares `## Methods` with
`ClientMessage` and `## Notifications` with `Notification` in `crates/lapis-rpc/src/protocol.rs`.

Every method but `hello` takes `platform` (1 to 32 of `a-z`, `0-9`, `-`). Engine errors come back as
`-32000` with `data.code` (see [errors/ipc.md](errors/ipc.md)).

## Methods

### hello

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `token` (required, this run's `LAPIS_IPC_TOKEN`), `protocolVersion` (optional)
- **Result:** `{protocolVersion, gameId}`
- **Errors:** a wrong or missing token, or any other first line, closes the connection without a reply; a second `hello` is `-32600`
- **Events:** -
- **Example:** `{"jsonrpc":"2.0","id":1,"method":"hello","params":{"token":"<64 hex>","protocolVersion":1}}`
- **Notes:** Must be the first line, within 5 seconds. [Handshake](../../protocol/v1/lapis-ipc.md#handshake).

### userIdentity

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `platform`, `userId` (required), `accountId`, `displayName`
- **Result:** `{}`
- **Errors:** `ipc.platformUnknown`, `-32602`
- **Events:** -
- **Example:** `{"jsonrpc":"2.0","id":2,"method":"userIdentity","params":{"platform":"steam","userId":"76561198000000000"}}`
- **Notes:** Fills `{StoreUserId}`/`{StoreAccountId}` in this game's save paths from the next launch, while the host has set no identity for the platform.

### achievementUnlocked

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `platform`, `apiName`, `unlockedAt` (RFC 3339), `current` and `max` (together)
- **Result:** `{firstUnlock, unlockedAt?, current?, max?}`
- **Errors:** `library.invalidAchievement`, `ipc.tooManyAchievements`
- **Events:** `achievementUnlocked` (engine event and IPC notification, first unlock only)
- **Example:** `{"jsonrpc":"2.0","id":3,"method":"achievementUnlocked","params":{"platform":"steam","apiName":"ACH_FIRST_BLOOD"}}`
- **Notes:** At most 10000 different `apiName`s per run.

### richPresence

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `platform`, `status` (≤ 256 bytes), `fields` (≤ 20 strings)
- **Result:** `{}`
- **Errors:** `-32602`
- **Events:** `richPresence`
- **Example:** `{"jsonrpc":"2.0","id":5,"method":"richPresence","params":{"platform":"steam","status":"In the caves"}}`
- **Notes:** Not stored; the host gets at most one a second.

### saveFlush

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `platform`
- **Result:** `{scheduled: true}`
- **Errors:** TODO
- **Events:** -
- **Example:** `{"jsonrpc":"2.0","id":6,"method":"saveFlush","params":{"platform":"steam"}}`
- **Notes:** The snapshot is taken after a short delay; bursts merge. Failures are logged as `ipc.flushFailed` / `ipc.flushSkipped`.

### suspendRequest

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `platform`
- **Result:** `{}`
- **Errors:** `game.suspendUnsupported`, `game.suspendFailed`
- **Events:** `gameSuspended`
- **Example:** `{"jsonrpc":"2.0","id":7,"method":"suspendRequest","params":{"platform":"steam"}}`
- **Notes:** Refused like any suspend (multiplayer-only, kernel anti-cheat, unsupported OS).

## Notifications

Sent by the engine, never answered. A game need not read them; what overflows its 64-line queue
is dropped.

### achievementUnlocked

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `apiName`, `unlockedAt`, and when known `name`, `description`, `rarity`, `iconPath`
- **Result:** -
- **Errors:** -
- **Events:** mirrors the engine event `achievementUnlocked`
- **Example:** `{"jsonrpc":"2.0","method":"achievementUnlocked","params":{"apiName":"ACH_FIRST_BLOOD","unlockedAt":"2026-01-02T03:04:05Z"}}`
- **Notes:** First unlock only, however it was reported. `iconPath` goes to the run's own connections only.

### suspended

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `{}`
- **Result:** -
- **Errors:** -
- **Events:** mirrors `gameSuspended`
- **Example:** `{"jsonrpc":"2.0","method":"suspended","params":{}}`
- **Notes:** A suspended game reads it once it runs again.

### resumed

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `{}`
- **Result:** -
- **Errors:** -
- **Events:** mirrors `gameResumed`
- **Example:** `{"jsonrpc":"2.0","method":"resumed","params":{}}`
- **Notes:** -
