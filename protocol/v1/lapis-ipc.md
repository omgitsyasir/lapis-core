# Lapis local IPC, version 1

How a running game talks to the engine that started it: [JSON-RPC 2.0](https://www.jsonrpc.org/specification)
over a local named pipe or Unix socket. Nothing listens on a network. The shapes of the
messages are also in [`lapis-ipc.schema.json`](lapis-ipc.schema.json).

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
< {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"gameId":"6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11"}}
```

`protocolVersion` is optional; the answer says which version the engine speaks.

A connection speaks for its own game only. No parameter names a game.

## Methods

Every method but `hello` takes `platform`: the store the game speaks for, 1 to 32 of
`a-z`, `0-9` and `-` (upper case is lowered).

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

```
> {"jsonrpc":"2.0","id":2,"method":"userIdentity","params":{"platform":"steam","userId":"76561198000000000","accountId":"39734272","displayName":"Ada"}}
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

## Errors

```
< {"jsonrpc":"2.0","id":8,"error":{"code":-32000,"message":"ipc.rateLimited","data":{"code":"ipc.rateLimited"}}}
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
| Over the limit | A request gets `ipc.rateLimited`; a notification is dropped |

A connection over the first limit is closed at once. The messages of one connection are
handled one at a time, in order.

## Reconnecting

A connection ends when its run does, when the engine shuts down, or on the errors above. If
it ends while the game is still running — the engine restarted — connect again to the same
endpoint with the same token, backing off between attempts. An engine that has forgotten the
run, or seen it exit, closes without a word.
