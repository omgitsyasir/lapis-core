# lapis-core reference

One entry per public item of lapis-core: engine methods, DTOs, events, error codes, IPC,
sidecar methods, the extension manifest, overlays, the tree hash and the store. The guides
([engine-api.md](../engine-api.md), [extensions.md](../extensions.md)) explain how things fit
together; `protocol/v1/` stays the normative source for wire formats.

## Doc standard

Every entry is a `###` heading that is **exactly the item's name** (optionally in backticks),
followed by these fields:

**Name · Since · Params · Result · Errors · Events · Example · Notes**

- **Name** is the heading itself.
- A field that does not apply says `-`; one nobody has written yet says `TODO`.
- **Since** is the release that shipped the item. Everything that existed at
  `0.1.0-beta.5` says `0.1.0-beta.5 or earlier`; new surfaces name the release that ships them
  (for example `0.1.0-beta.6`).
- Items that are not calls rename the middle fields to what fits them: data types use
  Since · Fields · Used by · Example · Notes; events Since · Payload · Emitted when · Emitted by ·
  Example · Notes; error codes Since · Meaning · Returned by · Notes; tables and settings keys
  Since · Shape · Owner · Notes.
- A `##` heading groups entries by area. A `#### ` heading or a heading inside a fenced code
  block is never an entry.

A filled-in entry:

```md
### open

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `config: EngineConfig`
- **Result:** `Result<(Self, StartupReport)>`
- **Errors:** `engine.alreadyRunning`
- **Events:** TODO
- **Example:** `let (engine, report) = LapisEngine::open(EngineConfig::new(data_dir)).await?;`
- **Notes:** Takes the data folder's lock, recovers what an earlier engine left and loads the extensions.
```

## Index

| File | Covers | Checked by `just docs-check` |
| :--- | :--- | :--- |
| [engine-methods.md](engine-methods.md) + [engine/](engine/) | every `pub fn` of `impl LapisEngine` | yes: `###` in any `##` section of the index and every `engine/*.md` |
| [dtos.md](dtos.md) | engine DTOs and other data types | yes: only `###` under `## Engine DTOs` (every `pub` type of `lapis-engine/src/dto.rs` and `*_dto.rs`) |
| [events.md](events.md) | `EngineEvent` by its JSON `type` | yes: every `###` |
| [errors.md](errors.md) + [errors/](errors/) | error, notice and diagnostic codes | yes: every `###` of the index and every `errors/*.md`, against the [code rule](errors.md#what-just-docs-check-counts-as-a-code) |
| [ipc.md](ipc.md) | local JSON-RPC methods and notifications | yes: `###` under `## Methods` (`ClientMessage`) and `## Notifications` (`Notification`) |
| [sidecar.md](sidecar.md) | methods the engine sends to extension sidecars | no |
| [manifest.md](manifest.md) | `lapis-extension.json` | no |
| [overlay-packs.md](overlay-packs.md) | `.lapis-vanilla/`, overlay packs, bindings, processor overlays | no |
| [tree-hash.md](tree-hash.md) | `lapis-tree-v1` | no |
| [achievement-formats.md](achievement-formats.md) | achievement file layouts, source patterns and limits | no |
| [blobs.md](blobs.md) | the blob store, save manifests and nodes, blob GC | no |
| [merge.md](merge.md) | applying received sync ops: `receive_batch`, `apply_pending`, `MergeReport`, the merge rules per dataset | no |
| [store.md](store.md) | `records.db` tables and settings keys | no |
| [../../protocol/v1/lapis-sync.md](../../protocol/v1/lapis-sync.md) | sync between devices, Remote and Service extension kinds (spec; API from beta.9; Service events and requests from beta.10, detailed in [lapis-extension-sidecar.md](../../protocol/v1/lapis-extension-sidecar.md)) | no |
| [../local-development.md](../local-development.md) | building a downstream repo against a local lapis-core | no |

## `just docs-check`

```sh
just docs-check            # or: .\scripts\dev.ps1 docs-check
```

It parses the workspace sources (`xtask/docs-check`, binary `lapis-docs-check`) and compares
each checked surface above with the `###` headings. It prints one `missing in ...` line per
item with no entry, one `stale in ...` line per entry that names nothing that exists, one
`duplicate in ...` line per repeated heading, and then `docs-check: N missing, M stale`. It
exits 1 if anything is reported or a file can't be read.

It is **non-blocking until P2**: `just verify` does not run it, and CI runs it in its own job
with `continue-on-error: true`. Keep it at `0 missing, 0 stale` anyway: add the entry in the
same change that adds the item.
