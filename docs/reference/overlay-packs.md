# Overlays and overlay packs

The filesystem overlay (`crates/lapis-fs`) lays files over a game's install for the length of a
launch and keeps the originals in `.lapis-vanilla/`. It is used by overlay packs (extensions of kind
`Overlay`, such as storefront emulators), by overlay bindings, and by the executable processor.
Not checked by `just docs-check`. Entry format: [README](README.md#doc-standard).

Guides: [Overlay packs](../extensions.md#overlay-packs) (pack format) and
[Overlays](../engine-api.md#overlays) (bindings, launch order, failure handling).

## Surfaces

### .lapis-vanilla

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** -
- **Errors:** `overlay.blocked`, `overlay.pathConflict`, `overlay.stripIncomplete`
- **Events:** -
- **Example:** TODO
- **Notes:** The folder in the game's install that holds the originals an overlay replaced. Left out of `recalculate_install_size` and of tree hashes ([tree-hash.md](tree-hash.md#overlays)). Layout: TODO.

### overlay pack

- **Since:** 0.1.0-beta.5 or earlier (`role`, `emulates` since 0.1.0-beta.7; `prepare`, `prepareOptional`, `replace[].arch` since 0.1.0-beta.8)
- **Params:** the manifest's `overlay` object: `replace` (`target`, `source`, `arch?`), `add` (`path`, `source`, `beside`), `role` (`emulator` | `patch` | `mod`, default `patch`), `emulates` (optional canonical-id namespace, `^[a-z0-9-]{1,64}$`), `prepare` and `prepareOptional` (see [overlay prepare](#overlay-prepare))
- **Result:** -
- **Errors:** `extension.nothingToReplace`, `extension.notOverlay`, `extension.sourceChanged`, `overlay.archMismatch`; `overlay.prepareFailed`, `overlay.prepareTooLarge` with `prepare`
- **Events:** -
- **Example:** see [Overlay packs](../extensions.md#overlay-packs)
- **Notes:** Needs the `gameFiles` permission and to be enabled; its integrity is checked before it is applied. Can't add the program that is launched. `role` and `emulates` only label the pack for hosts (shown on `RegistryDto.overlay[]` as `role` / `emulates?`); core applies every role alike and never interprets `emulates`.

### overlay prepare

- **Since:** 0.1.0-beta.8
- **Params:** the manifest's `overlay.prepare: true` (and optional `overlay.prepareOptional`); the sidecar gets `{gameId, canonicalId, title, installDir, stagingDir, targetDirs, metadata, achievements, stats, dlc, language?, storeIdentity?}` ([sidecar.md](sidecar.md#prepare))
- **Result:** `{files: [<relative path>]}`: files in `stagingDir`, copied into the install and recorded in the pack's layer
- **Errors:** `overlay.prepareFailed`, `overlay.prepareTooLarge` (the launch fails, nothing is applied, the game is not started); with `prepareOptional` the launch notice `overlayPrepareSkipped` instead
- **Events:** a `diagnostic` (`launch.notice.overlayPrepareSkipped`, warning) for a skipped prepare
- **Example:** an emulator pack writing `bin/steam_settings/configs.user.ini` and `bin/steam_appid.txt` beside the replaced `steam_api64.dll`; see [the fixture](../../protocol/v1/fixtures/sidecar/prepare/ok.json)
- **Notes:** Runs before each launch with the pack bound, after the save snapshot and before any pack goes on, in binding order. The program is `entryPoints[0]` of the platform's package. 30 s in all; at most 1 GiB in total, no cap per file. Each returned path must be under one of `targetDirs` (the folders of the files the pack's replace rules match; `""` is the install root), name a regular file in `stagingDir` with no link on the way, and be listed once. A game file at a prepared path is backed up and restored on strip, like a replaced one (`replacesOriginal: true`); a path the pack itself writes is `overlay.pathConflict`. The staging folder (`<data>/overlay-staging/<game id>/<extension id>`) is emptied before and removed after each run. The prepared files are hashed again when applied, and the overlay is taken off if what it wrote differs.

### replace arch

- **Since:** 0.1.0-beta.8
- **Params:** `replace[].arch`: `x86` \| `x86_64` \| `arm64` (schema version 2)
- **Result:** of the rules for one target name, the one whose arch is the game file's PE, ELF or thin Mach-O machine replaces it
- **Errors:** `overlay.archMismatch` when the file's machine can't be read (not a binary, truncated, a fat Mach-O) or no rule has it: the launch fails and nothing is applied; `extension.invalidManifest` for the same (target, arch) twice, or a target mixing rules with and without `arch`
- **Events:** -
- **Example:** `"replace": [{"target": "libsteam_api.so", "source": "files/x86/libsteam_api.so", "arch": "x86"}, {"target": "libsteam_api.so", "source": "files/x86_64/libsteam_api.so", "arch": "x86_64"}]`
- **Notes:** Only the headers are read (`lapis_fs::read_machine`). Rules without `arch` apply to every file of the name, as before.

### overlay binding

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `{extensionId, confirmed, extraFiles: [{path, text}]}`
- **Result:** -
- **Errors:** `overlay.invalidBinding`, `extension.notFound`, `extension.notOverlay`; at launch `overlay.protectedTitle`, `overlay.needsConfirmation`
- **Events:** -
- **Example:** TODO
- **Notes:** Set with `set_game_overlays`, read with `game_overlays`; stored under the `overlay.bindings.*` setting ([store.md](store.md)).

### processor overlay

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** -
- **Errors:** logged as `processor.mountFailed`, `processor.pathOwned`, `processor.protected`
- **Events:** `processorStarted`, `processorFinished`
- **Example:** TODO
- **Notes:** The executable processor mounts its processed executable as an overlay layer after the packs. See [Executable processor](../engine-api.md#executable-processor).
