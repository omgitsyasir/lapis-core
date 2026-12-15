# Roadmap

The current release is `0.1.0-beta.5`. The API may still change between betas.

## Shipped

### `0.1.0-beta.1`

- `LapisEngine`: one facade with serde DTOs, stable error codes, a typed event bus and
  graceful shutdown.
- A game library in SQLite, with computed capabilities and a single-engine data lock.
- Transfers with pause, resume, cancel, verification, atomic swap and crash recovery.
- Launching with hooks, Wine/Proton, emulator templates, playtime, force stop, and pick-up of
  games still running after a restart.
- Save snapshots, history and restore; per-device and per-client config profiles.
- Extensions: signed packages, publisher trust and approval, and sidecar acquisition
  providers over JSON-RPC.
- CI on Windows and Linux, on a current toolchain and Rust 1.90.

### `0.1.0-beta.2`

- Library editing: `add_local_game`, metadata, actions, save paths, artwork in a media folder,
  DLC, versions, launch-action gating by OS, CPU, branch and DLC.
- Save rules that select by file name and expand store account ids; save labels.
- Suspend and resume of single-player games.
- Playtime for runs that ended unseen, play history and a diagnostics log.
- Engine-managed overlay packs, applied for each launch and stripped afterwards.
- Uninstalling, with a dry-run plan, a choice about saves, configs, media and caches, and a
  crash-safe journal.
- Achievements with merged per-device unlocks.
- `lapis-rpc`: local IPC for running games, and `Companion` extensions such as a HUD.
- `MetadataProvider` extensions and `refresh_metadata`.
- Installing and updating extensions from GitHub Releases; approval status as data.

### `0.1.0-beta.3`

- `lapis-extpack` and the reusable extension release workflow.
- `install_extension_file`, `set_p2p_available`, and checks on delivered launch actions.

### `0.1.0-beta.4`

- Provider search and tag discovery (`search_games`, `discover_tags`, `list_by_tag`).
- User details overrides, `set_title` and the derived `effective` view.
- Setup status, `add_catalog_game`, `relink_game`.
- Inline and global hook scripts, `test_script`, per-game emulator saves, `set_install_dir`.

### `0.1.0-beta.5`

- Logo, screenshots and trailers in artwork and metadata refreshes.
- `probe_game_folder` and PCGamingWiki save-path suggestions.
- The executable processor, with its cache and launch mount.
- Checked installed versions, `check_latest_version`, `snapshot_before_update` and per-DLC
  active overrides.

## Next: `0.1.0-beta.6`

- Extensions without trust: publishers, signatures, approvals and fingerprints are gone. An
  extension runs when it is enabled and passes integrity checks (`extension.integrity`,
  `wrongPlatform`, `tooLarge`, `badArchive`). `lapis-extpack` packs and verifies without a key.
- Extension sources and manifest v2: every extension records where it came from (`bundled`,
  `github`, `file`, `folder`). The `Discover`, `ManifestSource`, `SaveSync` and `Preset` kinds
  are removed (`extension.unsupportedKind`).

## Not built

There is no plan or date for any of these; see also
[what `lapis-core` leaves out](engine-api.md#not-in-lapis-core).

- Built-in acquisition providers, store logins and an updater.
- Running the `Remote` and `Service` extension kinds, which are loaded and listed only.
- Syncing saves, playtime or achievements between devices; a network server.
- `lapis-cored`, a background daemon.
- Editing the ROMs of an existing game.
- Including emulator save folders in save snapshots.
- Testing on macOS, and suspending games there.
