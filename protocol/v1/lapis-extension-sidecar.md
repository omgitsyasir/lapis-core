# Lapis extension sidecar protocol, v1

How the engine runs an extension's program and talks to it. Packaging, signing and trust are
in [lapis-extension-signing.md](lapis-extension-signing.md).

Version 1 covers two methods: `acquire`, served by `acquisition:<key>` capabilities, and
[`describe`](#describe-host-to-sidecar), served by `metadata:<namespace>` capabilities.

An `acquisition:depot` capability serves the driver key `depot` and any `depot.<variant>` that no
other extension claims exactly. A built-in provider for the key, or for its family (`depot`),
wins over any extension.

## Who is started

Only `entryPoints[0]` of the package that provides the capability, and only if, immediately
before this start, the package is:

- enabled, and won the capability key;
- signed by a trusted publisher and approved by the player, with every file unchanged (this is
  checked again for every start);
- not of kind `overlay` or `preset`, and has an entry point;
- reachable: a package with the `server` permission is not started while the server is offline.

The entry point must be a regular file inside the package folder, not a link. It is started
directly, with no arguments. On Unix it needs its execute bit. On Windows, an entry point not
named `*.exe` is refused when `<entry point>.exe` also exists, because Windows would run that file.

**Permissions are not a sandbox.** A started sidecar runs with the player's rights. The
permissions tell the player what to expect before they approve; nothing enforces them.

Long-lived daemons are out of scope for v1.

## Process model

- One process per operation. It is started for one `acquire` or `describe` and ends with it.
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
  | `LAPIS_PROTOCOL_VERSION` | `1` |

  A host variable that is not set is not passed.
- The sidecar and everything it starts are killed together (a job object on Windows, a process
  group on Unix) when the operation finishes, is abandoned or times out. A Unix child that
  leaves the process group escapes this, and must not.

## Framing

JSON-RPC 2.0, one UTF-8 JSON object per line, each ended by `\n` (`\r\n` is accepted).

| Stream | Carries | Limit |
| :--- | :--- | :--- |
| stdin | messages from the host | none |
| stdout | messages from the sidecar, and nothing else | per line, without the newline: 1 MiB for `acquire`, 8 MiB for `describe` |
| stderr | free-form log lines | lines are cut to 8 KiB |

Every stdout line must be a message. A blank line, other text, a batch array, a request from
the sidecar, a response with an id other than `1`, a second response, or a known notification
with bad params is a protocol error: the sidecar is killed and the operation fails with
`sidecar.protocol`. A last line with no newline is ignored.

Each stderr line appears in the transfer's log, prefixed `[stderr] `.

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
| `code` | required by JSON-RPC; any integer; not otherwise used |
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
| `availableVersion` | `{buildId?, branch?, label?, updatedAt?}`, the newest build on offer; ignored if it doesn't parse |
| `dlc` | `{canonicalId?, name, description?, sizeBytes?, releasedOn?, header?}`; `header` is an image |
| `achievements` | `{apiName, name, description?, hidden?, globalPercent?, icon?, iconLocked?}`; `icon` and `iconLocked` are images |

The `kind` of a `header` or an icon is required like any image's, and then ignored.

### Rules

The description is not trusted. It is checked as a whole before anything is copied or written,
and one breach refuses all of it:

- **Image files.** `file` and `thumbFile` are `/`-separated paths below `stagingDir`, without
  `..`, of files that exist and are really inside it (a link may not lead out). PNG, JPEG, WebP,
  GIF or ICO up to 64 MiB; a `Video` may also be MP4 or WebM up to 2 GiB.
- **Addresses.** `remoteUrl`, `thumbUrl`, `streamUrl`, `storeUrl` and `website` start with
  `http://` or `https://` and hold no control characters; an empty string counts as absent. The
  engine downloads nothing.
- **Actions.** At most 64. `executable` and `workingDir` are relative, inside the install folder
  (a leading `./` is fine; `workingDir` may be `.` or empty, or end with `/`). `env` must be empty.
- **Save paths.** At most 256. `path` and `workingDir` don't start with `/` or `\`, hold no `:`
  and have no `..` segment: use `{InstallDir}`, `%APPDATA%`, `~` and the like.
- **Counts.** At most 256 artwork images, 4096 DLC and 10000 achievements. DLC need a name and
  achievements an `apiName` and a name, without repeats of a canonical id or `apiName`; a
  `globalPercent` is from 0 to 100.

A save path that would take in far more than one game keeps is dropped without refusing the
rest, and the player is told: one whose part below `{InstallDir}`, `%NAME%`, `$NAME` or `~` (or
the whole of a relative path) is empty, `AppData`, `AppData/Roaming`, `AppData/Local`,
`AppData/LocalLow`, `Documents`, `Documents/My Games`, `Saved Games`, `Desktop`, `Downloads`,
`Pictures`, `Videos`, `Music`, `Movies`, `.config`, `.local` or `.local/share`, ignoring case.
Outside the install folder a leading `OneDrive` or `OneDrive - <name>` is set aside first, so
`OneDrive/Documents` is as wide as `Documents`. The install folder itself is allowed with an
`include`.
`workingDir` counts: a `path` that starts with none of those is judged joined to it.
A rule with a Windows short name (`DOCUME~1`) anywhere in `path` or `workingDir` is dropped
too, since it can stand for any folder.

`actions` and `savePaths` are only written for a game that is installed here.

### Cancel

`cancel` is sent when the player cancels the refresh or the engine shuts down. Whatever the
sidecar answers then, nothing is written; it may simply exit.

## Codes the host produces

| Code | `retryable` | When |
| :--- | :--- | :--- |
| `extension.unusable` | no | the package failed a check in [Who is started](#who-is-started); nothing was started |
| `sidecar.spawn` | yes* | the data folder or the process could not be created |
| `sidecar.exited` | yes | it exited, or closed stdout, without a response; the message has the exit status |
| `sidecar.timeout` | yes | it wrote no stdout or stderr line for 5 minutes (default) |
| `sidecar.protocol` | no | it broke the framing or message rules above |
| `sidecar.cancelled` | yes | it was cancelled and did not respond |
| `sidecar.error` | from `data`, default no | an error response without a usable `data.code` |

\* Not retryable when a path cannot be sent as UTF-8, or the data folder would be inside the
package.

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
