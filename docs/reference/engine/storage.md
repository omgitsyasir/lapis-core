# Engine methods: Data and storage

Entry format: [README](../README.md#doc-standard). How much disk the engine's data takes, by category, and three actions that give some of it back. Engine API only: nothing here is on the local IPC or the sidecar wire. Source: `crates/lapis-engine/src/storage.rs`, `storage_walk.rs`, `storage_media.rs`.

## Usage and clean-up

### storage_usage

- **Since:** 0.1.0-beta.10
- **Params:** `refresh: bool`
- **Result:** `Result<StorageUsage>`
- **Errors:** -
- **Events:** `storageUsageChanged`
- **Example:** `let usage = engine.storage_usage(false).await?;`
- **Notes:** Walks the disk on a blocking thread and caches the result; `refresh: false` serves the cache when there is one, `true` walks again. One walk runs at a time: a caller that arrives during a walk waits for it and gets its result (also with `refresh: true`). Every finished walk emits `storageUsageChanged`; a failed walk caches and emits nothing. A walk stops at shutdown. Links are never followed and what cannot be read is left out; a folder is counted in one category only. Categories: `games` = every distinct `install_dir` (its `.lapis-vanilla/` included) and `exe-cache/`, items = games with an install folder; `snapshots` = `save-snapshots/`, `blobs/`, `config-profiles/`, `config-sessions/`, items = distinct save snapshots the history and device heads keep; `transfers` = the staging and retired folders of every recorded job, items = jobs recorded; `extensions` = every extension folder and `extension-data/`, items = recorded extensions; `media` = `media/`, items = files; `library` = `records.db` (with `-wal` and `-shm`), `.lapis/`, `cache/`, `metadata-staging/`, `overlay-staging/`, items = games. Host settings are in `records.db`, so in `library`. Items saturate at `u32::MAX`.

### clear_media_cache

- **Since:** 0.1.0-beta.10
- **Params:** -
- **Result:** `Result<u64>`
- **Errors:** -
- **Events:** -
- **Example:** `let freed = engine.clear_media_cache().await?;`
- **Notes:** Returns the bytes freed. Removes only orphaned media: the folders of games no longer in the library, loose entries of `media/`, and the files directly in a game's folder that none of its artwork names (images, logo, screenshots, trailer posters). A file a record still names stays, even when the record also has a `remoteUrl`: nothing fetches artwork again today and a library must show its covers offline. `user/`, `achievements/` and `dlc/` are never touched, and a link or junction in `media/` is left alone and never followed. No record or op is written and no `gameChanged` is sent. A file that cannot be removed is left and not counted. Holds off artwork edits meanwhile. The next `storage_usage(false)` walks again.

### prune_snapshots

- **Since:** 0.1.0-beta.10
- **Params:** -
- **Result:** `Result<u64>`
- **Errors:** -
- **Events:** -
- **Example:** `let freed = engine.prune_snapshots().await?;`
- **Notes:** Returns the bytes freed. Runs the blob retention of `protocol/v1/lapis-sync.md` section 4 now, the same one the engine runs daily: blobs that no save history, device head, live config profile, media override, unpushed op or `.incoming/` names go once they are 24 hours old, so a blob an in-flight save has written but not recorded is safe. There is no count or age limit on the history itself. The next `storage_usage(false)` walks again.

### remove_finished_transfers

- **Since:** 0.1.0-beta.10
- **Params:** -
- **Result:** `Result<u32>`
- **Errors:** -
- **Events:** `transferRemoved`
- **Example:** `let removed = engine.remove_finished_transfers().await?;`
- **Notes:** Returns how many jobs were removed: `Completed`, `Failed` and `Cancelled` ones, each as `discard` would, so a job that did not complete loses its staging folder (a finished install stays). `Queued`, `Running`, `Paused` and `Interrupted` jobs stay, and so does a job with a half-applied swap: undoing it is the user's decision (`resume` or `discard`). A job discarded by someone else meanwhile is skipped; any other error is returned after the jobs already removed. The next `storage_usage(false)` walks again.
