# Error codes: Extensions and sidecars

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

## `extension.`

### extension.assetAmbiguous

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** More than one asset of release '…' matches.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::AssetAmbiguous`. Source: `lapis-engine/src/error.rs`.

### extension.assetNotFound

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** No release asset matches '…'.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::AssetNotFound`. Source: `lapis-engine/src/error.rs`.

### extension.badArchive

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The archive can't be installed.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::BadArchive`. Source: `lapis-engine/src/error.rs`.

### extension.bundled

- **Since:** 0.1.0-beta.6
- **Meaning:** Extension '…' came with the app and can't be uninstalled; disable it instead.
- **Returned by:** `uninstall_extension` on an extension whose `source` is `bundled`
- **Notes:** Nothing changes. `set_enabled(id, false)` still works. From `ExtensionError::Bundled`. Source: `lapis-engine/src/error.rs`.

### extension.disabled

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Extension '…' is disabled.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::Disabled`. Source: `lapis-engine/src/error.rs`.

### extension.downloadFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Download failed.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::DownloadFailed`. Source: `lapis-engine/src/error.rs`.

### extension.idMismatch

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The release holds extension '…', not '…'.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::IdMismatch`. Source: `lapis-engine/src/error.rs`.

### extension.integrity

- **Since:** 0.1.0-beta.6
- **Meaning:** Extension '…' failed its integrity check: a listed file is missing, changed or of the wrong size, a file is not listed, or one is a link.
- **Returned by:** `set_enabled(id, true)`, `install_extension`, `install_extension_file`, `update_extension`, and at use (a sidecar start, an overlay pack applied at launch)
- **Notes:** From `ExtensionError::Integrity`. Source: `lapis-engine/src/error.rs`.

### extension.inUse

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Extension '…' has files in use, or runs right now.
- **Returned by:** `install_extension*` and `update_extension` (an old version can't be moved aside); `uninstall_extension` (since 0.1.0-beta.6: a sidecar of it is alive, it is an `Overlay` or `Companion` while a game runs, or its folder can't be moved)
- **Notes:** Nothing changes. From `ExtensionError::InUse`. Source: `lapis-engine/src/error.rs`.

### extension.invalidManifest

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Invalid extension manifest; invalid lapis-extension.json.
- **Returned by:** TODO
- **Notes:** From `CoreError::InvalidManifest`, `ExtensionError::InvalidManifest`. Since 0.1.0-beta.7 also a `configSchema` outside core's subset (the message names the schema path, like `configSchema/properties/port: unsupported keyword 'oneOf'`), a `configSchema` in a schema version 1 manifest, and an overlay `emulates` that isn't `^[a-z0-9-]{1,64}$`. Source: `lapis-engine/src/error.rs`.

### extension.invalidConfig

- **Since:** 0.1.0-beta.7
- **Meaning:** The config doesn't fit the extension's `configSchema`; the message lists each failing JSON pointer with why (at most 20, `; `-separated), like `/port: must be at most 65535; /host: is required`.
- **Returned by:** `set_extension_config`
- **Notes:** Nothing is stored and no event is emitted. The value must also be a JSON object of at most 64 KiB. Since 0.1.0-beta.10 `data.paths` lists the failing JSON pointers, and a top-level key re-sent equal to the stored value is not checked again (a value merged from a newer version can be sent back). From `ExtensionError::InvalidConfig`. Source: `lapis-engine/src/error.rs`.

### extension.noGameSettings

- **Since:** 0.1.0-beta.10
- **Meaning:** The extension's manifest declares no `gameSettingsSchema`.
- **Returned by:** `set_game_extension_settings`
- **Notes:** The reads (`game_extension_settings`, `effective_game_extension_settings`) don't need a schema. From `ExtensionError::NoGameSettings`. Source: `lapis-engine/src/extension_codes.rs`.

### extension.invalidGameSettings

- **Since:** 0.1.0-beta.10
- **Meaning:** The settings don't fit the extension's `gameSettingsSchema`: a key that is not a property of it, an empty key, or a value the property's schema refuses.
- **Returned by:** `set_game_extension_settings`
- **Notes:** `data.paths` lists the failing JSON pointers, like `["/line1/template", "/buttons/1/url"]`; the message gives each with why (at most 20). Only keys that differ from the stored ones are checked. Nothing is written and no event is emitted. From `ExtensionError::InvalidGameSettings`. Source: `lapis-engine/src/extension_codes.rs`.

### extension.invalidRepo

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The repository must be given as owner/repo.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::InvalidRepo`. Source: `lapis-engine/src/error.rs`.

