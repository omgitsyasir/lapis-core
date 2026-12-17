# Extension manifest

`lapis-extension.json`, the manifest at the root of every extension package. Not checked by
`just docs-check`. Entry format: [README](README.md#doc-standard).

Normative sources:

- [lapis-extension.schema.json](../../protocol/v1/lapis-extension.schema.json): the v2 schema
  (current); [lapis-extension.v1.schema.json](../../protocol/v1/lapis-extension.v1.schema.json):
  the v1 schema, kept for reference.
- [lapis-extension-package.md](../../protocol/v1/lapis-extension-package.md): layout, integrity
  checks, what can run. `publisherKey` and `signature` are ignored since `0.1.0-beta.6`.
- [lapis-extension-releases.md](../../protocol/v1/lapis-extension-releases.md): the release asset
  and how a release is chosen and updated.
- [extensions.md](../extensions.md): the guide for extension authors.

## Versions

### v1

- **Since:** 0.1.0-beta.5 or earlier (still read)
- **Params:** -
- **Result:** -
- **Errors:** `extension.invalidManifest` when the manifest does not validate; `extension.unsupportedKind` for a kind v2 removed
- **Events:** `extensionsChanged` when a package is (re)loaded
- **Example:** see [Package and manifest](../extensions.md#package-and-manifest)
- **Notes:** `"schemaVersion": 1`, or no `schemaVersion` at all. Still loads: `publisherKey` and `signature` are ignored, the v2 kinds are accepted. The kinds only v1 had (`Discover`, `ManifestSource`, `Preset`, `SaveSync`) are refused: a load error starting `unsupported kind '<Kind>'`, or `extension.unsupportedKind` when installing.

### v2

- **Since:** 0.1.0-beta.6
- **Params:** -
- **Result:** -
- **Errors:** `extension.invalidManifest` when the manifest does not validate (also any `schemaVersion` other than 1 or 2)
- **Events:** `extensionsChanged` when a package is (re)loaded
- **Example:** see [Package and manifest](../extensions.md#package-and-manifest)
- **Notes:** `"schemaVersion": 2` (required by the schema). No `publisherKey`/`signature`. `kind` is `Overlay`, `Acquisition`, `MetadataProvider`, `Companion`, `Remote` or `Service`; each `provides` entry starts with its prefix: `overlay:`, `acquisition:`, `metadata:`, `companion:`, `remote:`, `service:`. `Remote` runs as a long-lived sidecar (needs a `remote` section and an entry point); `Service` runs as a long-lived sidecar too (needs schema version 2 and an entry point; an optional [`service`](#service) section). `lapis-extpack pack` always writes v2. Per-field entries: TODO.

## Fields

### permissions

- **Since:** 0.1.0-beta.5 or earlier (`library` since 0.1.0-beta.10, `friends` since 0.1.0-beta.12)
- **Params:** optional array of `network`, `server`, `gameFiles`, `library` and `friends`, without repeats
- **Result:** what the engine offers the extension; not a sandbox. `ExtensionManifest.permissions` holds it as `Permission`
- **Errors:** `extension.invalidManifest` for an unknown name or a repeat
- **Events:** -
- **Example:** `"permissions": ["library"]`
- **Notes:** `library` reads the library (titles, tags, playtime, artwork links, what is being played). Any kind may declare it, but only a `Service` uses it: without it a `Service` gets no `service.events` and its [`getGame`](sidecar.md#getgame) and [`getPresenceText`](sidecar.md#getpresencetext) requests are answered `-32601`. Hosts show it at install like the others. `DaemonInfo.library` tells whether a manifest lists it. `friends` makes a `Service` (with `network`, providing `service:friends`) the friend transport; `DaemonInfo.friends` tells whether a manifest lists it.

### configSchema

- **Since:** 0.1.0-beta.7 (schema version 2 only; a v1 manifest with it is `extension.invalidManifest`)
- **Params:** an optional JSON Schema object describing the extension's config
- **Result:** offered to hosts by `extension_config` (`ExtensionConfigDto.schema`); values are checked by `set_extension_config` and given to the extension in `.lapis/extension-config.json`, secrets in `LAPIS_EXTENSION_SECRETS` ([sidecar.md](sidecar.md#config))
- **Errors:** `extension.invalidManifest` (the package fails to load) when it uses anything outside the subset below; the message names the schema path, like `configSchema/properties/port: unsupported keyword 'oneOf'`
- **Events:** -
- **Example:** `"configSchema": {"type": "object", "required": ["host"], "properties": {"host": {"type": "string", "minLength": 1}, "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 8080}, "token": {"type": "string", "format": "secret"}}}`
- **Notes:** A closed subset of draft 2020-12. The root must be `"type": "object"`. Allowed keywords, nothing else: `$schema` (root only, string); `type` (`object`, `array`, `string`, `number`, `integer`, `boolean`; since 0.1.0-beta.11 also `[T, "null"]` in either order for `T` in `string`, `number`, `integer`, `boolean`, where `null` is valid and the other keywords such as `minimum` and `maxLength` apply to the non-null value, see fixture `protocol/v1/fixtures/config-schema/nullable.json`); `properties`; `required` (unique names of listed properties); `enum` (non-empty); `minimum`/`maximum` (on `number`/`integer`); `minLength`/`maxLength` (non-negative integers, on `string`); `pattern` (on `string`; Rust `regex` syntax, so no lookaround or backreferences, unanchored as in JSON Schema, at most 1024 bytes); `items` (on `array`); `default` (must fit its own schema); `description`, `title`; `format: "secret"` (on `string` only). A secret may not be `required`, have a `default`, or sit under `items`. At most 16 levels deep and 64 KiB. Properties the schema does not list are allowed in values. A `format: "secret"` value is kept only in the OS keychain, never in `records.db` or a file (see [extensions.md](../extensions.md#config)).

### gameSettingsSchema

- **Since:** 0.1.0-beta.10 (schema version 2 only; a v1 manifest with it is `extension.invalidManifest`)
- **Params:** an optional JSON Schema object describing what one game's settings for the extension may hold; any extension kind
- **Result:** checked by `set_game_extension_settings` and read with `game_extension_settings` and `effective_game_extension_settings`; the settings sync per key (`gameExtensionSettings` ops)
- **Errors:** `extension.invalidManifest` (the package fails to load) when it uses anything outside the [`configSchema`](#configschema) subset, has `format: "secret"` anywhere, or the manifest is schema version 1; the message names the path, like `gameSettingsSchema/properties/token: a secret can't be a game setting`
- **Events:** -
- **Example:** `"gameSettingsSchema": {"type": "object", "properties": {"line1": {"type": "object", "properties": {"template": {"type": "string", "maxLength": 128}}}, "buttons": {"type": "array", "items": {"type": "object", "properties": {"url": {"type": "string", "pattern": "^https://"}}}}, "applicationId": {"type": "string"}}}`
- **Notes:** The same dialect and limits as `configSchema`, without secrets. A key may be in only `gameSettingsSchema` (`applicationId`), only `configSchema` (a default for every game) or both (a default the game can override); no rule forbids overlap. Only the top-level keys of a game's settings are overlaid: an object or array a game sets replaces the extension's value whole. `default`s here are not applied. A local write is checked for the keys it changes: each must be a property of the schema and fit it, the root `required` is not enforced (`{}` inherits everything). A `null` is valid only for a property whose schema accepts it under the existing checks: no `type`, or a nullable type like `["integer", "null"]` (since 0.1.0-beta.11), and `enum` absent or listing `null`; there is no `type: "null"` on its own. Keys merged from another device that this schema doesn't know or rejects are kept and passed through unchanged.

### overlay

- **Since:** 0.1.0-beta.5 or earlier (`role`, `emulates` since 0.1.0-beta.7; `prepare`, `prepareOptional`, `replace[].arch` since 0.1.0-beta.8, schema version 2 only)
- **Params:** `replace` (`target`, `source`, `arch?`: `x86` \| `x86_64` \| `arm64`), `add` (`path`, `source`, `beside`), `role` (`emulator` \| `patch` \| `mod`, default `patch`), `emulates` (optional, `^[a-z0-9-]{1,64}$`), `prepare` (boolean, default `false`), `prepareOptional` (boolean, default `false`)
- **Result:** the pack's files laid over a game ([overlay-packs.md](overlay-packs.md#overlay-pack)); `role` and `emulates` appear on its `RegistryDto.overlay[]` entry
- **Errors:** `extension.invalidManifest` for unsafe paths, a source that isn't one of its files, a non-`Overlay` kind, a missing `gameFiles` permission, an unknown `role` or a bad `emulates`; `prepare` without an entry point, `prepareOptional` without `prepare`, `prepare`/`prepareOptional`/`arch` in a schema version 1 manifest, the same (target, arch) twice, or one target mixing rules with and without `arch`
- **Events:** -
- **Example:** `"overlay": {"replace": [{"target": "steam_api64.dll", "source": "files/steam_api64.dll"}], "role": "emulator", "emulates": "steam"}`
- **Notes:** `role` and `emulates` are labels for hosts: core applies every role the same way and never interprets `emulates` (a canonical-id namespace the pack declares it stands in for). `prepare` runs `entryPoints[0]` of each platform package before each launch ([overlay prepare](overlay-packs.md#overlay-prepare)), so every platform package of such a pack declares its own program (e.g. `lapis-emu-prepare.exe` / `lapis-emu-prepare`). `arch` picks a rule by the game file's machine ([replace arch](overlay-packs.md#replace-arch)).

### remote

- **Since:** 0.1.0-beta.9 (schema version 2 only)
- **Params:** `protocol` (`1`), `instanceSchema` (a JSON Schema object in the `configSchema` subset; `format: "secret"` fields go to the OS keychain per instance), `datasets` (optional, non-empty, unique; `library`, `playtime`, `achievements`, `history`, `configProfiles`, `saves`; all six when absent), `maxInstances` (optional, at least 1), `maxBlobBytes` (optional, 1 to 268435456, default 268435456), since 0.1.0-beta.11 `encryption` (optional, `none`, `endToEnd` or since 0.1.0-beta.12 `perInstance`, default `none`: `endToEnd` only when every instance encrypts before anything leaves the device, so private datasets may be pushed to it; `perInstance` when each instance reports it in its `status`; `identity` and `joinMailbox` can't be listed in `datasets`)
- **Result:** the extension is run as a long-lived sidecar ([sidecar.md](sidecar.md#long-lived-sidecars)); `ExtensionManager::remote_info` returns the section
- **Errors:** `extension.invalidManifest` when the kind is `Remote` and the section or an entry point is missing, when another kind has the section, when the schema version is 1, or when a member breaks a rule above (an `instanceSchema` error names `remote/instanceSchema/...`)
- **Events:** -
- **Example:** `"remote": {"protocol": 1, "datasets": ["playtime", "saves"], "maxInstances": 4, "instanceSchema": {"type": "object", "required": ["bucket"], "properties": {"bucket": {"type": "string"}, "accessKey": {"type": "string", "format": "secret"}}}}`
- **Notes:** An extension that also acquires games ships its `Remote` as a second package, because a package has one kind. See [lapis-extension-package.md](../../protocol/v1/lapis-extension-package.md#remote).

### service

- **Since:** 0.1.0-beta.9 (schema version 2 only; `events` delivered since 0.1.0-beta.10)
- **Params:** `start` (optional: `open`, the default, or `demand`), `events` (optional array of names, any of the nine above, matching `^[a-z][A-Za-z0-9.]{0,63}$`, default empty)
- **Result:** the extension is run as a long-lived sidecar ([sidecar.md](sidecar.md#service-sidecars)); `ServiceManifest` and `ServiceStart` in `lapis-domain` carry it; `ExtensionManager::daemon_info` returns `service_start`
- **Errors:** `extension.invalidManifest` when the kind is `Service` and the schema version is 1 (`kind Service needs schema version 2`) or there is no entry point (`kind Service needs an entry point`), when another kind has the section (`service is only for kind Service`), when `start` is not `open` or `demand`, or when an `events` name does not match its pattern
- **Events:** -
- **Example:** `"service": {"start": "demand"}`
- **Notes:** The section is optional: a `Service` without it starts at `open`. `open` starts the process when the engine opens and when the extension is enabled; `demand` at the first `extension_call`. `events` names the engine events the service wants (Since 0.1.0-beta.10, with the [`library`](#permissions) permission): `runStarted`, `runEnded`, `runPidsChanged`, `runAttributesChanged`, `richPresence`, `achievementUnlocked`, `statsUpdated`, `gameChanged` and `gameExtensionSettingsChanged` (`lapis_domain::SERVICE_EVENTS`), each delivered as the notification [`event`](sidecar.md#event). A name the engine does not know is accepted and ignored. Without `library` nothing is delivered. A `Service` with schema version 1 or no entry point does not load: it is a load error with the reason above, listed as unusable, and never started. See [lapis-extension-package.md](../../protocol/v1/lapis-extension-package.md#service).
