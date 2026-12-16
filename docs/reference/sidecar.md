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
| `describe`, `search`, `discover`, `version` | `metadata:<namespace>` / `MetadataProvider` |
| `prepare` | an overlay pack with `overlay.prepare` / `Overlay` |

Packages of kind `Overlay` are started only for `prepare`; `Remote` and `Service` are loaded and listed but
not run yet (`extension.notRunnable`). The manifest v1 kinds `Discover`, `ManifestSource`,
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

### prepare

- **Since:** 0.1.0-beta.8
- **Params:** `protocolVersion`, `dataDir`, `gameId`, `canonicalId`, `title`, `installDir`, `stagingDir` (absolute, empty), `targetDirs` (relative, `/`-separated; `""` is the install root), `metadata`, `achievements` (`{apiName, name, description?, hidden, iconPath?, unlockedAt?}`), `stats` (`[]` until a provider supplies definitions), `dlc` (`{canonicalId, storeId?, name?, owned}`), `language?` (BCP 47, setting `host.language`), `storeIdentity?` (`{platform, userId, accountId, displayName}`) ([`prepare`](../../protocol/v1/lapis-extension-sidecar.md#prepare-host-to-sidecar)); unknown params must be ignored
- **Result:** `{"files": ["<path relative to stagingDir>"]}`; unknown members are ignored
- **Errors:** any failure (an error response, `sidecar.exited`, `sidecar.timedOut` after 30 s, a bad result or path) is reported as `overlay.prepareFailed`; over 1 GiB in total is `overlay.prepareTooLarge`; with `overlay.prepareOptional` both become the launch notice `overlayPrepareSkipped`
- **Events:** a `diagnostic` `launch.notice.overlayPrepareSkipped` (warning) when skipped
- **Example:** [fixtures/sidecar/prepare/ok.json](../../protocol/v1/fixtures/sidecar/prepare/ok.json)
- **Notes:** Run before each launch of a game the pack is bound to; the program is `entryPoints[0]` of the platform's package. One request (id `1`) per process, no `cancel`. The sidecar writes only into `stagingDir`, never into `installDir`; each returned path must be under a `targetDirs` entry. See [overlay prepare](overlay-packs.md#overlay-prepare).
