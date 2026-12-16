# Engine methods: Library and editing

Reading the library, adding games and editing their records. Entry format: [README](../README.md#doc-standard).

## Library and host state

Guide: [engine-api.md](../../engine-api.md#calls). Source: `crates/lapis-engine/src/library.rs`.

### games

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `Result<Vec<GameEntity>>`
- **Errors:** TODO
- **Events:** -
- **Example:** `let games = engine.games().await?;`
- **Notes:** Every game by title, with what can be done with it right now. Since 0.1.0-beta.9: records of one game that two devices made apart are merged and show as one game (the *alias display rule*: the survivor, the record with the smaller id, unless an alias alone is installed here; a member installed here is never hidden), with the merged-away ids in `aliases`, and their playtime, sessions and achievements united; `sync` says where the game stands with syncing (`notSynced`, `pending` with `pendingOps`, `syncing`, `synced` with `lastSyncedAt`, `conflict`); and `actions[].pending` is true for an action another device wrote that this device has not accepted (see [pending_actions](sync.md#pending_actions)). `sync` is derived on every read and is never stored; a change of it is announced with `gameChanged`.

### game

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<Option<GameEntity>>`
- **Errors:** -
- **Events:** -
- **Example:** `let game = engine.game(id).await?;`
- **Notes:** One game, read like [`games`](#games) (derived `sync`, `aliases`, `actions[].pending`). The id of a merged-away record returns the game it follows, with the survivor's own id: match on the returned `id`. After [`split_alias`](sync.md#split_alias) it returns the record itself again.

### emulator_template

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `system: &str`
- **Result:** `Result<Option<EmulatorTemplate>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** TODO

### set_emulator_template

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `system: &str`, `template: EmulatorTemplate`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** How ROMs of `system` are run.

### set_config_profiles

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `profiles: Vec<ConfigProfile>`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the game's config profiles and nothing else of its record. Since 0.1.0-beta.9 each stored copy under `config-profiles/<game>/` is hashed into the blob store and one `configProfile` op is appended per changed profile, a `""` tombstone per removed one, nothing when unchanged, all in the transaction that writes the record. The profile folder stays the working copy a swap uses; see [Blob store layout](../blobs.md#blob-store-layout).

### set_connectivity

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `state: ConnectivityState`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** What the host found it can reach; capabilities and extensions follow it.

### set_p2p_available

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `available: bool`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Whether the lapis-p2p daemon can be reached, which the host knows and calls this with. It drives `can_share_p2p`; a real change is announced as `ConnectivityChanged`.

## Adding games

Guide: [engine-api.md](../../engine-api.md#adding-and-editing-games). Source: `crates/lapis-engine/src/import.rs`.

### add_local_game

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game: LocalGameDto`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Adds the game in `install_dir` without touching the folder. A record of the same canonical id with no install takes it over. Transfers never write over it.

## Identity

Guide: [engine-api.md](../../engine-api.md#catalog-entries-relinking-and-install-folders). Source: `crates/lapis-engine/src/identity.rs`.

### add_catalog_game

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `canonical_id: String`, `title: String`
- **Result:** `Result<GameEntity>`
- **Errors:** `game.idInUse`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Adds a game that is only known (state `Catalog`: no install, no sources), for Search to Add to Library. An id that is already in the library is refused with `game.idInUse` instead of returning the existing record: this is a deliberate create, and the existing record may carry another title or state than the caller expects. The caller already holds the library list and can open that game. Emits `GameChanged`.

### relink_game

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `new_canonical_id: String`
- **Result:** `Result<GameEntity>`
- **Errors:** `game.busy`, `game.idInUse`, `game.running`, `metadata.busy`, `transfer.active`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Changes the canonical id of game `id`, keeping its Uuid and so everything keyed by it. Refused while the game is running or suspended (`game.running`), queued or transferring or has an active job (`transfer.active`), is being uninstalled (`game.busy`), has a metadata refresh in flight (`metadata.busy`), or when another game holds the id (`game.idInUse`). Relinking to the id the game already has succeeds with no write and no event; otherwise `GameChanged` is emitted. No setting is keyed by canonical id, so none is rewritten: overlay bindings, cache paths, save snapshots, media, sessions, playtime and save lineage are keyed by the record Uuid, and `launch.storeIdentity.<platform>` is per platform. The game's stopped transfer jobs (not `Completed`) take the new id so a resume uses it. Metadata, artwork, sources, DLC and user details are kept as they are: run a metadata refresh afterwards.

## Install folders

Guide: [engine-api.md](../../engine-api.md#catalog-entries-relinking-and-install-folders). Source: `crates/lapis-engine/src/install_dir.rs`.

### set_install_dir

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `path: Option<PathBuf>`
- **Result:** `Result<GameEntity>`
- **Errors:** `game.busy`, `game.installDirTaken`, `game.invalidInstallDir`, `game.running`, `metadata.busy`, `transfer.active`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Points the game at the folder its files are in, or with `None` says it has none here. Files are never touched. A folder gives `Installed` if the game has something to run, else `Staged` and `needsSetup`; `None` gives `Catalog`, or `Available` if a source remains. The folder must be an absolute path to an existing folder that is not a link and does not overlap the data or staging folders (`game.invalidInstallDir`), or another game's (`game.installDirTaken`). Refused while the game runs (`game.running`), is transferring (`transfer.active`), is being uninstalled (`game.busy`) or has its metadata refreshed (`metadata.busy`).

### recalculate_install_size

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<u64>`
- **Errors:** `game.notInstalled`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Counts the bytes of the game's folder again, leaving out its `.lapis-vanilla/`, and stores them. The game must be installed here (`game.notInstalled`).

## Editing

Guide: [engine-api.md](../../engine-api.md#adding-and-editing-games). Source: `crates/lapis-engine/src/editing.rs`.

### fill_metadata

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `metadata: GameMetadata`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Fills the gaps in the game's metadata. Known DRM and anti-cheat are only added to.

### set_metadata

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `metadata: GameMetadata`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the game's metadata. Known DRM and anti-cheat are only added to.

### set_actions

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `actions: Vec<LaunchAction>`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the game's launch actions. A game left with nothing to run is `Staged`, and becomes `Installed` again once it has an action.

### set_version

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `version: Option<GameVersion>`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Records which build is installed, or that it isn't known.

### set_available_version

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `version: Option<GameVersion>`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Records the newest build on offer, as whoever looked it up says.

### set_save_paths

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `rules: Vec<SavePathRule>`
- **Result:** `Result<GameEntity>`
- **Errors:** `game.notFound`, `game.running`, `saves.restorePending`, `library.invalidSavePath`, `rules.tooWide` (since 0.1.0-beta.8)
- **Events:** `gameChanged`
- **Example:** `set_save_paths(id, vec![SavePathRule::file("%DOCUMENTS%/My Games/Foo", vec![])])`
- **Notes:** Replaces where the game keeps its saves. Refused while it runs, suspended or not, or while a restore of its saves is unfinished. Since 0.1.0-beta.8 a rule that takes in a shared folder is refused with `rules.tooWide` (see [errors](../errors/achievements.md#rulestoowide)); rules already stored are never rewritten.

## Title and user details

Guide: [engine-api.md](../../engine-api.md#title-and-user-details). Source: `crates/lapis-engine/src/user_details.rs`.

### set_user_details

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `input: UserDetailsInput`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the game's user details as a whole. Images given as files are copied under `media/<id>/user/`; those no longer named are removed. A refresh never touches them. A copy is also put into the blob store and its size kept in `MediaOverride::Local.sizeBytes`, so the override can be synced as a blob reference ([blobs.md](../blobs.md)).

### set_title

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `title: String`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Renames the game. The title is edited directly, not overridden.

## Media

Guide: [engine-api.md](../../engine-api.md#artwork). Source: `crates/lapis-engine/src/media.rs`.

### media_root

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `PathBuf`
- **Errors:** -
- **Events:** TODO
- **Example:** TODO
- **Notes:** Where artwork files live. `local_path` and `thumb_path` are relative to it.

### set_artwork

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `request: ArtworkRequest`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the game's whole artwork, copying the given files into the media folder and removing those of the game that are no longer named.

## DLC

Guide: [engine-api.md](../../engine-api.md#dlc). Source: `crates/lapis-engine/src/dlc.rs`.

### set_dlc

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `dlc: Vec<DlcInput>`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the game's DLC list, copying the given header files into the media folder and removing the headers that are no longer named. The player's `active_override` of an entry that stays (same canonical id, or same name when neither has one) is kept.

### set_dlc_active

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `dlc_id: &str`, `active: Option<bool>`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Switches one DLC on or off whatever its install says; `None` goes back to following `installed`. `dlc_id` is the entry's canonical id.
