# Lapis extension sidecar protocol, v1

How the engine runs an extension's program and talks to it. Packaging and integrity are in
[lapis-extension-package.md](lapis-extension-package.md).

Version 1 covers six methods: `acquire`, served by `acquisition:<key>` capabilities,
[`describe`](#describe-host-to-sidecar), [`search`](#search-host-to-sidecar),
[`discover`](#discover-host-to-sidecar) and [`version`](#version-host-to-sidecar), all four served
by `metadata:<namespace>` capabilities, and [`prepare`](#prepare-host-to-sidecar), run for an
overlay pack that sets `overlay.prepare`. A provider that does not know `search`, `discover` or
`version` answers JSON-RPC error `-32601`.

An `acquisition:depot` capability serves the driver key `depot` and any `depot.<variant>` that no
other extension claims exactly. A built-in provider for the key, or for its family (`depot`),
wins over any extension.

## Who is started

Only `entryPoints[0]` of the package that provides the capability, and only if, immediately
before this start, the package is:

- enabled, and won the capability key;
- intact: every file unchanged, as listed (this is checked again for every start);
- a one-shot sidecar's package: never of kind `Overlay`, `Remote` or `Service`, and it has an
  entry point. The exceptions: an `Overlay` pack with `overlay.prepare` is started for
  [`prepare`](#prepare-host-to-sidecar) only, and `Remote` and `Service` extensions run as
  [long-lived sidecars](#long-lived-sidecars-remote) instead;
- reachable: a package with the `server` permission is not started while the server is offline.

The entry point must be a regular file inside the package folder, not a link. It is started
directly, with no arguments. On Unix it needs its execute bit. On Windows, an entry point not
named `*.exe` is refused when `<entry point>.exe` also exists, because Windows would run that file.

**Permissions are not a sandbox.** A started sidecar runs with the player's rights. The
permissions tell the player what to expect before they enable it; nothing enforces them.

A one-shot sidecar is started per operation, as below. `Remote` and `Service` extensions are the
exception: they run for as long as they are enabled and in use, see
[Long-lived sidecars](#long-lived-sidecars-remote).

## Process model

- One process per operation. It is started for one `acquire`, `describe`, `search`, `discover`, `version` or `prepare` and ends with it.
- Working directory: the extension's data folder, `<data root>/extension-data/<id in lower
  case>/`. It persists between operations. The sidecar must not write into its package folder:
  an added or changed file makes the package fail verification.
- Downloaded files go into `stagingDir` and nowhere else.
- The environment is cleared. Only these are set:

  | Variable | Value |
  | :--- | :--- |
  | `PATH` | the host's |
  | `SystemRoot`, `TEMP`, `TMP` | the host's, Windows only |
  | `HOME`, `TMPDIR` | the host's, Unix only |
  | `LAPIS_EXTENSION_ID` | the id in the manifest |
  | `LAPIS_EXTENSION_DATA_DIR` | the data folder |
  | `LAPIS_EXTENSION_CONFIG` | the path of `.lapis/extension-config.json` in the data folder (since 0.1.0-beta.7) |
  | `LAPIS_EXTENSION_SECRETS` | a JSON object `{"<json pointer>": "<value>"}` of the stored secrets, like `{"/webApiKey": "..."}`; only when at least one is stored (since 0.1.0-beta.7) |
  | `LAPIS_EXTENSION_KIND` | the extension's kind, `Remote`; only for a long-lived sidecar (since 0.1.0-beta.9) |
  | `LAPIS_PROTOCOL_VERSION` | `1` |

  A host variable that is not set is not passed.
- `.lapis/extension-config.json` (since 0.1.0-beta.7): the engine writes it into the data folder
  before **every** start and makes it read-only. It holds the extension's config (see
  `configSchema` in [lapis-extension-package.md](lapis-extension-package.md#config)): what the
  player stored, with the schema's defaults filled in and every `format: "secret"` field left
  out; `{}` when the manifest declares no `configSchema` or nothing is stored. Read it, never
  write it. The data folder belongs to the extension (a `config.json` of its own is never
  touched); `.lapis/` inside it is the engine's and must not be written.
  Since 0.1.0-beta.10 the config syncs between devices, so it may carry keys this version of the
  extension does not know or values its schema would refuse (from another device's newer version):
  pass them through and ignore what you do not understand.
- Secrets (since 0.1.0-beta.7) are kept only in the OS keychain (service
  `lapis-extension/<lowercased id>`, account = the field's JSON pointer) and passed in
  `LAPIS_EXTENSION_SECRETS` at each start, never in a file. When the keychain can't be read the
  sidecar starts without them.
- The sidecar and everything it starts are killed together (a job object on Windows, a process
  group on Unix) when the operation finishes, is abandoned or times out. A Unix child that
  leaves the process group escapes this, and must not.

## Framing

JSON-RPC 2.0, one UTF-8 JSON object per line, each ended by `\n` (`\r\n` is accepted).

| Stream | Carries | Limit |
| :--- | :--- | :--- |
| stdin | messages from the host | none |
| stdout | messages from the sidecar, and nothing else | per line, without the newline: 1 MiB for `acquire`, `version` and `prepare`, 8 MiB for `describe`, `search` and `discover` |
| stderr | free-form log lines | lines are cut to 8 KiB |

Every stdout line must be a message. A blank line, other text, a batch array, a request from
the sidecar, a response with an id other than `1`, a second response, or a known notification
with bad params is a protocol error: the sidecar is killed and the operation fails with
`sidecar.protocol`. A last line with no newline is ignored.

Each stderr line appears in the transfer's log, prefixed `[stderr] `.

## Long-lived sidecars (`Remote`)

Since 0.1.0-beta.9. A `Remote` extension (see [lapis-sync.md section 6](lapis-sync.md#6-remote-sidecar-protocol-p4-core-06))
is started once for all its instances and keeps running: one process while the extension is
enabled and has an instance, started again with backoff when it exits, and stopped by
`shutdown`. It is described in `lapis-sync.md`, not here, and differs from the one-shot sidecars in
these points:

- The environment is the one above, plus `LAPIS_EXTENSION_KIND=Remote` (`Service` for a
  [`Service`](#long-lived-sidecars-service)).
- The framing is the one above, except that the host sends requests with increasing integer ids
  (up to 8 in flight, answered in any order), sends `$/cancel` and `shutdown`, and the sidecar may
  send notifications at any time. Its stdout lines may be up to 8 MiB.
- The methods are `initialize`, `configure`, `forget`, `authorize`, `test`, `unlock`, `lock`,
  `status`, `pushOps`, `pullOps`, `hasBlobs`, `putBlob` and `getBlob`, and the notifications
  `authorized`, `remoteChanged`, `statusChanged`, `progress` and `log`.
- `initialize` also carries `hostParams` (since 0.1.0-beta.9): an object the host set with
  `set_extension_host_params`, empty when none, that core never interprets. For a `Remote` its
  members are also top-level members of every `configure` and `authorize` (never replacing
  `remoteId`, `config`, `secrets` or `protocolVersion`). While the sidecar runs, a change is sent
  as the notification `hostParamsChanged {hostParams}` (the whole new object), followed by
  `configure` for every instance; it never restarts the process. A sidecar must not log host params.
- `hostParams` also holds `language` (since 0.1.0-beta.10): the host's BCP 47 language tag, put
  there by the engine and absent while the host has not set one. The names `remoteId`, `config`,
  `secrets`, `protocolVersion` and `language` are reserved: a host may not use them for its own
  members, and `language` is never a member of `configure` or `authorize`. When the language
  changes, every running `Remote` and `Service` process gets `hostParamsChanged {hostParams}` with
  the whole object, without `configure` and without a restart. A host may set params for an
  extension that is not installed yet; they are delivered when it is installed and started.
- **Sidecar-to-engine calls: a `Remote` has none; protocol v1 answers -32601.** (A `Service` has two,
  see [below](#long-lived-sidecars-service).) A request from the sidecar (an
  object with `method` and `id`) is not a protocol error: it is answered with
  `{"jsonrpc":"2.0","id":<same id>,"error":{"code":-32601,"message":"method not found"}}` and the
  process is kept. Later versions add methods additively.
- A response to an id that was never issued, a line that is not JSON and a line over 8 MiB are
  protocol errors: the process is killed and started again.

### Long-lived sidecars (`Service`)

Since 0.1.0-beta.9. A `Service` extension (see [lapis-sync.md section 7](lapis-sync.md#7-service-kind-p4-core-07))
is one process with the same framing, supervision (backoff, crash loop, `shutdown`, 10 s grace)
and limits as a `Remote`. It differs in these points:

- The environment holds `LAPIS_EXTENSION_KIND=Service`.
- `initialize` is `{protocolVersion: 1, kind: "Service", deviceId, engineVersion, hostParams}`:
  there is no `remoteIds` member, because a `Service` has no instances. It answers
  `{protocolVersion: 1}`; any other version fails the start for good. The engine sends nothing
  else after it: there is no `configure`.
- The method set is the extension's own. The host sends a request whenever an application calls
  `extension_call(id, method, params)`; the method may be any name except `initialize`,
  `shutdown` and names starting with `$/`, `params` is an object, and the result (or the error,
  `-32000` with `data.code`, `-32601` for a method the sidecar does not have) goes back to the
  caller unchanged. A call that is not answered in 60 s is given up with `$/cancel`.
- Every notification the sidecar sends, whatever its name, is forwarded to the application as
  `extensionNotification {id, method, params}` (at most 20 a second and 64 KiB of params for the
  extension; the rest is dropped), except `log`, which only reaches the engine log. `progress`
  during a call is forwarded the same way.
- Since 0.1.0-beta.10 the engine sends the notification `event` with params `{type, ...}` for the
  names the manifest lists in `service.events` (see [Events](#events-engine-to-service)), and the
  service may make two requests of the engine (see [Requests](#requests-service-to-engine)). Both
  need the `library` permission. A sidecar must ignore `event` types it does not know.
- Host params reach it in `initialize.hostParams` and `hostParamsChanged`, as for a `Remote`,
  `language` included: the host's BCP 47 language tag, put there by the engine, absent while the
  host has none. A language change sends `hostParamsChanged` and never restarts the process.
  Core does not log host params.
- It restarts (shutdown, then `initialize`) when its config or secrets change, and stops when it
  is disabled, uninstalled, updated or the engine closes.

#### Events (engine to `Service`)

Since 0.1.0-beta.10. A `Service` whose manifest lists the `library` permission gets
`{"jsonrpc":"2.0","method":"event","params":{"type":"<name>", ...}}` for each type in its
`service.events` that the engine knows, and only for runs on this device. Timestamps are Unix
milliseconds, integers, in members whose names end in `Ms`. Without `library` nothing is sent.
Fixtures: [`sidecar/service-events/`](fixtures/sidecar/service-events).

| `type` | Other params |
| :--- | :--- |
| `runStarted` | `gameId`, `runId`, `pids` (u32 array), `startedAtMs`, `attributes` (string map) |
| `runPidsChanged` | `gameId`, `runId`, `pids`: the full current set of processes the engine tracks for the run (the launched process and its descendants), whenever it changes; looked at every 2 s. The first process is often a stub: `runStarted.pids` is not final |
| `runEnded` | `gameId`, `runId`, `endedAtMs`, `sessionSeconds` |
| `runAttributesChanged` | `gameId`, `runId`, `attributes`: the full map after the change |
| `richPresence` | `gameId`, `runId`, `platform`, `status?`, `fields` (string map): the full current map as the game set it, empty when cleared; core does not localize or expand it |
| `achievementUnlocked` | `gameId`, `apiName`, `displayName?` (from the stored definition, absent without one), `unlockedAtMs`, `source?` |
| `statsUpdated` | `gameId`, `platform`, `stats` |
| `gameChanged` | `gameId`: the game record changed (a local edit or a merge) while a run is live; read `getGame` again |
| `gameExtensionSettingsChanged` | `gameId`: only the receiving extension's own settings for the game |

- Every type except `runStarted`, `runEnded` and `runPidsChanged` is sent only while the game has a
  run on this device.
- At most 20 events a second per service. `richPresence`, `statsUpdated` and `runPidsChanged` are
  coalesced to the latest while queued for the same game; `runStarted` and `runEnded` never are,
  and the rate limit never drops them.
- At most 1024 events wait per service. Beyond that every event except `runStarted` and `runEnded`
  is dropped. Once delivery catches up, and before any newer event, the service gets
  `event {type: "eventsDropped", count}` (always, whether or not it lists the name): its state may be
  stale, so it calls `getGame` again and waits for the next `richPresence`.
- **Catch-up.** A service that starts while runs are live gets, right after `initialize` and before
  anything else, a `runStarted` for each (current pids and attributes, the original `startedAtMs`),
  then that run's latest `richPresence` if there is one and the service lists it. A restart repeats it.

#### Requests (`Service` to engine)

Since 0.1.0-beta.10. Two methods, for a `Service` with the `library` permission; at most 20 a
second per service, else `-32000` with `data.code` `extension.rateLimited`. Any other method, and
any request without `library`, is answered `-32601`. Missing or ill-typed params are `-32602`.
Engine errors are `-32000` with their stable `data.code` (`game.notFound`,
`engine.invalidLanguageTag`). Core never logs params or results. Fixtures:
[`sidecar/service-requests/`](fixtures/sidecar/service-requests).

`getGame {gameId}` returns the game as the library shows it. A member with no value is absent,
never `null`:

| Member | Contents |
| :--- | :--- |
| `gameId`, `title` | the effective title; `sortTitle` only when it differs from the title |
| `platform?` | the first platform of the metadata |
| `tags`, `collections` | string arrays |
| `links` | `{kind, label?, url}`: `store` and `website` from the metadata, `other` (with `label`) for the player's own links; `wiki` and `community` are reserved, and an unknown `kind` is ignored |
| `providerIds` | `{<metadata namespace>: <id>}` |
| `artwork` | `cover`, `hero`, `icon`, `logo`, each `{url?, path?}` (the remote URL the metadata gave, and the local file as an absolute path) |
| `playtime` | `{totalSeconds, sessionCount, lastPlayedAtMs?}`: the stored total, which excludes the live run (add `runStarted.startedAtMs` to now yourself) |
| `achievements` | `{unlocked, total}` |
| `device` | `{deviceId, name}` of this device |
| `settings` | the effective game extension settings of the caller, and only of the caller |

`getPresenceText {gameId, language}` (BCP 47) returns the text tables of the first provider of the
game that has tokens, as `{provider, format, language, tokens, fallback?, fetchedAtMs,
maxAgeSeconds}` (`provider` is the metadata namespace) or `null`. The engine asks the providers of
the game's `providerIds` in registry order; a provider that answers `-32601`, fails, or breaks
a limit counts as no result. See [`presenceText`](#presencetext-host-to-sidecar) for the cache: an
answer is served from it at once, even an expired one, which is refreshed in the background; only
the first fetch of a key waits, at most 10 s, and then answers `null` and lets the fetch finish
into the cache.

#### Friends (`Service` with `friends`)

Since 0.1.0-beta.12. The friend transport is the enabled, running `Service` whose manifest holds
the permission `friends` (with `network`, `service.start: open`, `provides: ["service:friends"]`).
With several, the lowest extension id carries, the others are not heard and the diagnostic
`friends.transportConflict` is logged once. The engine is the only sender: `extension_call`
refuses every method starting `friend.` with `extension.callNotAllowed`. A transport id is
`{kind, id}` ([protocol §5](lapis-identity.md)). `message` is at most 47,104 bytes of a
core-signed message in standard base64, which the sidecar never reads; the engine pads it and
takes it padded or not. Fixtures: [`sidecar/friends/`](fixtures/sidecar/friends).

| Method (engine to sidecar) | Params | Result |
| :--- | :--- | :--- |
| `friend.pairStart` | `ttlSeconds` | `{pairing}`, a string the engine puts in the invite and does not read |
| `friend.pairAccept` | `pairing` | `{transport}`: paired, with the inviter's transport |
| `friend.send` | `userId`, `transportIds`, `message`, `ttlSeconds?`, `scope` | `{results: [{transport, state}]}`, one for each transport, `state` `delivered`, `queued` or `unreachable` |
| `friend.forgetPeer` | `transport` | `{removed}` |

- `friend.send` means all of the transports. The sidecar holds a message for a device that is not
  there only when `ttlSeconds` is given (at most 604800). `scope` is always sent: `friend`.
  `own` is for the user's own devices and is not sent since 0.1.0-beta.12; the sidecar never
  sends `own` to a peer that is not `full` or `admin` and reports it `unreachable`. It bounds the whole call to 45 s; the engine gives it up
  after 60 s. The engine has one call in flight for each `userId` and at most 8 at once.
- `friend.forgetPeer` removes the peer only when its role is `restricted`; any other peer gives
  `removed: false`. The engine asks at once after a removal or a block, never for a transport of
  this device, nor, unless pairing gave it, for one that another friend or request of this user
  names, and never for a request the user declined or blocked unless pairing gave the transport.
- The engine sends no `cause` since 0.1.0-beta.12; the sidecar drops what is queued and removes
  the peer at once. A `deferred` member of an answer is not read. A call with no answer, or an
  error, is not made again. A sidecar answers a call for a peer it does not know with
  `removed: false`.

| Notification (sidecar to engine) | Params |
| :--- | :--- |
| `friend.received` | `transport`, `message` |
| `friend.peerSeen` | `transport`, `online`, `lastSeenAtMs?` |
| `friend.transportIds` | `ids`: every transport id of this device, after `initialize` and on each change |

They are never forwarded as `extensionNotification` and do not count against its limit. The
engine takes them in order, at most 256 waiting; more are dropped. What the sidecar wrote before
the answer to a call is taken in before the engine uses the answer, so `friend.transportIds`
sent before a `friend.pairStart` or `friend.pairAccept` answer is in this device's certificate.
The set must keep the certificate payload within 448 bytes; a larger one is refused and the
device keeps its certificate.

`friend.peerSeen` says whether a peer is connected now: send it on each change, and after a
start for the peers already connected, since the engine drops what it knew when the sidecar
stops. `lastSeenAtMs` is not read. A `delivered` result of `friend.send` and a `friend.received`
tell the engine that the transport can be reached.

An error is `{code, message, data: {code, retryable}}`:

| `data.code` | JSON-RPC code | The engine |
| :--- | :--- | :--- |
| `friends.bad-request` | -32602 | `friends.transportFailed` |
| `friends.too-large` | -32000 | `friends.transportFailed` |
| `friends.pair-failed` | -32000 | `friends.transportFailed` |
| `friends.pair-rejected` | -32000 | `invite.invalid` on `accept_invite` |
| `friends.unavailable` | -32000 | `friends.transportFailed` |
| `friends.busy` | -32000 | `friend.send` is tried once more after 1 s |

`friends.transportFailed` carries `data` `{code, retryable}`. A failed `friend.send` answers no
call of the host; it is written to the engine's log as `friends.transportFailed`, at most once a
minute, with the code and never with the message or whom it was for.

## `acquire` (host to sidecar)

The first line on stdin, always with id `1`.

```json
{"jsonrpc":"2.0","id":1,"method":"acquire","params":{ ... }}
```

| Param | Type | Meaning |
| :--- | :--- | :--- |
| `protocolVersion` | integer | `1` |
| `capability` | string | the capability being used, e.g. `acquisition:depot` |
| `jobId` | string | the transfer's UUID; the same across attempts |
| `canonicalId` | string | the game, e.g. `steam:70` |
| `title` | string | the game's name |
| `stagingDir` | string | absolute; exists; where the game's files go |
| `dataDir` | string | absolute; the data folder |
| `driverState` | string or null | what the sidecar last saved with `driverState` |
| `attempt` | integer | counts tries of this job |
| `mode` | string, optional | `"delta"` when the job updates the game's existing install folder in place; omitted for a fresh install. |
| `existingInstallDir` | string, optional | absolute, read-only folder of the game's current install; present with `mode: "delta"`. The sidecar may copy from it but never writes into it. |
| `installedVersion` | object, optional | the build the host recorded: `{buildId?, branch?, depots?: [{depotId, manifestId?}]}`; absent when unknown. |

The three delta fields are additive and optional: a sidecar that does not know them ignores
them, and a host that does not send them gives the same behavior as before. A delta update is
still an ordinary acquire: only `stagingDir` is delivered and committed.

`stagingDir` may hold files from an earlier, interrupted attempt. Continue from them.

## Notifications (sidecar to host)

Send any number, in any order, before the response. Unknown methods are ignored.

| Method | Params | Meaning |
| :--- | :--- | :--- |
| `progress` | `{"bytesDone": u64, "bytesTotal"?: u64, "bytesPerSecond"?: number}` | the latest totals, not increments |
| `log` | `{"line": string}` | a line for the transfer's log; cut to 8 KiB; the newest 50 lines are kept |
| `driverState` | `{"state": string}` | opaque detail handed back on a resume; replaces the last one |

## `cancel` (host to sidecar)

```json
{"jsonrpc":"2.0","method":"cancel"}
```

Sent at most once, when the transfer is paused, cancelled or the engine shuts down. The
sidecar should save its `driverState`, then respond (with a result if it finished anyway, else
an error) and exit. After the grace period (10 s by default) the whole tree is killed. The
engine may give up sooner and kill it without waiting, so save `driverState` as you go.

## Response (sidecar to host)

Exactly one, with id `1`. The host then closes stdin, and the sidecar should exit. It has the
grace period to do so before it is killed. Its exit status does not matter once it has
responded.

### Result

```json
{"jsonrpc":"2.0","id":1,"result":{"expectedTreeHash":"tree:blake3:<64 hex>","content":{}}}
```

- `expectedTreeHash` (optional): the [lapis-tree-v1](lapis-tree-v1.md) root the staged files
  should have. The install fails if they differ. A hash the job already had takes precedence.
- `content` (required object): what came with the files. Every member is optional.
  - `actions`: ways to start the game, `{name, executable, arguments?: [string], workingDir?,
    isPrimary?, os?: ["windows"|"linux"|"macos"], runtime?: "native"|"wine"|"proton",
    env?: {name: value}, id?, kind?, arch?, branch?, requiresDlc?}`. `executable` is relative to
    the install folder.
    - `executable` and `workingDir` must be relative paths inside the install, as for `describe`,
      and `env` must be empty. The executable must be a regular file, not a link, among the
      delivered files. Otherwise the transfer fails with `delivery.invalidAction`, not retryable.
    - `id`: unique among the actions; one is made from the name if missing or repeated.
    - `kind`: `"game"` (default), `"tool"`, `"config"`, `"server"`, `"editor"` or `"other"`. Only
      `game` actions are started without the player picking one.
    - `arch`: `"x86"`, `"x64"` or `"arm64"`; leave it out if it doesn't matter.
    - `branch`: the only branch the action is for.
    - `requiresDlc`: the canonical id of a DLC the player must own, e.g. `"steam:71"`.
  - `roms`: `{path, system, label?, region?, discNumber?, sizeBytes?, blake3?}`.
  - `savePaths`: `{path, kind?: "File"|"Registry", os?: [...], workingDir?, isRegex?,
    include?: [string], recursive?, store?}`.
    - `include`: patterns over file names (`*` any run, `?` one character) that pick the saves in
      the folder; leave it out for the whole tree. At most 64, each 1 to 255 characters, without
      `/`, `\` or a `{Store...}` token. A rule with a bad pattern is not used.
    - `recursive`: `include` also matches in subfolders.
    - `store`: the platform whose account fills the tokens, e.g. `"steam"`; by default the
      namespace of `canonicalId`.
    - `path` and `workingDir` may hold `{StoreUserId}` and `{StoreAccountId}`, which the engine
      fills with the player's ids on that store. Don't send the ids themselves.
  - `version`: which build the files are, `{buildId?, branch?, label?, updatedAt?}`. No `branch`
    means the store's default one; `updatedAt` is RFC 3339.

  A few optional members are read leniently, so that one of them can't lose the delivery: an
  unknown or non-string action `kind` reads as `"other"`, an invalid `arch` or `requiresDlc` is
  dropped from its action, `null` for any of the three counts as absent, and a `version` that
  doesn't parse is ignored. Everything else must be well typed, or it is a protocol error.

### Error

```json
{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"no seeds",
 "data":{"code":"torrent.no-seeds","retryable":true,"action":"Try again later."}}}
```

(Shown wrapped; on the wire it is one line.)

| Field | Meaning |
| :--- | :--- |
| `code` | required by JSON-RPC; any integer; only `-32601` is read, see below |
| `message` | shown to the player; cut to 8 KiB |
| `data.code` | stable, machine-readable; must match `^[a-z0-9][a-z0-9._-]{0,63}$`, else it becomes `sidecar.error` |
| `data.retryable` | whether trying again can help; default `false` |
| `data.action` | optional: what the player can do about it; cut to 8 KiB |

## `describe` (host to sidecar)

Asks what the sidecar knows about one game. It is the only line the host sends, apart from
`cancel`, and has id `1`.

```json
{"jsonrpc":"2.0","id":1,"method":"describe","params":{ ... }}
```

| Param | Type | Meaning |
| :--- | :--- | :--- |
| `protocolVersion` | integer | `1` |
| `capability` | string | e.g. `metadata:steam`, after the namespace of the game's canonical id |
| `canonicalId` | string | the game, e.g. `steam:70` |
| `title` | string | the game's name |
| `language` | string | BCP 47, the language wanted for texts, e.g. `en` |
| `stagingDir` | string | absolute; exists and is empty; where image files go |
| `dataDir` | string | absolute; the data folder |

`progress`, `log` and `driverState` notifications are accepted and thrown away; they still count
as output for the idle timeout. An error response is the same as for `acquire`.

### Description

The `result` is one object, on one line. Every member is optional, unknown members are ignored,
and there is no way to send launch scripts. Leave out what you don't know: an omitted member
blanks nothing.

| Member | Contents |
| :--- | :--- |
| `metadata` | `sortTitle`, `description` and `shortDescription` (plain text), `developers`, `publishers`, `genres`, `tags`, `platforms`, `categories`, `engine`, `releasedOn`, `singleplayer`, `multiplayerModes`, `storeUrl`, `website`, `protection`, `ratings`, `controllerSupport`, `compatibility`, `languages`, `ageRating`. `notes`, `collections`, `source` and `fetchedOn` are ignored |
| `artwork` | images, `{kind, file?, thumbFile?, remoteUrl?, thumbUrl?, streamUrl?, streamKind?, title?, sortOrder?}`; `kind` is `Poster`, `Hero`, `Logo`, `Header`, `Icon`, `Screenshot`, `Video` or `Other`. Each needs a `file`, `remoteUrl` or `streamUrl` |
| `actions` | as in the [result of `acquire`](#result), with the same leniency |
| `savePaths` | as in the result of `acquire` |
| `savePathHints` | since 0.1.0-beta.8: `[{rule, reason}]`, `rule` a save path rule exactly as `set_save_paths` takes it, `reason` text of at most 256 bytes; at most 32. Stored on the game as suggestions (`GameEntity.suggestedSavePaths`), never applied. See [hints](#hints) |
| `configPathHints` | since 0.1.0-beta.8: `[{rule, reason}]`, `rule` a config path rule `{path, snapshot?}` exactly as `set_config_paths` takes it; at most 32. Stored as `GameEntity.suggestedConfigPaths`, never applied |
| `availableVersion` | `{buildId?, branch?, label?, updatedAt?}`, the newest build on offer; ignored if it doesn't parse |
| `dlc` | `{canonicalId?, name, description?, sizeBytes?, releasedOn?, header?}`; `header` is an image |
| `achievements` | `{apiName, name, description?, hidden?, globalPercent?, icon?, iconLocked?}`; `icon` and `iconLocked` are images |
| `logo` | `{file?, remoteUrl?}`; the title logo; needs a `file` or `remoteUrl` |
| `screenshots` | `[{full, thumb?}]`; `full` and `thumb` are `{file?, remoteUrl?}`, each needing a `file` or `remoteUrl`; at most 64, extras are dropped and reported |
| `trailers` | `[{name?, poster?, webm?, mp4?, hls?}]`; `poster` is `{file?, remoteUrl?}`; at most 16, each with at least one stream; streams are `http://` or `https://` addresses and are never downloaded |

Older providers may omit `logo`, `screenshots` and `trailers`; each then reads as absent or empty.
Their images need no `kind`: the host treats them as a logo, screenshots and trailer posters.

The `kind` of a `header` or an icon is required like any image's, and then ignored.

### Rules

The description is not trusted. It is checked as a whole before anything is copied or written,
and one breach refuses all of it:

- **Image files.** `file` and `thumbFile` are `/`-separated paths below `stagingDir`, without
  `..`, of files that exist and are really inside it (a link may not lead out). PNG, JPEG, WebP,
  GIF or ICO up to 64 MiB; a `Video` may also be MP4 or WebM up to 2 GiB. The same image rules
  apply to the files of `logo`, `screenshots` and trailer `poster`s; video files are not accepted
  for them.
- **Addresses.** `remoteUrl`, `thumbUrl`, `streamUrl`, `storeUrl` and `website` start with
  `http://` or `https://` and hold no control characters; an empty string counts as absent. The
  engine downloads nothing. A trailer's `webm`, `mp4` and `hls` follow the same rule, and a trailer
  without any stream refuses the description.
- **Actions.** At most 64. `executable` and `workingDir` are relative, inside the install folder
  (a leading `./` is fine; `workingDir` may be `.` or empty, or end with `/`). `env` must be empty.
- **Save paths.** At most 256. `path` and `workingDir` don't start with `/` or `\`, hold no `:`
  and have no `..` segment: use `{InstallDir}`, `%APPDATA%`, `~` and the like.
- **Counts.** At most 64 screenshots and 16 trailers (more are cut to the first ones, the rest
  are skipped and the player is told), 256 artwork images, 4096 DLC and 10000 achievements. DLC need a name and
  achievements an `apiName` and a name, without repeats of a canonical id or `apiName`; a
  `globalPercent` is from 0 to 100.

A save path that would take in far more than one game keeps is dropped without refusing the
rest, and the player is told: one whose part below `{InstallDir}`, `%NAME%`, `$NAME` or `~` (or
the whole of a relative path) is empty, `AppData`, `AppData/Roaming`, `AppData/Local`,
`AppData/LocalLow`, `Documents`, `Documents/My Games`, `Saved Games`, `Desktop`, `Downloads`,
`Pictures`, `Videos`, `Music`, `Movies`, `.config`, `.local`, `.local/share`, `.local/state`,
`.cache`, `Public`, `Public/Documents` or `ProgramData`, ignoring case. Since 0.1.0-beta.8 an
anchor is first replaced by the folder it stands for (`%APPDATA%` is `AppData/Roaming`,
`%LOCALAPPDATA%` `AppData/Local`, `%LOCALLOW%` `AppData/LocalLow`, `%DOCUMENTS%` `Documents`,
`%SAVEDGAMES%` `Saved Games`, `%PUBLIC%` `Public`, `%PROGRAMDATA%` `ProgramData`,
`$XDG_DATA_HOME` `.local/share`, `$XDG_CONFIG_HOME` `.config`, `$XDG_STATE_HOME` `.local/state`,
`$XDG_CACHE_HOME` `.cache`, any other `$XDG_*_HOME` nothing). So these are too wide: bare
`%DOCUMENTS%`, `%DOCUMENTS%/My Games`, `%SAVEDGAMES%`, `%LOCALLOW%`, `%PROGRAMDATA%`, `%PUBLIC%`,
`%USERPROFILE%/Documents/My Games`, and `$XDG_*_HOME` alone; deeper folders such as
`%DOCUMENTS%/My Games/Foo` or `%PUBLIC%/Documents/Steam/CODEX/*` are not. The same list is
enforced by `set_save_paths`, `set_config_paths` and `set_achievement_sources`.
Outside the install folder a leading `OneDrive` or `OneDrive - <name>` is set aside first, so
`OneDrive/Documents` is as wide as `Documents`. The install folder itself is allowed with an
`include`.
`workingDir` counts: a `path` that starts with none of those is judged joined to it.
A rule with a Windows short name (`DOCUME~1`) anywhere in `path` or `workingDir` is dropped
too, since it can stand for any folder.
The list, the anchor mapping and judged examples are published as
[`fixtures/rules/too-wide.json`](fixtures/README.md#too-wide-rules) (since 0.1.0-beta.9); core's
tests hold it to the engine, so compare against it rather than a copy.

`actions` and `savePaths` are only written for a game that is installed here.

#### Hints

`savePathHints` and `configPathHints` are checked one hint at a time and **never refuse the
description**. A hint is dropped when:

- it doesn't parse as `{rule, reason}`, or `reason` is blank or longer than 256 bytes;
- its `path` (or a save rule's `workingDir`) starts with `/` or `\`, holds `:` or has a `..`
  segment, as for `savePaths`;
- it fails the checks of its setter: too wide (the list above), a bad pattern, or, in a config
  rule, a `{Store…}` token (config rules may not use them);
- it repeats an earlier hint of the same member, or it is past the 32nd.

Each dropped hint is listed in the refresh's `skipped` as `savePathHints:<path>` or
`configPathHints:<path>` (`<index>` when no path could be read), and one warning diagnostic
`metadata.hintsDropped` gives their count. The hints kept are stored on the game, whether it is
installed or not, with the reason `<capability key>: <reason>`, replacing what was stored only
for a member that is present: an omitted member keeps the stored hints, `[]` clears them. A hint
equal to a rule the game already holds is not suggested. A rule whose anchor doesn't exist on
this OS (`$XDG_CONFIG_HOME` on Windows, `%APPDATA%` on Linux outside a prefix) simply matches
nothing, without a diagnostic.

### Cancel

`cancel` is sent when the player cancels the refresh or the engine shuts down. Whatever the
sidecar answers then, nothing is written; it may simply exit.

## `search` (host to sidecar)

Asks a metadata provider for games matching a text. It is the only line the host sends, apart
from `cancel`, and has id `1`.

```json
{"jsonrpc":"2.0","id":1,"method":"search","params":{ ... }}
```

| Param | Type | Meaning |
| :--- | :--- | :--- |
| `protocolVersion` | integer | `1` |
| `capability` | string | e.g. `metadata:steam` |
| `query` | string | what to look for; not empty, at most 200 characters |
| `limit` | integer | 1 to 50: the most candidates wanted |
| `language` | string | BCP 47, the language wanted for texts, e.g. `en` |
| `dataDir` | string | absolute; the data folder |

The `result` is one object, on one line:

```json
{"candidates":[{"canonicalId":"steam:70","title":"Half-Life","releaseYear":1998,"tags":["FPS"],
 "artwork":{"capsuleUrl":"https://...","coverUrl":"...","headerUrl":"...","heroUrl":"..."},
 "shortDescription":"..."}]}
```

| Member | Contents |
| :--- | :--- |
| `canonicalId` | required; the game's canonical id, in the namespace of the capability |
| `title` | required; plain text |
| `releaseYear` | optional integer |
| `tags` | optional array of strings |
| `artwork` | optional; each of `capsuleUrl`, `coverUrl`, `headerUrl` and `heroUrl` is optional and an address, never a file |
| `shortDescription` | optional plain text |

Unknown members are ignored. `progress`, `log` and `driverState` are accepted and thrown away,
and an error response is the same as for `acquire`.

### Rules

The answer is not trusted. Unlike `describe`, a bad item is dropped and the rest kept:

- **Refused.** Only a result of the wrong shape: not an object, `candidates` (or, for `discover`,
  `groups`) not an array, or an item that is not an object. It fails with `sidecar.protocol`.
- **Candidates.** One is dropped when its `canonicalId` is missing, does not parse or has another
  namespace than the capability's, or when its `title` is empty after trimming. A repeated
  `canonicalId` keeps the first. At most `min(limit, 100)` are kept.
- **Texts.** `title` is trimmed and cut to 256 characters, `shortDescription` to 1024 (empty means
  absent). At most 32 `tags`, each trimmed, not empty, cut to 64 characters. A `releaseYear`
  outside 1900 to 2200 is ignored.
- **Addresses.** Every address starts with `http://` or `https://` (any case), holds no control
  character and has at most 2048 bytes. One that does not is removed on its own; the item stays.
  The engine downloads nothing.

### Cancel

`cancel` is sent when the player cancels or the engine shuts down. Whatever the sidecar answers
then, nothing is used; it may simply exit.

## `discover` (host to sidecar)

Asks for the provider's tags, or for the games of one tag. Sent and answered like `search`, with
id `1`.

| Param | Type | Meaning |
| :--- | :--- | :--- |
| `protocolVersion` | integer | `1` |
| `capability` | string | e.g. `metadata:steam` |
| `mode` | string | `tags` or `byTag` |
| `tagId` | string | only for `byTag`: an `id` from an earlier `tags` result |
| `limit` | integer | only for `byTag`: 1 to 50 |
| `language` | string | BCP 47 |
| `dataDir` | string | absolute; the data folder |

The result of `byTag` is the same as the result of `search`, with the same rules. The result of
`tags` is:

```json
{"groups":[{"id":"moods","title":"Moods","kind":"mood",
 "tags":[{"id":"cozy","name":"Cozy","gameCount":120,"artUrls":["https://..."]}]}]}
```

| Member | Contents |
| :--- | :--- |
| group `id`, `title` | required |
| group `kind` | `mood`, `genre` or `other`; anything else reads as `other` |
| group `tags` | required array |
| tag `id`, `name` | required |
| tag `gameCount` | optional integer |
| tag `artUrls` | optional array of addresses |

Rules, as for `search`: a group or tag whose `id` does not match `^[A-Za-z0-9._:-]{1,128}$`, or
whose title or name is empty after trimming, is dropped; so is a group left with no tags. Titles
and names are cut to 128 characters. At most 64 groups and, in all of them, 500 tags are kept (the
later ones are dropped). Of `artUrls`, the addresses that fail the rule above are removed and at
most 4 are kept. Cancel is as for `search`.

## `version` (host to sidecar)

Asks a metadata provider for the latest build id of one game. Sent and answered like `search`,
with id `1`. The method reports a build id only: the host never downloads anything through it
and never sends or accepts credentials, manifests or depot keys.

| Param | Type | Meaning |
| :--- | :--- | :--- |
| `protocolVersion` | integer | `1` |
| `capability` | string | e.g. `metadata:steam` |
| `canonicalId` | string | the game, in the namespace of the capability |
| `branch` | string | omitted for the store's default branch |
| `dataDir` | string | absolute; the data folder |

The `result` is one object, on one line (schema:
[lapis-version.schema.json](lapis-version.schema.json)):

```json
{"buildId":"12345678","branch":"public","depots":[{"depotId":"71","manifestId":"7446"}]}
```

| Member | Contents |
| :--- | :--- |
| `buildId` | required; 1 to 64 characters of `A-Za-z0-9._-` (not only digits: the contract is store-agnostic) |
| `branch` | optional; same characters, 1 to 64 |
| `depots` | optional array of `{depotId, manifestId?}`, ids as digit strings of 1 to 20 digits; opaque, only recorded |

Unknown members are ignored.

### Rules

- **Refused.** A result that is not an object, or whose `buildId` is missing, not a string or
  invalid. It fails with `sidecar.protocol`.
- **Dropped.** An invalid `branch` is ignored. `depots` that is not an array reads as empty; a
  depot that is not an object, has an invalid `depotId` or repeats an earlier `depotId` is
  dropped, and an invalid `manifestId` is ignored. At most 256 depots are kept.
- **Unsupported.** `-32601` means the provider has no `version`; the engine reports
  `version.unsupported`.
- The canonical id must have the capability's namespace; the host refuses to start otherwise.

### Cancel

As for `search`.

## `presenceText` (host to sidecar)

Since 0.1.0-beta.10. Asks a metadata provider for the localized texts it has for one game, so that
a `Service` can word what the player is doing in the host's language. Sent and answered like
`describe`, with id `1`, and only to the extension that provides `metadata:<namespace>`.

| Param | Type | Meaning |
| :--- | :--- | :--- |
| `protocolVersion` | integer | `1` |
| `capability` | string | e.g. `metadata:example` |
| `externalId` | string | the provider's own id for the game (the part of the canonical id after the namespace) |
| `language` | string | BCP 47, the language asked for |
| `dataDir` | string | absolute; the data folder |

The `result` is one object, on one line:

```json
{"format":"plain","language":"de-DE","tokens":{"menu":"Hauptmenue"},"fallback":{"language":"en","tokens":{"menu":"Main menu"}},"fetchedAtMs":1766000000000,"maxAgeSeconds":3600}
```

| Member | Contents |
| :--- | :--- |
| `format` | required; opaque to core: the provider's word for how tokens are to be used |
| `language` | the language of `tokens` |
| `tokens` | token name to text; absent reads as empty |
| `fallback` | optional `{language, tokens}` (usually English) for tokens missing from `tokens` |
| `fetchedAtMs` | when the provider fetched it, Unix milliseconds; kept as given (absent is 0) |
| `maxAgeSeconds` | optional; how long the engine keeps it: absent is 86400, 0 is allowed, more than 7 days is 7 days |

Unknown members are ignored. Fixtures: [`sidecar/presenceText/`](fixtures/sidecar/presenceText).

### Rules

- **Limits.** At most 4096 tokens per table, names of at most 128 bytes, values of at most 1024
  bytes, and 1 MiB for the whole result. A result over a limit, a token value that is not a string,
  or a missing `format` is treated as empty: no tokens, and still cached (see below).
- **No result.** An answer with no tokens in `tokens` and none in `fallback` is empty. A service
  asking for a game takes the first provider whose answer is not empty.
- **Unsupported.** `-32601` means the provider has no `presenceText`; it counts as no result and
  nothing is cached, so a later update of the provider is picked up. Any other failure also counts
  as no result and caches nothing.
- **Cache.** The engine keeps each answer in `records.db`, on this device only and never synced,
  per (metadata namespace, `externalId`, `language`; the namespace and language ignoring case), for
  `maxAgeSeconds` counted by its own clock from when it stored the answer. An empty answer is kept
  too, as a negative result. One fetch runs at a time per key; later callers wait for it. An expired
  entry is served at once (stale-while-refresh) while one refresh runs in the background, and a
  refresh that fails keeps the stale entry. Only a first fetch is waited for, at most 10 s.
- Every string of an answer is scrubbed of the extension's secrets before it is stored or passed on.

### Cancel

As for `describe`.

## `prepare` (host to sidecar)

Since 0.1.0-beta.8. Asks an overlay pack for files made for one game, before each launch of a
game the pack is bound to. They are laid over the game with the pack's own files.

**Who is started.** A pack of kind `Overlay` whose manifest sets `overlay.prepare: true`
(schema version 2). Its program is `entryPoints[0]` of the package installed for this
platform: packages are per platform (`lapis-extension-<platform>.zip`), so every platform
package of such a pack declares one, e.g. `lapis-emu-prepare.exe` in the `windows-x86_64`
package and `lapis-emu-prepare` in the `linux-x86_64` one. The other checks of
[Who is started](#who-is-started) apply: enabled, intact, a regular file inside the package.

**Process model.** As for every method: one request (id `1`) per process, then the host
closes stdin and the sidecar exits. The whole run, from the start to the end of the process
tree, may take **30 s**; then the tree is killed and the run fails. There is no `cancel`.

```json
{"jsonrpc":"2.0","id":1,"method":"prepare","params":{ ... }}
```

| Param | Type | Meaning |
| :--- | :--- | :--- |
| `protocolVersion` | integer | `1` |
| `dataDir` | string | absolute; the data folder |
| `gameId` | string | the game's record UUID |
| `canonicalId` | string | the game, e.g. `steam:70` |
| `title` | string | the game's name |
| `installDir` | string | absolute; the game's folder. **Never write into it.** |
| `stagingDir` | string | absolute; exists and is empty; where the files go |
| `targetDirs` | array of string | relative, `/`-separated folders holding the files the pack's replace rules match; `""` is `installDir` itself |
| `metadata` | object | the game's metadata, as the engine's `GameMetadata` DTO |
| `achievements` | array | `{apiName, name, description?, hidden, iconPath?, unlockedAt?}`; `iconPath` is the absolute path of the cached icon, `unlockedAt` an RFC 3339 time when unlocked on any device |
| `stats` | array | `{apiName, type: "int" \| "float" \| "avgrate", default?}`; empty until a provider supplies definitions |
| `dlc` | array | `{canonicalId, storeId?, name?, owned}` for each DLC with a canonical id; `storeId` is its key when it is on the game's own store |
| `language` | string | omitted unless set; the host's UI language as a BCP 47 tag (setting `host.language`); map it to store names yourself |
| `storeIdentity` | object | omitted unless set; `{platform, userId, accountId, displayName}`, the identity the player set for the namespace of `canonicalId` (never one a game reported) |

Sidecars must ignore params they don't know: the host may add some without a protocol bump.

The `result` names the files written, relative to `stagingDir` (and so to `installDir`):

```json
{"files":["bin/steam_settings/configs.user.ini","bin/steam_appid.txt"]}
```

Unknown members are ignored.

### Rules

- Each path must be a safe relative path (`/`-separated, no `..`, not absolute, not into
  `.lapis-vanilla/`), lie below one of `targetDirs` (compared ignoring ASCII case; a file
  directly in a target folder is fine), name a regular file in `stagingDir` reached through no
  link, and appear once ignoring case. Anything else fails the run.
- **1 GiB in all**, no cap per file. More fails with `overlay.prepareTooLarge` before anything
  is copied.
- The engine copies the files into `installDir` and records them in the pack's overlay layer.
  A game file at the same path is kept and put back when the overlay comes off, as for replaced
  files. A path the pack itself writes is refused (`overlay.pathConflict`).
- `stagingDir` is removed after the launch's overlays are on, or the launch failed.

### Failure

An error response, a run that exits without a result or takes over 30 s, a result that does not
read, or a path that breaks a rule aborts the launch with `overlay.prepareFailed`; nothing is
applied and the game is not started. If the manifest also sets `overlay.prepareOptional: true`,
such a failure (and `overlay.prepareTooLarge`) only adds the launch notice
`overlayPrepareSkipped` and a warning diagnostic `launch.notice.overlayPrepareSkipped` carrying
the code; the pack goes on without the prepared files.

## Codes the host produces

| Code | `retryable` | When |
| :--- | :--- | :--- |
| `extension.unusable` | no | the package failed a check in [Who is started](#who-is-started); nothing was started |
| `sidecar.spawn` | yes* | the data folder or the process could not be created |
| `sidecar.exited` | yes | it exited, or closed stdout, without a response; the message has the exit status |
| `sidecar.timeout` | yes | it wrote no stdout or stderr line for 5 minutes (default) |
| `sidecar.timedOut` | no | a `prepare` took longer than 30 s in all; the engine reports `overlay.prepareFailed` |
| `sidecar.protocol` | no | it broke the framing or message rules above |
| `sidecar.cancelled` | yes | it was cancelled and did not respond |
| `sidecar.unsupported` | no | the sidecar answered JSON-RPC error `-32601` without a usable `data.code`; the engine reports it as `metadata.unsupported`, or `version.unsupported` for `version` |
| `sidecar.error` | from `data`, default no | an error response without a usable `data.code` |

\* Not retryable when a path cannot be sent as UTF-8, or the data folder would be inside the
package.

A valid `data.code` always wins over `-32601`. A v0.1 provider that does not know `search` or
`discover` should answer `-32601`; the host then knows the provider can't do it.

A long quiet stretch of work must still report: send `progress` (an unchanged one counts).

## Example

`>` is stdin, `<` is stdout.

```text
> {"jsonrpc":"2.0","id":1,"method":"acquire","params":{"protocolVersion":1,"capability":"acquisition:depot","jobId":"7f9c…","canonicalId":"steam:70","title":"Half-Life","stagingDir":"/games/.staging/7f9c","dataDir":"/data/extension-data/depot","driverState":null,"attempt":1}}
< {"jsonrpc":"2.0","method":"progress","params":{"bytesDone":0,"bytesTotal":1048576}}
< {"jsonrpc":"2.0","method":"log","params":{"line":"fetching manifest"}}
< {"jsonrpc":"2.0","method":"driverState","params":{"state":"manifest=123"}}
< {"jsonrpc":"2.0","method":"progress","params":{"bytesDone":1048576,"bytesTotal":1048576,"bytesPerSecond":524288}}
< {"jsonrpc":"2.0","id":1,"result":{"content":{"actions":[{"name":"Play","executable":"hl.exe","isPrimary":true}]}}}
```

The host closes stdin; the sidecar exits.
