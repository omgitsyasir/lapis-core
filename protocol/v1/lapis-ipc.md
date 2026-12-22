# Lapis local IPC, version 1

How a running game talks to the engine that started it: [JSON-RPC 2.0](https://www.jsonrpc.org/specification)
over a local named pipe or Unix socket. Nothing listens on a network. The shapes of the
messages are also in [`lapis-ipc.schema.json`](lapis-ipc.schema.json), and as Rust types in the
serde-only crate [`lapis-ipc-types`](../../crates/lapis-ipc-types/README.md). Every method has
conformance fixtures in [`fixtures/ipc/`](fixtures/README.md).

In the examples, `> ` is what the game sends and `< ` what the engine sends.

## Finding the engine

The engine sets two environment variables for the game it starts:

| Variable | Holds |
| :--- | :--- |
| `LAPIS_IPC_ENDPOINT` | The pipe's name (`\\.\pipe\lapis-<name>`) or the socket's path |
| `LAPIS_IPC_TOKEN` | This run's secret, 64 hex digits |

Only native runs get them: launch actions and ROM emulators. A game run through Wine or
Proton does not, and neither does a hook script. A game that finds no variables, or can't
connect, simply runs without Lapis.

The same two variables go to the run's [companion](lapis-companion.md), such as a HUD, also
beside a Wine or Proton game.

The endpoint stays the same for a data folder. The token is new for every run.

- **Windows:** a byte-mode pipe that refuses remote clients. Its access list lets in the
  creating user and `SYSTEM` only; no other user can open it. Other local users can still list
  the name, and take it while the engine is closed, so a client should open the pipe with
  identification-level impersonation (`SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`) and
  may check that the pipe's owner is who it expects.
- **Elsewhere:** `$XDG_RUNTIME_DIR/lapis/<name>.sock` when that path is at most 103 bytes,
  else `/tmp/lapis-<euid>/<name>.sock`. The folder is mode `0700`, the socket `0600`.

## Framing

One JSON object per line, UTF-8, ended by `\n` (`\r\n` is accepted). A line is at most
65536 bytes without its newline; a longer one closes the connection. Batches are not
supported.

A message with an `id` (string, number or `null`) is a request and gets exactly one
response. One without is a notification: it is carried out and never answered, even when it
fails. Unknown members of `params` are ignored, and a member that is `null` counts as absent.

## Handshake

The first line must be `hello` with this run's token, within 5 seconds. Anything else — no
token, a wrong one, another method, an unreadable or over-long line, silence — closes the
connection **without a byte written**. A second `hello` is `-32600`.

```
> {"jsonrpc":"2.0","id":1,"method":"hello","params":{"token":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","protocolVersion":1}}
< {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"protocolMinor":4,"gameId":"6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11","platform":"steam"}}
```

`protocolVersion` is optional; the answer says which version the engine speaks. `platform`
(since IPC 1.1) is the namespace of the game's canonical id, lower-cased, when it is a valid
`platform` (see below); it is left out otherwise.

**Detecting the minor version.** Later versions of protocol 1 only add: `protocolVersion` stays
`1`. Since IPC 1.3 the answer also has `protocolMinor`, the minor version of protocol 1 the engine
speaks (`4` now). **An answer without `protocolMinor` comes from an engine of minor 2 or less**;
which of 1.1 and 1.2 it has can still be told only by trying. Every later additive change raises
`protocolMinor` by one, so a client may rely on a feature when `protocolMinor` is at least the
minor that introduced it.

A connection speaks for its own game only. No parameter names a game.

## Methods

Every method but `hello`, `sessionInfo`, `achievementSummary` and `takeSnapshot` takes
`platform`: the store the game speaks for, 1 to 32 of `a-z`, `0-9` and `-` (upper case is
lowered).

### `userIdentity`

Who the player is on the platform, to fill `{StoreUserId}` and `{StoreAccountId}` in this
game's save paths. `platform` must be the game's own (the namespace of its canonical id) or
a store one of its save rules names. It is kept for this game only, is used only while the
host has set no identity for the platform, and takes effect from the next launch.

| Param | | |
| :--- | :--- | :--- |
| `userId` | required | 1–128 of `A-Z a-z 0-9 - _ . @`, not starting or ending with `.`, no `..` |
| `accountId` | optional | the same |
| `displayName` | optional | at most 256 bytes |
| `appId` | optional | the game's id on the platform, 1–64 of `A-Z a-z 0-9 - _ .` (since IPC 1.1) |

`appId` is kept with the run's play session. When `platform` is the namespace of the game's
canonical id and `appId` is not its key, the engine logs the diagnostic `ipc.appIdMismatch` (once
a run); the request still succeeds.

```
> {"jsonrpc":"2.0","id":2,"method":"userIdentity","params":{"platform":"steam","userId":"76561198000000000","accountId":"39734272","displayName":"Ada","appId":"70"}}
< {"jsonrpc":"2.0","id":2,"result":{}}
```

### `achievementUnlocked`

An unlock, or progress towards one. `current` and `max` come together; while `current` is
below `max` it is progress. `unlockedAt` is RFC 3339; one in the future is taken as now. A
run may report at most 10000 different `apiName`s.

```
> {"jsonrpc":"2.0","id":3,"method":"achievementUnlocked","params":{"platform":"steam","apiName":"ACH_FIRST_BLOOD","unlockedAt":"2026-01-02T03:04:05Z"}}
< {"jsonrpc":"2.0","id":3,"result":{"firstUnlock":true,"unlockedAt":"2026-01-02T03:04:05Z"}}
> {"jsonrpc":"2.0","id":4,"method":"achievementUnlocked","params":{"platform":"steam","apiName":"ACH_COLLECTOR","current":3,"max":10}}
< {"jsonrpc":"2.0","id":4,"result":{"firstUnlock":false,"current":3,"max":10}}
```

### `richPresence`

What the player is doing now. `status` is at most 256 bytes; `fields` holds at most 20
strings, keys at most 64 bytes and values at most 256. It is passed on to the host and not
stored. The host gets at most one a second: of several within a second, the newest, at the
second's end.

```
> {"jsonrpc":"2.0","id":5,"method":"richPresence","params":{"platform":"steam","status":"In the caves","fields":{"level":"3"}}}
< {"jsonrpc":"2.0","id":5,"result":{}}
```

### `saveFlush`

Asks for the saves to be recorded now, while the game runs. The snapshot is taken a little
later (2 s by default), and a burst of requests becomes one, at most five such delays after
the first. Call it when the save files are complete on disk. Nothing is recorded while a
save location holds a config file or an overlay file that Lapis put there for this run.

```
> {"jsonrpc":"2.0","id":6,"method":"saveFlush","params":{"platform":"steam"}}
< {"jsonrpc":"2.0","id":6,"result":{"scheduled":true}}
```

### `suspendRequest`

Asks to be suspended, as the player would from the host. Refused like any suspend: for a
multiplayer-only game, kernel anti-cheat, or where processes can't be frozen.

```
> {"jsonrpc":"2.0","id":7,"method":"suspendRequest","params":{"platform":"steam"}}
< {"jsonrpc":"2.0","id":7,"result":{}}
```

## Methods added in IPC 1.1

These came with 0.1.0-beta.7. `protocolVersion` stays `1`: a game can tell whether the engine has
them only by trying, and an older engine answers `-32601`.

### `statsUpdated`

The latest value of each named stat. `stats` holds at most 100 entries; a name is 1 to 256 bytes
and a value any JSON number (an integer stays an integer). The latest value per game, platform and
name is stored, and the host is told. Like `richPresence`, at most once a second per run: the
first call is written at once, later ones within the second merge (the newer value of a name
wins) and are written when it is over. A game may have at most 10000 different names on a
platform; one more is `ipc.tooManyStats` and nothing of that call is stored.

```
> {"jsonrpc":"2.0","id":8,"method":"statsUpdated","params":{"platform":"steam","stats":{"kills":42,"accuracy":0.75}}}
< {"jsonrpc":"2.0","id":8,"result":{}}
```

### `sessionInfo`

The run's play session. No params. `playtimeSeconds` is this session's time, as it would be
counted if it ended now (time suspended left out); `totalPlaytimeSeconds` adds every device's
recorded total; `gameName` is the game's display title. `gameIconPath`, when present, is the
absolute path of the game's cached icon image on this machine (absent on older engines or when
the game has no cached icon). Without an open session the answer is
`ipc.runOver`. Since IPC 1.3 it also has `attributes`, the run's [attributes](#run-attributes-added-in-ipc-13):
**an engine of minor 3 or more always sends it** (`{}` when there are none), so a client treats
it as missing only when `hello.protocolMinor` is absent or below 3.

