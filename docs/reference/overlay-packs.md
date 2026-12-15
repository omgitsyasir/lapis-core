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

- **Since:** 0.1.0-beta.5 or earlier (`role`, `emulates` since 0.1.0-beta.7)
- **Params:** the manifest's `overlay` object: `replace` (`target`, `source`), `add` (`path`, `source`, `beside`), `role` (`emulator` | `patch` | `mod`, default `patch`) and `emulates` (optional canonical-id namespace, `^[a-z0-9-]{1,64}$`)
- **Result:** -
- **Errors:** `extension.nothingToReplace`, `extension.notOverlay`, `extension.sourceChanged`
- **Events:** -
- **Example:** see [Overlay packs](../extensions.md#overlay-packs)
- **Notes:** Needs the `gameFiles` permission and to be enabled; its integrity is checked before it is applied. Can't add the program that is launched. `role` and `emulates` only label the pack for hosts (shown on `RegistryDto.overlay[]` as `role` / `emulates?`); core applies every role alike and never interprets `emulates`.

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
