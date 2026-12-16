# Engine methods: Saves

Save snapshots, restores, history, store identities, config paths and emulator saves. Entry format: [README](../README.md#doc-standard).

## Saves

Guide: [engine-api.md](../../engine-api.md#launching-and-saves). Source: `crates/lapis-engine/src/saves.rs`.

### snapshot_saves

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `request: LaunchRequestDto`
- **Result:** `Result<SnapshotResult>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Records the saves as they are now. `request` says which game and how it would be run, which decides where its saves are. Since 0.1.0-beta.8 a snapshot covers three categories of location: the save rules (`save`, the default, omitted from manifests), config paths with `snapshot: true` (`config`) and the per-game emulator save folder (`emulator`, rule `{EmulatorSaves}`). Snapshots of saves only keep the fingerprints they had. The first launch after config or emulator files start being captured takes them as the baseline without a `changedOutside` notice; a later outside change to them is flagged as for saves. Since 0.1.0-beta.9 the files are stored in the shared blob store (`<data_dir>/blobs/`, not `save-snapshots/<game>/blobs/`; the first open moves older ones), and each new own-device save also stores its [manifest](../blobs.md#save-manifest) and appends a `saveNode` and a `saveHead` op with its history row. `saves:blake3:` ids are unchanged.

### snapshot_before_update

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `reason: &str`
- **Result:** `Result<PreUpdateSnapshot>`
- **Errors:** `game.running`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Pins the saves as they are, before something changes the install, and tags that state in the save history with `reason` (updaters pass `preUpdate`). Any future updater MUST call this before it changes the install. It is refused while the game runs (`game.running`) or is not installed here, and then records nothing. When the saves are unchanged the newest state is reused: it gets `reason` only if it has none yet, a reason already there is never overwritten, and its id is returned either way.

### restore_saves

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `request: LaunchRequestDto`, `save_id: &str`
- **Result:** `Result<RestoreResult>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Puts an earlier save state back, keeping the one it replaces. Files are matched to locations by category and rule, so `config` and `emulator` files go back where they came from, and a location the snapshot holds nothing for (an older snapshot taken before config or emulator saves were captured) is left as it is. A snapshot file whose location no longer resolves is `saves.unresolvedRule`. Files are read from the blob store and checked against their hash first; a missing or altered one is `saves.snapshotDamaged`. Since 0.1.0-beta.9 `save_id` may also be a node of the shared history (64 hex digits, see [`save_nodes`](sync.md#save_nodes)): its blobs are fetched first when they are not local (`sync.blobMissing`, `saveFetchProgress`), and the restore then goes like any other, a new local state that descends from this device's head.

### save_history

- **Since:** 0.1.0-beta.5 or earlier; `categories` since 0.1.0-beta.8
- **Params:** `game_id: Uuid`, `limit: u32`
- **Result:** `Result<Vec<SaveLineageEntry>>`
- **Errors:** `store.*`
- **Events:** -
- **Example:** `save_history(id, 10)` -> `[{ saveId: "saves:blake3:...", categories: ["save", "config", "emulator"], ... }]`
- **Notes:** The recorded save states of a game, newest first. `categories` lists the categories holding files in each snapshot (ordered save, config, emulator), read from the snapshot manifest kept on this device; an entry whose manifest is not here (another provider, removed, or from before 0.1.0-beta.8 and unreadable) has `[]`.

### set_save_label

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `save_id: &str`, `label: Option<String>`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Names a recorded save state; `None` or a blank name takes the name away. Since 0.1.0-beta.9 one `saveLabel` op `{"label": ...}` is appended for each affected [save node](../blobs.md#save-node) whose name changed; clearing a name is `{"label": null}`, a value rather than a tombstone.

### set_store_identity

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `mut identity: StoreIdentity`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Records who the player is on a store, which fills `{StoreUserId}` and `{StoreAccountId}` in save paths.

### clear_store_identity

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `store: &str`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Forgets who the player is on a store, what games reported included.

### store_identity

- **Since:** 0.1.0-beta.7
- **Params:** `platform: &str` (a canonical-id namespace, any case)
- **Result:** `Result<Option<StoreIdentity>>`
- **Errors:** `saves.invalidIdentity` when `platform` isn't letters, digits and `-`
- **Events:** -
- **Example:** `let steam = engine.store_identity("steam").await?;`
- **Notes:** The identity the player set with `set_store_identity`, `None` when unset or after `clear_store_identity`. What a game reported about itself (over IPC) is never returned. Hosts read this instead of keeping their own `identity.json`.

### store_identities

- **Since:** 0.1.0-beta.7
- **Params:** -
- **Result:** `Result<Vec<StoreIdentity>>`
- **Errors:** -
- **Events:** -
- **Example:** `for identity in engine.store_identities().await? { /* ... */ }`
- **Notes:** Every identity the player set, one per platform, sorted by platform. Game-reported identities are left out.

## Emulator saves

Guide: [engine-api.md](../../engine-api.md#emulator-saves). Source: `crates/lapis-engine/src/emulator_saves.rs`.

### emulator_saves_mode

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `Result<EmulatorSaves>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Whether emulated games keep their saves in a folder of their own (the default) or in the emulator's shared location.

### set_emulator_saves_mode

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `mode: EmulatorSaves`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Takes effect at the next launch.

### emulator_save_dir

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<EmulatorSaveDir>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Where the game's emulated saves are. The folder is not created. Since 0.1.0-beta.8 save snapshots capture it under category `emulator` with rule `{EmulatorSaves}`, and `restore_saves` puts it back (files added since are removed, as the folder is the game's own).

## Config paths

Guide: [engine-api.md](../../engine-api.md#config-paths). Source: `crates/lapis-engine/src/config_paths.rs`.

### set_config_paths

- **Since:** 0.1.0-beta.8
- **Params:** `id: Uuid`, `rules: Vec<ConfigPathRule>`
- **Result:** `Result<GameEntity>`
- **Errors:** `rules.invalidPattern`, `rules.tooWide`, `game.running`, `saves.restorePending`, `game.notFound`
- **Events:** `gameChanged`
- **Example:** `engine.set_config_paths(id, vec![ConfigPathRule { path: "{InstallDir}/cfg/settings.ini".into(), snapshot: true }]).await?`
- **Notes:** Replaces `GameEntity.configPaths`. Every rule is checked before anything changes: the pattern rules of achievement sources (`{Store…}` variables refused), at most 32 rules, no path twice, a `snapshot: true` rule may have wildcards only in its file name, and a pattern whose folder is shared (`%APPDATA%/*.ini`, `{InstallDir}/*`) is `rules.tooWide`. Refused while the game runs or a restore of its saves is unfinished, as `set_save_paths` is.

### test_config_path

- **Since:** 0.1.0-beta.8
- **Params:** `id: Uuid`, `rule: ConfigPathRule`
- **Result:** `Result<ConfigPathTest>`
- **Errors:** `rules.invalidPattern`, `rules.tooWide`, `game.notFound`
- **Events:** -
- **Example:** `let test = engine.test_config_path(id, rule).await?; // test.matched_files, test.total_bytes`
- **Notes:** A dry run with the setter's checks: the files the rule matches now, sorted, resolved as the game's open run resolves them (or natively), and their summed size. A variable this device doesn't have matches nothing. Records nothing and sends no event.