```
> {"jsonrpc":"2.0","id":9,"method":"sessionInfo"}
< {"jsonrpc":"2.0","id":9,"result":{"startedAt":"2026-01-02T03:04:05Z","playtimeSeconds":754,"totalPlaytimeSeconds":36754,"gameName":"Half-Life","attributes":{}}}
```

### `achievementSummary`

The game's achievements at a glance. No params. `unlocked` and `total` count the defined
achievements. `recent` holds the latest unlocks, newest first, at most 10, each with `apiName`,
`unlockedAt` and, when known, `name`, `rarity` and `iconPath` as in the `achievementUnlocked`
notification. `inProgress` holds those not unlocked whose `current` and `max` are known (`max`
above 0), ordered by `apiName`, at most 100.

```
> {"jsonrpc":"2.0","id":10,"method":"achievementSummary","params":{}}
< {"jsonrpc":"2.0","id":10,"result":{"unlocked":1,"total":2,"recent":[{"apiName":"ACH_FIRST_BLOOD","name":"First blood","unlockedAt":"2026-01-02T03:04:05Z","rarity":"Rare"}],"inProgress":[{"apiName":"ACH_COLLECTOR","name":"Collector","current":3,"max":10}]}}
```

### `takeSnapshot`

A save flush now, without the delay of `saveFlush` and under the same rules; no `platform`. The
save it records, or the latest one when nothing changed, gets the reason `manual` unless it has
one, and `label` (optional, at most 128 bytes) when one is given. When the flush is skipped,
nothing is marked.

```
> {"jsonrpc":"2.0","id":11,"method":"takeSnapshot","params":{"label":"Before the boss"}}
< {"jsonrpc":"2.0","id":11,"result":{"scheduled":true}}
```

## Notifications from the engine

```
< {"jsonrpc":"2.0","method":"achievementUnlocked","params":{"apiName":"ACH_FIRST_BLOOD","unlockedAt":"2026-01-02T03:04:05Z"}}
< {"jsonrpc":"2.0","method":"suspended","params":{}}
< {"jsonrpc":"2.0","method":"resumed","params":{}}
```

`achievementUnlocked` is sent the first time an achievement is unlocked, however it was
reported. Beside `apiName` and `unlockedAt` it carries what the engine has stored about the
achievement. Each of these is left out when it isn't known, and is never `null`:

| Param | |
| :--- | :--- |
| `name` | The name to show, cut to 256 bytes. Without it, show `apiName` |
| `description` | Cut to 1024 bytes |
| `rarity` | `Common`, `Uncommon`, `Rare` or `UltraRare`, from how many players have it |
| `iconPath` | An image file on this machine, as an absolute path of at most 4096 bytes |

The path is told only to the run's own connections.

```
< {"jsonrpc":"2.0","method":"achievementUnlocked","params":{"apiName":"ACH_FIRST_BLOOD","unlockedAt":"2026-01-02T03:04:05Z","name":"First blood","description":"Win a fight","rarity":"Rare","iconPath":"/home/ada/.lapis/media/6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11/achievements/icon.png"}}
```