### extension.loadError

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** An extension failed to load at open or `reload`.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event); also in `StartupReport.extensionErrors`
- **Notes:** Source: `lapis-engine/src/diagnostics.rs`.

### extension.noConfig

- **Since:** 0.1.0-beta.7
- **Meaning:** The extension's manifest declares no `configSchema`, so it has no config to set.
- **Returned by:** `set_extension_config`
- **Notes:** `extension_config` of such an extension succeeds with `schema: null`, `value: {}`. From `ExtensionError::NoConfig`. Source: `lapis-engine/src/error.rs`.

### extension.notFound

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** No extension '…'.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::NotFound`. Source: `lapis-engine/src/error.rs`.

### extension.notFromRelease

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Extension '…' was not installed from a release.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::NotFromRelease`. Source: `lapis-engine/src/error.rs`.

### extension.notOverlay

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Extension '…' is not an overlay pack.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::NotAnOverlay`. Source: `lapis-engine/src/error.rs`.

### extension.notRunnable

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Extension '…' has no program that can be run.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::NotRunnable`. Source: `lapis-engine/src/error.rs`.

### extension.notUsable

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Extension '…' can't be used.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::NotUsable`. Source: `lapis-engine/src/error.rs`.

### extension.nothingToReplace

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Nothing in the game folder is replaced by '…'.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::NothingToReplace`. Source: `lapis-engine/src/error.rs`.

### extension.rateLimited

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** GitHub's rate limit is used up. Since 0.1.0-beta.10 it also answers a request of a `Service` (`getGame`, `getPresenceText`) as `data.code` of a -32000 error when the service has made more than 20 requests in one second, or when 64 are already waiting for the engine.
- **Returned by:** TODO; the requests of a `Service` (Since 0.1.0-beta.10)
- **Notes:** From `ExtensionError::RateLimited`. The limit of requests is checked first, before the method and the `library` permission, so a service that floods the engine is told so whatever it asks. Source: `lapis-engine/src/error.rs`, `lapis-engine/src/service_requests.rs`.

### extension.releaseNotFound

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Release not found; a private repository needs a token.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::ReleaseNotFound`. Source: `lapis-engine/src/error.rs`.

### extension.secretStoreUnavailable

- **Since:** 0.1.0-beta.7
- **Meaning:** The OS keychain (`EngineConfig.secret_store`) can't be used: missing, locked, or refused access. Secrets never fall back to plaintext.
- **Returned by:** `set_extension_config` when the call sets or clears a secret (nothing is stored then); a warning `diagnostic` log entry when a sidecar or companion starts without its secrets (once per engine run per extension) and when `uninstall_extension` could not delete the secrets (it uninstalls anyway)
- **Notes:** `extension_config` still answers, with `secretsSet: []` and `secretStoreAvailable: false`. An extension whose schema declares no secret never touches the keychain. The message names the extension and the keychain's failure, never a secret. From `ExtensionError::SecretStoreUnavailable`. Source: `lapis-engine/src/error.rs`, `lapis-extensions/src/secrets.rs`.

