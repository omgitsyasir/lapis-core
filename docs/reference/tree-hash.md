# Tree hash

`lapis-tree-v1`: the BLAKE3 hash of an install folder that transfers verify against
(`crates/lapis-fs`). The normative source, with exclusions, overlays and golden vectors, is
[lapis-tree-v1.md](../../protocol/v1/lapis-tree-v1.md). Not checked by `just docs-check`.
Entry format: [README](README.md#doc-standard).

## Surfaces

### lapis-tree-v1

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** an install folder
- **Result:** a root hash (`TreeHash`) and a manifest of files
- **Errors:** `tree.unhashable`, `tree.mismatch` (on a transfer, see [errors/transfers.md](errors/transfers.md))
- **Events:** -
- **Example:** see [Golden vector](../../protocol/v1/lapis-tree-v1.md#golden-vector)
- **Notes:** `.lapis-vanilla/` and other Lapis folders are excluded; see [Exclusions](../../protocol/v1/lapis-tree-v1.md#exclusions) and [Overlays](../../protocol/v1/lapis-tree-v1.md#overlays).
