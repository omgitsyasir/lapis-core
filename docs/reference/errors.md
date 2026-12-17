# Error codes

Every stable code the engine and its crates produce, one `###` entry each, grouped by prefix in
the files below. Match on the code; message text may change. Entry format:
[README](README.md#doc-standard); codes use Since · Meaning · Returned by · Notes.

Codes reach a host on four channels:

- **Call errors:** `EngineError { code, message, notices, data }` from a `LapisEngine` call; `data` (since 0.1.0-beta.9) is present only for codes that carry detail, such as `sync.blobMissing` (`{"retryable": bool}`) and `sync.remoteFailed` (`{"code": "<the remote's code>"}`).
- **Transfer failures:** `job.error.code` of a failed `TransferJob` (`transferChanged`): the
  provider's own code, an extension's `sidecar.*`, or one of the engine's.
- **Log entries:** the `code` of a `Diagnostic` (`diagnostics`, `diagnostic` event).
- **IPC:** `data.code` of a `-32000` JSON-RPC error.

| Prefixes | File |
| :--- | :--- |
| `engine.`, `game.`, `store.` | [errors/game.md](errors/game.md) |
| `launch.`, `run.`, `script.`, `processor.`, `companion.`, `playtime.` | [errors/launch.md](errors/launch.md) |
| `saves.`, `uninstall.`, `overlay.` | [errors/saves.md](errors/saves.md) |
| `library.`, `media.`, `metadata.`, `version.`, `wiki.` | [errors/library.md](errors/library.md) |
| `transfer.`, `commit.`, `delivery.`, `destination.`, `finalize.`, `install.`, `job.`, `provider.`, `staging.`, `tree.` | [errors/transfers.md](errors/transfers.md) |
| `extension.`, `sidecar.` | [errors/extensions.md](errors/extensions.md) |
| `ipc.` | [errors/ipc.md](errors/ipc.md) |
| `achievements.`, `rules.` | [errors/achievements.md](errors/achievements.md) |
| `sync.`, `remote.` | [errors/sync.md](errors/sync.md) |
| `settings.` | [errors/settings.md](errors/settings.md) |
| `identity.` | [errors/identity.md](errors/identity.md) |
| `document.`, `avatar.`, `friends.`, `invite.` | [errors/documents.md](errors/documents.md) |

## What `just docs-check` counts as a code

A string literal in non-test source of `crates/*/src` (macro arguments included, attributes and doc
comments excluded) whose prefix is one of the known ones above (and `media`, `metadata`, ...
as listed in `xtask/docs-check/src/codes.rs`), followed by a dot and `[a-z][a-zA-Z_]*`, that is not
a file extension (`game.exe`) and does not initialise a `*_KEY` / `*_PREFIX` constant (settings
keys, see [store.md](store.md)). `internal` is always expected.

Two transfer codes are still snake_case (`overlay.strip_incomplete`, `commit.half_applied`); the
rule accepts them so they are checked like the rest.

## Other

### internal

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Anything unexpected: an I/O or database error with no code of its own.
- **Returned by:** any call
- **Notes:** The message is for logs only. Source: `lapis-engine/src/error.rs`, `lapis-engine/src/fs_codes.rs`, `lapis-engine/src/probe/mod.rs`.

