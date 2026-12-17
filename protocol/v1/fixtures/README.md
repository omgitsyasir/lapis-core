# Conformance fixtures

Recorded exchanges for the two line protocols of v1, so that the other side of each can test
itself against exactly what core speaks:

| Folder | Protocol | Initiator (`send`) | Responder (`expect`) |
| :--- | :--- | :--- | :--- |
| `ipc/*.json` | [lapis-ipc.md](../lapis-ipc.md) | the game or its companion | the engine |
| `sidecar/<method>/*.json` | [lapis-extension-sidecar.md](../lapis-extension-sidecar.md) | the host (engine) | the sidecar |
| `config-schema/*.json` | [lapis-extension-package.md](../lapis-extension-package.md) (`configSchema`) | test vectors: a schema and config values with the problems core reports | - |
| `identity/*.json` | [lapis-identity.md](../lapis-identity.md) | test vectors, not exchanges: each file has its own shape | - |

Core replays them in its own tests: `lapis-ipc-types` reads every IPC message into its type and
writes it back unchanged, `lapis-rpc` replays every IPC fixture through the real server, and
`lapis-extensions` checks every sidecar fixture against the host's own request builders and
readers.

## Shape

Every file has the same shape:

```json
{
  "description": "What the exchange shows.",
  "direction": "game-engine",
  "exchange": [
    {"send": {"jsonrpc": "2.0", "id": 0, "method": "hello", "params": {"token": "fixture-token"}}},
    {"expect": {"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "gameId": "00000000-0000-4000-8000-000000000001"}}},
    {"expectClosed": true}
  ]
}
```

- `direction`: `game-engine` for `ipc/`, `host-sidecar` for `sidecar/`.
- `exchange`: the steps in order. Each is exactly one of:
  - `{"send": <message>}`: a line from the initiator. A JSON string is written as it is (only to
    show a line that is not JSON); anything else is written as one line of JSON.
  - `{"expect": <message>}`: the next line from the responder, the responder's notifications
    included.
  - An `expect` step may also carry `"arrival": true`: a notification the engine sends right after
    the `hello` answer, before anything else (IPC 1.3, sync state on arrival).
  - `{"expectClosed": true}`: the responder closes the connection, with nothing more written.
- Messages are whole JSON-RPC objects, compared as JSON values: member order and whitespace do
  not matter. A request without `id` is never answered, so it has no `expect`.

## IPC conventions

- The run's token is `fixture-token`, its game `00000000-0000-4000-8000-000000000001` and its
  platform `steam`. A token that is not `fixture-token` belongs to no run.
- Every fixture that is not about the handshake starts with the `hello` send/expect pair. Since
  IPC 1.4 (0.1.0-beta.12) the `hello` result of every fixture carries `"protocolMinor": 4`, and the
  `sessionInfo` result carries `attributes`.
- The run attributes fixtures (since 0.1.0-beta.10, IPC 1.3) are `set-run-attribute.json` (a game
  sets `private` to `"true"`, reads it back with `sessionInfo`, and removes it with `value: null`,
  each real change followed by a `runAttributesChanged` to the caller),
  `set-run-attribute-invalid.json` (a bad key is `-32000` `run.invalidAttribute` with
  `data.paths` `["/key"]`) and `notify-run-attributes-changed.json` (the notification alone, as
  after a host's change). The answer and the notification of one change may arrive in either order;
  the fixtures show the answer first.
- `notify-friend-presence-changed.json` and `notify-friend-request-received.json` (since
  0.1.0-beta.12, IPC 1.4): the two friend notices, the second also without a name.
- `notify-sync-state-on-arrival.json` (since 0.1.0-beta.10, IPC 1.3): a connection arrives while
  `playtime` is `offline` and `saves` is in `error`; both are told right after the `hello` answer,
  in dataset-name order, and the answer to its `sessionInfo` marks the end of the arrival notices.
- Some answers depend on the engine's state (`ipc.runOver`, `ipc.rateLimited`,
  `ipc.tooManyAchievements`, `ipc.tooManyStats`, `ipc.tooManyConnections`): the fixture shows the
  exchange once that state is reached. For `hello-too-many-connections`, the run already has 4
  other connections.
- An `expect` without `id` is a notification from the engine; it may come at any time after the
  handshake.
- Companions (a HUD, for example) speak this same protocol with the run's token: there are no
  companion methods of their own, and [lapis-companion.md](../lapis-companion.md) defines none.

## Too-wide rules

`rules/too-wide.json` (since 0.1.0-beta.9) is not an exchange: it is the canonical list behind
`rules.tooWide` (save paths, config paths, achievement sources; see
[lapis-extension-sidecar.md "Rules"](../lapis-extension-sidecar.md)), for hosts that judge a rule
while it is typed and for sidecars that drop wide paths before sending them.

- `folders`: the too-wide folders below an anchor, lower case, `/`-separated; `""` is the anchor
  itself. Compare after lower-casing, dropping trailing `.` and spaces from each segment and
  empty segments, and, outside the install folder, a leading `OneDrive` or `OneDrive - <name>`.
- `windowsAnchors` (`%NAME%`, any case) and `unixAnchors` (`~`, `$NAME`, `${NAME}`): the folder
  below the profile each anchor stands for. An anchor not listed stands for the profile itself.
