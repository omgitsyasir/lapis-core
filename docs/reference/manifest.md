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
- **Notes:** `"schemaVersion": 2` (required by the schema). No `publisherKey`/`signature`. `kind` is `Overlay`, `Acquisition`, `MetadataProvider`, `Companion`, `Remote` or `Service`; each `provides` entry starts with its prefix: `overlay:`, `acquisition:`, `metadata:`, `companion:`, `remote:`, `service:`. `Remote` and `Service` are accepted and listed, not run yet. `lapis-extpack pack` always writes v2. Per-field entries: TODO.
