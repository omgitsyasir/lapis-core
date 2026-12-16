# Engine methods: Extensions

Loading, enabling, installing, updating and uninstalling extensions. Entry format: [README](../README.md#doc-standard).

## Extensions

Guide: [extensions.md](../../extensions.md#integrity). Source: `crates/lapis-engine/src/extensions.rs`.

### reload

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Scans the extension folders again.

### extensions

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `Result<ExtensionsOverview>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The recorded extensions, and why any failed.

### registry

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `Result<RegistryDto>`
- **Errors:** `extension.*`, `store.*`
- **Events:** -
- **Example:** `registry()` -> `{ overlay: [{ key: "overlay:emu", role: "emulator", prepare: true, prepareOptional: false, ... }], ... }`
- **Notes:** What the usable extensions offer right now. Since 0.1.0-beta.8 each `overlay[]` entry reports `prepare` and `prepareOptional` from its manifest (`false` when not declared); entries of other kinds leave both out (see [CapabilityDto](../dtos.md#capabilitydto)).

### set_enabled

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: &str`, `enabled: bool`
- **Result:** `Result<()>`
- **Errors:** `extension.notFound`; when enabling, `extension.integrity`, `extension.wrongPlatform`, `extension.tooLarge`, `extension.notUsable`
- **Events:** `extensionsChanged` on success
- **Example:** `engine.set_enabled("example-provider", true).await?;`
- **Notes:** Enabling checks the package's integrity again; an enabled, sound extension runs, with no approval. Disabling always works, also for a bundled extension (which can't be uninstalled). Since 0.1.0-beta.9 disabling a `Remote` or `Service` ends its process (`shutdown`, then the tree is killed 10 s later if it is alive; `extensionProcessChanged` says `stopped`), and enabling starts a `Service` whose `service.start` is `open` (a process that failed is started again, its exits forgotten); a `demand` Service waits for its first `extension_call`.

### uninstall_extension

- **Since:** 0.1.0-beta.6
- **Params:** `id: &str`
- **Result:** `Result<()>`
- **Errors:** `extension.notFound` (no such id); `extension.bundled` (bundled: disable it instead); `extension.inUse` (a sidecar of it is alive, it is an `Overlay` or `Companion` while a game runs, or its folder can't be moved); `extension.notUsable` (its package is not in the first extension folder)
- **Events:** `extensionsChanged` on success
- **Example:** `engine.uninstall_extension("example-provider").await?;`
- **Notes:** Moves `<root>/<id>` aside, forgets the record and its release origin, rescans, then deletes the moved folder. Nothing changes when it fails. The extension's data folder (`<data_dir>/extension-data/<id>`) is kept. Since 0.1.0-beta.7 it also deletes the extension's secrets from the OS keychain (service `lapis-extension/<lowercased id>`): every account the extension ever stored, not only its current schema's: those of its schema's secret fields, those recorded in `extension_secrets` (since 0.1.0-beta.8; each secret set is recorded there, the pointer only) and any other the store can list. An extension that has no secret field and never stored a secret never touches the keychain. When the keychain can't be used it still uninstalls, keeps the recorded pointers and writes a warning diagnostic `extension.secretStoreUnavailable` that the secrets could not be deleted. Guide: [Uninstalling](../../extensions.md#uninstalling). Since 0.1.0-beta.9 the process of a `Service` is stopped first, as a `Remote`'s is.

### extension_config

- **Since:** 0.1.0-beta.7
- **Params:** `id: &str` (any case)
- **Result:** `Result<ExtensionConfigDto>`: `{ schema, value, secretsSet, secretStoreAvailable }`
- **Errors:** `extension.notFound`
- **Events:** -
- **Example:** `let config = engine.extension_config("example-provider").await?;`
- **Notes:** `schema` is the manifest's `configSchema` (`null` when it declares none or its package isn't loaded); `value` is the stored config with the schema's defaults filled in and secret fields left out, `{}` when nothing is stored (and always without a schema). Secret values are never returned: `secretsSet` lists the JSON pointers (like `/webApiKey`) of the secrets stored in the OS keychain, sorted. When the keychain can't be read it still answers, with `secretsSet: []` and `secretStoreAvailable: false`; without secret fields the keychain isn't read. Source: `crates/lapis-engine/src/extension_config.rs`. Guide: [Config](../../extensions.md#config). Since 0.1.0-beta.10 the non-secret keys sync between devices; a key merged from a newer version that this schema does not know is returned as it is.

### set_extension_config

- **Since:** 0.1.0-beta.7
- **Params:** `id: &str` (any case), `value: serde_json::Value` (a JSON object)
- **Result:** `Result<()>`
- **Errors:** `extension.notFound`; `extension.noConfig` (no `configSchema`); `extension.invalidConfig` (the message lists each failing JSON pointer, like `/port: must be at most 65535`; since 0.1.0-beta.10 `data.paths` lists them too); `extension.secretStoreUnavailable` (since 0.1.0-beta.7: the call sets or clears a secret and the OS keychain can't be used)
- **Events:** `extensionConfigChanged { id }` once, on success only (also when only a secret changed)
- **Example:** `engine.set_extension_config("example-provider", json!({"host": "nas", "port": 8080})).await?;`
- **Notes:** Replaces the whole stored config; nothing is stored when it fails. Fields with `format: "secret"` go to the OS keychain (`EngineConfig.secret_store`, service `lapis-extension/<lowercased id>`, account = the field's JSON pointer) and never to `records.db` (`extension_configs`) or a file: a string sets the secret (an empty string too, unless the schema's `minLength` refuses it), `null` clears it, and an absent field leaves it as it is. A secret is checked against its schema like any other field; any other type is `extension.invalidConfig`. When the keychain refuses a change nothing is stored. The next start of the extension gets the new `.lapis/extension-config.json` and `LAPIS_EXTENSION_SECRETS`; a running one is not told. Source: `crates/lapis-engine/src/extension_config.rs`. Since 0.1.0-beta.9 the process of a `Service` starts over too (`shutdown`, `initialize`); a `demand` Service that is not running stays down. Since 0.1.0-beta.10 the non-secret keys sync (`extensionConfig` ops): the new config is compared with the stored one per top-level key and only added, changed or removed keys write an op; a key re-sent unchanged is not validated again, so a value merged from a newer version can be sent back; a config merged from another device emits `extensionConfigChanged` and restarts the process the same way.

## Per-game extension settings

What one game overrides of an extension, for extensions whose manifest declares a
[`gameSettingsSchema`](../manifest.md#gamesettingsschema). The settings are synced ops of kind
`gameExtensionSettings` (`protocol/v1/lapis-sync.md` §3.8): one op per key, last writer wins per
key, kept when the game is deleted. Source: `crates/lapis-engine/src/game_settings.rs`.

### game_extension_settings

- **Since:** 0.1.0-beta.10
- **Params:** `game_id: Uuid`, `extension_id: &str` (any case)
- **Result:** `Result<serde_json::Map<String, Value>>`: only the keys that were set, `{}` initially
- **Errors:** `game.notFound`; `extension.notFound`
- **Events:** -
- **Example:** `let own = engine.game_extension_settings(game_id, "example-presence").await?;`
- **Notes:** Needs the extension installed and the game stored, not a `gameSettingsSchema`: keys merged from another device's newer version stay readable, including keys this version's schema doesn't know and values it would refuse. A `null` is a value. Defaults are not applied; see `effective_game_extension_settings`.

### set_game_extension_settings

- **Since:** 0.1.0-beta.10
- **Params:** `game_id: Uuid`, `extension_id: &str` (any case), `values: serde_json::Map<String, Value>`
- **Result:** `Result<serde_json::Map<String, Value>>`: the whole set after the call
- **Errors:** `game.notFound`; `extension.notFound`; `extension.noGameSettings` (no `gameSettingsSchema`); `extension.invalidGameSettings` (`data.paths` lists the failing JSON pointers, like `["/line1/template", "/buttons/1/url"]`)
- **Events:** `gameExtensionSettingsChanged { gameId, extensionId }` once, only when at least one op was written
- **Example:** `engine.set_game_extension_settings(game_id, "example-presence", json!({"line1": {"template": "Playing"}}).as_object().cloned().unwrap_or_default()).await?;`
- **Notes:** Replaces the whole set: `{}` removes every key (inherit everything). Only keys that differ from the stored ones are checked and written: an op for an added or changed key, a tombstone for a removed one, nothing for an equal one. A key re-sent unchanged is not checked, so a value merged from a newer version can be sent back as it is. A key must be a property of the schema, an empty key is refused (`/`), the root `required` is not enforced, and the whole value is at most 64 KiB. Nothing is written when a check fails.

### effective_game_extension_settings

- **Since:** 0.1.0-beta.10
- **Params:** `game_id: Uuid`, `extension_id: &str` (any case)
- **Result:** `Result<serde_json::Map<String, Value>>`
- **Errors:** `game.notFound`; `extension.notFound`
- **Events:** -
- **Example:** `let effective = engine.effective_game_extension_settings(game_id, "example-presence").await?;`
- **Notes:** What the extension is given for this game: its non-secret config with the `configSchema` defaults filled in (secret fields are never included), overlaid per top-level key by the game's settings. A `null` in the game's settings overlays as `null`; an array or object replaces the whole value. Defaults of the `gameSettingsSchema` are not applied.

## Extension installs

Guide: [extensions.md](../../extensions.md#installing-from-github-releases). Source: `crates/lapis-engine/src/installs.rs`.

### install_extension

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `repo: &str`, `options: InstallOptions`
- **Result:** `Result<InstalledExtension>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Downloads an extension from the releases of `owner/repo` and puts it in the first extension folder. A new install is never enabled by this; an update keeps the player's choice. The record has `source: github`. Since 0.1.0-beta.9, when a process (`Remote` or `Service`) of the extension runs, it is stopped before the package is replaced and started again after, with the new package, or with the old one when the replace failed; one that may not run (disabled, no longer usable) stays down.

### install_extension_file

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `archive: &Path`
- **Result:** `Result<InstalledExtension>`
- **Errors:** `extension.sourceConflict`, `extension.unsupportedKind`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Installs a `lapis-extension-<platform>.zip` that is on disk, such as one a friend sent. A new install is never enabled by this, and an id that came from a GitHub release or is bundled is refused (`extension.sourceConflict`). The record has `source: file` (since 0.1.0-beta.6). Since 0.1.0-beta.9, when a process (`Remote` or `Service`) of the extension runs, it is stopped before the package is replaced and started again after, with the new package, or with the old one when the replace failed; one that may not run (disabled, no longer usable) stays down.

### install_extension_folder

- **Since:** 0.1.0-beta.6
- **Params:** `path: &Path`
- **Result:** `Result<InstalledExtension>`
- **Errors:** `extension.badArchive` (not a folder); `extension.invalidManifest` (no or a bad `lapis-extension.json`); `extension.unsupportedKind`; `extension.integrity` (a missing, changed or unlisted file, or a link); `extension.wrongPlatform`; `extension.tooLarge`; `extension.sourceConflict` (the id is bundled or from GitHub); `extension.idMismatch`; `extension.inUse`
- **Events:** `extensionsChanged` once on success
- **Example:** `let installed = engine.install_extension_folder(Path::new("dev/my-ext")).await?;`
- **Notes:** Copies the manifest and exactly the files it lists from an unpacked package folder into the first extension folder, checking the copy like any package; the source folder is left as it is. A new install is never enabled by this. The record has `source: folder`. Guide: [Installing a package folder](../../extensions.md#installing-a-package-folder). Since 0.1.0-beta.9, when a process (`Remote` or `Service`) of the extension runs, it is stopped before the package is replaced and started again after, with the new package, or with the old one when the replace failed; one that may not run (disabled, no longer usable) stays down.

### check_extension_updates

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `options: UpdateOptions`
- **Result:** `Result<Vec<ExtensionUpdate>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Asks after every extension that came from a release. One that can't be checked says why in its entry.

### update_extension

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: &str`, `options: UpdateOptions`
- **Result:** `Result<Option<InstalledExtension>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Installs the newer release of an extension, chosen as it was installed. `None` when there is none. Since 0.1.0-beta.9, when a process (`Remote` or `Service`) of the extension runs, it is stopped before the package is replaced and started again after, with the new package, or with the old one when the replace failed; one that may not run (disabled, no longer usable) stays down.

### set_extension_host_params

- **Since:** 0.1.0-beta.9
- **Params:** `extension_id: &str`, `params: Map<String, Value>`
- **Result:** `Result<()>`
- **Errors:** `extension.notFound` (the id is not a valid extension id; an extension need not be installed, since 0.1.0-beta.10), `sync.invalidRemoteConfig`
- **Events:** -
- **Example:** `set_extension_host_params("Vault", params).await?`
- **Notes:** Host-owned parameters for an extension's long-lived process, such as OAuth client ids. Memory only: never stored, logged, announced or shown; replaced whole on each call; gone when the engine closes; core never reads them. They reach `initialize.hostParams` at every start and, for a `Remote`, every `configure` and `authorize` as top-level members. A call while the process runs sends `hostParamsChanged` and re-sends every `configure`; it never restarts the process. Members named `remoteId`, `config`, `secrets`, `protocolVersion` or `language` are refused with `data.paths` like `['/remoteId']`. Since 0.1.0-beta.10 any valid extension id (the rule of a manifest's `id`) is accepted, installed or not: the params wait in memory and are delivered when the extension is installed and its process starts; an id that is not valid is `extension.notFound`. Also since 0.1.0-beta.10 the engine adds a `language` member (the `host.language` tag, absent while none is set) to `initialize.hostParams` and `hostParamsChanged.hostParams` of every `Remote` and `Service` process, never to `configure` or `authorize` and never to what log scrubbing hides; see [`set_host_language`](lifecycle.md#set_host_language).

## Service requests and presence texts

Since 0.1.0-beta.10 a `Service` that holds the `library` permission ([manifest.md](../manifest.md#permissions)) may call the engine. The process sends a JSON-RPC request on its stdout and gets its answer on its stdin ([sidecar.md](../sidecar.md)); there is no engine method to call, the requests are answered by the engine itself. Two are known; any other method, and any call from a service without `library`, is answered -32601 as before.

- `getGame {gameId}`: the library's view of the game: `gameId`, `title` (effective), `sortTitle?` (only when it differs from the title), `platform?` (the first of the game's platforms), `tags`, `collections`, `links` (`{kind: "store" | "website" | "other", url, label?}`), `providerIds` (`{namespace: key}` of the canonical id, empty for `local` and `lapis-tree-v1`; merged aliases are not added), `artwork` (`cover`, `hero`, `icon`, `logo`, each `{url?, path?}` with `path` an absolute file path, an image with neither is left out), `playtime` (`totalSeconds`, `sessionCount`, `lastPlayedAtMs?`: the effective stored values, with the player's overrides and never a live run), `achievements` (`unlocked`, `total`), `device` (`deviceId`, `name`) and `settings` (the caller's own [effective settings](#effective_game_extension_settings) for the game, nobody else's). Optional members are absent, never `null`. An unknown game fails with `game.notFound`.
- `getPresenceText {gameId, language}`: [`presence_text`](metadata.md#presence_text) for the game, as a [`PresenceTextDto`](../dtos.md#presencetextdto), or `null` when no provider has texts. A bad tag fails with `engine.invalidLanguageTag`.

A failure is JSON-RPC -32000 with the engine's stable code as `data.code`; missing or ill-typed params are -32602. At most 20 requests a second are answered for each service; the next one is `extension.rateLimited` ([errors](../errors/extensions.md#extensionratelimited)), and so is a request that finds 64 waiting. Params and results are never logged. The host language reaches a `Service` as the `language` member of `hostParams`; see [`set_extension_host_params`](#set_extension_host_params).

## Extension calls and processes

Guide: [Extension calls and Services](../../engine-api.md#extension-calls-and-services). Source: `crates/lapis-engine/src/extension_call.rs`, `extension_call_remote.rs`, `extension_processes.rs`.

### extension_call

- **Since:** 0.1.0-beta.9
- **Params:** `id: &str`, `method: &str`, `params: Value`
- **Result:** `Result<Value>`
- **Errors:** `extension.notFound`, `extension.disabled`, `extension.notUsable`, `extension.callNotAllowed`, `extension.callFailed`, `extension.callTimeout`, `extension.notRunning`, `extension.protocolMismatch`, `sync.remoteNotFound`
- **Events:** -; a `status` refresh may emit `remotesChanged` and `syncStateChanged`
- **Example:** `extension_call("Relay", "x.ping", json!({"n": 1})).await?` for a Service; `extension_call("Vault", "unlock", json!({"remoteId": id, "passphrase": p})).await?` for a Remote
- **Notes:** Calls `method` of the extension's process and returns its answer unchanged, within 60 s (the wait for a starting process counts). `params` is an object; `null` is read as `{}`; anything else is `extension.callNotAllowed`. A method name is 1 to 128 bytes without control characters. A `Service` takes any method except `initialize`, `shutdown` and names starting `$/`; its process starts for the call when it is not running (`demand`). A `Remote` takes `authorize`, `test`, `unlock`, `lock` and `status` with the `remoteId` of one of its instances (`extension.callNotAllowed` when missing, `sync.remoteNotFound` when unknown or another extension's) and `x.*` methods with an optional `remoteId`; every other method is the engine's. A `Remote` with no instance starts for an `x.*` call and keeps running until it is disabled, uninstalled, updated, its last instance is removed or the engine closes. `authorize` also carries the members set by [`set_extension_host_params`](#set_extension_host_params) (they win over same-named members of `params`); a `Service`'s params are passed untouched. After an answer (a result or an error of the process) to a call naming an instance, the instance's wait for the user ends and a pass is asked for. A `status` result is stored as the instance's status like a `statusChanged`; after a successful `unlock`, `lock` or `test` the engine asks `status` (best effort, 30 s) and stores that. A process error is `extension.callFailed` with `data` `{code, message, data}`, scrubbed of the extension's secrets and host params; a timeout sends `$/cancel` and is `extension.callTimeout`. Params, results and error data are never logged, stored, announced or put in an error message. Source: `crates/lapis-engine/src/extension_call.rs`.

### extension_processes

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** `Result<Vec<ExtensionProcessDto>>`
- **Errors:** -
- **Events:** -
- **Example:** `let running = engine.extension_processes().await?;`
- **Notes:** The process of every `Remote` and `Service` extension that has one now: `{id, kind, state, restarts, message?}`, sorted by id; the facts `extensionProcessChanged` carries, for a host that was not listening when they changed. An extension whose process was never started (disabled, a `demand` Service not yet called, a `Remote` with no instance) has no entry. Source: `crates/lapis-engine/src/extension_processes.rs`.
