# Engine methods: Extensions

Loading, approving, trusting, installing and updating extensions. Entry format: [README](../README.md#doc-standard).

## Extensions

Guide: [extensions.md](../../extensions.md#trust-and-approval). Source: `crates/lapis-engine/src/extensions.rs`.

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
- **Notes:** The recorded extensions, why any failed, and whose signatures count.

### registry

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `Result<RegistryDto>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** What the usable extensions offer right now.

### approve

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: &str`, `version: &str`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Lets this exact build run once it is enabled.

### revoke_approval

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: &str`, `version: &str`
- **Result:** `Result<bool>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO

### set_enabled

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: &str`, `enabled: bool`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO

### trust_publisher

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `key: &str`, `name: &str`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Adds or renames a publisher by its base64 ed25519 public key.

### untrust_publisher

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `key: &str`
- **Result:** `Result<bool>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO

## Extension installs

Guide: [extensions.md](../../extensions.md#installing-from-github-releases). Source: `crates/lapis-engine/src/installs.rs`.

### install_extension

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `repo: &str`, `options: InstallOptions`
- **Result:** `Result<InstalledExtension>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Downloads an extension from the releases of `owner/repo` and puts it in the first extension folder. It is never trusted, approved or enabled by this.

### install_extension_file

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `archive: &Path`
- **Result:** `Result<InstalledExtension>`
- **Errors:** `extension.sourceConflict`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Installs a signed `lapis-extension-<platform>.zip` that is on disk, such as one a friend sent. It is never trusted, approved or enabled by this, and an id that came from a GitHub release is refused (`extension.sourceConflict`).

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
