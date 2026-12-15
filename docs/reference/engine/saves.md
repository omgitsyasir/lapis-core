# Engine methods: Saves

Save snapshots, restores, history, store identities and emulator saves. Entry format: [README](../README.md#doc-standard).

## Saves

Guide: [engine-api.md](../../engine-api.md#launching-and-saves). Source: `crates/lapis-engine/src/saves.rs`.

### snapshot_saves

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `request: LaunchRequestDto`
- **Result:** `Result<SnapshotResult>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Records the saves as they are now. `request` says which game and how it would be run, which decides where its saves are.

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
- **Notes:** Puts an earlier save state back, keeping the one it replaces.

### save_history

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `limit: u32`
- **Result:** `Result<Vec<SaveLineageEntry>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The recorded save states of a game, newest first.

### set_save_label

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `save_id: &str`, `label: Option<String>`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Names a recorded save state; `None` or a blank name takes the name away.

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
- **Notes:** Where the game's emulated saves are. The folder is not created. Not part of save snapshots yet. Snapshot locations are rule-keyed so that a restore on another device finds them; a folder outside the rules needs a rule spelling and restore support first. That is a follow-up.
