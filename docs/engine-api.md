# Embedding `lapis-engine`

For Tauri apps, CLIs and daemons. `LapisEngine` is `Clone + Send + Sync`, needs a tokio
runtime, and has no Tauri dependency. `cargo doc -p lapis-engine --open` has every type.

Per-item reference (every method, DTO, event and error code): [docs/reference/](reference/README.md).

## Open and shut down

```rust
let config = EngineConfig::new(data_dir);        // then change any field
let (engine, report) = LapisEngine::open(config).await?;
let events = engine.subscribe();                 // subscribe right away
// ...
engine.shutdown().await;
```

`open` locks the data folder, recovers what an earlier engine left behind and loads the
extensions. A second engine on the same folder fails with `engine.alreadyRunning`.
`StartupReport` (camelCase in JSON) carries `deviceId`, `runId` (marks this engine's
[log entries](#diagnostics-log)), `extensionErrors`, `bundled` (the
[bundled extensions](extensions.md#bundled-extensions) installed on this open: `installed`,
`updated`, `failed` `{file, reason}`) and what recovery did:

- `transfers`: `interrupted`, `committed` and `failed` (`{id, reason}`). Interrupted transfers
  are listed, not resumed: call `resume` yourself.
- `launches`: `stillRunning`, `releasedGames`, `restoredProfiles`, `resumed`,
  `strippedOverlays`, `finishedUninstalls`, `cancelledUninstalls`, `failed`
  (`{gameId?, reason}`), `estimatedSessions` (runs that ended unseen and were counted by
  [estimate](#playtime-nobody-saw)) and `abandonedSessions` (those that could not be).

| `EngineConfig` field | Default |
| :--- | :--- |
| `data_dir` | the argument of `new` |
| `extension_roots` | empty, meaning `<data_dir>/extensions` |
| `secret_store` | `KeyringSecretStore` (the OS keychain): where extension secrets and, since 0.1.0-beta.11, the user key are kept; tests use `MemorySecretStore` |
| `kit_kdf` | `KdfParams::CONTRACT` (Argon2id, 64 MiB, 3 passes, 1 lane): the cost of the recovery kits `export_recovery_kit` makes; a kit records its own, so any restores anywhere. Tests lower it |
| `bundled_extensions_dir` | `None`: no [bundled extensions](extensions.md#bundled-extensions); else a folder of zips installed on open |
| `device_id` | `None`: generated once and stored |
| `host` | `None`: read from the process environment |
| `transfer` | 2 concurrent, 10 s cancel grace, keeps 50 completed jobs |
| `hook_timeout` | 60 s |
| `orphan_poll` | 2 s |
| `sidecar` | 5 min idle timeout, 10 s cancel grace |
| `providers` | none |
| `process_runner`, `sidecar_runner` | `TokioRunner`, `OsRunner` (replaceable in tests) |
| `release_source` | `GitHubReleases` |
| `ipc` | `true`: serve the [local IPC](../protocol/v1/lapis-ipc.md) to running games |
| `flush_delay` | 2 s: how long after a game's IPC `saveFlush` its saves are recorded |
| `tool_runner` | `None`: [executable processor](#executable-processor) tools use `process_runner` |
| `wiki` | `HttpWiki`: the PCGamingWiki client of [`suggest_save_paths`](#save-path-suggestions) |
| `save_manifest` | `SaveManifestConfig`: the [Ludusavi manifest](#save-path-suggestions) URL, `id_namespaces: []`, `max_age: 7 days` (since 0.1.0-beta.8) |
| `manifest_fetcher` | `HttpManifest`: downloads the manifest (HTTPS, 128 MiB, streamed to disk); `FixtureManifest` in tests (since 0.1.0-beta.8) |
| `clock` | `SystemClock`: how old the cached manifest is; tests pass their own `Clock` (since 0.1.0-beta.8) |

`shutdown` refuses new calls (`engine.shuttingDown`), waits for those in progress, stops
transfers and their sidecars, **leaves games running**, resumes
[suspended](#suspending-a-game) ones, and releases the folder.

## Calls

All return `Result<_, EngineError>` except `subscribe` and `media_root` (not `async`) and
`shutdown` (`async`, returns `()`). Each `async` call runs on its own task, so dropping the
future does not leave the work half done. Every call can fail with `engine.shuttingDown`.

| Method | Returns |
| :--- | :--- |
| `games()`, `game(id)` | `Vec<GameEntity>`, `Option<GameEntity>` |
| `add_local_game(LocalGameDto)` | `GameEntity` |
| `add_catalog_game(canonical_id, title)`, `relink_game(id, new_canonical_id)` | `GameEntity` |
| `set_install_dir(id, Option<PathBuf>)` | `GameEntity` |
| `recalculate_install_size(id)` | `u64` |
| `fill_metadata(id, metadata)`, `set_metadata(id, metadata)` | `GameEntity` |
| `set_title(id, title)`, `set_user_details(id, UserDetailsInput)` | `GameEntity` |
| `set_actions(id, actions)`, `set_save_paths(id, rules)` | `GameEntity` |
| `set_artwork(id, ArtworkRequest)` | `GameEntity` |
| `set_dlc(id, Vec<DlcInput>)`, `set_dlc_active(game_id, dlc_id, Option<bool>)` | `GameEntity` |
| `set_achievements(game_id, Vec<AchievementInput>)`, `achievements(game_id)` | `Vec<Achievement>` |
| `unlock_achievement(game_id, AchievementReport)` | `UnlockResult { first_unlock, unlocked_at, current, max }` |
| `set_achievement_sources(id, Vec<AchievementSource>)` | `GameEntity` |
| `achievement_formats()` (not `async`) | `Vec<AchievementFormatDto>` |
| `test_achievement_source(id, AchievementSource)` | `AchievementSourceTest { matched_files, parsed, unlocked, error }` |
| `set_version(id, version)`, `set_available_version(id, version)` | `GameEntity` |
| `set_installed_version(game_id, Option<InstalledVersionInput>)` | `GameEntity` |
| `check_latest_version(game_id)` | `VersionCheck` |
| `refresh_metadata(id, RefreshOptions)` | `RefreshResult { game, provider, skipped }` |
| `cancel_metadata_refresh(id)` | `bool` |
| `search_games(namespace, query, limit)`, `list_by_tag(namespace, tag_id, limit)` | `SearchResult` |
| `discover_tags(namespace)` | `TagCatalog` |
| `probe_game_folder(ProbeTarget)` | `GameProbe` |
| `suggest_save_paths(game_id)` | `SaveSuggestions` |
| `uninstall_plan(game_id, options)`, `uninstall_game(game_id, options)` | `UninstallPlan`, `UninstallReport` |
| `set_cache_paths(game_id, rules)`, `cache_paths(game_id)` | `()`, `Vec<SavePathRule>` |
| `media_root()` (not `async`) | `PathBuf` |
| `set_config_profiles(game_id, profiles)` | `()` |
| `set_game_overlays(id, Vec<OverlayBinding>)`, `game_overlays(id)` | `()`, `Vec<OverlayBinding>` |
| `emulator_template(system)`, `set_emulator_template(system, template)` | `Option<EmulatorTemplate>`, `()` |
| `emulator_saves_mode()`, `set_emulator_saves_mode(mode)` | `EmulatorSaves`, `()` |
| `host_language()`, `set_host_language(tag)` | `Option<String>`, `()` |
| `emulator_save_dir(id)` | `EmulatorSaveDir { path, exists, mode }` |
| `scripts_settings()`, `set_scripts_settings(ScriptsSettings)` | `ScriptsSettings`, `()` |
| `set_game_scripts(id, GameScripts)` | `GameEntity` |
| `test_script(Option<id>, hook, ScriptHook)` | `ScriptReport` |
| `processor_settings()`, `set_processor_settings(ProcessorSettings)` | `ProcessorSettings`, `()` |
| `set_game_processor(id, GameProcessorConfig)`, `clear_processor_cache(id)` | `GameEntity` |
| `rerun_processor(id)` | `ProcessorRecord` |
| `set_connectivity(state)` | `()` |
| `set_p2p_available(available)` | `()` |
| `enqueue(TransferRequestDto)` | `EnqueueResult { job, already_active }` |
| `pause(id)`, `resume(id)`, `cancel(id)` | `TransferJob` |
| `discard(id)` | `()` |
| `job(id)`, `jobs(limit)` | `Option<TransferJob>`, `Vec<TransferJob>` |
| `launch(LaunchRequestDto)` | `LaunchResult { session_id, pid, notices }` |
| `stop(game_id)` | `()` |
| `suspend_game(game_id)`, `resume_game(game_id)` | `()` |
| `forget_run(game_id)` | `()` |
| `run_attributes(game_id)`, `set_run_attributes(game_id, changes)` | `BTreeMap<String, String>` |
| `play_sessions(from, to, game)` | `Vec<PlayInterval>` |
| `playtime_days(from, to, utc_offset_minutes, device_id: Option<&str>)` | `Vec<PlaytimeDay>` |
| `sync_status()` | `SyncStatusDto` |
| `export_changes(since, limit)`, `apply_changes(batch)` | `ChangeBatch`, `ApplyReport` |
| `sync_now(remote_id: Option<&str>)` | `SyncPassReport` |
| `list_conflicts(game_id)`, `resolve_conflict(id, ConflictChoice)` | `Vec<SyncConflictDto>`, `ResolveResult` |
| `devices()`, `set_device_name(name)`, `forget_device(device_id)` | `Vec<DeviceDto>`, `()`, `()` |
| `save_nodes(game_id)`, `fetch_save(game_id, save_id)` | `Vec<SaveNodeDto>`, `()` |
| `split_alias(alias_id)` | `GameEntity` |
| `pending_actions(game_id)`, `accept_actions(game_id, ids)`, `reject_actions(game_id, ids)` | `Vec<PendingActionDto>`, `()`, `()` |
| `diagnostics(DiagnosticFilter)` | `Vec<Diagnostic>` |
| `snapshot_saves(request)` | `SnapshotResult { fingerprint, change, skipped_links, conflict_copy }` |
| `snapshot_before_update(game_id, reason)` | `PreUpdateSnapshot { saveId, change, reason }` |
| `restore_saves(request, save_id)` | `RestoreResult { diverged, preserved }` |
| `save_history(game_id, limit)` | `Vec<SaveLineageEntry>` |
| `set_save_label(game_id, save_id, label)` | `()` |
| `set_store_identity(StoreIdentity)`, `clear_store_identity(platform)` | `()` |
| `store_identity(platform)`, `store_identities()` | `Option<StoreIdentity>`, `Vec<StoreIdentity>` |
| `reload()` | `()` |
| `extensions()`, `registry()` | `ExtensionsOverview`, `RegistryDto` |
| `set_enabled(id, enabled)` | `()` |
| `extension_config(id)` | `ExtensionConfigDto { schema, value, secretsSet, secretStoreAvailable }` |
| `set_extension_config(id, value)` | `()` |
| `game_extension_settings(game_id, id)`, `effective_game_extension_settings(game_id, id)` | `Map<String, Value>` |
| `set_game_extension_settings(game_id, id, values)` | `Map<String, Value>` |
| `install_extension(repo, InstallOptions)` | `InstalledExtension` |
| `install_extension_file(path)` | `InstalledExtension` |
| `install_extension_folder(path)` | `InstalledExtension` |
| `uninstall_extension(id)` | `()` |
| `check_extension_updates(UpdateOptions)` | `Vec<ExtensionUpdate>` |
| `update_extension(id, UpdateOptions)` | `Option<InstalledExtension>` |

The extension calls are described in [extensions.md](extensions.md), including
[installing from GitHub Releases](extensions.md#installing-from-github-releases) and the
`enabled`, `problem`, `source` (`bundled`, `github`, `file` or `folder`) and `sourceKey` of an
[installed extension](extensions.md#where-an-extension-stands), [installing a package
folder](extensions.md#installing-a-package-folder) and [uninstalling](extensions.md#uninstalling).
`RegistryDto` has one list per kind of capability (`acquisition`, `overlay`, `metadata`,
`companion`, `remote`, `service`); `companion` holds the [companions](extensions.md#companions),
`remote` holds the [Remotes](extensions.md#remote) (run when they have an instance) and `service`
is listed, not run yet. Each `overlay` entry also carries `role`
(`emulator`, `patch` or `mod`; `patch` when the manifest names none) and `emulates` when the pack
declares a namespace; other entries carry neither. `extension_config` and
`set_extension_config` read and set an extension's [config](extensions.md#config); a set emits
`extensionConfigChanged { id }` (since 0.1.0-beta.10 the non-secret keys sync, and a config merged from another device emits it too). Since 0.1.0-beta.10 a game can override an extension's settings (`set_game_extension_settings`, `gameExtensionSettingsChanged`) when its manifest declares a [`gameSettingsSchema`](extensions.md#config), and `host_settings` / `set_host_settings` keep a host application's own synced settings (`hostSettingsChanged`). `format: "secret"` values live only in the OS keychain
(`EngineConfig.secret_store`): `extension_config` lists the set ones in `secretsSet`, never their
values, and a set that changes a secret while the keychain can't be used fails with
`extension.secretStoreUnavailable`. `uninstall_extension` deletes the extension's secrets.
`shutdown` does not wait for a
download or an update check: the call fails with `engine.shuttingDown`.

## Adding and editing games

`add_local_game` records a game that is already on disk. `LocalGameDto` takes `title`,
`install_dir` and optionally `canonical_id` (default: a new `local:` id), `actions`, `roms`,
`save_paths` and `metadata`. **Nothing in the folder is created or changed.** The folder must
be absolute, without `..`, a real folder (not a link), and must not be a whole drive, the home
folder or one holding it, overlap the data folder (`game.invalidInstallDir`) or overlap another
game or active transfer (`game.installDirTaken`). A record of the same canonical id with no
install takes the folder over, keeping its details and playtime; its non-empty actions, ROMs,
save paths and artwork win over the ones passed in. An installed record, or one with an active
transfer, fails with `game.exists`.

A half-applied transfer (`transfer.halfApplied`) holds on to its folder and record even after it
has stopped: neither can be added until the transfer is resolved. **Discarding it can delete the
folder's contents.** The game gets `install_origin: Adopted`, and no transfer will write over it
(`transfer.adoptedInstall`). Without actions or ROMs it is `Staged`.

- `fill_metadata` fills empty fields; `set_metadata` replaces them. Neither removes known DRM
  or anti-cheat.
- `set_actions` needs a name and an executable per action, and no `id` twice; an action without
  an `id` is given one from its name. A relative executable must stay inside the install folder. An `Installed` game left with nothing to run becomes `Staged`, and
  returns to `Installed` once it has an action.
- `set_save_paths` refuses `..`, a bad `include` or `store` (`library.invalidSavePath`, see
  [Save rules](#save-rules)), a running game (`game.running`) and a game with an unfinished
  save restore (`saves.restorePending`).
- `set_version` records the installed build and `set_available_version` the newest one on offer;
  `None` clears either. The engine looks neither up. An install sets `version` from what was
  delivered, clears it if the files changed without one, and drops `available_version` once both
  have the same `buildId`.

### Catalog entries, relinking and install folders

- `add_catalog_game(canonical_id, title)` records a game with no install and no source
  (`Catalog`). A canonical id is `namespace:key`, at most 160 characters; the namespace is
  `[a-z0-9-]` and lowercased, and `steam` and `gog` keys are digits (`game.invalidId`). The title
  follows the `set_title` rules (`game.invalidDetails`). An id already in the library is
  `game.idInUse` or `game.exists`; the existing record is not returned.
- `relink_game(id, new_canonical_id)` changes a record's canonical id and keeps its uuid and
  everything keyed by it; stopped transfer jobs follow. Metadata, artwork, sources, DLC and user
  details are untouched: refresh afterwards. Refused with `game.invalidId`, `metadata.busy`,
  `game.notFound`, `game.busy`, `game.running` (also suspended), `transfer.active` and
  `game.idInUse`. The same id writes nothing and sends no event.
- `set_install_dir(id, Some(path))` points a record at a folder that is already on disk.
  **Nothing is moved or written.** The folder follows the `add_local_game` rules
  (`game.invalidInstallDir`, `game.installDirTaken`) and is measured and scanned for DRM and
  anti-cheat; the tree hash is cleared, a game without a folder becomes `Adopted`, and the state is
  `Installed`, or `Staged` with nothing to run. `None` forgets the folder: size, tree hash and its
  local source go, and the game is `Available` if another source remains, else `Catalog`. Also
  refused: `metadata.busy`, `game.busy`, `game.running`, `transfer.active`.
- `recalculate_install_size(id)` measures the folder again (links not followed, `.lapis-vanilla/`
  left out), stores and returns the byte count. `game.notInstalled` when there is no folder here.

All of them send `GameChanged`.

### Title and user details

`set_title` writes `title` itself: trimmed, 1 to 512 characters, no control characters
(`game.invalidDetails`). A metadata refresh never writes the title.

`GameEntity.user` is the player's own layer over provider data, written only by
`set_user_details`, which replaces the whole layer. A missing field means "no override"; an
empty list overrides with nothing. Refreshes and `set_artwork` never touch it. A
`UserDetailsInput` has `sortTitle`, `releasedOn`, `developers`, `publishers`, `genres`, `tags`,
`description`, `links` (`{label, url}`), `completionStatus` (`notPlayed`, `planned`, `playing`,
`played`, `beaten`, `completed`, `onHold`, `abandoned`), `hidden`, `favorite`,
`playtimeSecondsOverride`, `playCountOverride`, `lastPlayedOverride`, the images `icon`, `cover`,
`background` and `logo`, `screenshots` (`{full, thumb?}`) and `trailers`
(`{name?, poster?, webm?, mp4?, hls?}`).

An image is tagged by `kind`: `file` (`source` is copied to `media_root()/<game id>/user/`),
`url` (an http(s) address, not downloaded), `keep` (the current override; single images only)
or `stored` (`path` of a copy the record already names). Text is trimmed and blank or repeated
list items dropped. Limits: `sortTitle` 512 characters, `description` 65,536, lists 128 items of
200 characters, 64 links, 64 screenshots, 16 trailers (each with at least one stream), image
files as for [artwork](#artwork) but no video. The whole input is checked before any file is
copied; a breach is `game.invalidDetails` (or a `media.` code) and changes nothing.

`GameEntity.effective` is derived and never stored: for each of `title`, `sortTitle`,
`releasedOn`, `developers`, `publishers`, `genres`, `tags`, `description`, `completionStatus`,
`hidden`, `favorite`, `playtimeSeconds`, `playCount`, `lastPlayed`, `icon`, `cover`,
`background`, `logo`, `screenshots` and `trailers`, the user's override, else the provider's or
the ledger's value. **Show `effective`; edit `user`.**

### State and setup

`GameEntity.state` is `Catalog`, `Available`, `Queued`, `Transferring`, `Staged`, `Installed`,
`Running`, `Suspended` or `Broken`. `capabilities.setup` sums it up for a UI: `notInstalled`
(no folder, or `Catalog` to `Transferring`), `ready` (running, or `Installed` with an action or
ROM) or `needsSetup` (installed with nothing to run, `Staged` or `Broken`).

Capabilities are truthful (since 0.1.0-beta.7): `canSyncSaves` needs the game installed here and
an enabled, configured `Remote` extension, and the server flags (`showsServerCloudStatus`,
`canReportIssue`, `canManageServerLibrary`, `hasServerTools`) need a matching server source and
an enabled `Remote` asking for the `server` permission (all but `showsServerCloudStatus` also
need the server online). "Configured" means an instance of an enabled, usable `Remote` carries
`saves`, so with none `canSyncSaves` is always `false`. Installing from the server still
needs only the online server source. See [GameCapabilities](reference/dtos.md#gamecapabilities).

### Artwork

`set_artwork` replaces a game's `images` and `logoPosition`; `logo`, `screenshots` and
`trailers` are kept (they come from a [refresh](#refreshing-metadata)). An image `kind` is
`Poster`, `Hero`, `Logo`, `Header`, `Icon`, `Screenshot`, `Video` or `Other`. Each `ArtworkInput` has a `kind` and at least one
of `source` (a file to copy), `remote_url` or `stream_url`, plus optional `thumb_source`,
`thumb_url`, `stream_kind`, `title` and `sort_order`. The engine downloads nothing. Files may be
png, jpg, jpeg, webp, gif or ico up to 64 MiB, and for `Video` also mp4 or webm up to 2 GiB; at
most 256 entries. If any entry is refused, nothing changes.

Copies live in `media_root()` (`<data_dir>/media`). `local_path` and `thumb_path` are relative
to it, with `/`. **Scope your app's file access to that folder.** The engine only creates and
removes files in its per-game `<game id>` folders.

### DLC

`set_dlc` replaces a game's DLC list. A `DlcInput` has `name` and optionally `canonical_id`,
`description`, `owned`, `installed`, `size_bytes`, `released_on` and `header`, an `ArtworkInput`
(its `kind` is ignored, as it is stored as `Header`, but must still be present). Headers follow the artwork file rules and are
copied to `media_root()/<game id>/dlc/`. An empty name, a repeated `canonical_id` or more than
4096 entries is refused (`library.invalidDlc`). If any entry is refused, nothing changes.

A `DlcEntry` also has `installed` (from providers or `set_dlc`; core reads no DLC list from
emulator or overlay config), `activeOverride` (`null`, `true` or `false`: the player's choice) and
the derived `active`, which is `activeOverride` or else `installed`. `set_dlc_active(game_id,
dlc_id, Option<bool>)` sets or clears the override of the entry with that canonical id; a
malformed id or one no entry has is `library.invalidDlc`. `set_dlc` keeps the override of an entry
that stays (same canonical id, or same name when neither has one) and a metadata refresh never
overwrites `activeOverride` or `installed`; new entries from a refresh have no override. Launch
DLC selection still uses `owned`.

## Versions

`GameEntity.version` is the installed build: `buildId`, `branch`, `label`, `updatedAt`, `depots`
(`depotId`, `manifestId`, opaque digit strings) and `source` (`provider` or `manual`).
`set_installed_version(game_id, Option<InstalledVersionInput>)` is the checked way to write it.
`buildId` is required, 1 to 64 characters of `A-Za-z0-9._-` (any store's ids fit); `branch`
(blank is the default branch) has the same characters; `label` is at most 64 characters without
control characters; at most 256 depots, each `depotId` 1 to 20 digits, `manifestId` empty or 1 to
20 digits, no `depotId` twice. Anything else is `version.invalid` and nothing changes. A valid
call stores `source: "manual"` and `updatedAt`; `None` clears the version. `set_version` stays as
the unchecked legacy call.

`check_latest_version(game_id)` asks the enabled `metadata:<namespace>` provider of the game's
canonical id for the latest build id (sidecar `version` method, one process per call; the
installed branch is sent when there is one). `metadata.noProvider` when there is none;
`version.unsupported` when the provider answers `-32601`; a malformed answer is `metadata.invalid`
and the cached check stays as it was. On success the game keeps `versionCheck` (`latestBuildId`,
`branch`, `depots`, `checkedAt`, `updateAvailable`) and `availableVersion` (`source: "provider"`).
`updateAvailable` is derived: true only when an installed `buildId` exists and differs from
`latestBuildId`; it is worked out again after every manual set or clear.

The engine tracks and compares build ids only. It has no download or update code, and handles no
depot manifest contents, depot keys or logins.

## Achievements

`set_achievements` replaces a game's whole list of definitions and keeps its order; an empty list
removes them and their icon files. An `AchievementInput` has `api_name` (the game's own name for
it, matched exactly) and `name`, and optionally `description`, `hidden`, `global_percent`, `icon`
and `icon_locked`. The icons are `ArtworkInput`s (their `kind` is ignored, as they are stored as
`Icon`, but must still be present) that follow the artwork file rules and are copied to
`media_root()/<game id>/achievements/`. More than 10000 entries, an `api_name` that is repeated,
empty or over 256 bytes, a blank `name` or a `global_percent` outside 0 to 100 is refused
(`library.invalidAchievement`). If any entry is refused, nothing changes.

`achievements` returns each definition with `rarity`, `unlockedAt`, `current` and `max`.
**`hidden` is only a flag**: the name and description are returned as given, and either
description may be missing, so what to show while locked is the host's choice. `rarity` comes
from `global_percent`, and is `null` without it: `Common` from 40, `Uncommon` from 15, `Rare`
above 5 and `UltraRare` at 5 or less.

`unlock_achievement` takes an `AchievementReport`: `api_name`, and optionally `unlocked_at`,
`current` and `max`. `current` and `max` come together and `max` is above 0
(`library.invalidAchievement`). A report with `current` below `max` and no `unlocked_at` only
records progress. Every other report unlocks, at `unlocked_at` or else now.

Progress is kept per device and merged: the earliest `unlocked_at` and the highest `current` and
`max`, so reports may arrive in any order and repeat. An unlock needs no definition. It waits for
one with its `api_name`, and replacing the definitions never deletes it.
[`AchievementUnlocked`](#events) is sent only for the first unlock of an achievement.

## Achievement sources

Since 0.1.0-beta.8 a game can name the files it (or a layer applied to it) writes its unlocks to:
`GameEntity.achievementSources`, a list of `AchievementSource { path, format }` set with
`set_achievement_sources(id, rules)`. `path` is a pattern with the save-path variables and `*` /
`?` within a segment (`{InstallDir}/steam_settings/saves/*/achievements.json`); `format` is one of
the ids `achievement_formats()` lists, in this order: `gse`, `codex`, `rune`, `onlineFix`,
`ali213`, each with a `displayName` and `defaultPaths` a host can offer. Layouts, pattern rules and
limits are in [reference/achievement-formats.md](reference/achievement-formats.md).

The setter checks every rule before changing anything: an unknown format (`smartSteamEmu`
included, which has no parser yet) is `achievements.unknownFormat`; a bad pattern (blank, no
anchor, a wildcard in the anchor, `.`/`..`/`**` segments, a trailing separator, over 1024
characters, more than 32 rules) is `rules.invalidPattern`; a pattern that takes in a shared folder
(`%APPDATA%/*/achievements.json`, `{InstallDir}/*/x.ini`, `%USERPROFILE%/Documents/*.ini`) is
`rules.tooWide`. It emits `gameChanged` and may be called while the game runs.

`test_achievement_source(id, rule)` is a dry run: the same checks, then the files the rule matches
now, resolved as the game's open run resolves them (or natively), with `parsed` and `unlocked`
counts and the first unreadable file as `error { code: "achievements.sourceUnreadable", message }`.
It records nothing and sends no event.

**Ingest.** Only runs this engine started are watched while they play. While one is going the
engine polls the rules' files every `EngineConfig.achievement_poll` (default and most 2 s) and
parses those whose modification time or size changed; when the game exits it reads every matched
file once more. Other runs (such as one an earlier engine started and this one adopted) are read
once, every matched file with native paths, when their end is seen.
Unlocked entries go through the `unlock_achievement` merge (earliest time wins; a time in the
future counts as now, a missing one is the file's modification time), so
[`achievementUnlocked`](#events), with `source: "file:<format>"`, and the IPC
`achievementUnlocked` notification to the run's connections are sent only for a first unlock. A
file that exists but can't be read or parsed is logged as the game diagnostic
`achievements.sourceUnreadable` (with its path) once per run per file; an unresolvable variable is
not logged.

## Config paths

Since 0.1.0-beta.8 a game can name its config files: `GameEntity.configPaths`, a list of
`ConfigPathRule { path, snapshot }` set with `set_config_paths(id, rules)`. `path` is a pattern
like an achievement source's (`{InstallDir}/cfg/settings.ini`, `%APPDATA%/X/*.ini`).

**Validation.** The setter checks every rule first: the achievement-source pattern rules (store
variables refused), at most 32 rules and no path twice (`rules.invalidPattern`); a rule with
`snapshot: true` may have wildcards only in its file name (`rules.invalidPattern`); a pattern
whose folder is shared, or `{InstallDir}/*`, is `rules.tooWide`. Like `set_save_paths` it is
refused while the game runs (`game.running`) or a restore is unfinished
(`saves.restorePending`). It emits `gameChanged`.

**Dry run.** `test_config_path(id, rule)` applies the same checks, then returns
`ConfigPathTest { matchedFiles, totalBytes }`: the files matched now (sorted), resolved as the
open run resolves them or natively, and their summed size. It records nothing.

**Snapshots.** A rule with `snapshot: true` is captured with the saves under snapshot category
`config` and restored with them; files are told apart by category and rule, so an older snapshot
of saves only restores as before and leaves config and emulator files alone. The first launch
after config or emulator files start being captured (a rule set to `snapshot: true`, a game that
gains emulator saves, a new save rule) takes them as the baseline: no `changedOutside` notice, a
history entry noted `newly covered`. Later changes to them outside Lapis are flagged as usual. An
uninstall's safety snapshot covers the same locations (see [Uninstalling](#uninstalling)).

**Profile fallback.** A config profile that lists no `files` swaps the game's wildcard-free config
rules (any `snapshot` flag): live path the rule's path, stored under `rules/` with every
character outside `[A-Za-z0-9._-]` replaced by `_`. Wildcard rules name no single file and are
skipped.

## Stats

A running game may report stats over IPC (`statsUpdated`, since 0.1.0-beta.7): named numbers such
as `kills` or `accuracy`, per platform. The engine keeps the latest value of each and sends
[`statsUpdated`](#events) when it stores them, at most once a second per run (calls within the
second merge, the newer value of a name winning). `game_stats(id)` returns them as `GameStat`
`{gameId, platform, name, value, updatedAt}`, by platform and then name; `value` is the JSON number
the game sent, so an integer stays an integer. An unknown game is `game.notFound`. A game may have
at most 10000 different names on a platform; the IPC call that would pass that is refused with
`ipc.tooManyStats`. Stats go with the game's record.

## Local IPC for running games

Running games (and their companions) talk to the engine over the
[local IPC](../protocol/v1/lapis-ipc.md) when `ipc` is on. Its wire types are the serde-only crate
`lapis-ipc-types`, which `lapis-rpc` uses and games, HUDs and emulators can depend on by git tag;
[conformance fixtures](../protocol/v1/fixtures/README.md) cover every method. IPC 1.1
(0.1.0-beta.7, `protocolVersion` still `1`) added `userIdentity.appId` (kept on the run's play
session as `PlaySession.appId`; one that is not the canonical id's key is logged as
`ipc.appIdMismatch`), `statsUpdated`, the quick-menu queries `sessionInfo` and
`achievementSummary`, `takeSnapshot` (a save flush now whose save gets the reason `manual` and an
optional label) and `platform` in the `hello` result.

## Refreshing metadata

`refresh_metadata` asks an enabled [metadata provider](extensions.md#metadata-providers) about a
game and writes its answer. The provider is the one that provides `metadata:<namespace>` for the
game's canonical id. `RefreshOptions` is `{replace, language}`, `language` being BCP 47 and `en`
by default. `provider` in the result is the extension's id.

The answer is not trusted: it is
[checked as a whole](../protocol/v1/lapis-extension-sidecar.md#rules) before anything is copied
or written, and one breach is `metadata.invalid` with nothing changed. By default the game's
values win and the provider only fills gaps; with `replace` the provider's win. In both modes
what the provider leaves out blanks nothing, and nothing already listed is removed.

| What | By default | With `replace` |
| :--- | :--- | :--- |
| metadata | empty fields are filled | sent fields win |
| artwork | kinds the game lacks are added | every image of a sent kind is swapped |
| DLC (matched by `canonicalId`, else name) | empty members are filled, new ones added | sent members and name win |
| achievements (matched by `apiName`) | empty description, percentage and icons filled, new ones appended | sent values, name, `hidden` and order win; unlisted ones stay, after |
| logo, screenshots, trailers | filled when the game has none | sent ones win |
| actions, save paths | written into an empty list | swap the list |

`notes`, `collections`, DLC `owned` and `installed`, unlocks and the logo position are never
touched, and known DRM and anti-cheat are only added to. `source` becomes the provider's id and
`fetched_on` now, when metadata was sent. `availableVersion` is written whenever sent, in both
modes, to `available_version`; `version` is never touched.

`skipped` lists what was sent and not written:

- `actions`, `savePaths`: the game isn't installed here. A download fills those lists only when
  they are empty, so a guess written now would hide what it delivers. `savePaths` is also
  skipped while the game runs or a restore of its saves is unfinished.
- `screenshots`, `trailers`: more than 64 or 16 were sent; the first ones are kept.
- `savePaths:<path>`: a rule too wide to trust, such as `%APPDATA%` itself, or `.`
  with `workingDir` `%APPDATA%`, or one holding a Windows short name such as `DOCUME~1`.

A game has one refresh at a time (`metadata.busy`). `cancel_metadata_refresh` returns `true` if
there was one to stop; it then ends with `metadata.cancelled` and writes nothing. It returns
`false` once the writing has begun. `shutdown` cancels every refresh. Other codes:
`metadata.noProvider`, `metadata.failed` (the provider's error, as `<code>: <message>`),
`extension.notUsable` and `game.notFound`.

`set_p2p_available(bool)` is for the host to call when the lapis-p2p daemon becomes reachable or
unreachable. It is not kept across runs. While it is `true`, `canShareP2P` holds for a game that
is `Installed` here with a tree hash; a call that changes the value publishes
`ConnectivityChanged`, a repeated value publishes nothing. `install_extension_file(path)` installs
a local `lapis-extension-<platform>.zip`, see
[installing a local file](extensions.md#installing-a-local-file).

## Searching a provider's catalog

`search_games(namespace, query, limit)`, `discover_tags(namespace)` and
`list_by_tag(namespace, tag_id, limit)` ask the enabled `metadata:<namespace>` provider (sidecar
methods [`search` and `discover`](../protocol/v1/lapis-extension-sidecar.md)); one process per
call. Nothing is written to the library and no event is sent. The query is trimmed and 1 to 200
characters, and a tag id `^[A-Za-z0-9._:-]{1,128}$`, else `metadata.invalidQuery` before any
process starts. `limit` is clamped to 1 to 50 and the language is `en`.

`SearchResult` is `{provider, candidates}`: each candidate is `{canonicalId, title, releaseYear?,
tags, artwork: {capsuleUrl, coverUrl, headerUrl, heroUrl}, shortDescription?, inLibrary}`,
`inLibrary` being the id of the library game with that canonical id, or `null`. `TagCatalog` is
`{provider, groups}`, a group `{id, title, kind: mood|genre|other, tags: [{id, name, gameCount?,
artUrls}]}`. The answer is trimmed to what is safe: candidates of other namespaces or repeated
ids are dropped, image URLs must be http(s). Add a hit with `add_catalog_game`.

Codes: `metadata.invalidQuery`, `metadata.noProvider`, `metadata.unsupported` (the provider
answered `-32601`), `metadata.invalid`, `metadata.cancelled`, `metadata.failed`,
`extension.notUsable`.

## Installing a game

Transfers create records too. Something must fetch the files: an extension, or an
`AcquisitionProvider` you pass in `EngineConfig::providers`. A built-in keeps its key over an
extension. This one copies the top-level files of a folder:

```rust
/// Copies the files of one folder. Serves the driver key `local`.
#[derive(Debug)]
struct LocalFolder {
    source: PathBuf,
}

impl AcquisitionProvider for LocalFolder {
    fn key(&self) -> &str {
        "local"
    }

    fn acquire(&self, context: AcquisitionContext) -> ProviderFuture<'_> {
        let source = self.source.clone();
        Box::pin(async move {
            let (staging, cancel) = (context.staging_dir, context.cancel);
            let copy = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                for entry in std::fs::read_dir(source)? {
                    let entry = entry?;
                    if cancel.is_cancelled() {
                        break;
                    }
                    if entry.file_type()?.is_file() {
                        std::fs::copy(entry.path(), staging.join(entry.file_name()))?;
                    }
                }
                Ok(())
            });
            let failed = |message: String| ProviderError {
                code: "local.copy".to_owned(),
                message,
                retryable: true,
                action: None,
            };
            copy.await
                .map_err(|e| failed(e.to_string()))?
                .map_err(|e| failed(e.to_string()))?;
            Ok(Delivery {
                expected_tree_hash: None,
                content: DeliveredContent {
                    actions: vec![LaunchAction::primary("Play", "game.exe")],
                    ..Default::default()
                },
            })
        })
    }
}
```

A provider writes only into `staging_dir`, never blocks the async thread, and must be safe to
drop: a later attempt continues in the same folder. `context.progress` reports bytes and log
lines. **A delivery with no `actions` or `roms` leaves a new game `Staged`, not `Installed`.**

Then queue it and follow the job:

```rust
let mut events = engine.subscribe();
let queued = engine
    .enqueue(TransferRequestDto {
        canonical_id: CanonicalId::steam(app_id),
        title: "Example Game".to_owned(),
        source: GameSource::new(GameSourceKind::Depot, driver_key, app_id.to_string()),
        driver_key: driver_key.to_owned(),
        kind: TransferKind::Depot,
        destination,                    // absolute; empty or this game's own install
        expected_tree_hash: None,
        driver_state: None,
        metadata: Default::default(),
    })
    .await?;

let mut job = queued.job;
while !matches!(
    job.state,
    TransferState::Completed | TransferState::Failed | TransferState::Cancelled
) {
    match events.recv().await {
        Ok(EngineEvent::TransferChanged { job: changed }) if changed.id == job.id => {
            job = changed;
        }
        // Events were missed: read the job again.
        Ok(EngineEvent::Resync) | Err(broadcast::error::RecvError::Lagged(_)) => {
            job = engine.job(job.id).await?.ok_or("the job is gone")?;
        }
        Ok(_) => {}
        Err(broadcast::error::RecvError::Closed) => break,
    }
}
```

On failure `job.error` has a stable `code`, a `message`, `retryable` and maybe an `action`.
A delivery whose actions lead outside the install folder, set `env`, or name an executable that is
not a regular, non-link file among the delivered files fails with `delivery.invalidAction`, not
retryable, before anything is hashed or written to the game record.

## Uninstalling

`uninstall_plan(game_id, options)` says what would be deleted and kept now, and changes nothing.
`uninstall_game` plans again and does it, so what happens can differ from an earlier plan.

`UninstallOptions` (camelCase in JSON, everything off or empty by default):

| Field | Deletes or allows |
| :--- | :--- |
| `files` | the install folder |
| `saves` | the save files outside shared folders |
| `configProfiles`, `media`, `snapshots` | the engine's copies: config profiles, artwork, save history |
| `caches`, `extraCacheDirs` | the game's cache paths, and these absolute folders (only with `caches`) |
| `removeRecord` | the game's record, with its playtime, achievements and unlocks |
| `allowAdopted` | deleting in the folder of a game that was added by hand |
| `prefix` | where a Wine or Proton game's saves and caches are |

`set_cache_paths` names a game's caches as [save rules](#save-rules); an empty list removes them.
Each is deleted whole, so it must be a `file` rule without a regex or wildcards, name a folder of
the game's own and, for a native install, not be a shared folder (`library.invalidCachePath`).

**Shared folders** hold more than one game's files, so nothing in them is deleted: drive roots,
home, the install folder, Documents, Desktop, Downloads, Pictures, Videos, Music and Movies
(moved ones too, as named by their variables), each OneDrive folder with those inside it, AppData,
the XDG folders and the system's. On Windows a network path that may be this computer
(`localhost`, a loopback address, its own name), an admin share (`C$`, `ADMIN$`) or a whole share
counts as one; other folders on a NAS don't.

The **plan** is `{gameId, items, kept, safetySnapshot, removeRecord, stateAfter}`. An item is
`{category, path, folder, bytes}`; `folder` means the whole tree goes. `kept` lists what was
asked for and stays, as `{category, path, reason}`: `SharedFolder` (saves among other things,
such as loose in Documents), `Link` (links are never followed, so what a path reaches through a
link in a folder that goes stays), `UnresolvedRule` (`path` is then
the rule), `Missing` or `Changed` (a save written after it was planned). `stateAfter` is `null`
with `removeRecord`. The **report** is `{gameId, removed, kept, safetySaveId, recordRemoved}`.

**Saves.** Unless `snapshots` is set, saves that are about to go, by `saves` or along with a
folder, are first recorded in the save history (`safetySnapshot`, `safetySaveId`). Since
0.1.0-beta.8 an uninstall that removes `files`, `saves` or the record takes that snapshot
whenever anything a launch snapshot covers holds files (saves, config paths with
`snapshot: true`, the emulator save folder), even for a game with no save rules, and it covers
all three. A Wine or Proton game with no save rules and no `prefix` gets none. With
`removeRecord` that snapshot stays on disk but no longer appears in any history. **Saves in
folders that no save rule names are removed with the install.**

**The record.** Once `files` are gone the game is `Available` if a server, depot or peer source
remains and `Catalog` otherwise; its local source for that folder goes, DLC is no longer
`installed` and playtime is kept. `media` keeps the remote URLs, of achievement icons too, and unlocks stay. Before deleting `files` or
`saves`, or the record, overlays are taken off and the config is restored where possible.

**Refusals** delete nothing:

| Code | When |
| :--- | :--- |
| `game.notFound`, `game.running`, `game.busy` | unknown, running or suspended, or already being uninstalled |
| `transfer.active`, `transfer.halfApplied` | a transfer must be finished, cancelled or resolved first |
| `uninstall.adoptedInstall` | something in a hand-added game's folder would go, without `allowAdopted` |
| `uninstall.unsafePath` | a folder to delete is a link, shared (home, Documents, Pictures, OneDrive, a drive...), part of the data folder or of another game, or a cache holding the install folder or saves that stay |
| `uninstall.savesUnresolved` | `files` without `saves`, and saves that may be in the install folder can't be found |
| `uninstall.savesWouldBeLost` | saves would go with a folder, and `snapshots` would take their history |
| `saves.restorePending` | `snapshots` with an unfinished save restore |
| `launch.runnerRequired` | a Wine or Proton game whose paths are needed, without `prefix` |

A failed deletion is `uninstall.incomplete`: the game is released, `Broken` with
`uninstall incomplete: <path>: ...` if its install folder may be half gone, and a new call plans
afresh. While an uninstall runs, the game can't be launched, edited or queued (`game.busy`).

**Stops and crashes.** The plan is stored before anything is deleted. The next `open` releases an
uninstall that had deleted nothing (`StartupReport.launches.cancelledUninstalls`) and finishes
one that had begun (`finishedUninstalls`). A stopped transfer keeps its staging folder until it
is discarded.

## Launching and saves

`LaunchRequestDto` needs only `game_id`. Optional: `action` (by id, else name), `rom` (by path),
`client_id` (picks a config profile), `compat` (Wine or Proton: `program`, `args`, `env`,
`prefix`) and `extra_args`. `launch` returns once the game has started; `GameExited` reports
the end, after clean-up. `stop` force-kills the game and its child processes.

**Run attributes** (since 0.1.0-beta.10). A live run carries opaque string key/values that the
host or the game sets and core never interprets: `LaunchRequestDto.attributes` at launch,
`set_run_attributes(game_id, changes)` later (`Some` sets, `None` removes) and
`run_attributes(game_id)` to read them. Keys match `^[a-z][A-Za-z0-9.]{0,63}$`, values are at most
256 bytes, a run holds at most 32; a map that breaks that is `run.invalidAttribute` with
`data.paths`, and nothing changes. `private` is the one well-known key: only the exact value
`"true"` means private. `RunAttributesChanged { game_id, run_id, attributes }` is sent once for
each real change (never for a no-op), in order; `run_id` names the run and survives an engine
restart while the game runs. A game not running is `game.notRunning`.

**Which action runs.** Without `action`, only `game` actions count that fit the host's OS and
processor, the installed `branch` and the DLC owned (`requiresDlc`). The primary one wins, then
one naming the installed branch, then the closest processor build (64-bit over 32-bit on a 64-bit
host), then list order. If none fits, the first disc runs, else `launch.nothingToRun`. A named
action may be of any `kind`, branch or processor, though a fitting one is preferred among
namesakes; if it needs DLC the player doesn't own, the launch fails with `launch.dlcRequired`.

A launch records the saves before and after on its own. `snapshot_saves` and `restore_saves`
take the same request, since `compat` decides where saves are. They are refused while the game
runs, and `restore_saves` keeps a copy of what it replaces.

**Saving is not gated like launching.** Neither call needs the executable or an emulator. When
no action may be launched (unowned DLC, another branch or processor, not a `game`), the closest
action for this OS still says which runtime the saves are in, so a Wine or Proton game still
needs `compat`. An unknown `action` or `rom` still fails.

`save_history` entries carry `label`, `sizeBytes` (`null` on entries from before it was kept)
and `conflict`, set on the copy a restore put aside. `set_save_label` names every entry of a
save: the text is trimmed, a blank one or `None` removes the name, more than 200 characters is
`saves.invalidLabel` and an unknown save `saves.snapshotMissing`. A restore keeps the name.

### Before an update

`snapshot_before_update(game_id, reason)` pins the saves as they are and tags that state in the
history with `reason` (the `reason` field of a `save_history` entry, `null` otherwise). Updaters
pass `"preUpdate"`; a reason is a token `^[a-z][A-Za-z0-9]{0,31}$`, else `saves.invalidReason`.
It returns `PreUpdateSnapshot { saveId, change, reason }` (`saveId` is `null` when there are no
saves). **Any future updater MUST call it before it changes the install.** It is refused while
the game runs (`game.running`) and for a game not installed here (`game.notInstalled`), and then
records nothing. When the saves are unchanged the newest state is reused: it is tagged only if it
has no reason yet (an existing reason is never overwritten) and its id is still returned. A restore
keeps the reason of the state it puts back.

## Scripts

Hooks run only while `ScriptsSettings.enabled` is on (off by default). `ScriptsSettings` is
`{enabled, global}`, and `global` and each game's `GameScripts` are `{preLaunch, postLaunch,
postExit}`, each an optional `ScriptHook`: `{path, arguments, timeoutSeconds, continueOnError,
script, shell, runGlobal}`.

- A hook is a file (`path`, absolute and existing) or inline text (`script`, at most 64 KiB, no
  NUL), not both. `shell` is `powershell`, `cmd` (Windows) or `sh` (not Windows); by default
  PowerShell on Windows and `sh` elsewhere. `timeoutSeconds` is 1 to 600, else
  `EngineConfig.hook_timeout`. A breach is `script.invalid` and nothing is stored.
- The global hook of a kind runs first unless the game's hook sets `runGlobal: false`.
- `preLaunch` runs before the game starts and stops the launch on failure
  (`launch.scriptFailed`, `launch.scriptTimedOut`) unless `continueOnError`. `postLaunch` runs
  once the game has started, and `postExit` after it ends; their failures are notices.
- Scripts run in the install folder with the engine's environment plus `LAPIS_GAME_ID`,
  `LAPIS_GAME_CANONICAL_ID`, `LAPIS_GAME_TITLE`, `LAPIS_INSTALL_DIR`, `LAPIS_HOOK`,
  `LAPIS_SCRIPT_SCOPE` (`global` or `game`) and, with IPC on, `LAPIS_IPC_ENDPOINT` (never the
  token). A timeout kills the script's process tree.

`set_game_scripts` sends `GameChanged`; `set_scripts_settings` sends nothing.
`test_script(game_id, hook, script)` runs one hook now, even with scripts off, without claiming
the game: in its install folder with its environment, or with `None` in a scratch folder. It
returns `ScriptReport {hook, exitCode, timedOut, durationMs, stdoutTail, stderrTail}` (the last
4 KiB of each stream); a failing script is a report, not an error.

## Emulator saves

`emulator_saves_mode` is `perGame` (default) or `shared`, changed with
`set_emulator_saves_mode` for the next launch. With `perGame`, a launch with an emulator overlay
bound sets `GseSavePath` to `<data_dir>/emulator-saves/<game id>` (in `Z:\` form under Wine or
Proton) unless the action sets it. `emulator_save_dir(id)` says where that is and whether it
exists, without creating it. Since 0.1.0-beta.8 save snapshots capture the folder under category
`emulator` (rule `{EmulatorSaves}`) and `restore_saves` puts it back, removing files added since.
A game with no such folder snapshots exactly as before.

## Executable processor

The player can name command-line tools that rewrite a game's executable, such as an unpacker.
Lapis ships none, and no extension kind runs them. `ProcessorSettings` is `{tools}`, at most
32, each `{id, name, path, args, outputPattern, timeoutSec}`: `id` 1 to 64 of `[a-z0-9._-]`,
`path` an absolute existing file, `args` with the placeholders `{input}`, `{output}`, `{dir}`
and `{exeName}`, `outputPattern` (default `{exeName}`) relative, `timeoutSec` 1 to 600
(default 120). A breach is `processor.invalidTool`.

`set_game_processor(id, {enabled, toolId, exe})` turns it on for a game (`processor.invalidConfig`
for an unknown tool or an `exe` that isn't a file in the folder; `game.running`). The tool then
runs in the background, and again after `set_actions`, `add_local_game` and `set_install_dir`,
on a copy in `<data_dir>/exe-processor/`. Exit 0 and exactly one changed output is `applied` and
cached in `<data_dir>/exe-cache/`; none is `notNeeded`, more than one `failed`.
`GameEntity.processor` holds the `ProcessorRecord {status, sourceSha256, toolId, outputPath,
ranAt, message}`, `status` being `off`, `pending`, `applied`, `notNeeded` or `failed`. A failed or
unneeded result is not retried for the same executable and tool.

At launch the cached file goes over the executable as an overlay layer and comes off with the
others. **It never stops a launch:** a problem is a `processorSkipped` notice
(`processor.failed`, `processor.protected`, `processor.pathOwned`, `processor.mountFailed`).
`rerun_processor` ignores the cache and waits for the run (`processor.notConfigured`,
`game.notInstalled`, `game.running`); `clear_processor_cache` deletes the game's cached output.
Uninstalling removes it too. Runs send `ProcessorStarted` and `ProcessorFinished`.

## Overlays

`set_game_overlays` binds [overlay packs](extensions.md#overlay-packs) to a game, applied in
that order for the length of each launch. A binding is `{extensionId, confirmed, extraFiles}`;
`extraFiles` are `{path, text}` written along with the pack's, such as an emulator's settings.
`game_overlays` returns what was set, and an empty list removes it. It may be set while the game
runs, and takes effect at the next launch.

Refused with `overlay.invalidBinding`: an extension bound twice, more than 64 extra files in a
binding, one over 256 KiB, a path that is absolute, leaves the folder, has `:` or a reserved
Windows name, is in `.lapis-vanilla/` or another folder of Lapis's, or is written twice. An
extension that isn't recorded is `extension.notFound`, one of another kind
`extension.notOverlay`. Integrity, enablement and the game's protection are checked at launch,
not here.

**Launch order:** overlays an earlier run left are removed, the saves are recorded, the config
profile goes in, the packs and then a processed executable are applied, then the pre-launch
hook runs and the game starts. After
the exit: post-exit hook, overlays off, config restored, saves recorded. `GameEntity.overlay`
lists the layers while they are on.

**A pack that can't be applied stops the launch**, and whatever went on is taken off:
`extension.notFound`, `extension.sourceChanged`, `extension.disabled`, `extension.notUsable`,
`extension.nothingToReplace`,
`overlay.protectedTitle` (Denuvo or kernel anti-cheat: unbind to launch),
`overlay.needsConfirmation` (other protection, with `confirmed` false), `overlay.pathConflict`
or `overlay.blocked`. An overlay that can't be taken off after the exit is in the summary's
`errors`, or `overlay.stripIncomplete` at the next launch, which it stops.

**The config restore waits for the strip**, since an overlay may be over a file the profile
swapped. While an overlay can't be taken off, the profile stays swapped in and `snapshot_saves`
and `restore_saves` fail. The next launch or `open` that removes the overlay restores it.

**Cleanup after a crash runs at the next `open`**, and not before: until then the install stays
overlaid. The games it cleaned are in `StartupReport.launches.strippedOverlays`. A game that is
still running keeps its overlays until it ends, also across `shutdown`.

## Suspending a game

`suspend_game` freezes a running game and everything it started; `resume_game` lets it go on.
The state is `Suspended` in between. Both do nothing if there is nothing to change, and each
real change sends `GameSuspended` or `GameResumed` and then `GameStateChanged`. The engine grabs
no keys: **the hotkey is the host's.** Time spent suspended is not playtime.

A `Suspended` game is still running: it can't be launched, have its saves snapshotted or
restored, have its save paths replaced or be queued for a transfer (`game.running`). `stop`
kills it without resuming it first.

`game.suspendUnsupported` refuses, without touching any process:

- a game with kernel anti-cheat, in its metadata or found in its install folder, since it may
  ban the player;
- a multiplayer-only game (`multiplayer_modes` without `singleplayer`). Single-player, hybrid
  and unknown games are allowed;
- macOS, and a `process_runner` that doesn't implement `suspend_tree`.

`game.suspendFailed` means the install folder couldn't be checked or a process couldn't be
frozen or resumed. A failed `suspend_game` resumes whatever it had frozen.

**Nothing stays frozen.** The processes are stored before they are frozen. `shutdown` resumes
them; if the engine died instead, the next `open` does, and lists the games in
`StartupReport.launches.resumed`. A game that exits while suspended has its remaining processes
resumed and is cleaned up as usual, with no `GameResumed`.

On Windows, resume with the same rights the game was suspended with. An engine restarted with
fewer (say, no longer as administrator) that may not even read a process cannot resume it: it
takes the PID for another program's and drops the entry, so the process stays frozen. One it
can read but not resume is kept and reported, and retried on the next `open`.

Limits: a process whose parent had already exited is not found, and keeps running. If another
tool suspends the same processes, that is not tracked: on Windows each suspension is counted,
while on Linux resuming here resumes them for everyone.

## Play history

`play_sessions(from, to, game)` returns the stretches in which a game ran that overlap
`[from, to)`, of one game or (`None`) of all, whole and oldest first:
`{sessionId, gameId, deviceId, startedAt, endedAt, estimated}`. `endedAt` is `null` while the
game runs, and time suspended is in no stretch.

`playtime_days` cuts them to the range and adds them up per day and game, as
`{date, gameId, seconds}`. Days turn at midnight of a fixed offset from UTC that you pass; an
offset of a day or more is `playtime.invalidOffset`. No time zone is stored.

Both cover the sessions of **every device that syncs with this one** (since 0.1.0-beta.9; a
game's merged records count as one game). `playtime_days` takes `device_id: Option<&str>`:
`None` adds up every device, `Some(id)` only that device's, so pass `sync_status().device_id`
for this device alone, which is what it counted before.

### Playtime nobody saw

While a game runs, the engine notes every 60 s and at `shutdown` that it saw it. A run that
ended with no engine watching is taken to have ended then, or at the last write to a save file
if that is later; a write after a restart of the computer is ignored. Its sessions have
`estimated` set. The limits:

- with no later save, the estimate is short by up to the 60 s between notes;
- a sync tool that writes the save after the game ended, with no restart, makes it too long;
- Windows fast startup may not count as a restart;
- runs from before this was kept are not counted.

## Forgetting a run

`forget_run(game_id)` declares over a game an **earlier** engine started, **without killing
anything**: for one that reads as `Running` but isn't, or that shouldn't be waited for. A
suspended game is resumed first, playtime is estimated as above, the overlays are removed, the
config profile is restored (only once they are off) and the game is `Installed` again; no script runs and no save is
recorded. `GameStateChanged` and
`GameChanged` follow, and no `GameExited`. A process that is still there keeps running, and the
game can be launched again beside it. A game this engine started is refused with `game.running`
(use `stop`), and one that isn't running with `game.notRunning`. If its playtime can't be
written, `game.forgetFailed` is returned and the game stays `Running` for another try.

## Data and storage

`storage_usage(refresh)` gives the six rows of a storage view: `games`, `snapshots`, `transfers`,
`extensions`, `media` and `library`, each `{bytes, items}`, with `measuredAt`. What each row
measures is in [reference/engine/storage.md](reference/engine/storage.md). A walk reads the
whole data folder and every install folder, so show the cached result first (`refresh: false`)
and pass `refresh: true` only when the user asks or the numbers are old; callers that overlap
share one walk, and every finished walk sends `storageUsageChanged` with the same value.

`clear_media_cache()`, `prune_snapshots()` and `remove_finished_transfers()` are the actions
behind the rows. They return what they freed or removed and do not walk: call
`storage_usage(true)` afterwards (the next plain call walks again by itself). `clear_media_cache`
removes only media no record names, so a cover the library still shows is kept; where a file at
`local_path` is missing a host shows `remoteUrl`, and `refresh_metadata` copies it again.
`prune_snapshots` applies the blob retention (a day's grace) now. Since 0.1.0-beta.10.

## Diagnostics log

The engine keeps what went wrong, and what it recovered, across restarts. A `Diagnostic` is
`{id, runId, time, level, source, code, message, game}`: `level` is `info`, `warning` or `error`,
`source` is `engine`, `recovery`, `extension`, `launch` or `transfer`, and `code` is stable
(an `EngineError` or transfer error code, `launch.notice.<type>`, `script.failed`,
`script.timedOut`, `script.skipped`, `processor.*`, `recovery.*`, `extension.loadError`,
`launch.exitFailed`, `companion.failed`, `ipc.unavailable`, `ipc.flushSkipped`,
`ipc.flushFailed`, `ipc.appIdMismatch`, `transfer.failed`, `events.lost`).
`companion.failed` is a warning: a [companion](extensions.md#companions) didn't start beside a
game, which ran without it. `diagnostics` reads it newest first;
`DiagnosticFilter` narrows by `runId`, `game`, `minLevel`, `source` and `limit`. Only the newest
2000 entries are kept, and each new one is also sent as the `Diagnostic` event.

Messages are cut to 2000 characters after being redacted: the home folder becomes `~`,
environment values of 8 characters or more `<env>`, as do the values of a launch's `compat.env`
(4 or more) in that launch's entries, and stored store ids, display names and any run of 8 or
more digits `<id>`. It is redaction by known values: **look over a log before you share it.**

## Save rules

A `SavePathRule` is `{path, kind, os, workingDir, isRegex, include, recursive, store}`.

- `include`: patterns over file **names** that pick the saves in the folder; empty means the
  whole tree. `*` is any run of characters, `?` exactly one, everything else is literal. Case is
  ignored where the game ignores it. At most 64 patterns of 255 characters, none empty, with
  `/` or `\`, or with a `{Store...}` token: one bad pattern skips the whole rule.
- `recursive`: `include` also matches in subfolders. It means nothing without `include`.
- `store`: the platform whose account fills the tokens (`[a-z0-9-]+`, any case). Default: the
  namespace of the game's canonical id.

Rules with the same portable path are one location holding what any of them includes; one
without `include` takes the whole tree. If they stand for different folders (two `store`s), the
first one that resolves wins. `%LOCALLOW%` is a known folder.

`{StoreUserId}` and `{StoreAccountId}` expand anywhere in `path` and `workingDir` from
`set_store_identity` (`{platform, userId, accountId?, displayName?}`, one per platform), read back
with `store_identity(platform)` and `store_identities()` (only what the player set, never what a
game reported, so hosts need no `identity.json` of their own). An id is
1 to 128 ASCII letters, digits or `-_.@`, without `..` or a `.` at either end
(`saves.invalidIdentity`). A rule whose id isn't known is skipped, as are the other rules that
can't be used here: a launch says so with the `skippedSaveRules` notice.

**What a restore deletes.** Every file of the snapshot is written, whatever the rules say now.
Files are deleted only where all of these hold: the folder is not a shared one (home, AppData,
`LocalLow`, Documents, Pictures, OneDrive, the install folder...), the rule selects the file, and the snapshot holds
at least one file of that rule.

**Nothing is overwritten without a copy.** The state kept before a restore (`preserved`, or
`conflictCopy` when an interrupted one is finished) holds what the rules select and, besides,
every file the snapshot is about to change that they no longer select. Restoring it brings those
back. `diverged` only looks at the selected files.

## Probing a folder

`probe_game_folder(target)` reads a folder without running anything. `target` is
`{"gameId": uuid}` (the result is also stored as `GameEntity.probe` and `GameChanged` sent) or
`{"path": dir}` (nothing is stored). It returns `GameProbe {exeCandidates, steamworks,
antiCheat, launchers, willUseEmu, probedAt}`: up to 16 ranked `.exe` files with `score` and
`reasons`, the Steamworks DLL with its interfaces and features, anti-cheat markers, third-party
launchers (Ubisoft Connect, Rockstar, Epic Online Services, Battle.net, EA app), and whether an
enabled emulator overlay is bound to a Steamworks game. Links are not followed; it looks 6
folders deep, at 20,000 entries and 128 MiB in all. `game.notFound`, or `game.notInstalled` when
there is no folder. The shape is in [lapis-probe.schema.json](../protocol/v1/lapis-probe.schema.json).

Since 0.1.0-beta.8 the probe also suggests rules (`suggestedSavePaths`,
`suggestedAchievementSources`, `suggestedConfigPaths`, each `[{rule, reason}]` with `rule` exactly
as its setter takes it), and `suggestions(id)` runs the same sources for a game of the library
without storing anything: describe hints stored on the game, format markers in the folder
(`steam_settings/`, `codex.ini`, `rune.ini`, `steam_emu.ini`, `OnlineFix.ini`, `ALI213.ini` ->
achievement sources at the format's default paths), config files near the top executable, the
Ludusavi manifest, then PCGamingWiki. Every suggestion passes its setter's checks, none repeats a
rule the game holds, each list holds at most 32. A source that can't be reached never fails the
call: its code goes into `suggestionWarnings` / `warnings`.

## Save-path suggestions

`suggest_save_paths(game_id)` asks **PCGamingWiki over the network** (`www.pcgamingwiki.com`,
HTTPS, 30 s, 2 MiB) for a game's save and config locations, by Steam app id for `steam:` games,
else by title; only that id or title is sent. It writes nothing: pass the rules you want to
`set_save_paths`. `SaveSuggestions` is `{source: {page, matchedBy} | null, rules: [{kind, os,
template, rule, resolvedPath, exists, skipped}]}`, Windows and Linux only, at most 64. `rule` is
`null` and `skipped` says why when an entry can't be used (registry, regex, another drive, a
shared folder...). A page that isn't found gives `{source: null, rules: []}`. Codes:
`game.notFound`, `wiki.unavailable`, `wiki.badResponse`, `wiki.notFound`. Nothing is cached.
`EngineConfig.wiki` replaces the client, e.g. with `FixtureWiki` in tests.

Since 0.1.0-beta.8 the **Ludusavi manifest** sits beside the wiki: its rules follow the wiki's
(`provider: "ludusavi"`, `manifest: {title, matchedBy}`). The manifest
(`EngineConfig.save_manifest.url`, by default the `mtkennerly/ludusavi-manifest` YAML on GitHub)
is downloaded on first use into `<data_dir>/cache/save-manifest/` (streamed to a temp file,
indexed once into `index.jsonl`, the YAML deleted; `meta.json` keeps `url`, `etag`,
`checkedAt`), and checked again with `If-None-Match` once `max_age` (7 days) has passed or the URL
changed. A failed download keeps the index held; without one there are no Ludusavi rules. Only
the manifest's URL leaves the machine. Games match by normalised title, one alias followed;
matching the canonical id against the manifest's store ids is **opt-in**: list the namespaces in
`save_manifest.id_namespaces` (e.g. `["steam"]`); core never interprets a namespace.

## Events

`subscribe` gives a `tokio::sync::broadcast::Receiver<EngineEvent>`. JSON is tagged by `type`
and every name is camelCase (`{"type":"gameExited","gameId":...}`), so a Tauri host can forward
events unchanged.

| Event | Fields |
| :--- | :--- |
| `transferChanged`, `transferRemoved` | `job`; `id` |
| `gameStarted` | `gameId`, `sessionId`, `pid` |
| `gameExited` | `gameId`, `summary` (exit code, seconds, save id, notices, errors) |
| `gameSuspended`, `gameResumed` | `gameId` |
| `gameStateChanged` | `gameId`, `state` (`null`: record gone) |
| `gameChanged` | `gameId`: a call added or edited it, so read it again |
| `saveConflict` | `gameId`, `reason` (`conflictCopy`, `changedOutside`, `diverged`), `saveId` |
| `achievementUnlocked` | `gameId`, `apiName`, `unlockedAt`, `source` (optional, `file:<format>` for [file ingest](#achievement-sources)): the [first unlock](#achievements) only |
| `richPresence` | `gameId`, `platform`, `status`, `fields`: what a game reported over IPC; at most one a second, not kept |
| `statsUpdated` | `gameId`, `platform`, `stats` (name to number): [stats](#stats) a game reported and the engine stored; at most one a second per run |
| `processorStarted` | `gameId`, `toolId`, `trigger` (`auto`, `launch`, `rerun`) |
| `processorFinished` | `gameId`, `record`; followed by `gameChanged` |
| `extensionsChanged`, `connectivityChanged` | none: read again (`connectivityChanged` also follows a real change of `set_p2p_available`) |
| `storageUsageChanged` | `usage`: a [storage walk](#data-and-storage) finished |
| `diagnostic` | `diagnostic`: a new [log entry](#diagnostics-log) |
| `resync` | none: the engine missed events, so read everything again |
| `shutDown` | none: always last |

A receiver more than 256 events behind gets `RecvError::Lagged`; treat it like `Resync`.

## Errors

`EngineError { code, message, notices, data }` serializes as is. Match on `code`; `message` may
change. `notices` is present when a failed launch had noticed something. `data` (since
0.1.0-beta.9) is present only for codes that carry detail: `sync.blobMissing` has
`{"retryable": bool}` and `sync.remoteFailed` has `{"code": "<the remote's code>"}`.

The full list of codes `LapisEngine` calls return:

| Prefix | Codes |
| :--- | :--- |
| `engine.` | `alreadyRunning`, `shuttingDown` |
| `game.` | `notFound`, `running`, `notRunning`, `stillStarting`, `stopFailed`, `busy`, `notInstalled`, `exists`, `idInUse`, `invalidId`, `invalidState`, `invalidDetails`, `invalidInstallDir`, `installDirTaken`, `suspendUnsupported`, `suspendFailed`, `forgetFailed` |
| `launch.` | `unknownAction`, `unknownRom`, `nothingToRun`, `dlcRequired`, `noEmulator`, `runnerRequired`, `invalidPath`, `startFailed`, `scriptFailed`, `scriptTimedOut` |
| `transfer.` | `notFound`, `unknownProvider`, `invalidDestination`, `destinationTaken`, `installElsewhere`, `invalidState`, `notPausable`, `notResumable`, `tooLateToCancel`, `active`, `adoptedInstall`, `halfApplied` |
| `saves.` | `snapshotMissing`, `snapshotDamaged`, `unresolvedRule`, `prefixMissing`, `changed`, `blocked`, `configInUse`, `invalidProfile`, `restorePending`, `invalidIdentity`, `invalidLabel`, `invalidReason` |
| `library.` | `invalidAction`, `invalidDlc`, `invalidAchievement`, `invalidSavePath`, `invalidCachePath` |
| `uninstall.` | `adoptedInstall`, `unsafePath`, `savesUnresolved`, `savesWouldBeLost`, `incomplete` |
| `media.` | `invalidSource`, `tooLarge`, `unsupportedType` |
| `metadata.` | `noProvider`, `busy`, `cancelled`, `invalid`, `failed`, `unsupported`, `invalidQuery` |
| `version.` | `invalid`, `unsupported` |
| `script.` | `invalid` |
| `processor.` | `invalidTool`, `invalidConfig`, `notConfigured` |
| `wiki.` | `unavailable`, `badResponse`, `notFound` |
| `saveManifest.` | `unavailable`, `badResponse` (only as suggestion warnings, since 0.1.0-beta.8) |
| `extension.` | `notFound`, `sourceChanged`, `disabled`, `notUsable`, `integrity`, `wrongPlatform`, `tooLarge`, `notRunnable`, `notOverlay`, `nothingToReplace`, `invalidManifest`, `unsupportedKind`, `invalidRepo`, `releaseNotFound`, `assetNotFound`, `assetAmbiguous`, `unauthorized`, `rateLimited`, `downloadFailed`, `badArchive`, `sourceConflict`, `idMismatch`, `inUse`, `notFromRelease`, `bundled` |
| `overlay.` | `invalidBinding`, `protectedTitle`, `needsConfirmation`, `pathConflict`, `blocked`, `stripIncomplete` |
| `playtime.` | `invalidOffset` |
| `achievements.` | `unknownFormat` (`sourceUnreadable` is a diagnostic and a dry-run result, not a call error) |
| `rules.` | `invalidPattern`, `tooWide` (also from `set_save_paths` since 0.1.0-beta.8) |
| other | `store.unsupportedSchema`, `store.notFound`, `internal` |

A failed transfer's `job.error.code` is a separate set: the provider's own code (an extension's
`sidecar.*` included) or one of the engine's, such as `delivery.invalidAction`,
`destination.occupied`, `provider.missing`, `provider.panic`, `staging.io`, `staging.empty`,
`staging.reserved`, `finalize.io`, `tree.unhashable`, `tree.mismatch`, `install.busy`,
`job.invalid` and `engine.error`. Two of them are still snake_case: `overlay.strip_incomplete`
and `commit.half_applied`.

## Sync

Since 0.1.0-beta.9 every synced write is an op in a log, and the engine can exchange the log
with other devices. Specification: [lapis-sync.md](../protocol/v1/lapis-sync.md); calls:
[reference/engine/sync.md](reference/engine/sync.md).

**What moves.** Six datasets: `library`, `playtime`, `achievements`, `history`,
`configProfiles` and `saves` (nodes and heads of each game's save history, with the blobs of
their files). Blobs travel apart from ops and are fetched when a device wants them. What is true
only on this device (install state, paths, accepted actions) never moves.

**Two ways to move it.** `export_changes(since, limit)` and `apply_changes(batch)` carry ops by
hand, with no instance (a host that has its own transport, or a test). A *sync instance* is
one configured use of a [`Remote` extension](extensions.md#remote) that the engine pulls from and
pushes to (see [Remotes](reference/engine/remotes.md)). Until one is configured there is no pass: `sync_status().state` is `disabled`, `sync_now` returns an empty
report, and every `GameEntity.sync` is `notSynced`.

**A pass** for one instance: `status`; pull and apply every page since the stored cursor; fetch
missing blobs; push what is pending (blobs first, save nodes before heads). One pass at a time
for each instance, instances in parallel. Positions are stored after each batch, so an
interrupted pass resumes, and no op goes back to the instance it came from. The passes run on
`sync_now`, after a game exits and by themselves: 10 s after local changes (at most 60 s after
the first), every `sync.intervalMinutes` (default 15), within 2 s of a sidecar's `remoteChanged`,
at open and when the network returns; a failed pass is retried after 30 s, doubling to 30 min,
and an instance that needs the user (sign-in, unlock, quota, a config error) is left alone until
`update_remote`, a status change of its sidecar or `sync_now`
([Automatic passes](reference/engine/sync.md#automatic-passes)).

**Remotes.** `add_remote(extension_id, config, name)` makes an instance of a `Remote` extension:
the config is checked against the extension's `instanceSchema` (`sync.invalidRemoteConfig` with
`data.paths`), secret fields go to the keychain, the extension's process starts when it has none
and the instance is asked for its `status`; `authRequired` and `locked` are normal results the
host shows (`RemoteDto.status.action` says what to offer: `authorize`, `editConfig`, `unlock`,
`create`). `update_remote`, `rename_remote`, `set_remote_datasets`, `remotes` and
`remove_remote` do the rest; `sync_status().remotes` lists the same `RemoteDto`s with the usage
the remote reports and `lastSyncAt`. Changes are announced with `remotesChanged`, the process's
life with `extensionProcessChanged` and what a sidecar says unasked with `extensionNotification`.
Host-owned parameters for the process (OAuth client ids) are given with
`set_extension_host_params`. Calls: [reference/engine/remotes.md](reference/engine/remotes.md).

**After a game exits** the clean-up syncs that game's saves first, then everything else, on every
instance that carries saves. The save sync is capped at 10 s from the exit and carries on in the
background after it; `gameExited` and the closing of the game's IPC connections come after it.
The game's own connections hear `syncStateChanged` and `conflictDetected` meanwhile
([ipc.md](reference/ipc.md)). A companion is stopped 5 s after the clean-up ends and never later
than 15 s after the exit. Without a registered instance, timing is as before.

**Save histories.** Each device's saves form a graph of nodes. A node another device added is
followed (its files restored) only when the game is installed here, not running, this device's
files equal its head and every blob is here; otherwise the pass leaves it, and tries again after
the game exits. If the files changed since the head, they are saved as a node first, and the two
histories are a **conflict**: `list_conflicts` shows the sides and `resolve_conflict` with
`keepLocal`, `keepRemote` or `keepBoth` writes one merge node with every head as parent. The
other devices see the conflict end with their next pass (`conflictResolved`). A game that runs
refuses it (`game.running`). `save_nodes` lists every device's nodes, `fetch_save` makes one's
blobs local and `restore_saves` of a node that is not local fetches first.

**Devices.** `devices()` lists the devices that wrote a record, this one first; `set_device_name`
names this one for all; `forget_device` hides another until it writes again.

**Merged games.** Two devices that add the same game apart make two records, and the merge
joins them: the larger id follows the smaller. Hosts see one game (`games()`, `game(id)`, with
`aliases` listing the merged-away ids), except that a record installed here is never hidden.
`split_alias` undoes it for good on every device.

**Actions from other devices are code.** An action another device wrote is `pending` here
(`actions[].pending`) and cannot be launched (`launch.actionPending`) until `accept_actions`;
`reject_actions` hides it. Decisions are per device and by fingerprint of the whole action.

**`GameEntity.sync`.** Derived on each read, never stored: `conflict` (a save conflict is
open), else `notSynced` (no instance carries anything), `syncing` (a running pass covers the
game), `pending` (ops of it wait to be pushed; `pendingOps` counts them), else `synced`
(`lastSyncedAt` is the oldest successful pass among the instances, once each has one). A change
is announced with `gameChanged`: when a pass ends, and for the post-exit pass also when it
starts.

**Events** (see [Events](#events)): `syncStateChanged`, `conflictDetected`, `conflictResolved`,
`devicesChanged`, `saveFetchProgress`, `remotesChanged`, `extensionProcessChanged`,
`extensionNotification`. **Errors**: [errors/sync.md](reference/errors/sync.md), with `data` on
`sync.blobMissing`, `sync.remoteFailed` and `sync.invalidRemoteConfig`.

### Extension calls and Services

`extension_call(id, method, params) -> Value` calls a method of the long-lived process of a
`Remote` or `Service` extension and returns its answer unchanged (60 s limit). A `Service`
takes any method but `initialize`, `shutdown` and `$/` names, and is started for the call when
its manifest says `service.start: "demand"`; a `Remote` takes `authorize`, `test`, `unlock`,
`lock`, `status` (with an instance's `remoteId`) and `x.*`. Failures are
`extension.callNotAllowed`, `extension.callFailed` (with `data` `{code, message, data}`),
`extension.callTimeout`, `extension.notRunning` and `extension.protocolMismatch`; what a call
carries and answers is never logged or stored. A process's notifications arrive as
`extensionNotification`, its life as `extensionProcessChanged`, and `extension_processes()`
lists where every process stands now, for a host that connects later. Since 0.1.0-beta.10 a
`Service` with the `library` permission also hears of the runs on this device (`event`
notifications, at most 20 a second, with a catch-up after `initialize`) and may ask `getGame` and
`getPresenceText`; see [Service](extensions.md#service) and
[reference/engine/extensions.md](reference/engine/extensions.md#extension_call).

## Changes in 0.1.0-beta.9

Breaking for Rust hosts:

- `playtime_days(from, to, utc_offset_minutes)` gained a fourth argument, `device_id:
  Option<&str>`. Pass `None` for the new default (every device's sessions) or `Some(id)` for one
  device's, which is what the old call counted.
- `play_sessions` and `playtime_days` now include sessions of other devices.
- `GameEntity` gained `sync` and `aliases` and `LaunchAction` gained `pending` (all
  `#[serde(default)]`; build struct literals with `..Default::default()`).
- `EngineError` gained `data: Option<Value>`.
- `games()` hides records merged into another (see [Sync](#sync)).

Added: the sync calls, events and error codes above, `extension_call` and `extension_processes`, IPC 1.2 notifications, and the `device_id`
filter.

## Known limitations

- **Stale `Running`.** `games()` and `game()` can report `Running` while saves are being
  snapshotted or restored, or while a launch is being prepared. No event follows if the launch
  never starts. **Read `game()` again after those calls return.**
- **Slow shutdown.** It waits for running hook scripts and `test_script`. Each hook may take
  its own `timeoutSeconds` (up to 600 s, else `hook_timeout`, 60 s), and a global and a game
  hook run one after the other. Always call it before your process exits.
- **Playtime.** A game that exits while the engine is closed is counted by
  [estimate](#playtime-nobody-saw). Its save changes are picked up at the next launch or
  snapshot.
- The ROMs of an existing game can't be edited (only `add_local_game` sets them). Scripts can,
  with `set_game_scripts`.
- Disabling an extension does not stop an operation it is already running.
- A failed `set_enabled(id, true)` sends no `extensionsChanged`.
- A leftover run whose process start time was never recorded shows as `Running` while a process
  has that id, unless that process or the computer started after it. `stop` will not kill it;
  `forget_run` releases it.
- Emulator save folders (`perGame` mode) are not part of save snapshots.

## Not in `lapis-core`

These are left to the host or to extensions:

- **Getting games.** No store, download or login code ships; files come from an
  `AcquisitionProvider` you pass or an `Acquisition` extension. The engine compares build ids
  but has no updater, and handles no depot manifests, keys or accounts.
- **Metadata and search.** Only through `metadata:<namespace>` extensions. The one built-in
  network call is PCGamingWiki in `suggest_save_paths`; artwork URLs are never downloaded.
- **UI, hotkeys and notifications.** The engine sends events; a HUD is a
  [companion](extensions.md#companions) extension.
- **Sync instances** (what moves ops and blobs between devices: a `Remote` extension's
  sidecar) and a network server. The engine runs the passes, merges, conflicts and devices
  (see [Sync](#sync)) and the processes of `Remote` extensions (see [Remotes](reference/engine/remotes.md)), but
  no Remote ships with it. Without an instance, `sync_now` has nothing to do.
- **Sandboxing.** Enabled extensions, hook scripts and processor tools run with the player's
  rights.
- **macOS** is not tested in CI, and cannot suspend games.