A suspended game reads `suspended` once it runs again. A game need not read at all: what
doesn't fit its queue of 64 lines is dropped, so none of these is guaranteed.

## Notifications added in IPC 1.2

A running game's own connections also receive these, for **that game only**. They are additive:
`protocolVersion` stays 1, and a game that doesn't read them loses nothing.

```
< {"jsonrpc":"2.0","method":"syncStateChanged","params":{"state":"synced","dataset":"saves","remote":"My bucket"}}
< {"jsonrpc":"2.0","method":"syncStateChanged","params":{"state":"error","dataset":"saves","code":"remote.auth-required"}}
< {"jsonrpc":"2.0","method":"conflictDetected","params":{"dataset":"saves","conflictId":"sc_0f3a9c1d"}}
```

| Param | |
| :--- | :--- |
| `state` | `syncing`, `synced`, `error` or `offline`. An instance that needs signing in or is locked is sent as `error`; a degraded one as `synced` |
| `dataset` | `library`, `playtime`, `achievements`, `history`, `configProfiles` or `saves` |
| `remote` | The instance's display name, at most 128 bytes. Never a URL, a path or a config value |
| `code` | With `error` only: a stable code such as `remote.auth-required`. Never raw text |
| `conflictId` | `conflictDetected`: the id of the save conflict |

Each member is left out when it isn't known, and is never `null`. `syncStateChanged` is sent
only when the `state` of a `dataset` changes (no repeated `syncing`), and at most once a second
per connection and dataset; the final state of a sync is always sent. The engine always sends
`dataset` in `syncStateChanged` and never leaves it out; a consumer that meets a notice without one
treats it as not about saves. `conflictDetected` means the game's
saves have diverged between devices; the player resolves it in the host, not through the IPC.

