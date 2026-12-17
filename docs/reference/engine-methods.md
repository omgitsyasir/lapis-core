# Engine methods

Every public method of `LapisEngine` (`crates/lapis-engine`), one `###` entry each, split by area.
The narrative guide is [engine-api.md](../engine-api.md). Entry format: [README](README.md#doc-standard).

Common to all calls that return `Result`: `engine.shuttingDown` once `shutdown` has begun, and
`internal` for anything unexpected. They are not repeated per entry.

| Area | File |
| :--- | :--- |
| Open, shut down, subscribe, diagnostics | [engine/lifecycle.md](engine/lifecycle.md) |
| Library, adding and editing games, identity, install folders, user details, media, DLC | [engine/library.md](engine/library.md) |
| Versions, achievements, playtime, stats | [engine/progress.md](engine/progress.md) |
| Refresh/metadata, presence texts, search, probe, save-path suggestions | [engine/metadata.md](engine/metadata.md) |
| Installs/transfers, uninstall | [engine/transfers.md](engine/transfers.md) |
| Launch, suspend, scripts, overlays, processor | [engine/launch.md](engine/launch.md) |
| Saves, store identity, emulator saves | [engine/saves.md](engine/saves.md) |
| Sync, devices, save conflicts, save nodes of every device | [engine/sync.md](engine/sync.md) |
| Sync instances (`Remote` extensions): add, update, rename, remove | [engine/remotes.md](engine/remotes.md) |
| User identity: read and create | [engine/identity.md](engine/identity.md) |
| Signed documents: profile, avatar, identity settings, my documents, friends' documents | [engine/documents.md](engine/documents.md) |
| Friends: the list, nicknames, accepting, removing, blocking | [engine/friends.md](engine/friends.md) |
| Extensions, installs, `extension_call`, `extension_processes` | [engine/extensions.md](engine/extensions.md) |
| Data and storage: usage by category, clearing media, pruning snapshots, removing finished transfers | [engine/storage.md](engine/storage.md) |

`just docs-check` reads this file and every `engine/*.md`, and compares their `###` headings (in
any `##` section) with the `pub fn`s of the `impl LapisEngine` blocks.
