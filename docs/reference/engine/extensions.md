# Engine methods: Extensions

Loading, enabling, installing and updating extensions. Entry format: [README](../README.md#doc-standard).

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
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** What the usable extensions offer right now.

### set_enabled

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: &str`, `enabled: bool`
- **Result:** `Result<()>`
- **Errors:** `extension.notFound`; when enabling, `extension.integrity`, `extension.wrongPlatform`, `extension.tooLarge`, `extension.notUsable`
- **Events:** `extensionsChanged` on success
- **Example:** `engine.set_enabled("example-provider", true).await?;`
- **Notes:** Enabling checks the package's integrity again; an enabled, sound extension runs, with no approval. Disabling always works.

## Extension installs

Guide: [extensions.md](../../extensions.md#installing-from-github-releases). Source: `crates/lapis-engine/src/installs.rs`.

### install_extension

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `repo: &str`, `options: InstallOptions`
- **Result:** `Result<InstalledExtension>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Downloads an extension from the releases of `owner/repo` and puts it in the first extension folder. A new install is never enabled by this; an update keeps the player's choice unless a data-only package now can run code.

### install_extension_file

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `archive: &Path`
- **Result:** `Result<InstalledExtension>`
- **Errors:** `extension.sourceConflict`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Installs a `lapis-extension-<platform>.zip` that is on disk, such as one a friend sent. A new install is never enabled by this, and an id that came from a GitHub release is refused (`extension.sourceConflict`).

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
- **Notes:** Installs the newer release of an extension, chosen as it was installed. `None` when there is none.