**After the game exits.** The sync of the game's saves that follows an exit is part of the
clean-up after the game and is capped at 10 s from the exit. Within it the run's connections
may still receive `syncStateChanged` for `saves` and `conflictDetected`; nothing else is sent
after the exit. The connections close when the clean-up ends. A sync still running at the cap
goes on in the background and is no longer reported here. A [companion](lapis-companion.md#lifecycle)
is kept at least 5 s after the run's connections close, as long as they close within 10 s of the game's exit (the usual case: the post-exit sync is capped at 10 s), and is killed no later than 15 s after the exit. A clean-up that runs past 10 s shortens the time after the close, to none past 15 s. These are the host's sensible settings (`companion_grace` 5 s, `companion_cap` 15 s, `post_exit_sync_cap` 10 s).

## Run attributes (added in IPC 1.3)

Since 0.1.0-beta.10 (`protocolMinor` 3). A run has **attributes**: opaque string key/values the
host sets when it launches the game or later, and that the game or its companion may also set.
The engine never interprets them, except that the well-known key `private` means private only with
the exact value `"true"` (`"True"`, `"1"` and an absent key are not). A key matches
`^[a-z][A-Za-z0-9.]{0,63}$`, a value is at most 256 bytes, and a run holds at most 32. They live
as long as the run, including across an engine restart while the game runs.

### `setRunAttribute`

Sets one attribute, or removes it with `null`. Any connection of the run may call it, a companion
too. The answer is the whole map as it now is.

| Param | | |
| :--- | :--- | :--- |
| `key` | required | a key as above |
| `value` | optional | a string of at most 256 bytes, or `null` to remove the key; absent counts as `null` |

```
> {"jsonrpc":"2.0","id":12,"method":"setRunAttribute","params":{"key":"private","value":"true"}}
< {"jsonrpc":"2.0","id":12,"result":{"attributes":{"private":"true"}}}
> {"jsonrpc":"2.0","id":13,"method":"setRunAttribute","params":{"key":"private","value":null}}
< {"jsonrpc":"2.0","id":13,"result":{"attributes":{}}}
```

- A key that breaks the pattern, or would be the 33rd attribute, is `-32000` with `data.code`
  `run.invalidAttribute` and `data.paths` `["/key"]`; a value over 256 bytes is the same with
  `["/value"]`. Paths are JSON Pointers (RFC 6901) into `params`. A wrong type (a `key` that is not a
  string, a `value` that is neither a string nor `null`) is `-32602` as always. Nothing changes.
- Setting the value a key already has, or removing a key that is not there, changes nothing: the
  answer is the map and nobody is told.
- **Rate.** At most 10 `setRunAttribute` a second on one connection (a burst of 10). That limit is
  **in addition to** the run's request budget (100 at once, then 20 a second): a call counts
  against both, and when either has nothing left the answer is `ipc.rateLimited`.
- After the run is over the answer is `ipc.runOver` and the connection closes, as for every method.

### `runAttributesChanged`

```
< {"jsonrpc":"2.0","method":"runAttributesChanged","params":{"attributes":{"private":"true"}}}
```

Sent to **every connection of the run, the one that made the change included**, when the
attributes really change, whoever made the change (a game, a companion or the host). `attributes`
is always the full map, `{}` once the last key is gone. Notifications are in the order of the
changes. It may arrive before or after the answer to the `setRunAttribute` that caused it. Like
any notification it is dropped for a connection whose queue is full; `sessionInfo` gives the
current map. Another run's connections never get it.

### Sync state on arrival

Also since IPC 1.3. When a connection says `hello`, the engine sends it, right after the answer
and before any other notification, the current `syncStateChanged` of each dataset of the run whose
last told state is `syncing`, `error` or `offline`, sorted by dataset name (the wire name, ascending,
bytewise: `achievements`, `configProfiles`, `history`, `library`, `playtime`, `saves`). A `synced`
dataset is the quiet default and is not sent. Each counts in the once-a-second limit of its
dataset, so a [companion](lapis-companion.md) that connects in the middle of a pass sees it. Only
the new connection is told. The order is: the connection is subscribed first, then the snapshot is
taken and sent, then what happened since is forwarded. A change that happens in between arrives
after the snapshot, never before it and never lost, and a notice equal to the one already sent to
that connection for the dataset is dropped, so the new state is told exactly once.

**Where arrival ends.** The engine queues every arrival notice before it reads the connection's
next request, so they all come before the answer to any request sent after `hello`. A client that
needs an exact end sends a request after `hello` (for example `sessionInfo`): when its answer
arrives, the arrival notices are over. At `protocolMinor` 3 and later, a dataset with no arrival
notice by then is **settled** (not syncing, no error), so a client clears any `syncing`, `error` or
`offline` it still shows for it from an earlier connection. Fixture:
`fixtures/ipc/notify-sync-state-on-arrival.json`.

## Friend notices (added in IPC 1.4)

Since 0.1.0-beta.12 (`protocolMinor` 4). A toast of the host would be hidden behind a fullscreen
game, so every connection of every live run is told of the user's friends. They are additive: a
client that does not know them ignores them.

```
< {"jsonrpc":"2.0","method":"friendPresenceChanged","params":{"userId":"hh3rpjmcsavuzcs5hz3t4xmkd24r6c7mb5iwbiqaxcn5g3ftmlzq","displayName":"Ada","online":true,"inGame":{"name":"Example Game"}}}
< {"jsonrpc":"2.0","method":"friendRequestReceived","params":{"displayName":"Ada"}}
```

| Notification | Params |
| :--- | :--- |
| `friendPresenceChanged` | `userId`; `displayName`; `online` (`true`); `inGame.name` while the friend plays a game that is not private |
| `friendRequestReceived` | `displayName`, when known. No `userId`: the request is answered in the host |

- `friendPresenceChanged` is sent **only when a friend comes online or starts a different game**.
  Going offline, stopping to play and a private run are not told. So it is an event to show, not
  the friend's state: a client does not keep a friend list from it.
- `displayName` is the user's nickname for the friend, else the friend's own display name, else
  their fingerprint. It and `inGame.name` are at most 64 bytes, without control and bidirectional
  characters. No canonical id is sent.
- Only a friend is ever online; a blocked user or a request never produces
  `friendPresenceChanged`.
- **Rate:** at most one friend notice a second on a connection. A newer one about the same user
  replaces the one that waits.
- Nothing is sent once the game has exited, while the clean-up keeps its connections open.
- **Gate:** the host's engine setting `friends.toastsInGame` (default `true`); with `false`
  nothing is sent.

Fixtures: `fixtures/ipc/notify-friend-presence-changed.json`,
`fixtures/ipc/notify-friend-request-received.json`.

## Errors

```
< {"jsonrpc":"2.0","id":12,"error":{"code":-32000,"message":"ipc.rateLimited","data":{"code":"ipc.rateLimited"}}}
```

| `code` | Meaning |
| :--- | :--- |
| `-32700` | The line is not JSON (`id` is `null`) |
| `-32600` | Not a request object, a batch, or a second `hello` |
| `-32601` | Unknown method |
| `-32602` | A parameter is missing, of the wrong type or out of bounds |
| `-32000` | Everything else; `data.code` says which, stably |

A message never carries a path, a token or the engine's own error text. Codes under
`-32000`:

| `data.code` | |
| :--- | :--- |
| `ipc.runOver` | The run has ended; the connection closes |
| `ipc.rateLimited` | Too many requests; try again shortly |
| `ipc.tooManyConnections` | The run already has 4; the connection closes |
| `ipc.platformUnknown` | `userIdentity` for a platform the game has nothing to do with |
| `ipc.tooManyAchievements` | Over 10000 different `apiName`s in one run |
| `ipc.tooManyStats` | Over 10000 different stat names for the game on the platform |
| `run.invalidAttribute` | `setRunAttribute` with a bad key, a value over 256 bytes or a 33rd attribute; `data.paths` (IPC 1.3) |

Others are the engine's codes, such as `game.suspendUnsupported` or `engine.shuttingDown`. An
`achievementUnlocked` whose `apiName` is empty or over 256 bytes, that has `current` without
`max` (or the reverse), or a `max` of 0, is `-32000` with `library.invalidAchievement`, not
`-32602`.

## Limits

| | |
| :--- | :--- |
| Connections in all | 32, of which 8 may be before their `hello` |
| Connections per run | 4 |
| Requests per run | 100 at once, then 20 a second; reconnecting buys none |
| `setRunAttribute` | 10 at once, then 10 a second, per connection, and also against the run's requests |
| Run attributes | at most 32 per run; keys of 1 to 64 bytes; values of at most 256 bytes |
| Over the limit | A request gets `ipc.rateLimited`; a notification is dropped |
| `statsUpdated` | 100 entries a call, names of 1 to 256 bytes; 10000 names per game and platform |
| `achievementSummary` | `recent` at most 10, `inProgress` at most 100 |
| `takeSnapshot` | `label` at most 128 bytes |

A connection over the first limit is closed at once. The messages of one connection are
handled one at a time, in order.

**Closing.** When the engine ends a run's connections (the run is over, an `ipc.runOver` was
answered, or the engine shuts down), the lines queued before are still written: it waits for them
to be read for at most 1 second (the linger), and then closes the connection, even if the other end
has not read everything. A client that reads late can lose the end of what it was sent; one that
keeps reading gets it, final notices included. On Windows the engine also flushes the pipe to the
reader (`FlushFileBuffers`) before it disconnects, within that same second. This is defence in
depth for pipes where the OS would otherwise drop data the client has not read yet; it does not
extend the second.

## Reconnecting

A connection ends when its run does, when the engine shuts down, or on the errors above. If
it ends while the game is still running — the engine restarted — connect again to the same
endpoint with the same token, backing off between attempts. An engine that has forgotten the
run, or seen it exit, closes without a word.
