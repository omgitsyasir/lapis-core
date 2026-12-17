# Engine methods: Sync

Syncing with other devices: status, passes, ops carried by hand, save conflicts, devices and the
save nodes of every device. Entry format: [README](../README.md#doc-standard).

Guide: [engine-api.md](../../engine-api.md#sync). Specification: `protocol/v1/lapis-sync.md` §5.
Source: `crates/lapis-engine/src/sync_api.rs`, `sync_conflicts.rs`, `sync_devices.rs`, `sync_saves.rs`.

The calls that configure instances are in [remotes](remotes.md); `extension_call` arrives with
P4-core-07. Until an instance is registered there is no pass: `sync_status` says
`disabled` and `sync_now` returns an empty report, and `GameEntity.sync` is `notSynced`. The
last four entries (`split_alias`, `pending_actions`, `accept_actions`, `reject_actions`) are the
game-level calls of the same API. Source of those: `crates/lapis-engine/src/sync_actions.rs`;
`GameEntity.sync` is derived in `sync_state.rs`.

## Automatic passes

The engine starts passes by itself; there is no call for it. One task per engine, started at open
and ended at shutdown. Each trigger skips an instance that is waiting (below) and one whose
pass is already running; a trigger that arrives meanwhile makes one more pass after it.

- **At open:** a pass for every instance, once its extension's process runs.
- **On change:** the op log is looked at every 2 s. A pass for every instance starts 10 s after
  the last growth, and at most 60 s after the first one that no pass has answered. Ops a pass
  received count as growth, so that an engine with two instances passes what one delivered on to
  the other.
- **Every `sync.intervalMinutes`** (setting, default 15, read before each wait, 1 to 1440).
- **On `remoteChanged`** of a sidecar: that instance, within 2 s; notifications a second apart
  make one pass.
- **When the network returns** (`set_connectivity` leaves `serverOffline`): every instance that
  waits to retry, at once.
- **When a retry falls due.**

**Waiting.** A pass that ended with a retryable error, `remote.offline` or `extension.notRunning`
is retried after 30 s, then 60 s, 120 s and so on up to 30 min, until one succeeds. A pass that
ended any other way (an error that will repeat, `authRequired`, `locked`, `remote.quota-exceeded`)
is not retried: the instance waits for the user until `update_remote`, `set_remote_datasets`, a
`statusChanged` or `authorized` notification of its sidecar, a restart of its process or
`sync_now`. `sync_status` and `remotes` show the last outcome.

## Sync

### sync_status

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** `Result<SyncStatusDto>`
- **Errors:** -
- **Events:** -
- **Example:** `sync_status().await?` -> `{ state: "idle", deviceId, clock, pendingOps: 0, lastSyncAt, conflicts: 0, missingBlobs: 0 }`
- **Notes:** How syncing stands. `state` is `disabled` while no sync instance is registered, `syncing` while a pass runs, else `offline` or `error` when the last pass of an instance ended so, else `idle`. `pendingOps` counts ops not yet pushed to every instance that carries their dataset; `missingBlobs` the blobs this device wants and lacks (manifests of the heads of installed games, the files of the manifests it holds, config profile files, media). `remotes` lists every instance as a `RemoteDto` (see [remotes](remotes.md)). Since 0.1.0-beta.11 `initialPullDone` has a key for every dataset (all nine, `friends` since 0.1.0-beta.12) and says whether the first full pull of it has finished on this device: a full pass that pulled from an instance carrying the dataset marks it, once ever, and sends `initialSyncComplete`. A device upgraded from an older build starts with all false and marks them at its next pass; a pass that was refused at the status call or failed in its pull marks nothing.

### export_changes

- **Since:** 0.1.0-beta.9
- **Params:** `since: VersionVector`, `limit: Option<u32>`
- **Result:** `Result<ChangeBatch>`
- **Errors:** `store.*`
- **Events:** -
- **Example:** `export_changes(VersionVector::new(), Some(500)).await?`
- **Notes:** The ops written after the newest op of each device in `since` (`{}`: everything), at most `limit` (default and most 2000) and 4 MiB, in the order each device wrote them, so that `next` can be passed back as `since`; `more` says ops were left out. Ops pulled through any instance are exported too. Ops of unknown kinds or newer schemas travel as stored. Blobs do not travel: with no instance the receiver has `missing_blobs > 0`.

### apply_changes

- **Since:** 0.1.0-beta.9
- **Params:** `batch: ChangeBatch`
- **Result:** `Result<ApplyReport>`
- **Errors:** `sync.invalidBatch`, `store.*`
- **Events:** `gameChanged`, `gameStateChanged`, `conflictDetected`, `conflictResolved`, `devicesChanged`
- **Example:** `apply_changes(batch).await?` -> `{ applied: 12, duplicates: 3, deferred: 1, conflicts: [], missingBlobs: 2 }`
- **Notes:** Stores and applies a batch another engine exported. A batch with another schema, over 2000 ops or 4 MiB, or with any malformed op is refused whole (`sync.invalidBatch`) and nothing is stored. `deferred` counts ops kept but not applied (newer schema, unknown kind, waiting for ancestry) and ops that can never apply here. What a merge refuses is logged (`sync.invalidOp`, `sync.deleteKept`, `sync.unsafeValueDropped`, `sync.clockSkew`, `sync.actionsPending`). A save history another device moved on is followed when it is safe (installed, not running, blobs local or fetchable).

### list_conflicts

- **Since:** 0.1.0-beta.9
- **Params:** `game_id: Option<Uuid>`
- **Result:** `Result<Vec<SyncConflictDto>>`
- **Errors:** `store.*`
- **Events:** -
- **Example:** `list_conflicts(None).await?` -> `[{ id: "sc_0f3a...", dataset: "saves", gameId, detectedAt, sides: [..] }]`
- **Notes:** The open save conflicts of a game, or of every game, by detection time. One side for each head: `local` is this device's head, listed first, with the device names from `devices`; `playtimeSeconds` is that device's playtime for the game when it saved.

### resolve_conflict

- **Since:** 0.1.0-beta.9
- **Params:** `id: &str`, `choice: ConflictChoice`
- **Result:** `Result<ResolveResult>`
- **Errors:** `sync.conflictNotFound`, `sync.blobMissing`, `game.running`, `game.notInstalled`
- **Events:** `conflictResolved`, `gameChanged`
- **Example:** `resolve_conflict("sc_0f3a...", ConflictChoice::KeepRemote).await?` -> `{ saveId }`
- **Notes:** Writes one merge node whose parents are every head; the other devices see the conflict go with their next pass. Refused while the game runs. The head kept as local is this device's own head, else the newest head. `keepLocal` records this device's files as the merge; `keepRemote` fetches the newest other head's blobs (`sync.blobMissing`, nothing written), restores its files and records it (only recorded when the game is not installed here); `keepBoth` is `keepLocal` plus a `saveLabel` of `<device name>, <savedAt>` on every other head. Needs the game installed here except for `keepRemote`.

### sync_now

- **Since:** 0.1.0-beta.9
- **Params:** `remote_id: Option<&str>`
- **Result:** `Result<SyncPassReport>`
- **Errors:** `sync.remoteNotFound`, `sync.remoteFailed`
- **Events:** `syncStateChanged`, `saveFetchProgress`, `gameChanged`, `conflictDetected`, `conflictResolved`, `devicesChanged`
- **Example:** `sync_now(None).await?` -> `{ remotes: [{ remoteId, state: "synced", pulled: 4, pushed: 2, applied: 4, conflicts: [], missingBlobs: 0 }] }`
- **Notes:** Runs a pass for the named instance, or for every one in parallel, and returns when each has ended (one pass at a time for each instance). A pass is, in order: `status`, pull and apply every page since the stored cursor, fetch the missing blobs, push what is pending (blobs first, save nodes before heads), advancing the position after each batch. Failures are in each `RemotePassReport.error` and `Ok` is returned, except when one instance is named and its pass failed: `sync.remoteFailed`, `data.code` the remote's code. With no instance registered the report is empty. Passes also run after a game exits (see [launch](launch.md)) and by themselves (see [Automatic passes](#automatic-passes)). Asking for a pass ends a wait: an instance that failed and was left alone (see below) is tried at once, and its schedule starts over with the outcome.

### devices

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** `Result<Vec<DeviceDto>>`
- **Errors:** -
- **Events:** -
- **Example:** `devices().await?` -> `[{ deviceId, name: "Desk PC", os: "windows", isThisDevice: true, .. }]`
- **Notes:** The devices with a live `device` record, this one first (also before its first record is written). A forgotten device is left out until it writes its record again. `lastSeenAt` is the wall time of its newest op held here; `lastSyncAt` what it last wrote in its record (at most hourly); `via` the instances its ops came through.

### set_device_name

- **Since:** 0.1.0-beta.9
- **Params:** `name: &str`
- **Result:** `Result<()>`
- **Errors:** `sync.invalidDeviceName`
- **Events:** `devicesChanged`
- **Example:** `set_device_name("Desk PC").await?`
- **Notes:** Names this device in the record every device shares. Trimmed; 1 to 128 bytes, no control characters. Nothing is written, and no event sent, when the name is unchanged.

### forget_device

- **Since:** 0.1.0-beta.9
- **Params:** `device_id: &str`
- **Result:** `Result<()>`
- **Errors:** `sync.thisDevice`
- **Events:** `devicesChanged`
- **Example:** `forget_device("9e2a...").await?`
- **Notes:** Hides another device's record; its data stays, and it shows again when it writes its record (its next pass does). Unknown or already forgotten ids are a no-op.

### save_nodes

- **Since:** 0.1.0-beta.9
- **Params:** `game_id: Uuid`
- **Result:** `Result<Vec<SaveNodeDto>>`
- **Errors:** `store.*`
- **Events:** -
- **Example:** `save_nodes(id).await?` -> `[{ saveId, parents, deviceId, deviceName, isHead: true, headOf: [..], blobsLocal: false, .. }]`
- **Notes:** Every node of the game's save history from every device, newest first. `blobsLocal` is true when the manifest and every file are here. `conflict` marks a node that is a parent of a merge node with another manifest, or a local state set aside by a restore.

### fetch_save

- **Since:** 0.1.0-beta.9
- **Params:** `game_id: Uuid`, `save_id: &str`
- **Result:** `Result<()>`
- **Errors:** `saves.snapshotMissing`, `sync.blobMissing`
- **Events:** `saveFetchProgress`
- **Example:** `fetch_save(id, &save_id).await?`
- **Notes:** Makes the manifest and every file of a save node local, asking each registered instance in turn. `saveFetchProgress` is sent at most four times a second and once at the end. If no instance delivers a blob: `sync.blobMissing` with `data.retryable` true when one answered `remote.blob-unavailable`. [`restore_saves`](saves.md#restore_saves) does this itself for a node that is not local.

### split_alias

- **Since:** 0.1.0-beta.9
- **Params:** `alias_id: Uuid`
- **Result:** `Result<GameEntity>`
- **Errors:** `sync.notAnAlias`
- **Events:** `gameChanged` (for the alias and for the record it followed)
- **Example:** `split_alias(alias_id).await?` -> the record that was merged away, now shown apart
- **Notes:** Two records of one game made on different devices are merged on every device (the larger id follows the smaller; see [library](library.md#game)). This undoes it everywhere: an `alias` op with `into: null` and `apartFrom` the survivor is written, so the pair is never merged again. Returns the record `alias_id` names, read with its derived fields. `sync.notAnAlias` when it is not merged into another (also for an unknown id). Nothing is copied or deleted: both records keep their own data, and playtime, sessions and achievements are shown on the record that wrote them again.

### pending_actions

- **Since:** 0.1.0-beta.9
- **Params:** `game_id: Uuid`
- **Result:** `Result<Vec<PendingActionDto>>`
- **Errors:** `store.*`
- **Events:** -
- **Example:** `pending_actions(id).await?` -> `[{ actionId: "tool", action: {..}, fromDeviceId, fromDeviceName: "Desk PC", reason: "new" }]`
- **Notes:** The launch actions that wait for this device's decision (protocol §8). An action another device wrote is code, so it cannot be launched here (`launch.actionPending`) until accepted. `reason` is `new` for an action this device never had and `changed` when another device edited one this device had decided on (decisions are by fingerprint of the whole action). `fromDeviceId` is the device that wrote the record's actions last; `fromDeviceName` is joined from `devices` when known. Actions this device created or edited itself, and every action of a game that existed before sync, are accepted. The same actions show as `GameEntity.actions[].pending`, and a merge that brings new ones logs `sync.actionsPending`.

### accept_actions

- **Since:** 0.1.0-beta.9
- **Params:** `game_id: Uuid`, `ids: Vec<String>`
- **Result:** `Result<()>`
- **Errors:** `sync.actionNotPending`
- **Events:** `gameChanged`
- **Example:** `accept_actions(id, vec!["tool".into()]).await?`
- **Notes:** Lets this device launch the actions with these ids. Every id must name a pending action, else nothing is written (`sync.actionNotPending`). The decision is kept in a table of this device only (`action_marks`) and never synced: other devices decide for themselves. If another device edits an accepted action later, it is pending again.

### reject_actions

- **Since:** 0.1.0-beta.9
- **Params:** `game_id: Uuid`, `ids: Vec<String>`
- **Result:** `Result<()>`
- **Errors:** `sync.actionNotPending`
- **Events:** `gameChanged`
- **Example:** `reject_actions(id, vec!["tool".into()]).await?`
- **Notes:** Hides the actions with these ids on this device. They stay in the shared record, also when a local edit of the game rewrites it, and reach other devices unchanged. A rejected action is pending again only if another device changes it.

## Host settings

Settings of a host application (a launcher, a server), kept by the engine under the host's name and synced as ops of kind `hostSettings` (`protocol/v1/lapis-sync.md` §3.8), last writer wins per key. Which keys sync, and the toggle that turns syncing of them on, stay with the host: core never reads them. A host name is 1 to 64 bytes of `a-z`, `0-9`, `.` and `-`, starting with a letter. A key is 1 to 128 bytes without control characters; at most 256 keys, and each value at most 16 KiB serialized. Source: `crates/lapis-engine/src/host_settings.rs`.

### host_settings

- **Since:** 0.1.0-beta.10
- **Params:** `host: &str`
- **Result:** `Result<serde_json::Map<String, Value>>`: `{}` initially
- **Errors:** `settings.invalid` (`data.paths` `["/host"]`)
- **Events:** -
- **Example:** `let settings = engine.host_settings("desktop").await?;`
- **Notes:** A `null` is a value, not a missing key. Keys merged from another device are returned as they are.

### set_host_settings

- **Since:** 0.1.0-beta.10
- **Params:** `host: &str`, `changes: BTreeMap<String, Option<serde_json::Value>>`
- **Result:** `Result<serde_json::Map<String, Value>>`: the whole map after the call
- **Errors:** `settings.invalid` (the host, or an empty, over-long or control-character key; `data.paths` names them); `settings.tooLarge` (more than 256 keys: `["/"]`; a value over 16 KiB: `["/<key>"]`)
- **Events:** `hostSettingsChanged { host }` once, only when at least one op was written
- **Example:** `engine.set_host_settings("desktop", BTreeMap::from([("theme".into(), Some(json!("dark")))])).await?;`
- **Notes:** `None` removes a key (a tombstone op), `Some(value)` sets it, `Some(Value::Null)` stores `null`. Only keys whose value changes write an op. The limits apply to the map as it would be after the call; nothing is written when one is exceeded.
