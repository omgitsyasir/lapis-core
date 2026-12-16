# Engine methods: Installs, transfers and uninstall

The transfer queue and uninstalling. Entry format: [README](../README.md#doc-standard).

## Installs and transfers

Guide: [engine-api.md](../../engine-api.md#installing-a-game). Source: `crates/lapis-engine/src/transfers.rs`.

### enqueue

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `request: TransferRequestDto`
- **Result:** `Result<EnqueueResult>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Queues the game's files; a game with an active job keeps that one.

### pause

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<TransferJob>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO

### resume

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<TransferJob>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO

### cancel

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<TransferJob>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO

### discard

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Removes the job and what it staged; a finished install stays.

### job

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<Option<TransferJob>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO

### jobs

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `limit: u32`
- **Result:** `Result<Vec<TransferJob>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The newest first.

## Uninstall

Guide: [engine-api.md](../../engine-api.md#uninstalling). Source: `crates/lapis-engine/src/uninstall.rs`.

### uninstall_plan

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `options: UninstallOptions`
- **Result:** `Result<UninstallPlan>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** What `uninstall_game` would delete and keep now. Changes nothing.

### uninstall_game

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `options: UninstallOptions`
- **Result:** `Result<UninstallReport>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Removes what `options` asks for. Saves that are about to go are recorded in the save history first. Since 0.1.0-beta.8, unless `snapshots` is set, an uninstall that removes `files`, `saves` or the record first takes a safety snapshot whenever anything a launch snapshot covers holds files: saves, config paths with `snapshot: true` or the emulator save folder, even for a game with no save rules (`safetySnapshot`, `safetySaveId`). When the install folder or the record goes, so does what the executable processor cached for the game (only the folder its last run recorded). Since 0.1.0-beta.9 the files of removed snapshots live in the shared blob store: removing `snapshots` deletes the game's `save-snapshots/<game>/` folder and its history rows, and the space the files held is freed by the next [Blob GC](../blobs.md#blob-gc) (at most a day later), not at once.

### set_cache_paths

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `rules: Vec<SavePathRule>`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the folders an uninstall's `caches` option deletes; none removes them.

### cache_paths

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`
- **Result:** `Result<Vec<SavePathRule>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO
