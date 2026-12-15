# Extension manifest

`lapis-extension.json`, the manifest at the root of every extension package. Not checked by
`just docs-check`. Entry format: [README](README.md#doc-standard).

Normative sources:

- [lapis-extension.schema.json](../../protocol/v1/lapis-extension.schema.json): the v1 schema.
- [lapis-extension-package.md](../../protocol/v1/lapis-extension-package.md): layout, integrity
  checks, what can run. `publisherKey` and `signature` are ignored since `0.1.0-beta.6`.
- [lapis-extension-releases.md](../../protocol/v1/lapis-extension-releases.md): the release asset
  and how a release is chosen and updated.
- [extensions.md](../extensions.md): the guide for extension authors.

## Versions

### v1

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** -
- **Errors:** `extension.invalidManifest` when the manifest does not validate
- **Events:** `extensionsChanged` when a package is (re)loaded
- **Example:** see [Package and manifest](../extensions.md#package-and-manifest)
- **Notes:** Fields, kinds (`Acquisition`, `MetadataProvider`, `Overlay`, `Discover`, `ManifestSource`, `SaveSync`, `Preset`, companions), capabilities and permissions are defined by the schema. Per-field entries: TODO.

### v2

- **Since:** TODO (planned for P1)
- **Params:** -
- **Result:** -
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO: not designed yet.
