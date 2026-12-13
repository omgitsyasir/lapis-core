# `0.1.0-beta.2` roadmap

Planner's program plan. One row below is one Full Track plan (Planner, Worker, Auditor, ship).
`plan.json` holds the current one; the next Planner copies its section into `plan.json` and
re-checks it against the code as it landed. Planned against `v0.1.0-beta.1` (5e056f8).

| Plan | Scope (request item) | Needs |
| :--- | :--- | :--- |
| **6a** library editing and media (shipped, ebb1aae) | 4, 5 | - |
| **6b** domain enrichment and launch gating (shipped, b614afc) | 5 | 6a |
| **6c** save rules and save metadata (shipped) | 5 | - |
| **6d** suspend and resume (shipped) | 1 | - |
| **6e** playtime, recovery, diagnostics (shipped) | 1, 6 | 6d |
| **6f** overlays on launch (shipped) | 2 | 6a |
| **6g** uninstall (shipped) | 2 | 6c, 6f |
| **6h** achievements (shipped) | 3 | 6a |
| **6i** `lapis-rpc` local IPC (shipped) | 3 | 6c, 6d, 6h |
| **6j** metadata provider extensions (shipped) | 4 | 6a, 6b, 6h |
| **6k** approval status and GitHub installs (shipped) | 4 | - |

All of 6a-6k shipped in `v0.1.0-beta.2` (f2c77a6). Status after beta.2: `v0.1.0-beta.3` adds
`lapis-extpack`, the reusable extension release workflow, the `.lapis-vanilla` cleanup fix,
`set_p2p_available`, `install_extension_file` and acquire action checks (see
`F:\Projects\v0.1.0-ship-roadmap.md`).

Then a Fast Track docs pass (README, `docs/`, `protocol/v1`, roadmap caveats) and
`just release beta 0.1.0-beta.2`.

Every plan: `check_cmd` is `just check-crate <crate>` for each listed crate, then
`just verify`. No `unwrap`/`expect` in library code, files under ~300 lines, MSRV 1.90 (only CI
checks it unless the 1.90 toolchain is installed). Migrations are appended, numbered in the
order plans ship, never edited.

## What the request assumed that is not so

- `lapis-rpc` does not exist (only `CLAUDE.md` names it). 6i creates it.
- The workspace has `unsafe_code = "forbid"`, which a crate cannot override. 6d needs a new
  crate with its own lint table.
- Overlays are applied only by `ExtensionManager::apply_overlay`, which replaces files by name.
  `lapis-fs` can already add files; the pack format cannot ask for it (6f).
- Sessions are already stored one row each. Daily data needs intervals, not a buckets table (6e).

## Breaking changes across beta.2

The launcher pins the `v0.1.0-beta.1` tag, so nothing reaches it until it moves the tag.

1. `records.db` migrations are one way: `beta.1` then fails with `store.unsupportedSchema`.
2. `GameState::Suspended` (6d): exhaustive matches, and the launcher's TypeScript `GameState`.
3. New `EngineEvent` variants: `gameChanged`, `gameSuspended`, `gameResumed`,
   `achievementUnlocked`, `diagnostic`. The launcher already has a catch-all arm.
4. New fields on public structs (`GameEntity`, `LaunchAction`, `SavePathRule`, `ArtworkImage`,
   `GameMetadata`, `SaveLineageEntry`, `InstalledExtension`, `DeliveredContent`) break struct
   literals without `..Default::default()`. `ArtworkSet` loses `Eq` (6a).
5. New `ExtensionKind::MetadataProvider` (6j) and `SkipReason` variants (6c).
6. `ProcessRunner` gains `suspend_tree`/`resume_tree` with default "unsupported" bodies, so
   custom runners still compile.
7. Behaviour: abandoned sessions start counting time (6e); a transfer onto an imported folder
   is refused (6a).

## Decisions (all accepted by the user on 2026-12-12)

