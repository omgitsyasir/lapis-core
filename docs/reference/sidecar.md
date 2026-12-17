# Extension sidecar methods

The JSON-RPC methods the engine sends to an extension's program (`entryPoints[0]`), one process per
operation. The normative source is
[lapis-extension-sidecar.md](../../protocol/v1/lapis-extension-sidecar.md), with
[lapis-describe.schema.json](../../protocol/v1/lapis-describe.schema.json) and
[lapis-version.schema.json](../../protocol/v1/lapis-version.schema.json). Not checked by
`just docs-check`. Entry format: [README](README.md#doc-standard).

Codes the host itself produces (`extension.unusable`, `sidecar.*`) are in
[errors/extensions.md](errors/extensions.md).

| Method | Served by (capability / `ExtensionKind`) |
| :--- | :--- |
| `acquire`, `cancel` | `acquisition:<key>` / `Acquisition` |
| `describe`, `search`, `discover`, `version`, `presenceText` | `metadata:<namespace>` / `MetadataProvider` |
| `prepare` | an overlay pack with `overlay.prepare` / `Overlay` |
| `initialize`, `configure`, `forget`, `authorize`, `test`, `unlock`, `lock`, `status`, `pushOps`, `pullOps`, `hasBlobs`, `putBlob`, `getBlob`, `$/cancel`, `shutdown`, `hostParamsChanged` | `remote:<key>` / `Remote` ([long-lived sidecars](#long-lived-sidecars)) |

Packages of kind `Overlay` are started only for `prepare`; `Remote` runs as a long-lived sidecar
([below](#long-lived-sidecars)); `Service` is loaded and listed but not run yet
(`extension.notRunnable`). The manifest v1 kinds `Discover`, `ManifestSource`,
`Preset` and `SaveSync` no longer load (`extension.unsupportedKind`).

## Environment

### config

- **Since:** 0.1.0-beta.7
- **Params:** `LAPIS_EXTENSION_CONFIG`: the absolute path of `.lapis/extension-config.json` in the extension's data folder (`<data_dir>/extension-data/<id>/.lapis/extension-config.json`); `LAPIS_EXTENSION_SECRETS`: a JSON object of the extension's stored secrets, `{"<json pointer>": "<value>"}` like `{"/webApiKey": "..."}`, set only when at least one is stored
- **Result:** -
- **Errors:** `sidecar.spawn` (retryable) when the file can't be written; nothing is started then
- **Events:** -
- **Example:** `{"host": "nas", "port": 8080}`
- **Notes:** Written by the engine before **every** start (`acquire`, `describe`, `search`, `discover`, `version`, `prepare`, and a companion), then made read-only: the extension reads it and never writes it. It holds the stored config with the schema's defaults filled in and every `format: "secret"` field stripped, `{}` when the manifest declares no `configSchema` or nothing is stored. The data folder belongs to the extension (a `config.json` of its own is never touched); only `.lapis/` inside it is the engine's, and the extension must not write there. Secrets come only in `LAPIS_EXTENSION_SECRETS`, read from the OS keychain at each start and never written to a file; when the keychain can't be read the start goes on without it (a warning `extension.secretStoreUnavailable` is logged once per engine run). The other variables are `LAPIS_EXTENSION_ID`, `LAPIS_EXTENSION_DATA_DIR` and `LAPIS_PROTOCOL_VERSION`.

## Methods

### acquire

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `protocolVersion`, `capability`, `jobId`, `canonicalId`, `title`, `stagingDir`, `dataDir`, `driverState`, `attempt` ([`acquire`](../../protocol/v1/lapis-extension-sidecar.md#acquire-host-to-sidecar)); files go into `stagingDir` only
- **Result:** TODO (see [Result](../../protocol/v1/lapis-extension-sidecar.md#result))
- **Errors:** the sidecar's own `data.code`, else `sidecar.*`; becomes the transfer's `job.error.code`
- **Events:** `transferChanged` (from the sidecar's `progress`, `log` and `driverState` notifications)
- **Example:** TODO
- **Notes:** Started by `enqueue` / `resume` for a job whose driver key the extension serves.

### cancel

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** none
- **Result:** - (a notification; the sidecar then answers the pending `acquire`)
- **Errors:** `sidecar.cancelled` when the sidecar does not respond
- **Events:** -
- **Example:** `{"jsonrpc":"2.0","method":"cancel"}`
- **Notes:** Sent at most once, when the transfer is paused, cancelled or the engine shuts down; the process tree is killed after the grace period (10 s by default).

### describe

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** TODO (see [`describe`](../../protocol/v1/lapis-extension-sidecar.md#describe-host-to-sidecar))
- **Result:** a description per `lapis-describe.schema.json`
- **Errors:** mapped to `metadata.*` by `refresh_metadata`
- **Events:** -
- **Example:** TODO
- **Notes:** Used by `refresh_metadata`.

### search

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** TODO (see [`search`](../../protocol/v1/lapis-extension-sidecar.md#search-host-to-sidecar))
- **Result:** candidates
- **Errors:** `-32601` becomes `metadata.unsupported`
- **Events:** -
- **Example:** TODO
- **Notes:** Used by `search_games`.

### discover

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** TODO (see [`discover`](../../protocol/v1/lapis-extension-sidecar.md#discover-host-to-sidecar))
- **Result:** tag groups, or the games of one tag
- **Errors:** `-32601` becomes `metadata.unsupported`
- **Events:** -
- **Example:** TODO
- **Notes:** Used by `discover_tags` and `list_by_tag`. Belongs to `MetadataProvider` (the manifest v1 `Discover` kind, removed in 0.1.0-beta.6, never served it).

### version

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** TODO (see [`version`](../../protocol/v1/lapis-extension-sidecar.md#version-host-to-sidecar))
- **Result:** the latest build per `lapis-version.schema.json`
- **Errors:** `-32601` becomes `version.unsupported`
- **Events:** -
- **Example:** TODO
- **Notes:** Used by `check_latest_version`.

### presenceText

- **Since:** 0.1.0-beta.10
- **Params:** `protocolVersion`, `capability` (`metadata:<namespace>`), `externalId`, `language` (BCP 47), `dataDir` ([`presenceText`](../../protocol/v1/lapis-extension-sidecar.md#presencetext-host-to-sidecar)); unknown params must be ignored
- **Result:** `{format, language, tokens, fallback?: {language, tokens}, fetchedAtMs, maxAgeSeconds?}`; unknown members are ignored. `lapis_domain::PresenceText` carries it
- **Errors:** `-32601` is `sidecar.unsupported` and counts as no result; any other failure counts as no result too. Nothing is cached for either. An answer over a limit (4096 tokens a table, names 128 bytes, values 1024 bytes, 1 MiB in all), with a value that is not a string, or without `format` is read as empty and cached as a negative result
- **Events:** -
- **Example:** [presenceText/ok.json](../../protocol/v1/fixtures/sidecar/presenceText/ok.json), [english.json](../../protocol/v1/fixtures/sidecar/presenceText/english.json), [empty.json](../../protocol/v1/fixtures/sidecar/presenceText/empty.json), [over-limit.json](../../protocol/v1/fixtures/sidecar/presenceText/over-limit.json), [unsupported.json](../../protocol/v1/fixtures/sidecar/presenceText/unsupported.json)
- **Notes:** One request (id `1`) per process, started by `SidecarHost::run_presence_text` (`PresenceTextRequest` in `lapis-extensions`). `maxAgeSeconds` is how long the engine keeps the answer by its own clock: absent is 86400, 0 is allowed, over 7 days is 7 days. The cache is device-local ([store.md](store.md#presence_text_cache)); an expired entry is served at once while one refresh runs.

### prepare

- **Since:** 0.1.0-beta.8
- **Params:** `protocolVersion`, `dataDir`, `gameId`, `canonicalId`, `title`, `installDir`, `stagingDir` (absolute, empty), `targetDirs` (relative, `/`-separated; `""` is the install root), `metadata`, `achievements` (`{apiName, name, description?, hidden, iconPath?, unlockedAt?}`), `stats` (`[]` until a provider supplies definitions), `dlc` (`{canonicalId, storeId?, name?, owned}`), `language?` (BCP 47, setting `host.language`), `storeIdentity?` (`{platform, userId, accountId, displayName}`) ([`prepare`](../../protocol/v1/lapis-extension-sidecar.md#prepare-host-to-sidecar)); unknown params must be ignored
- **Result:** `{"files": ["<path relative to stagingDir>"]}`; unknown members are ignored
- **Errors:** any failure (an error response, `sidecar.exited`, `sidecar.timedOut` after 30 s, a bad result or path) is reported as `overlay.prepareFailed`; over 1 GiB in total is `overlay.prepareTooLarge`; with `overlay.prepareOptional` both become the launch notice `overlayPrepareSkipped`
- **Events:** a `diagnostic` `launch.notice.overlayPrepareSkipped` (warning) when skipped
- **Example:** [fixtures/sidecar/prepare/ok.json](../../protocol/v1/fixtures/sidecar/prepare/ok.json)
- **Notes:** Run before each launch of a game the pack is bound to; the program is `entryPoints[0]` of the platform's package. One request (id `1`) per process, no `cancel`. The sidecar writes only into `stagingDir`, never into `installDir`; each returned path must be under a `targetDirs` entry. See [overlay prepare](overlay-packs.md#overlay-prepare).

## Long-lived sidecars

Since 0.1.0-beta.9 a `Remote` extension is one process for all its instances, started with `LAPIS_EXTENSION_KIND=Remote` and otherwise the environment above. The host sends requests with increasing integer ids, up to 8 in flight; the sidecar answers each, in any order, and may send notifications at any time. Stdout lines may be up to 8 MiB. A request from the sidecar (method and id) is answered `-32601` and the process is kept: sidecar-to-engine calls are reserved and protocol v1 has none. A time limit that passes ends the request with `sidecar.timedOut` and sends `$/cancel`. Errors carry `data.code`, `data.retryable`, and optionally `data.paths` (JSON pointers) and `data.detail`. Supervision: restart after 1 s, doubling to 5 min, reset after 10 min up; 5 exits within 10 min is `Failed` until `restart`; another protocol is `Failed` with no restart loop. Normative: [lapis-sync.md section 6](../../protocol/v1/lapis-sync.md#6-remote-sidecar-protocol-p4-core-06) and the [sidecar protocol](../../protocol/v1/lapis-extension-sidecar.md#long-lived-sidecars-remote).

### initialize

- **Since:** 0.1.0-beta.9
- **Params:** `protocolVersion` (`1`), `kind` (`"Remote"`), `deviceId`, `engineVersion`, `remoteIds` (every instance of the extension), `hostParams` (an object the host set with `set_extension_host_params`, plus the engine's `language` member (BCP 47 tag) from 0.1.0-beta.10 when the host set a language; `{}` when none; never read by core)
- **Result:** `{"protocolVersion": 1}`; unknown members are ignored
- **Errors:** a result with another `protocolVersion` makes the daemon `Failed` with `extension.protocolMismatch` and no restart; any other failure starts the backoff
- **Events:** -
- **Example:** [initialize/ok.json](../../protocol/v1/fixtures/sidecar/initialize/ok.json)
- **Notes:** The first call after every start, before any other. Time limit 10 s. Host params may be secrets: they are never logged or shown in `Debug`; a sidecar must not log them.

### configure

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `config` (the instance's config without secrets), `secrets` (`{"<json pointer>": "<value>"}`), plus every member of the host params at top level, never replacing `remoteId`, `config`, `secrets` or `protocolVersion`
- **Result:** `{}`
- **Errors:** `remote.invalid-config` with `data.paths` when the config is refused
- **Events:** -
- **Example:** [configure/ok.json](../../protocol/v1/fixtures/sidecar/configure/ok.json)
- **Notes:** Sent for every instance after `initialize`, after an instance is added or changed, and after a host params change. Time limit 60 s. See also [configure/host-params.json](../../protocol/v1/fixtures/sidecar/configure/host-params.json) and [invalid-config.json](../../protocol/v1/fixtures/sidecar/configure/invalid-config.json).

### forget

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`
- **Result:** `{}`
- **Errors:** any `remote.*` code
- **Events:** -
- **Example:** [forget/ok.json](../../protocol/v1/fixtures/sidecar/forget/ok.json)
- **Notes:** Sent when an instance is removed; the sidecar deletes what it stored for it, the engine deletes its keychain secrets. Time limit 10 s.

### authorize

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, and the host params as members
- **Result:** `{"authUrl": "<url>"}`
- **Errors:** `remote.invalid-config`, any `remote.*` code
- **Events:** `authorized` (notification) when the flow ends
- **Example:** [authorize/ok.json](../../protocol/v1/fixtures/sidecar/authorize/ok.json)
- **Notes:** Starts an interactive flow; the host opens `authUrl` for the person. Time limit 60 s for the answer; the flow itself ends with the notification, which may come much later. See also [denied.json](../../protocol/v1/fixtures/sidecar/authorize/denied.json).

### test

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`
- **Result:** `{"ok": bool, "message"?: string}`
- **Errors:** any `remote.*` code
- **Events:** -
- **Example:** [test/ok.json](../../protocol/v1/fixtures/sidecar/test/ok.json)
- **Notes:** Checks that the instance works; `ok: false` is an answer, not an error. Time limit 60 s.

### unlock

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `passphrase` (a secret: never logged), `create` (`false` opens an existing remote, `true` creates it)
- **Result:** `{}`
- **Errors:** `remote.not-initialized` (`create: false` on an empty remote), `remote.wrong-passphrase`, any `remote.*` code
- **Events:** -
- **Example:** [unlock/ok.json](../../protocol/v1/fixtures/sidecar/unlock/ok.json)
- **Notes:** For an instance whose status is `locked`. Time limit 60 s. See also [not-initialized.json](../../protocol/v1/fixtures/sidecar/unlock/not-initialized.json).

### lock

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`
- **Result:** `{}`
- **Errors:** any `remote.*` code
- **Events:** -
- **Example:** [lock/ok.json](../../protocol/v1/fixtures/sidecar/lock/ok.json)
- **Notes:** The sidecar forgets the key and keeps the instance. Time limit 10 s.

### status

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`
- **Result:** `{"state": "ok"|"degraded"|"offline"|"authRequired"|"locked"|"error", "code"?, "message"?, "action"?: "authorize"|"editConfig"|"unlock"|"create", "usedBytes"?, "quotaBytes"?, "detail"?}`; unknown members are ignored, an unknown `state` reads as `error`
- **Errors:** as above
- **Events:** any `remote.*` code
- **Example:** [`statusChanged` (notification) when it changes without being asked](../../protocol/v1/fixtures/sidecar/`statusChanged` (notification) when it changes without being asked)
- **Notes:** status/ok.json

### pushOps

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `batchId` (lowercase UUID; the same batch pushed again is accepted again), `ops` (op-log entries, `lapis-sync.md` section 3)
- **Result:** `{"accepted": n}`, the number of ops stored
- **Errors:** `remote.offline`, `remote.quota-exceeded`, any `remote.*` code
- **Events:** -
- **Example:** [pushOps/ok.json](../../protocol/v1/fixtures/sidecar/pushOps/ok.json)
- **Notes:** Idempotent per `batchId`. Time limit 120 s.

### pullOps

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `cursor` (`null` from the beginning, else the last one returned), `limit` (at most 2000)
- **Result:** `{"ops": [...], "cursor": "<printable ASCII, 1 to 65536 bytes>", "more": bool}`
- **Errors:** `remote.cursor-expired` (the host pulls again from `null`), any `remote.*` code
- **Events:** -
- **Example:** [pullOps/pages.json](../../protocol/v1/fixtures/sidecar/pullOps/pages.json)
- **Notes:** The cursor is opaque. Time limit 120 s. See also [cursor-expired.json](../../protocol/v1/fixtures/sidecar/pullOps/cursor-expired.json).

### hasBlobs

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `hashes` (at most 1000 lowercase BLAKE3 hex strings)
- **Result:** `{"present": [hash...]}`; hashes that were not asked are dropped
- **Errors:** any `remote.*` code
- **Events:** -
- **Example:** [hasBlobs/ok.json](../../protocol/v1/fixtures/sidecar/hasBlobs/ok.json)
- **Notes:** Hashes are of the plaintext. Time limit 60 s.

### putBlob

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `hash`, `sizeBytes` (at most the manifest's `maxBlobBytes`), `path` (absolute, a file in the engine's staging folder for the instance)
- **Result:** `{}`
- **Errors:** `remote.quota-exceeded`, `remote.offline`, any `remote.*` code
- **Events:** `progress` (notification) while it runs
- **Example:** [putBlob/ok.json](../../protocol/v1/fixtures/sidecar/putBlob/ok.json)
- **Notes:** The sidecar reads the file and does not change it. Time limit 30 min.

### getBlob

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `hash`, `path` (absolute, does not exist yet)
- **Result:** `{"sizeBytes": n}`
- **Errors:** `remote.blob-not-found`, `remote.offline`, any `remote.*` code
- **Events:** `progress` (notification) while it runs
- **Example:** [getBlob/ok.json](../../protocol/v1/fixtures/sidecar/getBlob/ok.json)
- **Notes:** The sidecar writes the plaintext to `path`; the engine checks its hash. Time limit 30 min. See also [not-found.json](../../protocol/v1/fixtures/sidecar/getBlob/not-found.json).

### $/cancel

- **Since:** 0.1.0-beta.9
- **Params:** `id` (the request to give up)
- **Result:** -  (a notification)
- **Errors:** -
- **Events:** -
- **Example:** [remote-cancel/cancel.json](../../protocol/v1/fixtures/sidecar/remote-cancel/cancel.json)
- **Notes:** Sent when the host gives up a request, for example after its time limit. The sidecar may answer the request with an error or not at all; an answer to a cancelled id is ignored.

### shutdown

- **Since:** 0.1.0-beta.9
- **Params:** none (a notification)
- **Result:** -
- **Errors:** -
- **Events:** -
- **Example:** [shutdown/ok.json](../../protocol/v1/fixtures/sidecar/shutdown/ok.json)
- **Notes:** The sidecar exits within 10 s, or its process tree is killed.

### hostParamsChanged

- **Since:** 0.1.0-beta.9
- **Params:** `hostParams` (the whole new object; a notification)
- **Result:** -
- **Errors:** -
- **Events:** -
- **Example:** [configure/host-params.json](../../protocol/v1/fixtures/sidecar/configure/host-params.json)
- **Notes:** Sent when the host sets new host params while the sidecar runs; followed by `configure` for every instance. Since 0.1.0-beta.10 also sent, alone (no `configure`), to every running `Remote` and `Service` process when the host's language changes; `hostParams` is then the whole object including `language`. Never restarts the process.

### authorized

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `ok`, `message`? (notification, sidecar to host)
- **Result:** -
- **Errors:** -
- **Events:** reported as an event for the instance
- **Example:** [authorize/ok.json](../../protocol/v1/fixtures/sidecar/authorize/ok.json)
- **Notes:** Ends an `authorize` flow.

### remoteChanged

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId` (notification, sidecar to host)
- **Result:** -
- **Errors:** -
- **Events:** starts a sync pass for the instance
- **Example:** [remote-notifications/notifications.json](../../protocol/v1/fixtures/sidecar/remote-notifications/notifications.json)
- **Notes:** Tells the host the remote has new ops, for example a push from a peer.

### statusChanged

- **Since:** 0.1.0-beta.9
- **Params:** `remoteId`, `state`, `code`?, `message`?, `action`?, `usedBytes`?, `quotaBytes`?, `detail`? (notification, sidecar to host; the same members as the result of `status`)
- **Result:** -
- **Errors:** -
- **Events:** `syncStateChanged`
- **Example:** [remote-notifications/notifications.json](../../protocol/v1/fixtures/sidecar/remote-notifications/notifications.json)
- **Notes:** The host does not ask `status` again for it.

### progress

- **Since:** 0.1.0-beta.9
- **Params:** `requestId`, `bytesDone`, `bytesTotal`? (notification, sidecar to host)
- **Result:** -
- **Errors:** -
- **Events:** reported for the call it names
- **Example:** [putBlob/ok.json](../../protocol/v1/fixtures/sidecar/putBlob/ok.json)
- **Notes:** Only for `putBlob` and `getBlob`; an unknown `requestId` is ignored.

### log

- **Since:** 0.1.0-beta.9
- **Params:** `line` (notification, sidecar to host)
- **Result:** -
- **Errors:** -
- **Events:** written to the extension's log, cut to 8 KiB
- **Example:** [remote-notifications/notifications.json](../../protocol/v1/fixtures/sidecar/remote-notifications/notifications.json)
- **Notes:** Stderr lines are logged the same way. Never log secrets.

## Service sidecars

Since 0.1.0-beta.9 a `Service` extension is one long-lived process, supervised like a `Remote` (same framing, limits, backoff, crash loop and `shutdown`; see [Long-lived sidecars](#long-lived-sidecars)) and started with `LAPIS_EXTENSION_KIND=Service`.

### initialize (Service)

- **Since:** 0.1.0-beta.9
- **Params:** `protocolVersion` (`1`), `kind` (`"Service"`), `deviceId`, `engineVersion`, `hostParams` (as for a `Remote`, including `language`); no `remoteIds`
- **Result:** `{"protocolVersion": 1}`; unknown members are ignored
- **Errors:** another `protocolVersion` makes the daemon `Failed` with `extension.protocolMismatch` and no restart
- **Events:** `extensionProcessChanged`
- **Example:** [initialize/service.json](../../protocol/v1/fixtures/sidecar/initialize/service.json)
- **Notes:** Nothing is sent after it: a `Service` has no `configure`. Time limit 10 s.

### Service methods

- **Since:** 0.1.0-beta.9
- **Params:** an object (`null` is read as `{}`); the method is the extension's own name for it, 1 to 128 bytes without control characters, anything but `initialize`, `shutdown` and names starting with `$/` (a `Remote` uses the `x.` prefix by convention)
- **Result:** any JSON value; returned unchanged to the caller of `extension_call`
- **Errors:** `-32000` with `data.code`/`data.retryable`/`data` becomes `extension.callFailed`; `-32601` becomes `extension.callFailed` with `data.code` `sidecar.unsupported`; no answer in 60 s ends the call with `extension.callTimeout` and sends `$/cancel` (as in section 6.3: the sidecar may answer it or not)
- **Events:** -
- **Example:** [service-call/ok.json](../../protocol/v1/fixtures/sidecar/service-call/ok.json), [service-call/error.json](../../protocol/v1/fixtures/sidecar/service-call/error.json), [service-call/unsupported.json](../../protocol/v1/fixtures/sidecar/service-call/unsupported.json), [service-call/cancel.json](../../protocol/v1/fixtures/sidecar/service-call/cancel.json)
- **Notes:** The host sends one when an application calls `extension_call`. Params and results are never logged by core.

### Service notifications

- **Since:** 0.1.0-beta.9
- **Params:** any method name and params (notification, sidecar to host); `progress` of a call is forwarded too
- **Result:** -
- **Errors:** -
- **Events:** `extensionNotification {id, method, params}`, at most 20 a second and 64 KiB of params per extension, the rest dropped with `extension.notificationDropped`; `log` is never forwarded and goes to the engine log, cut to 8 KiB
- **Example:** [service-notifications/notifications.json](../../protocol/v1/fixtures/sidecar/service-notifications/notifications.json), [service-call/progress.json](../../protocol/v1/fixtures/sidecar/service-call/progress.json)
- **Notes:** The method `event` carries the engine-to-service notifications ([below](#event)); a sidecar ignores any `type` it does not know. A request from the sidecar is answered `-32601`, except the two of [`getGame`](#getgame) and [`getPresenceText`](#getpresencetext).

### event

- **Since:** 0.1.0-beta.10
- **Params:** `type` and the members of that type (a notification, engine to service). `runStarted`: `gameId`, `runId`, `pids`, `startedAtMs`, `attributes`; `runPidsChanged`: `gameId`, `runId`, `pids`; `runEnded`: `gameId`, `runId`, `endedAtMs`, `sessionSeconds`; `runAttributesChanged`: `gameId`, `runId`, `attributes`; `richPresence`: `gameId`, `runId`, `platform`, `status?`, `fields`; `achievementUnlocked`: `gameId`, `apiName`, `displayName?`, `unlockedAtMs`, `source?`; `statsUpdated`: `gameId`, `platform`, `stats`; `gameChanged`: `gameId`; `gameExtensionSettingsChanged`: `gameId`; `eventsDropped`: `count`. Timestamps are Unix milliseconds in members ending in `Ms`
- **Result:** -
- **Errors:** -
- **Events:** -
- **Example:** [service-events/run-started.json](../../protocol/v1/fixtures/sidecar/service-events/run-started.json) and the other files in [service-events/](../../protocol/v1/fixtures/sidecar/service-events)
- **Notes:** Needs the `library` permission and the type listed in `service.events` (`eventsDropped` needs only `library`), and only runs on this device count. At most 20 a second per service; `richPresence`, `statsUpdated` and `runPidsChanged` are coalesced to the latest, `runStarted` and `runEnded` never. At most 1024 queued; beyond that all but those two are dropped, and `eventsDropped {count}` follows when delivery catches up. A service that starts mid-run gets a `runStarted` for each live run, then its latest `richPresence`, right after `initialize`. `runPidsChanged` comes from polling the run's process tree every 2 s.

### getGame

- **Since:** 0.1.0-beta.10
- **Params:** `gameId` (a request of the service to the engine)
- **Result:** `{gameId, title, sortTitle?, platform?, tags, collections, links: [{kind, label?, url}], providerIds, artwork: {cover?, hero?, icon?, logo?}, playtime: {totalSeconds, sessionCount, lastPlayedAtMs?}, achievements: {unlocked, total}, device: {deviceId, name}, settings}`; each artwork slot is `{url?, path?}`; a member with no value is absent
- **Errors:** `-32601` without the `library` permission and for an unknown method; `-32602` for missing or ill-typed params; `game.notFound`; `extension.rateLimited` past 20 requests a second
- **Events:** -
- **Example:** [service-requests/get-game.json](../../protocol/v1/fixtures/sidecar/service-requests/get-game.json), [get-game-not-found.json](../../protocol/v1/fixtures/sidecar/service-requests/get-game-not-found.json), [no-library.json](../../protocol/v1/fixtures/sidecar/service-requests/no-library.json), [rate-limited.json](../../protocol/v1/fixtures/sidecar/service-requests/rate-limited.json)
- **Notes:** `playtime.totalSeconds` is the stored total and excludes the live run. `settings` are the caller's own effective game extension settings. Params and results are never logged. `SidecarRequest` in `lapis-extensions` is the handle the engine answers through; a request dropped unanswered gets `-32601`.

### getPresenceText

- **Since:** 0.1.0-beta.10
- **Params:** `gameId`, `language` (BCP 47)
- **Result:** `{provider, format, language, tokens, fallback?, fetchedAtMs, maxAgeSeconds}` or `null` (a value)
- **Errors:** as for [`getGame`](#getgame), and `engine.invalidLanguageTag`
- **Events:** -
- **Example:** [service-requests/get-presence-text.json](../../protocol/v1/fixtures/sidecar/service-requests/get-presence-text.json), [get-presence-text-null.json](../../protocol/v1/fixtures/sidecar/service-requests/get-presence-text-null.json)
- **Notes:** `provider` is the metadata namespace. The first provider of the game's `providerIds`, in registry order, whose answer has tokens wins ([`presenceText`](#presencetext)). A first fetch waits at most 10 s, then the answer is `null` and the fetch finishes into the cache; a cached answer, even an expired one, is returned at once.

### friend.pairStart

- **Since:** 0.1.0-beta.12
- **Params:** `ttlSeconds`
- **Result:** `{pairing}`
- **Errors:** `friends.bad-request`, `friends.unavailable`, `friends.busy`, `friends.pair-failed`
- **Events:** -
- **Example:** [sidecar/friends/pair.json](../../protocol/v1/fixtures/sidecar/friends/pair.json)
- **Notes:** For a `Service` with `friends`; `create_invite` asks it.

### friend.pairAccept

- **Since:** 0.1.0-beta.12
- **Params:** `pairing`
- **Result:** `{transport: {kind, id}}`
- **Errors:** `friends.bad-request`, `friends.unavailable`, `friends.busy`, `friends.pair-failed`, `friends.pair-rejected` (`invite.invalid`)
- **Events:** -
- **Example:** [sidecar/friends/pair.json](../../protocol/v1/fixtures/sidecar/friends/pair.json)
- **Notes:** `accept_invite` asks it, then sends the `hello` to that transport.

### friend.send

- **Since:** 0.1.0-beta.12
- **Params:** `userId`, `transportIds: [{kind, id}]`, `message` (base64), `ttlSeconds?`, `scope` (`own` or `friend`)
- **Result:** `{results: [{transport, state}]}`, `state` `delivered`, `queued` or `unreachable`
- **Errors:** `friends.bad-request`, `friends.unavailable`, `friends.busy`, `friends.too-large`
- **Events:** -
- **Example:** [sidecar/friends/send.json](../../protocol/v1/fixtures/sidecar/friends/send.json)
- **Notes:** One call in flight for each user, at most 8 at once; `friends.busy` is tried once more after 1 s. The sidecar bounds the call to 45 s. `scope` is always `friend` since 0.1.0-beta.12. A `delivered` transport is reached (`direct`). A call that fails is logged as `friends.transportFailed`, at most once a minute, with the code only; it is not made again.

### friend.forgetPeer

- **Since:** 0.1.0-beta.12
- **Params:** `transport: {kind, id}`; no `cause` since 0.1.0-beta.12
- **Result:** `{removed: bool}`; a `deferred` member is not read
- **Errors:** `friends.bad-request`, `friends.unavailable`, `friends.busy`
- **Events:** -
- **Example:** [sidecar/friends/forget-peer.json](../../protocol/v1/fixtures/sidecar/friends/forget-peer.json)
- **Notes:** Removes a `restricted` peer only. Asked once, at once, after a removal or a block; never for this device, nor, the paired transport apart, for one another friend or request of ours names. A call that fails or finds no sidecar is not made again; an unknown peer is answered `removed: false`.

### friend.received

- **Since:** 0.1.0-beta.12
- **Params:** `transport`, `message` (base64) (a notification, sidecar to engine)
- **Result:** -
- **Errors:** -
- **Events:** -
- **Example:** [sidecar/friends/notifications.json](../../protocol/v1/fixtures/sidecar/friends/notifications.json)
- **Notes:** Never a host event.

### friend.peerSeen

- **Since:** 0.1.0-beta.12
- **Params:** `transport`, `online`, `lastSeenAtMs?` (a notification, sidecar to engine)
- **Result:** -
- **Errors:** -
- **Events:** -
- **Example:** [sidecar/friends/notifications.json](../../protocol/v1/fixtures/sidecar/friends/notifications.json)
- **Notes:** Never a host event. `online: true` makes the friend who holds the transport online and the device `direct`; `false` ends that at once. `lastSeenAtMs` is not read. Nothing is kept for a removed or blocked user, and all of it goes when the sidecar stops ([protocol §16.8](../../protocol/v1/lapis-identity.md)).

### friend.transportIds

- **Since:** 0.1.0-beta.12
- **Params:** `ids: [{kind, id}]` (a notification, sidecar to engine)
- **Result:** -
- **Errors:** -
- **Events:** -
- **Example:** [sidecar/friends/notifications.json](../../protocol/v1/fixtures/sidecar/friends/notifications.json)
- **Notes:** After `initialize` and on each change; it re-issues this device's certificate. Never a host event.

## The `remote.*` codes

A `Remote` sidecar answers a failed call with a JSON-RPC error whose `data.code` matches
`^[a-z0-9][a-z0-9._-]{0,63}$` (`protocol/v1/lapis-sync.md` §6.3). The engine passes every code on
unchanged in pass reports, `syncStateChanged` and `data.code` of `sync.remoteFailed`; these are
the ones it acts on. Since 0.1.0-beta.9.

| Code | What the engine does |
| :--- | :--- |
| `remote.offline` | Ends the pass (state `offline`) and retries after 30 s, doubling to 30 min. |
| `remote.invalid-config` | Fails `add_remote` and `update_remote` with `sync.invalidRemoteConfig` (`data.paths`, strings only); at a restart the instance's status is `error` with this code and it is kept. |
| `remote.unknown-instance` | Sends that instance's `configure` again and repeats the call once. |
| `remote.cursor-expired` | Pulls again from the beginning (`null`). |
| `remote.blob-unavailable` | Tries the next instance; `fetch_save` says `sync.blobMissing` with `data.retryable` true if none delivers. |
| `remote.blob-not-found` | Tries the next instance; the pass goes on. |
| `remote.too-large` | Marks the blob unpushable to this instance, logs `sync.blobTooLarge` once and sends the ops without it. The engine also never calls `putBlob` for a blob over the instance's limit. |
| `remote.quota-exceeded` | Stops sending blobs for the rest of the pass, still pushes the ops and ends the pass in `error`; no automatic retry. |
| `remote.wrong-passphrase`, `remote.not-initialized`, `remote.already-initialized` | Answers of `unlock`, returned to the caller. |
| `remote.failed` and any other code | Ends the pass in `error`. Retried automatically only when the sidecar set `data.retryable`. |