- `cases`: rules (`path`, optional `workingDir` and `include`) with the engine's verdict
  `tooWide`. A relative path is below the install folder, which alone is allowed only with an
  `include`; a Windows short name (`DOCUME~1`) anywhere is too wide.

Core's tests fail if any of it differs from what the engine does, so the file cannot drift from
the tag it ships in.

## Using them

From Rust, depend on [`lapis-ipc-types`](../../../crates/lapis-ipc-types/README.md) by the same tag
and read the fixtures from that tag's checkout: a cargo git dependency is checked out under
`$CARGO_HOME/git/checkouts/lapis-core-*/<rev>/protocol/v1/fixtures`. A git submodule or a sparse
checkout of `protocol/v1/fixtures` at the tag works for any language.

- **A client** (a game, HUD or emulator) replays each IPC fixture against a fake engine that writes
  the `expect` lines and checks that the client's own lines, built from the same values, equal the
  `send` lines; or it reads each `expect` through its own parser.
- **A fake engine** for a client's tests replays the fixtures as a server: on each `send` it reads a
  line and compares, on each `expect` it writes the line, on `expectClosed` it closes.
- **A sidecar** reads each `send` of `sidecar/` from stdin and must write lines that its own tests
  compare with the `expect` lines.
- `sidecar/prepare/` (since 0.1.0-beta.8) shows the overlay pack `prepare` call: `ok.json` with
  every param (DLC, language, store identity, empty `stats`) and a result naming a nested
  settings file and a file at a target folder's root; `error.json` a failure with a stable code.
- Since 0.1.0-beta.9 the folders `initialize`, `configure`, `forget`, `authorize`, `test`, `unlock`,
  `lock`, `status`, `pushOps`, `pullOps`, `hasBlobs`, `putBlob`, `getBlob`, `remote-cancel`,
  `shutdown` and `remote-notifications` show the long-lived `Remote` sidecar
  ([lapis-extension-sidecar.md "Long-lived sidecars"](../lapis-extension-sidecar.md#long-lived-sidecars-remote)).
  One process lives through a whole exchange, so ids increase within a fixture and a `send` may be
  a notification (`$/cancel`, `shutdown`, `hostParamsChanged`: no `id`). An `expect` may be a
  notification of the sidecar (`authorized`, `progress`, `statusChanged`, `remoteChanged`, `log`)
  or an error response with `error.data.code`. `shutdown/ok.json` ends with `expectClosed`: the
  sidecar exits. `configure/host-params.json` and `initialize/host-params.json` show host params
  with two neutral providers, `providerA` and `providerB`; their values are made up.
- Since 0.1.0-beta.12 `status/ok-endToEnd.json` and `status/ok-none.json` show what an instance of
  a `perInstance` remote reports ([lapis-sync.md](../lapis-sync.md) §6.1), and `pushOps/private.json`
  an op of a private dataset marked `private: true` and the refusal `remote.not-encrypted` (§6.4).
- Since 0.1.0-beta.12 `sidecar/friends/` shows the `friend.*` methods of a `Service` that holds
  `friends` ([lapis-extension-sidecar.md](../lapis-extension-sidecar.md#friends-service-with-friends)):
  `pair.json`, `send.json` (to a friend, held 7 days), `send-own.json` (to own devices),
  `forget-peer.json` (with each `cause`), `notifications.json` (`friend.received`,
  `friend.peerSeen`, `friend.transportIds`) and `errors.json`.
- Since 0.1.0-beta.9 `initialize/service.json` and the folders `service-call` and
  `service-notifications` show the long-lived `Service` sidecar
  ([lapis-extension-sidecar.md "Service"](../lapis-extension-sidecar.md#long-lived-sidecars-service)).
  The method names are the extension's own (`x.ping` and `x.work` are made up), so a `send` may
  carry any method and object params, and the host passes them through unchanged. `initialize/service.json`
  has `kind: "Service"` and no `remoteIds`. `service-call/` shows a result, an error with
  `error.data.code` (`example.busy`, `retryable`), `-32601` for a method the sidecar does not have,
  `progress` notifications before a result and `$/cancel`. `service-notifications/` shows notifications
  at any time, with any name, and `log`. Exchanges may come in any order.
- Since 0.1.0-beta.10 three more folders and one file extend the `Service` and metadata fixtures.
  `sidecar/presenceText/` shows the provider method `presenceText` ([lapis-extension-sidecar.md
  "presenceText"](../lapis-extension-sidecar.md#presencetext-host-to-sidecar)): `ok.json` (a table and
  a fallback), `english.json` (no fallback, no `maxAgeSeconds`), `empty.json` (no tokens: a negative
  result), `over-limit.json` (a 1025-byte value, read as empty) and `unsupported.json` (`-32601`).
  `sidecar/service-events/` has one `event` notification a file, each a `send`: the nine types of
  `service.events` and `eventsDropped`; every timestamp is an integer in a member ending in `Ms`.
  `sidecar/service-requests/` shows the requests of a `Service` to the engine: the sidecar's request
  is the `expect` step and the engine's answer the `send` step after it (`getGame`, `getPresenceText`
  with a result and with `null`, `game.notFound`, `-32601` without `library` or for an unknown method,
  and `extension.rateLimited`). These show the shape of each answer; the values come from the
  engine's own tests. `initialize/service-language.json` shows `hostParams.language` in `initialize`
  and in a later `hostParamsChanged`. The ids in these fixtures are the neutral `example` namespace.
