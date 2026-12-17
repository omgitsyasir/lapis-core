# Local IPC

JSON-RPC 2.0 between a running game (or its companion) and the engine that started it, over a
named pipe or Unix socket (`crates/lapis-rpc`). The normative source is
[lapis-ipc.md](../../protocol/v1/lapis-ipc.md) with
[lapis-ipc.schema.json](../../protocol/v1/lapis-ipc.schema.json); this page is the per-item index.
Entry format: [README](README.md#doc-standard). `just docs-check` compares `## Methods` with
`Method` and `## Notifications` with `NotificationMethod` in `crates/lapis-ipc-types/src/method.rs`.

The wire types (params, results, notifications, error codes and the stateless checks) are the
serde-only crate `crates/lapis-ipc-types`, which games, HUDs and emulators can depend on by git tag.
Conformance fixtures for every method are in
[protocol/v1/fixtures/](../../protocol/v1/fixtures/README.md). IPC 1.1 (0.1.0-beta.7), IPC 1.2 (0.1.0-beta.9, the sync notifications), IPC 1.3 (0.1.0-beta.10,
run attributes, `hello.protocolMinor`, the sync state on arrival) and IPC 1.4 (0.1.0-beta.12, the friend
notices) only add: `protocolVersion` stays `1`, and `hello.protocolMinor` (4 since IPC 1.4; absent
means 2 or less) tells the minor.

Every method but `hello`, `sessionInfo`, `achievementSummary` and `takeSnapshot` takes `platform`
(1 to 32 of `a-z`, `0-9`, `-`). Engine errors come back as
`-32000` with `data.code` (see [errors/ipc.md](errors/ipc.md)).

## Methods

### hello

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `token` (required, this run's `LAPIS_IPC_TOKEN`), `protocolVersion` (optional)
- **Result:** `{protocolVersion, protocolMinor, gameId, platform?}`
- **Errors:** a wrong or missing token, or any other first line, closes the connection without a reply; a second `hello` is `-32600`; `ipc.tooManyConnections`
- **Events:** -
- **Example:** `{"jsonrpc":"2.0","id":1,"method":"hello","params":{"token":"<64 hex>","protocolVersion":1}}`
- **Notes:** Must be the first line, within 5 seconds. [Handshake](../../protocol/v1/lapis-ipc.md#handshake). `platform` (since 0.1.0-beta.7) is the namespace of the game's canonical id, lower-cased, when it is a valid `platform`; otherwise it is left out. `protocolMinor` (since 0.1.0-beta.10, IPC 1.3) is the minor version of protocol 1 the engine speaks, `4` since IPC 1.4; a result without it comes from an engine of minor 2 or less.

### userIdentity

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `platform`, `userId` (required), `accountId`, `displayName`, `appId` (since 0.1.0-beta.7: 1–64 of `A-Za-z0-9-_.`)
- **Result:** `{}`
- **Errors:** `ipc.platformUnknown`, `-32602`
- **Events:** `diagnostic` with `ipc.appIdMismatch` (at most once a run)
- **Example:** `{"jsonrpc":"2.0","id":2,"method":"userIdentity","params":{"platform":"steam","userId":"76561198000000000","appId":"70"}}`
- **Notes:** Fills `{StoreUserId}`/`{StoreAccountId}` in this game's save paths from the next launch, while the host has set no identity for the platform. `appId` is stored on the run's open play session (`PlaySession.appId`); one that differs from the key of the canonical id, on the canonical id's own platform, is logged as `ipc.appIdMismatch` and never refused.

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
- **Errors:** `ipc.runOver` (the run has ended), `engine.shuttingDown`; failures of the flush itself come later as log entries
- **Events:** `gameChanged` (when a save is recorded)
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

### statsUpdated

- **Since:** 0.1.0-beta.7
- **Params:** `platform`, `stats` (required: `{"<name>": number}`, at most 100 entries, names 1–256 bytes)
- **Result:** `{}`
- **Errors:** `-32602` (too many entries, a name too long, a value that is not a number), `ipc.tooManyStats`
- **Events:** `statsUpdated`
- **Example:** `{"jsonrpc":"2.0","id":8,"method":"statsUpdated","params":{"platform":"steam","stats":{"kills":42,"accuracy":0.75}}}`
- **Notes:** The latest value per game, platform and name is stored ([`game_stats`](engine/progress.md#game_stats)); an integer stays an integer. Like `richPresence`, at most once a second per run: the first call is written at once, later ones within the second merge (the newer value of a name wins) and are written when it is over. At most 10000 different names per game and platform.

### sessionInfo

- **Since:** 0.1.0-beta.7
- **Params:** none (`{}` or absent)
- **Result:** `{startedAt, playtimeSeconds, totalPlaytimeSeconds, gameName?, attributes}`
- **Errors:** `ipc.runOver` when the game has no open play session
- **Events:** -
- **Example:** `{"jsonrpc":"2.0","id":9,"method":"sessionInfo"}`
- **Notes:** `playtimeSeconds` counts this session as it would be counted if it ended now (time suspended left out); `totalPlaytimeSeconds` adds every device's recorded total. `gameName` is the game's display title. `attributes` (since 0.1.0-beta.10, IPC 1.3) is the run's [attributes](engine/launch.md#run_attributes): an engine of minor 3 or more always sends it, as `{}` when there are none, and a client treats it as missing only for an engine of minor 2 or less.

### achievementSummary

- **Since:** 0.1.0-beta.7
- **Params:** none (`{}` or absent)
- **Result:** `{unlocked, total, recent, inProgress}`
- **Errors:** `ipc.runOver`, `game.notFound`
- **Events:** -
- **Example:** `{"jsonrpc":"2.0","id":10,"method":"achievementSummary","params":{}}`
- **Notes:** `recent`: the latest unlocks, newest first, at most 10, each `{apiName, name?, unlockedAt, rarity?, iconPath?}` built like the `achievementUnlocked` notification. `inProgress`: not unlocked, with `current` and `max` known and `max > 0`, ordered by `apiName`, at most 100, each `{apiName, name?, current, max}`.

### takeSnapshot

- **Since:** 0.1.0-beta.7
- **Params:** `label` (optional, at most 128 bytes)
- **Result:** `{scheduled: true}`
- **Errors:** `-32602` (label too long); as for `saveFlush`
- **Events:** `gameChanged` (when a save is recorded or marked)
- **Example:** `{"jsonrpc":"2.0","id":11,"method":"takeSnapshot","params":{"label":"Before the boss"}}`
- **Notes:** A save flush due now, with no delay, under the same rules as `saveFlush` (skips are logged as `ipc.flushSkipped`). The save it records, or the latest one when nothing changed, gets the reason `manual` unless it has one, and the label when one was given. Nothing is marked when the flush is skipped.

### setRunAttribute

- **Since:** 0.1.0-beta.10
- **Params:** `key` (required), `value` (a string, or `null` to remove the key; absent reads as `null`, and is answered as such)
- **Result:** `{attributes}`, the whole map as it now is
- **Errors:** `run.invalidAttribute` (`-32000` with `data.paths` `["/key"]` for a key outside `^[a-z][A-Za-z0-9.]{0,63}$` or a 33rd attribute, `["/value"]` for a value over 256 bytes), `ipc.runOver`, `ipc.rateLimited`; `-32602` for a `key` that is missing or not a string, or a `value` that is neither a string nor `null`
- **Events:** `runAttributesChanged`, only when the map really changes
- **Example:** `{"jsonrpc":"2.0","id":12,"method":"setRunAttribute","params":{"key":"private","value":"true"}}`
- **Notes:** Sets or removes one attribute of this run, by the same path as the host's [`set_run_attributes`](engine/launch.md#set_run_attributes); any connection of the run may call it. The content rules are the engine's, so a breach is `-32000` with `data.code` `run.invalidAttribute` and not `-32602`; nothing changes. Setting the value a key already has, or removing an absent key, answers the map and tells nobody. Limits: at most 10 a second on one connection (a burst of 10), **in addition to** the run's request budget of [the limits](../../protocol/v1/lapis-ipc.md#limits): a call counts against both, and either one empty answers `ipc.rateLimited`. `ipc.runOver` closes the connection, like for any other method. The well-known key `private` means private only with the exact value `"true"`.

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

### syncStateChanged

- **Since:** 0.1.0-beta.9
- **Params:** `state` (`syncing`, `synced`, `error` or `offline`), and when known `dataset` (`library`, `playtime`, `achievements`, `history`, `configProfiles` or `saves`), `remote` (the instance's display name, at most 128 bytes) and, with `error` only, `code` (a stable code such as `remote.auth-required`)
- **Result:** -
- **Errors:** -
- **Events:** derived from the engine event `syncStateChanged` for the run's game; `authRequired` and `locked` are sent as `error`, `degraded` as `synced`, `idle` is not sent
- **Example:** `{"jsonrpc":"2.0","method":"syncStateChanged","params":{"state":"synced","dataset":"saves","remote":"My bucket"}}`
- **Notes:** Sent to the run's own connections, for that game only, and only when the `state` of a `dataset` changes (no repeated `syncing`), at most once a second per connection and dataset; the final state of a sync is always sent. Members are left out when unknown, never `null`; never a message, URL or path. During the clean-up after the game the connections get it for `saves` while the post-exit sync runs (capped at 10 s from the exit); they close when the clean-up ends. A companion is stopped up to 5 s after they close, and never later than 15 s after the exit ([lapis-companion.md](../../protocol/v1/lapis-companion.md#lifecycle)). The engine always sends `dataset`; a consumer that meets a notice without one treats it as not about saves. Since 0.1.0-beta.10 (IPC 1.3) a connection that has just said `hello` is told, right after the answer and before any other notification, the current notice of each dataset of its run whose last told state is `syncing`, `error` or `offline` (not `synced`), counted in the once-a-second limit. The connection is subscribed first, then the snapshot is sent, then later notices follow, any equal to what that connection was already sent for the dataset being dropped; a change in between arrives once, after the snapshot.

### conflictDetected

- **Since:** 0.1.0-beta.9
- **Params:** `dataset` (`saves`), `conflictId`
- **Result:** -
- **Errors:** -
- **Events:** derived from the engine event `conflictDetected` for the run's game
- **Example:** `{"jsonrpc":"2.0","method":"conflictDetected","params":{"dataset":"saves","conflictId":"sc_0f3a9c1d"}}`
- **Notes:** The game's saves have diverged between devices. Sent to the run's own connections only, also during the post-exit clean-up. Resolving it is done through the engine's `resolve_conflict`, not the IPC.

### runAttributesChanged

- **Since:** 0.1.0-beta.10
- **Params:** `attributes` (the whole map after the change)
- **Result:** -
- **Errors:** -
- **Events:** derived from the engine event `runAttributesChanged` of the run's game, when its `runId` is the live run's
- **Example:** `{"jsonrpc":"2.0","method":"runAttributesChanged","params":{"attributes":{"private":"true"}}}`
- **Notes:** Sent to every connection of the run, the caller of `setRunAttribute` included, and only for a real change, whether the game or the host made it, in the order the changes were made. It may arrive before or after the answer to the `setRunAttribute` that caused it. The map is always the full one, `{}` once the last key is removed. Never sent to another run's connections.

### friendPresenceChanged

- **Since:** 0.1.0-beta.12
- **Params:** `userId`, `displayName`, `online` (`true`), and while the friend plays `inGame: {name}`
- **Result:** -
- **Errors:** -
- **Events:** derived from the engine event `friendPresenceChanged`
- **Example:** `{"jsonrpc":"2.0","method":"friendPresenceChanged","params":{"userId":"hh3r...","displayName":"Ada","online":true}}`
- **Notes:** Sent to every connection of every live run, only when a friend comes online or starts a different game; going offline, stopping to play and a private run are not told. `displayName` is the nickname, else the friend's display name, else their fingerprint; it and `inGame.name` are at most 64 bytes without control or bidirectional characters. At most one friend notice a second on a connection, a newer one about the same user replacing the one that waits; nothing after the game exited; nothing at all while [`friends.toastsInGame`](engine/friends.md#set_friend_settings) is `false`. [Friend notices](../../protocol/v1/lapis-ipc.md#friend-notices-added-in-ipc-14).

### friendRequestReceived

- **Since:** 0.1.0-beta.12
- **Params:** `displayName`, when known
- **Result:** -
- **Errors:** -
- **Events:** derived from the engine event `friendRequestReceived`
- **Example:** `{"jsonrpc":"2.0","method":"friendRequestReceived","params":{}}`
- **Notes:** No `userId`: the request is answered in the host. Under the same rate, post-exit and `friends.toastsInGame` rules as `friendPresenceChanged`; a request that is answered or gone while its notice waits is not told.
