# Store (`records.db`)

The SQLite database in the data folder (`crates/lapis-store`). Its schema version is SQLite's
`user_version`; a newer database than the build supports fails `open` with `store.unsupportedSchema`.
Migrations are in `crates/lapis-store/src/migrations.rs`. Hosts should use the engine API, not the
tables. Not checked by `just docs-check`. Entry format: [README](README.md#doc-standard); tables
and keys use Since · Shape · Owner · Notes.

## Tables

### games

- **Since:** 0.1.0-beta.5 or earlier (migration V1)
- **Shape:** `id` (Uuid, PK), `canonical_id` (unique), `title`, `state`, `state_detail`, `install_dir`, `install_size_bytes`, `tree_hash`, `document` (JSON of the rest), `created_at`, `updated_at`
- **Owner:** `lapis-store`
- **Notes:** One row per library game.

### playtime_totals

- **Since:** 0.1.0-beta.5 or earlier (migration V1)
- **Shape:** `game_id`, `device_id` (PK together), `seconds`, `sessions`, `first_played`, `last_played`
- **Owner:** `lapis-store`
- **Notes:** Per-device totals: a grow-only counter, merged with max() so sync never conflicts.

### play_sessions

- **Since:** 0.1.0-beta.5 or earlier (migration V1, V3, V7; `app_id` since 0.1.0-beta.7, V15)
- **Shape:** `id`, `game_id`, `device_id`, `started_at`, `ended_at`, `pid`, `process_started`, `last_seen`, `estimated`, `app_id`
- **Owner:** `lapis-store`
- **Notes:** One row per run; V3 added the process so a restart can tell whether it still runs, V7 when it was last seen and whether its end is a guess. V15 added `app_id`: the game's id on its platform as the running game said it over IPC (`userIdentity.appId`), `NULL` until it does.

### play_intervals

- **Since:** 0.1.0-beta.5 or earlier (migration V6)
- **Shape:** `session_id`, `started_at`, `ended_at`
- **Owner:** `lapis-store`
- **Notes:** The stretches of a session in which the game ran; suspended time is in none of them. At most one open interval per session.

### transfer_jobs

- **Since:** 0.1.0-beta.5 or earlier (migration V1, V2)
- **Shape:** `id`, `kind`, `state`, `game_id`, `document` (JSON `TransferJob`), `created_at`, `updated_at`
- **Owner:** `lapis-store`
- **Notes:** V2: a game has at most one active (`Queued`, `Running`, `Paused`) job.

### save_lineage

- **Since:** 0.1.0-beta.5 or earlier (migration V1, V5, V11)
- **Shape:** `seq`, `game_id`, `provider`, `save_id`, `parent_save_id`, `device_id`, `saved_at`, `recorded_at`, `note`, `label`, `size_bytes`, `conflict`, `reason`
- **Owner:** `lapis-store`
- **Notes:** The save history. V5 added names, sizes and conflict copies; V11 why a state was pinned (`snapshot_before_update`).

### extensions

- **Since:** 0.1.0-beta.5 or earlier (migration V1, V4, V10, V12, V13)
- **Shape:** `id`, `version`, `kind`, `display_name`, `enabled`, `is_executable`, `folder`, `source_key`, `installed_at`, `provides`, `permissions`, `problem`, `source`
- **Owner:** `lapis-store`
- **Notes:** The recorded extensions, whether each is enabled, and why it can't be used. V12 (`0.1.0-beta.6`) dropped the `approval` and `publisher_key` columns and the `extension_approvals` and `trusted_publishers` tables.

### extensions.source (V13)

- **Since:** 0.1.0-beta.6
- **Shape:** `source TEXT NOT NULL DEFAULT 'file'`: `bundled`, `github`, `file` or `folder` (`ExtensionSource`)
- **Owner:** `lapis-store`
- **Notes:** Migration V13 adds the column; existing rows become `github` when their `source_key` starts with `github:` or they have a row in `extension_origins`, else `file`. It also deletes the rows (and their origins) of the kinds only manifest v1 had (`Discover`, `ManifestSource`, `Preset`, `SaveSync`); their packages, still on disk, then report `unsupported kind '<Kind>'` as a load error on the next scan.

### extension_errors

- **Since:** 0.1.0-beta.5 or earlier (migration V4)
- **Shape:** `folder` (PK), `extension_id`, `message`, `recorded_at`
- **Owner:** `lapis-store`
- **Notes:** Why a package did not load.

### extension_origins

- **Since:** 0.1.0-beta.5 or earlier (migration V10)
- **Shape:** `id` (PK, case-insensitive), `document`
- **Owner:** `lapis-store`
- **Notes:** The release each extension was installed from.

### extension_configs

- **Since:** 0.1.0-beta.7 (migration V14)
- **Shape:** `id` (PK, case-insensitive), `value` (JSON text), `updated_at`
- **Owner:** `lapis-store` (`Store::extension_config` / `set_extension_config`), written through `LapisEngine::set_extension_config`
- **Notes:** Each extension's config, validated against its manifest's `configSchema`, with every `format: "secret"` field already stripped: secrets are never stored here (they live in the OS keychain; see [extensions.md](../extensions.md#config)). Not in `settings`. Kept when the extension is uninstalled (like its data folder), so a reinstall finds it.

### game_stats

- **Since:** 0.1.0-beta.7 (migration V15)
- **Shape:** `game_id`, `platform`, `name` (PK together), `value` (the JSON number's text), `updated_at`
- **Owner:** `lapis-store` (`stats.rs`), written by the engine's IPC `statsUpdated`
- **Notes:** The latest value of each stat a game reports; rows go with the game (`ON DELETE CASCADE`). At most 10000 names per game and platform (`StoreError::TooManyStats`, `ipc.tooManyStats`). Read through `LapisEngine::game_stats`.

### diagnostics

- **Since:** 0.1.0-beta.5 or earlier (migration V7)
- **Shape:** `seq`, `run_id`, `time`, `level`, `source`, `code`, `message`, `game`
- **Owner:** `lapis-store`
- **Notes:** The engine's log; entries outlive the games they are about. Codes: [errors.md](errors.md).

### uninstalls

- **Since:** 0.1.0-beta.5 or earlier (migration V8)
- **Shape:** `game_id` (PK), `document`, `started_at`
- **Owner:** `lapis-store`
- **Notes:** Uninstalls under way; a game with a row is left alone by everything else.

### achievements

- **Since:** 0.1.0-beta.5 or earlier (migration V9)
- **Shape:** `game_id`, `api_name` (PK together), `position`, `document`
- **Owner:** `lapis-store`
- **Notes:** Achievement definitions.

### achievement_unlocks

- **Since:** 0.1.0-beta.5 or earlier (migration V9)
- **Shape:** `game_id`, `api_name`, `device` (PK together), `unlocked_at`, `current`, `max`
- **Owner:** `lapis-store`
- **Notes:** Each device's progress; no key to the definitions, since unlocks may arrive first.

### settings

- **Since:** 0.1.0-beta.5 or earlier (migration V1)
- **Shape:** `key` (PK), `value` (text, mostly JSON), `updated_at`
- **Owner:** `lapis-store`
- **Notes:** Key-value settings; the keys are below.

## Settings keys

Rows of the `settings` table. `*` stands for the id that follows the prefix.

### engine.deviceId

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** a UUID string
- **Owner:** lapis-engine (`open.rs`)
- **Notes:** This device's id, generated once unless `EngineConfig.device_id` is set.

### engine.ipcEndpoint

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** the pipe name or socket path
- **Owner:** lapis-engine (`open.rs`)
- **Notes:** Kept so the IPC endpoint stays the same for a data folder.

### processor.settings

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** JSON `ProcessorSettings`
- **Owner:** lapis-domain (`PROCESSOR_SETTINGS_KEY`)
- **Notes:** `processor_settings` / `set_processor_settings`.

### scripts.settings

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** JSON `ScriptsSettings`
- **Owner:** lapis-domain (`SCRIPTS_SETTINGS_KEY`)
- **Notes:** `scripts_settings` / `set_scripts_settings`.

### launch.emulatorSaves

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** JSON `EmulatorSaves`
- **Owner:** lapis-domain (`EMULATOR_SAVES_KEY`)
- **Notes:** `emulator_saves_mode` / `set_emulator_saves_mode`.

### overlay.bindings.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `overlay.bindings.<gameId>`: JSON `Vec<OverlayBinding>`
- **Owner:** lapis-domain (`OVERLAY_BINDINGS_PREFIX`)
- **Notes:** `set_game_overlays` / `game_overlays`.

### launch.storeIdentity.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.storeIdentity.<platform>`: JSON `StoreIdentity`
- **Owner:** lapis-domain (`STORE_IDENTITY_PREFIX`)
- **Notes:** `set_store_identity` / `clear_store_identity`, read back with `store_identity` / `store_identities` (since 0.1.0-beta.7, which skip the per-game keys); one key per platform so two writers can't lose each other's. `launch.storeIdentity.<platform>@<gameId>` holds what a game reported over IPC.

### launch.run.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.run.<gameId>`: TODO
- **Owner:** lapis-launch (`ipc.rs`)
- **Notes:** The IPC run record of a running game (`lapis-launch` `ipc.rs`).

### launch.overlay.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.overlay.<gameId>`: TODO
- **Owner:** lapis-launch (`overlays.rs`)
- **Notes:** Marker of overlays applied for a run, removed at the next `open` after a crash.

### launch.suspended.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.suspended.<gameId>`: TODO
- **Owner:** lapis-launch (`suspend.rs`)
- **Notes:** Journal of a suspended game, read by recovery at `open`.