| # | Question | Decision |
| :-- | :--- | :--- |
| D1 | Playtime for a game that exits while the engine is closed: the exit time cannot be read afterwards | Estimate from a 60 s heartbeat and the newest save write, marked `estimated`. Exact time needs a watcher process (`lapis-cored`, later) |
| D2 | Windows games under Wine/Proton cannot open a Unix socket | beta.2 IPC serves native clients only; a bridge or loopback TCP comes later |
| D3 | Which games may be suspended | Refuse kernel anti-cheat and multiplayer-only; allow single-player, hybrid and unknown |
| D4 | Engine stops or crashes with a game suspended | Resume it on shutdown, and on the next open after a crash |
| D5 | Uninstalling or transferring over an imported folder | Never delete or replace it unless `uninstall` is told `allow_adopted` |
| D6 | "Shader caches": the engine has no idea where they are | Per-game `cache_paths` rules plus folders the host passes in |
| D7 | Account ids: Steam uses both a long and a short id | Two generic tokens, `{StoreUserId}` and `{StoreAccountId}`, both supplied by the host |
| D8 | GitHub installs need HTTP, TLS and zip crates | Accept them behind a `ReleaseSource` trait, pinned to MSRV-compatible versions |

## 6b: domain enrichment and launch gating

Crates: domain, launch, engine, extensions (`wire.rs`), store (`transfer_commit.rs`).

1. `GameVersion { build_id, branch, label, updated_at }`; `GameEntity.version`,
   `available_version`; `DeliveredContent.version` (a commit overwrites `version`).
2. `GameMetadata`: `ratings: Vec<Rating { source, score: u32?, percent: u8?, count: u64?, label }>`,
   `controller_support`, `compatibility: Vec<{ target, level }>`, `languages`,
   `age_rating { board, rating }`. Integers, so `Eq` stays. Extend `fill_from`.
3. `GameEntity.dlc: Vec<DlcEntry { canonical_id?, name, description?, owned, installed,
   size_bytes?, released_on?, header: ArtworkImage? }>`; `set_dlc` imports headers as 6a does.
4. `LaunchAction`: `id` (engine assigns one when empty, unique per game), `requires_dlc`,
   `branch`, `arch`, `kind` (`game` default, `tool`, `config`, `server`, `editor`, `other`).
5. `LaunchRequestDto.action` matches `id`, then `name`. Automatic choice skips non-`game`
   kinds, other branches, wrong arch and unowned DLC; arch comes from `HostEnv`.
   An explicit choice with unowned DLC fails with `launch.dlcRequired`.

Acceptance: old documents and `acquire` responses still parse; each gating rule has a test;
two actions with one name are both reachable by id.

Re-checked against 6a (`plan.json` has the detail). Added: `lapis-saves` (`HostEnv` had no
arch), store `games.rs` and `editing.rs` (action ids must be assigned on every read and
write), `set_version` / `set_available_version`. DLC headers live in `media/<id>/dlc/`,
because `set_artwork` deletes every other file in `media/<id>/`. 6h icons need their own
subfolder for the same reason.

## 6c: save rules and save metadata

Crates: domain, saves, store, launch, engine.

