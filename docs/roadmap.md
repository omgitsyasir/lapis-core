# Roadmap

The current release is `0.1.0-beta.11`. The API may still change between betas.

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

### `0.1.0-beta.6`

- Extensions without trust: publishers, signatures, approvals and fingerprints are gone. An
  extension runs when it is enabled and passes integrity checks (`extension.integrity`,
  `wrongPlatform`, `tooLarge`, `badArchive`). `lapis-extpack` packs and verifies without a key.
- Extension sources and manifest v2: every extension records where it came from (`bundled`,
  `github`, `file`, `folder`); bundled extensions install and update from the host's folder.
  The `Discover`, `ManifestSource`, `SaveSync` and `Preset` kinds are removed
  (`extension.unsupportedKind`).

### `0.1.0-beta.7`

- `store_identity()`, truthful capability flags and per-extension config validated against the
  manifest's `configSchema`, with secrets in the OS keychain.
- `lapis-ipc-types`: the IPC wire types as a crate, with conformance fixtures in
  `protocol/v1/fixtures/`; `userIdentity.appId` and `statsUpdated`.
- A typed settings registry and `host.language`.

### `0.1.0-beta.8`

- Achievement sources: emulator achievement files read at launch end and during play.
- Config paths, and snapshot categories for saves, config and emulator save folders.
- Probe v2 with Ludusavi and PCGamingWiki suggestions, and `suggestions(id)`.
- The overlay `prepare` hook and architecture-aware replace rules.

### `0.1.0-beta.9`

- Sync between devices (`protocol/v1/lapis-sync.md`): shared game records and per-device
  installs, an op log with a hybrid logical clock, merge rules per dataset, content-addressed
  blobs, save histories with conflicts, devices, aliases and pending launch actions.
- `Remote` extensions run as supervised long-lived sidecars that carry the sync: instances,
  a scheduler with retry backoff, and host params for any long-lived sidecar.
- `Service` extensions run as supervised sidecars that hosts call with `extension_call`;
  `extension_processes()` lists every process's state.
- IPC 1.2: `syncStateChanged` and `conflictDetected` for a running game.

### `0.1.0-beta.10`

- Per-game extension settings (`gameSettingsSchema`), extension config synced as a diff, and
  synced host settings.
- `Service` context: the `library` permission, run events (`runStarted`, `runEnded`,
  `richPresence`, ... with coalescing and catch-up), `getGame` and `getPresenceText` requests, and
  `presenceText` providers with a cache. The host's `language` is a reserved host param.
- Run attributes (`private`) and IPC 1.3: `setRunAttribute`, `runAttributesChanged`,
  `hello.protocolMinor`, and the sync state told on arrival.
- Storage usage per category and three clean-up actions.
- docs-check fails on any `.rs` file that no `mod` reaches.

### `0.1.0-beta.11`

- User identity: a user key with device certificates, joining a second device, revocation, a
  recovery kit and key rotation. The engine creates no identity until the host chooses one.
- Signed public documents (profile, presence, stats, avatars) with size limits, a local cache
  and relaying. The friend layer that exchanges them is not in this release.
- Private datasets go only to end-to-end encrypted remotes, or ones the user opts in.
- Config schemas accept a scalar type paired with `"null"`.

## Next: `0.1.0-beta.12`

- Friends: friend records, invites, requests and blocks, synced to your own devices.
- One store id per user, with collision detection and migration.

## Not built

There is no plan or date for any of these; see also
[what `lapis-core` leaves out](engine-api.md#not-in-lapis-core).

- Built-in acquisition providers, store logins and an updater.
- A network server.
- `lapis-cored`, a background daemon.
- Editing the ROMs of an existing game.
- Testing on macOS, and suspending games there.