### extension.sourceChanged

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** '…' changed while it was applied, so the overlay was removed.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::SourceChanged`. Source: `lapis-engine/src/error.rs`.

### extension.sourceConflict

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Extension '…' is already installed from somewhere else.
- **Returned by:** `install_extension`, `install_extension_file`, `install_extension_folder`, `update_extension`; and in `StartupReport.bundled.failed` for a bundled zip
- **Notes:** Which source may replace which (since 0.1.0-beta.6): `bundled` only by `bundled`, and a bundled zip never replaces a `github`, `file` or `folder` install of the id (the player's package is kept and the zip is reported failed); `github` only by the same repository; `file` and `folder` by each other. From `ExtensionError::SourceConflict`. Source: `lapis-engine/src/error.rs`.

### extension.tooLarge

- **Since:** 0.1.0-beta.6
- **Meaning:** The package is too large: more than 5000 files or 2 GiB, a manifest over 4 MiB, or an archive over 2 GiB.
- **Returned by:** `install_extension`, `install_extension_file`, `update_extension`, `set_enabled(id, true)`
- **Notes:** From `ExtensionError::TooLarge`. Source: `lapis-engine/src/error.rs`.

### extension.unauthorized

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The token holds spaces or control characters; GitHub refused the token.
- **Returned by:** TODO
- **Notes:** From `ExtensionError::InvalidToken`, `ExtensionError::Unauthorized`. Source: `lapis-engine/src/error.rs`.

### extension.unsupportedKind

- **Since:** 0.1.0-beta.6
- **Meaning:** Unsupported kind '…': the manifest names a kind only schema version 1 had (`Discover`, `ManifestSource`, `Preset`, `SaveSync`).
- **Returned by:** `install_extension`, `install_extension_file`, `install_extension_folder`, `update_extension`
- **Notes:** Such a package in an extension folder is a load error (`extension.loadError`) whose message starts `unsupported kind '<Kind>'`, and gets no record. From `ExtensionError::UnsupportedKind`, `CoreError::UnsupportedKind`. Source: `lapis-engine/src/error.rs`.

### extension.unusable

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The extension asked cannot be used now.
- **Returned by:** a provider error from an extension sidecar; a transfer's `job.error.code`, or mapped by metadata calls
- **Notes:** Calls report it as `extension.notUsable`. Source: `lapis-engine/src/library_error.rs`, `lapis-extensions/src/host.rs`.

### extension.wrongPlatform

- **Since:** 0.1.0-beta.6
- **Meaning:** Extension '…' is not made for this platform: its `platforms` leaves it out.
- **Returned by:** `install_extension`, `install_extension_file`, `update_extension`, `set_enabled(id, true)`
- **Notes:** From `ExtensionError::WrongPlatform`. Source: `lapis-engine/src/error.rs`.

## `sidecar.`

### sidecar.cancelled

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The request was cancelled.
- **Returned by:** a provider error from an extension sidecar; a transfer's `job.error.code`, or mapped by metadata calls
- **Notes:** Metadata calls report `metadata.cancelled`. Source: `lapis-engine/src/library_error.rs`, `lapis-extensions/src/host.rs`, `lapis-extensions/src/session.rs`.

### sidecar.error

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The sidecar answered an error without a code.
- **Returned by:** a provider error from an extension sidecar; a transfer's `job.error.code`, or mapped by metadata calls
- **Notes:** Default code. Source: `lapis-extensions/src/wire.rs`.

### sidecar.exited

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The sidecar exited or closed its output without a response.
- **Returned by:** a provider error from an extension sidecar; a transfer's `job.error.code`, or mapped by metadata calls
- **Notes:** Retryable. Source: `lapis-extensions/src/session.rs`.

### sidecar.protocol

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The sidecar broke the protocol.
- **Returned by:** a provider error from an extension sidecar; a transfer's `job.error.code`, or mapped by metadata calls
- **Notes:** Metadata calls report `metadata.invalid`. Source: `lapis-engine/src/library_error.rs`, `lapis-extensions/src/session.rs`.

### sidecar.spawn

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The sidecar could not be started (since 0.1.0-beta.7 also: its `.lapis/extension-config.json` could not be written; retryable).
- **Returned by:** a provider error from an extension sidecar; a transfer's `job.error.code`, or mapped by metadata calls
- **Notes:** Source: `lapis-extensions/src/host.rs`, `lapis-extensions/src/host_search.rs`, `lapis-extensions/src/host_version.rs`, `lapis-extensions/src/session.rs`.

### sidecar.timedOut

- **Since:** 0.1.0-beta.8
- **Meaning:** An overlay pack's `prepare` took longer than its 30 s in all; its process tree was killed.
- **Returned by:** a provider error from `SidecarHost::run_prepare`; launches report it as `overlay.prepareFailed`
- **Notes:** Not retryable. Source: `lapis-extensions/src/host_prepare.rs`.

### sidecar.timeout

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The sidecar was silent for too long.
- **Returned by:** a provider error from an extension sidecar; a transfer's `job.error.code`, or mapped by metadata calls
- **Notes:** Retryable. Source: `lapis-extensions/src/session.rs`.

### sidecar.unsupported

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The sidecar does not know the method (`-32601`).
- **Returned by:** a provider error from an extension sidecar; a transfer's `job.error.code`, or mapped by metadata calls
- **Notes:** Metadata calls report `metadata.unsupported`. Source: `lapis-engine/src/library_error.rs`, `lapis-extensions/src/wire.rs`.

### extension.callNotAllowed

- **Since:** 0.1.0-beta.9
- **Meaning:** `extension_call` refused the call: the extension is not a `Remote` or `Service`, the method is not one its kind may be called with (a `Service`'s `initialize`, `shutdown` and `$/` names; every `Remote` method except `authorize`, `test`, `unlock`, `lock`, `status` and `x.*`), the method name is empty, over 128 bytes or has control characters, the params are not an object, or a `remoteId` is missing or not a string.
- **Returned by:** `extension_call`
- **Notes:** Nothing is sent to the process. `message` is `remoteId is required` for a missing `remoteId`. Source: `lapis-engine/src/call_codes.rs`, `call_rules.rs`, `error.rs`.

### extension.callFailed

- **Since:** 0.1.0-beta.9
- **Meaning:** The extension's process answered an `extension_call` with an error (or does not implement the method).
- **Returned by:** `extension_call`
- **Notes:** `data` is `{code, message, data}`: the process's `data.code` (`remote.failed` when it sent none; `sidecar.unsupported` for an unknown method), its message cut to 1 KiB, and its `data` with every string cut to 4 KiB. All of it is scrubbed of the extension's secrets and host params (replaced with `***`). `message` only says `the extension answered <code>`. Source: `lapis-engine/src/call_codes.rs`.

### extension.callTimeout

- **Since:** 0.1.0-beta.9
- **Meaning:** The process did not answer an `extension_call` within 60 s (waiting for a starting process counts).
- **Returned by:** `extension_call`
- **Notes:** `$/cancel` is sent for the request. The process may still be working on it. Source: `lapis-engine/src/call_codes.rs`.

### extension.notRunning

- **Since:** 0.1.0-beta.9
- **Meaning:** The extension's process is not running.
- **Returned by:** a sync instance's `status` and passes (`code` of a transport error, retryable), `add_remote` when the process could not be started, `extension_call` when it is not running, ends during the call or could not be started
- **Notes:** Source: `lapis-engine/src/remote_codes.rs`.

### extension.protocolMismatch

- **Since:** 0.1.0-beta.9
- **Meaning:** The sidecar answered `initialize` with a protocol other than 1; it is not started again.
- **Returned by:** `extensionProcessChanged.message`, `extension_processes`, the status of its instances, `extension_call`
- **Notes:** Enable the extension again after updating it. Source: `lapis-engine/src/remote_codes.rs`.

### extension.crashLoop

- **Since:** 0.1.0-beta.9
- **Meaning:** The process exited five times within ten minutes and is not started again.
- **Returned by:** a `diagnostic` log entry (warning), `extensionProcessChanged.message`, `extension_processes`, the status of its instances
- **Notes:** Enabling the extension again starts it. A `Service` call then fails `extension.notRunning`. Source: `lapis-engine/src/remote_codes.rs`.

### extension.notificationDropped

- **Since:** 0.1.0-beta.9
- **Meaning:** Notifications of an extension's process were dropped for exceeding 20 a second or 64 KiB.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** Logged at most once a second for each extension. Source: `lapis-engine/src/remote_events.rs`.

### extension.serviceEventIgnored

- **Since:** 0.1.0-beta.9
- **Meaning:** A `Service` manifest lists names in `service.events` that this engine does not know, which are ignored, or lists events without holding the `library` permission, so none is sent.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** Logged once for each extension while the engine runs, when its process is first started. One entry says both, when both apply. Since 0.1.0-beta.10 the engine sends the nine names of `SERVICE_EVENTS` as `event` notifications to a service with the `library` permission, so a warning is about a name outside those or about the missing permission; unknown names stay allowed. Source: `lapis-engine/src/services.rs`.