1. `SavePathRule.include: Vec<String>`, `recursive: bool`, `store: Option<String>` (platform,
   default the canonical id's namespace). Empty `include` keeps today's whole-tree behaviour.
2. Patterns (`*`, `?`) match file names, no `/`, with a linear (non-backtracking) matcher.
3. **Rules sharing a path merge their filters** into one location (Outer Wilds has four). The
   rule key stays the path, so existing snapshots still restore.
4. **Restore deletes only files the location's filters match.** Never in a broad folder.
5. `%LOCALLOW%` in `known_folder` and in the broad-folder list.
6. `{StoreUserId}`, `{StoreAccountId}` anywhere in a path, from
   `set_store_identity(StoreIdentity { platform, user_id, account_id?, display_name? })` kept in
   settings. Each value must be one safe path segment. Unknown: `SkipReason::UnknownStoreUser`.
   The rule key keeps the token. The launch `RunRecord` stores the identity used, so post-exit
   reads the same folder.
7. Migration: `save_lineage.label`, `size_bytes`, `conflict` (backfill from note
   `conflict copy`); `set_save_label`.

Acceptance: restore leaves non-matching neighbours; `save****.sav` cannot hang; a separator or
`..` in an identity is rejected; a `beta.1` snapshot restores after the upgrade.

From the 6b audit:
- `snapshot_saves` and `restore_saves` pick a launch action as a launch does, so the gating
  now blocks them (`launch.nothingToRun`, `launch.dlcRequired`). Save operations must not be
  gated: fall back to any action that fits the OS.
- An `acquire` response with an unknown action `kind` or `arch`, or a malformed
  `requiresDlc` or `content.version`, now fails as a whole (add `lapis-extensions`). Read an
  unknown `kind` as `other`, and drop a bad optional member instead of failing.
- Add a test loading an old transfer-job document; say in `docs/engine-api.md` that a DLC
  header's `kind` must still be present.

Re-checked against 6b (`plan.json` has the detail). Added: `lapis-extensions`. Restore also
deletes nothing in a location the snapshot has no file for, or a `beta.1` snapshot would empty
a folder whose rule only resolves now. The restore marker keeps token folders. Save operations
no longer need an executable either. New `SkipReason`s: `UnknownStoreUser`, `BadPattern`,
`SharedPath`.

## 6d: suspend and resume

Crates: new `lapis-proc`, domain, store, launch, engine.

1. `lapis-proc`: own lint table (`unsafe_code = "deny"`, else as the workspace), one Windows
   module with `#[allow(unsafe_code)]` and a `SAFETY` note per block. Windows: `OpenProcess`
   (suspend/resume + limited query), check the start mark with `GetProcessTimes` **on that
   handle**, then `NtSuspendProcess`/`NtResumeProcess` (`ntdll`, undocumented but long stable).
   Linux: `rustix` pidfd and `SIGSTOP`/`SIGCONT`, no unsafe. macOS: unsupported.
2. Suspend parents first and rescan until no new descendant (bounded). Suspend each process
   exactly once (Windows counts). Any failure resumes what was already suspended.
3. `GameState::Suspended`: `Running <-> Suspended`, to `Installed` or `Broken`. Audit every
   `GameState::Running` use: `running.rs` claim and release, `recovery.rs`, `forward.rs`
   `settled`, `has_files`, capabilities, `domain_code`.
4. Journal the suspended `(pid, mark)` set **before** suspending. `resume`, shutdown and
   recovery use it (D4). `stop` kills a suspended tree directly. Root exiting while suspended
   resumes the rest and cleans up as usual.
5. `suspend_game(id)`, `resume_game(id)`, both idempotent; events `GameSuspended`,
   `GameResumed`; codes `game.suspendUnsupported`, `game.suspendFailed`. External triggers call
   `resume_game` from the host (its hotkey) or 6i; the engine grabs no keys.
6. Migration: `play_intervals(session_id, started_at, ended_at)`; playtime and
   `ExitSummary.played_seconds` sum intervals, so suspended time never counts. Backfill one
   interval per counted session.

Acceptance: real child and grandchild stop making progress and resume, on both CI systems; a
wrong mark suspends nothing; shutdown and crash recovery leave nothing frozen; suspended time
is not counted; the Windows mark conversion equals `sysinfo`'s for the same process.

Re-checked against 6c (`plan.json` has the detail). Added: `proc_stat.rs` moves to `lapis-proc`
so there is one Linux mark; kernel anti-cheat is also looked for in the install folder; the V6
backfill includes open sessions; `abandon_session` deletes intervals (6e's estimate must add
them back); a child whose parent already exited is not found.

## 6e: playtime, recovery, diagnostics

Crates: store, launch, engine.

1. Heartbeat `play_sessions.last_seen` every 60 s and at shutdown. A dead session found on open
   ends at `max(last_seen, newest matching save write after it)`, capped by now and by boot time
   when the machine restarted; `estimated = true` (D1). No heartbeat: abandoned as today.
2. Sessions without a start mark: treat as dead if the PID's process started more than 60 s
   after the session, or the machine booted after it. Otherwise unchanged. **`stop` still never
   kills an unverified PID.** Add `forget_run(id)`: close the session, release the game, kill
   nothing.
3. `play_sessions(from, to, game?)` returns intervals; `playtime_days(from, to,
   utc_offset_minutes)` splits them at local midnight. No timezone is stored.
4. `diagnostics` table capped at 2000 rows: run id, time, level, source, code, message, game.
   Feed it recovery results, extension errors, launch notices and errors, failed transfers,
   lost events. No environment values or account ids. `diagnostics(filter)` and
   `EngineEvent::Diagnostic`.
5. From the 6a audit (add `lapis-transfers`): cancelling a queued update of a game `Staged`
   with "needs a launch action" keeps that detail (`worker.rs` `revert` passes `None`, after
   which `set_actions` cannot move the game to `Installed`).
6. Also from the 6a audit: resolve links in the transfer destination check, as adoption does
   (a linked path can install into a new subfolder of an imported folder); refuse
   `.lapis-staging` folders in `add_local_game`; compare folders without holding the database
   write lock (an unreachable network path stalls other writes).
7. Left by 6c (`lapis-transfers`): `carry_over.rs` treats a save path holding `{StoreUserId}`
   or `{StoreAccountId}` literally, so a shipped file the player changed there is set aside in
   `.lapis-vanilla/replaced` on update instead of kept in place.
8. From the 6c audit (add `lapis-saves`): after restoring a snapshot that holds files the
   rules no longer select, the next launch reports `ChangedOutside` (or a second restore
   `diverged`) though nothing moved. Compare only the head's selected files. Docs pass:
   `engine-api.md` calls a missing `sizeBytes` absent, but it serializes as `null`.

Acceptance: each estimate bound has a test; a reused PID no longer pins `Running` and is never
killed; an interval across midnight splits correctly; the log keeps the previous run and stays
capped.

Re-checked against 6d (`plan.json` has the detail). Added: `lapis-domain` (new types),
`lapis-saves`, `lapis-transfers`. Every new session starts with a heartbeat; only a verified
process is beaten. A save written after a reboot is ignored rather than clamped to boot time.
`forget_run` refuses a run this launcher supervises and is served by the orphan watcher. The
estimate keeps closed intervals and drops the one recovery's thaw opens.

## 6f: overlays on launch

Crates: domain, fs (only if a gap shows), extensions, launch, engine, protocol.

1. Manifest `overlay.add: [{ path, source, beside? }]` (`beside`: next to every match of a
   target). New canonical lines only when present, so old signatures stand; update the schema
   and signing doc.
2. `set_game_overlays(id, Vec<OverlayBinding { extension_id, confirmed, extra_files }>)`;
   `extra_files` are host-made text files (generated emulator settings), same path checks.
3. Pre-launch applies after the protection guard and before hooks; a failure strips and aborts
   the launch. Post-exit, failed launch and recovery of a dead game strip. A live orphan keeps
   its overlay. The pre-launch snapshot sees the vanilla folder.
4. Recovery can only run at the next `open`: document that.

Acceptance: after exit, failed spawn and simulated crash the install's tree hash equals the
original; replaced files are restored; `Denuvo` or kernel anti-cheat refuses to apply.

Re-checked against 6e (`plan.json` has the detail). Added: `lapis-store` (`set_overlay`), and in
`lapis-fs` only a public overlay path check. `hash_tree` looks through overlays, so a test must
also check bytes and manifests. Cleanup is driven by a `launch.overlay.<game>` setting written
before the first apply, and runs before the config profile is restored. A protected game with
bindings does not launch until they are cleared.

## 6g: uninstall

Crates: store, saves, launch, engine.

1. `UninstallOptions { files, saves, config_profiles, caches, snapshots, media, remove_record,
   allow_adopted, extra_cache_dirs }`; `uninstall_plan` (lists what would be deleted) and
   `uninstall_game`.
2. A journal row claims the game inside the same transaction rules that `claim_running` and
   enqueue check (`game.busy`), and lets the next open finish.
3. Refuse running, suspended, active or half-applied transfers. Install folder: not a root,
   home, data folder, a link, or overlapping another game. Links are never followed.
4. Saves: snapshot first, then delete only filter-matched files outside broad folders.
   `set_cache_paths` for D6, never broad.
5. Keep the record and playtime by default: state `Available` or `Catalog`.

Acceptance: a plan equals what gets deleted; each refusal deletes nothing; an imported folder
survives without `allow_adopted`; an interrupted uninstall finishes on reopen.

From the 6f audit:
- An overlay that can never be stripped (backup lost) blocks launch, save operations, repair
  and update, and unbinding does not help. Give a way out: uninstall must still work, and
  remove the `launch.overlay.<game>` and `overlay.bindings.<game>` settings.
- `lapis-launch` `overlays.rs` drops the marker when a game moved while overlaid; strip the
  current install folder instead.
- `engine-api.md` omits `extension.notFound` and `extension.sourceChanged` as launch failures;
  the `NotAnOverlay` message still says "files to replace".

## 6h: achievements

Crates: domain, store, engine.

1. `AchievementDefinition { api_name, name, description?, hidden, global_percent?, icon?,
   icon_locked? }`; derived rarity: `>= 40` common, `>= 15` uncommon, `> 5` rare, `<= 5` ultra
   rare, none without a percentage.
2. Tables `achievements` and `achievement_unlocks(game, api_name, device, unlocked_at, current,
   max)`, no key from unlocks to definitions. Merge: earliest unlock, highest progress.
3. `set_achievements` (icons imported under media), `achievements(game_id)`,
   `unlock_achievement`; `AchievementUnlocked` only for the first unlock.

Acceptance: missing description and locked icon parse; 137 definitions round-trip; merging is
order-independent; an unlock before its definition is kept.

Re-checked against 6g (`plan.json` has the detail). Added: `lapis-launch` (one line) and store
`uninstall.rs`, because uninstall with `media` deletes the icons and must forget their paths.
Both tables cascade with the game record. A report with `current < max` and no time is progress
only. Icons live in `media/<id>/achievements/`.

## 6i: `lapis-rpc` local IPC

Crates: new `lapis-rpc`, launch, engine, protocol; one line in `CLAUDE.md`.

1. JSON-RPC 2.0, one object per line. Windows named pipe (`first_pipe_instance`, remote clients
   rejected, default ACL); Unix socket `0600` in a `0700` folder under `XDG_RUNTIME_DIR`, with a
   short fallback path (108-byte limit).
2. A launch passes `LAPIS_IPC_ENDPOINT` and a random `LAPIS_IPC_TOKEN`; `hello` with the token
   binds a connection to that run, so a client can only speak for its own game. Keep the token
   in `RunRecord` for reconnects.
3. Messages tagged `platform`: `userIdentity`, `achievementUnlocked`, `richPresence`,
   `saveFlush` (debounced mid-run snapshot; retry on `SaveChanged`), `suspendRequest`.
4. Server to client: unlocks and suspend notices, through a bounded queue that drops for a slow
   or frozen client. 64 KiB lines, connection limit, no panic on any input.
5. No network listener; `lapis-cored` is not in beta.2. Native clients only (D2).

Acceptance: round trip on both CI systems; a wrong token gets nothing; a client that never
reads cannot block the engine; fuzzed lines do not panic.

## 6j: metadata provider extensions

Crates: domain, extensions, engine, protocol.

1. `ExtensionKind::MetadataProvider`, capability `metadata:<platform>`; schema, canonical kind
   name, executable rule.
2. Sidecar method `describe { protocolVersion, capability, canonicalId, title, language,
   stagingDir, dataDir }` returns metadata, artwork (files inside `stagingDir` or remote URLs),
   actions, save paths, version, DLC, achievements. Generalise `session.rs` past `Delivery`;
   raise this response's line limit to 8 MiB.
3. Third-party data is untrusted: relative executables and artwork paths only, no `env`, no
   scripts.
4. `refresh_metadata(id, { replace })`, cancellable, writes through the 6a, 6b and 6h calls,
   emits `GameChanged`. By default it fills gaps and keeps the player's actions and save rules.

Acceptance: a fake sidecar enriches a game end to end; escaping paths are rejected with nothing
written; `acquire` is unchanged.

## 6k: approval status and GitHub installs

Crates: domain, store, extensions, engine.

1. `InstalledExtension.approval` (`notRequired`, `approved`, `needed`, `changed`, `refused`) and
   `problem`; split `Verification::NeedsApproval` so no client parses text.
2. `ReleaseSource` trait; GitHub over HTTPS, redirects to GitHub hosts only, a generic user
   agent, size limits. Asset `lapis-extension-<platform>.zip`.
3. Unpack into `<root>/.incoming/<id>` with safe paths and no links; validate manifest, file
   hashes and signature; rename into `id/version`. Installing never trusts, approves or enables.
4. `install_extension(repo, tag?)`, `check_extension_updates`, `update_extension`;
   `source_key = github:<owner>/<repo>`. Local sideloading is unchanged.

Acceptance: a tampered, zip-slip or oversized archive installs nothing; an update comes up
disabled and unapproved; tests run without network.

Re-checked against 6j (`plan.json` has the detail). Added: private repos through a
pass-through token that is sent only to `api.github.com` and never stored; monorepos through
`tag_prefix` and `asset_pattern`, kept per extension in `extension_origins`. Also
`lapis-saves`, only to move its name matcher into `lapis-domain`.
