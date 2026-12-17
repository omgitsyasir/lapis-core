# Events

What `LapisEngine::subscribe` delivers (`EngineEvent` in `crates/lapis-engine/src/events.rs`). JSON is
tagged by `type` and every name is camelCase, e.g. `{"type":"gameExited","gameId":"...","summary":{...}}`.
Entry format: [README](README.md#doc-standard); events use Since · Payload · Emitted when · Emitted by · Example · Notes.
`just docs-check` compares the `###` headings here with the `type` names.

## Events

### transferChanged

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `job` (`TransferJob`)
- **Emitted when:** A transfer job was created or changed state or progress.
- **Emitted by:** `enqueue`, `pause`, `resume`, `cancel`, the transfer worker
- **Example:** TODO
- **Notes:** -

### transferRemoved

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `id` (Uuid)
- **Emitted when:** A job was removed.
- **Emitted by:** `discard`, pruning of completed jobs
- **Example:** TODO
- **Notes:** -

### gameStarted

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`, `sessionId` (nullable), `pid` (nullable)
- **Emitted when:** A game process started.
- **Emitted by:** `launch`
- **Example:** TODO
- **Notes:** -

### gameExited

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`, `summary` (`ExitSummary`: exit code, seconds, save id, notices, errors)
- **Emitted when:** The game ended and the clean-up after it is done.
- **Emitted by:** `launch`, `stop`
- **Example:** `{"type":"gameExited","gameId":"6f1c2f0e-...","summary":{...}}`
- **Notes:** -

### gameSuspended

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`
- **Emitted when:** The game's processes are frozen.
- **Emitted by:** `suspend_game`, IPC `suspendRequest`
- **Example:** TODO
- **Notes:** -

### gameResumed

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`
- **Emitted when:** A suspended game runs again.
- **Emitted by:** `resume_game`
- **Example:** TODO
- **Notes:** -

### runAttributesChanged

- **Since:** 0.1.0-beta.10
- **Payload:** `gameId`, `runId` (the run's id, kept across an engine restart while the game runs), `attributes` (the whole map)
- **Emitted when:** The attributes of a run really changed. Never for a change that alters nothing; in the order the changes were made.
- **Emitted by:** `set_run_attributes`, the IPC method `setRunAttribute`
- **Example:** TODO
- **Notes:** The same change is told to the run's IPC connections as the notification `runAttributesChanged`. Attribute values are never logged.

### gameStateChanged

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`, `state` (`GameState`, `null` once the record is gone)
- **Emitted when:** A game's state changed.
- **Emitted by:** TODO
- **Example:** TODO
- **Notes:** -

### saveConflict

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`, `reason` (`ConflictReason`), `saveId` (nullable)
- **Emitted when:** Saves changed in a way that needed a kept copy.
- **Emitted by:** `launch`, `restore_saves`, `snapshot_saves`
- **Example:** TODO
- **Notes:** `reason` is one of `conflictCopy` (changes an interrupted restore would have overwritten were kept), `changedOutside` (the saves changed while Lapis wasn't watching), `diverged` (a restore replaced saves that had moved on). `saveId` is the kept or newly recorded save, when there is one.

### gameChanged

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`
- **Emitted when:** A call added or edited this game, so read it again.
- **Emitted by:** editing calls, `processorFinished`
- **Example:** TODO
- **Notes:** -

### achievementUnlocked

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`, `apiName`, `unlockedAt`, `source` (optional, since 0.1.0-beta.8: `file:<format>` for an unlock read from an achievement file; omitted for calls and IPC)
- **Emitted when:** The first unlock of an achievement on any device.
- **Emitted by:** `unlock_achievement`, IPC `achievementUnlocked`, achievement-file ingest (since 0.1.0-beta.8, see `set_achievement_sources`)
- **Example:** `{"type": "achievementUnlocked", "gameId": "6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11", "apiName": "ACH_WIN", "unlockedAt": "2023-11-14T22:13:20Z", "source": "file:gse"}`
- **Notes:** Sent only the first time, whichever device reports it later. The run's IPC connections get the `achievementUnlocked` notification for it either way.

### richPresence

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`, `platform`, `status` (nullable), `fields` (map)
- **Emitted when:** What a game says its player is doing.
- **Emitted by:** IPC `richPresence`
- **Example:** TODO
- **Notes:** At most one a second per game, and not kept.

### statsUpdated

- **Since:** 0.1.0-beta.7
- **Payload:** `gameId`, `platform`, `stats` (map of name to JSON number)
- **Emitted when:** Stats a running game reported were stored.
- **Emitted by:** IPC `statsUpdated`
- **Example:** `{"type": "statsUpdated", "gameId": "6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11", "platform": "steam", "stats": {"kills": 42}}`
- **Notes:** At most one a second per run: calls within the second are merged, the newer value of a name winning. Read them all with `game_stats`.

### processorStarted

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`, `toolId`, `trigger` (`auto`, `launch`, `rerun`)
- **Emitted when:** The executable processor started on the game's executable.
- **Emitted by:** `launch`, `rerun_processor`, `set_game_processor`
- **Example:** TODO
- **Notes:** -

### processorFinished

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `gameId`, `record` (`ProcessorRecord`)
- **Emitted when:** The executable processor finished; `record` is what it stored.
- **Emitted by:** as `processorStarted`
- **Example:** TODO
- **Notes:** Followed by `gameChanged`.

### extensionsChanged

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** none
- **Emitted when:** The extensions changed: read them again.
- **Emitted by:** `reload`, `set_enabled`, installs and updates (`install_extension`, `install_extension_file`, `install_extension_folder` since 0.1.0-beta.6, `update_extension`), `uninstall_extension` (since 0.1.0-beta.6)
- **Example:** TODO
- **Notes:** A failed `set_enabled(id, true)`, install, folder install or uninstall sends none. Bundled installs on `open` send none: they are in `StartupReport.bundled`.

### extensionConfigChanged

- **Since:** 0.1.0-beta.7
- **Payload:** `id` (String): the extension's recorded id
- **Emitted when:** An extension's config was replaced, here or (since 0.1.0-beta.10) by a config op merged from another device that changed the stored one.
- **Emitted by:** `set_extension_config`, on success only; since 0.1.0-beta.10 also a merge, when the stored config changed
- **Example:** `{"type":"extensionConfigChanged","id":"example-provider"}`
- **Notes:** Once per successful call; a refused config emits nothing. Read the new value with `extension_config`. A running sidecar is not told; the next start gets the new `.lapis/extension-config.json` (and `LAPIS_EXTENSION_SECRETS`). Since 0.1.0-beta.10 a merge that changed the config of an installed extension emits it with the recorded id and starts the process of a running `Remote` or `Service` over, as `set_extension_config` does; for an extension that is not installed `id` is its lowercased id, nothing restarts, and the config is there when it is installed.

### gameExtensionSettingsChanged

- **Since:** 0.1.0-beta.10
- **Payload:** `gameId` (Uuid), `extensionId` (String): the extension's recorded id when it is installed, else its lowercased id
- **Emitted when:** The settings a game has set for an extension changed, here or by an op merged from another device.
- **Emitted by:** `set_game_extension_settings`, only when at least one op was written; a merge (`apply_changes`, a sync pass), only when a received op is now the winner of its key
- **Example:** `{"type":"gameExtensionSettingsChanged","gameId":"0b6c0c0e-2d0b-4f3a-9a64-3c1d1f5a7c11","extensionId":"example-presence"}`
- **Notes:** An unchanged re-send and a merged op that lost to a newer one emit nothing. Read the new value with `game_extension_settings` or `effective_game_extension_settings`.

### hostSettingsChanged

- **Since:** 0.1.0-beta.10
- **Payload:** `host` (String)
- **Emitted when:** The settings of a host changed, here or by an op merged from another device.
- **Emitted by:** `set_host_settings`, only when at least one op was written; a merge, only when a received op is now the winner of its key
- **Example:** `{"type":"hostSettingsChanged","host":"desktop"}`
- **Notes:** Read the new value with `host_settings`.

### storageUsageChanged

- **Since:** 0.1.0-beta.10
- **Payload:** `usage` ([`StorageUsage`](dtos.md#storageusage))
- **Emitted when:** A storage walk finished.
- **Emitted by:** `storage_usage`, whenever it walks (not when it serves the cache)
- **Example:** `{"type":"storageUsageChanged","usage":{"measuredAt":"2026-01-02T03:04:05Z","categories":{"games":{"bytes":0,"items":0},"snapshots":{"bytes":0,"items":0},"transfers":{"bytes":0,"items":0},"extensions":{"bytes":0,"items":0},"media":{"bytes":0,"items":0},"library":{"bytes":4096,"items":0}}}}`
- **Notes:** Carries the value the call returns, so every window of a host can update its numbers. The clean-up calls send nothing; they only make the next `storage_usage(false)` walk again.

### connectivityChanged

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** none
- **Emitted when:** Connectivity changed: read capabilities again.
- **Emitted by:** `set_connectivity`, `set_p2p_available`
- **Example:** TODO
- **Notes:** `set_p2p_available` sends it only on a real change.

### syncStateChanged

- **Since:** 0.1.0-beta.9
- **Payload:** `state` (`syncing`, `synced`, `idle`, `offline`, `error`, `authRequired`, `locked`, `degraded`); `remoteId` `Option<String>`; `gameIds` `Option<Vec<Uuid>>`; `datasets` `Option<Vec<Dataset>>`; `error` `Option<SyncEventError>`
- **Emitted when:** A sync pass for an instance started (`syncing`), ended (`synced`, or `degraded` when part of the remote was down), found the instance unusable (`offline`, `authRequired`, `locked`, `error`) or failed (`offline` for `remote.offline`, else `error`).
- **Emitted by:** `sync_now`, the post-exit sync
- **Example:** `{"type":"syncStateChanged","state":"synced","remoteId":"hub","gameIds":["..."],"datasets":["saves"]}`
- **Notes:** `gameIds` and `datasets` are present when the pass covers less than everything (the post-exit pass of one game covers its saves) and, on `synced`, name the games whose ops moved. `error.code` is the remote's own code, unchanged (`remote.offline`); the message is for people. Fields that are `None` are left out.

### conflictDetected

- **Since:** 0.1.0-beta.9
- **Payload:** `conflictId` `String`; `dataset` (`saves`); `gameId` `Uuid`
- **Emitted when:** A merge found that two devices' save histories diverged.
- **Emitted by:** `sync_now`, `apply_changes`, a fast-forward that could not follow
- **Example:** `{"type":"conflictDetected","conflictId":"sc_0f3a...","dataset":"saves","gameId":"..."}`
- **Notes:** Sent once for each conflict. See `list_conflicts` and `resolve_conflict`.

### conflictResolved

- **Since:** 0.1.0-beta.9
- **Payload:** `conflictId` `String`; `gameId` `Uuid`; `saveId` `String`; `byDeviceId` `String`
- **Emitted when:** A save conflict no longer exists: this device resolved it, or another device did and a pass brought the merge node.
- **Emitted by:** `resolve_conflict`, `sync_now`, `apply_changes`
- **Example:** `{"type":"conflictResolved","conflictId":"sc_0f3a...","gameId":"...","saveId":"...","byDeviceId":"..."}`
- **Notes:** `saveId` is the node that joins the histories; `byDeviceId` its device.

### devicesChanged

- **Since:** 0.1.0-beta.9
- **Payload:** none
- **Emitted when:** A device record was added, renamed or forgotten here, or a received one changed.
- **Emitted by:** `set_device_name`, `forget_device`, `sync_now`, `apply_changes`
- **Example:** `{"type":"devicesChanged"}`
- **Notes:** Read `devices` again.

### saveFetchProgress

- **Since:** 0.1.0-beta.9
- **Payload:** `gameId` `Uuid`; `saveId` `String`; `bytesDone` `u64`; `bytesTotal` `u64`
- **Emitted when:** Blobs of a save node are being fetched.
- **Emitted by:** `fetch_save`, `restore_saves`, `resolve_conflict`, fast-forwards
- **Example:** `{"type":"saveFetchProgress","gameId":"...","saveId":"...","bytesDone":1024,"bytesTotal":4096}`
- **Notes:** At most four a second for each fetch, and a last one with `bytesDone` equal to `bytesTotal`. `bytesTotal` is the sum of the sizes of the files the manifest lists that were missing.

### diagnostic

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** `diagnostic` (`Diagnostic`)
- **Emitted when:** An entry was added to the log.
- **Emitted by:** any operation that logs
- **Example:** TODO
- **Notes:** See [errors.md](errors.md) for the codes a log entry may carry.

### identityChanged

- **Since:** 0.1.0-beta.11
- **Payload:** `state` (`none` or `ready`)
- **Emitted when:** This device got a user identity (`ready`: created, restored, rotated, or another device of the user was seen after a merge), or a merge brought a newer own profile or identity settings, or the avatar the profile names arrived as a blob; or it lost it (`none`: another device revoked this one or rotated the key).
- **Emitted by:** `create_identity`, `restore_identity`, `rotate_user_key`, a merge of identity ops (sync, `apply_changes`), a sync pass that fetched blobs
- **Example:** `{"type":"identityChanged","state":"ready"}`
- **Notes:** Read the detail with `identity`. After a merge that brought a device in or took one out, `ready` is sent together with `devicesChanged`. A revoked device gets `none` once, with `deviceRevoked` for itself; a device whose key was rotated elsewhere gets `none` and `devicesChanged`. A profile or settings change made on this device is not announced, only one that arrives from another. The same event is sent once more when the avatar blob named by the own profile has arrived, because `avatar(hash)` is `avatar.unknown` until then.

### joinRequested

- **Since:** 0.1.0-beta.11
- **Payload:** `requestId` `String`; `deviceId` `String`; `name` `String`; `os` `String`
- **Emitted when:** Another device asked to join this device's identity: its request arrived through the join mailbox.
- **Emitted by:** a merge of join mailbox ops
- **Example:** `{"type":"joinRequested","requestId":"00000000-0000-4000-8000-000000000001","deviceId":"...","name":"Deck","os":"linux"}`
- **Notes:** Never carries the join code: the person reads it on the joining device. Once per request id for each engine run, and only on a device that can grant (it holds the identity). Requests beyond 3 per device or 10 in all are not announced (the oldest extra ones). List them with [`join_requests`](engine/identity.md#join_requests) and answer with [`approve_join`](engine/identity.md#approve_join) or [`reject_join`](engine/identity.md#reject_join).

### deviceRevoked

- **Since:** 0.1.0-beta.11
- **Payload:** `deviceId` `String`
- **Emitted when:** A device's certificate was revoked: by `revoke_device` here, or, with this device's own id, when a merged revocation shows another device revoked this one (its key is deleted from the keychain then).
- **Emitted by:** `revoke_device`, a merge of identity ops
- **Example:** `{"type":"deviceRevoked","deviceId":"6f1c..."}`
- **Notes:** `devicesChanged` follows. A device that learns of a revocation of a third device through sync sees it in `identity().devices`.

### friendDocumentsChanged

- **Since:** 0.1.0-beta.11
- **Payload:** `userId` `String`; `kinds` `Vec<String>` (`profile`, `presence`, `stats`, `revokedTokens`, `avatar`)
- **Emitted when:** A newer document of a friend was stored, or their avatar arrived.
- **Emitted by:** the receipt of a friend's documents
- **Example:** `{"type":"friendDocumentsChanged","userId":"hh3r...","kinds":["profile"]}`
- **Notes:** Read `friend_documents` again. One event for each document stored.

### identityRotationSeen

- **Since:** 0.1.0-beta.11
- **Payload:** `oldUserId` `String`; `newUserId` `String`
- **Emitted when:** A friend published a key rotation: a verified statement that their UserID `oldUserId` is now `newUserId`.
- **Emitted by:** the receipt of a friend's `keyRotation` document
- **Example:** `{"type":"identityRotationSeen","oldUserId":"hh3r...","newUserId":"k5a2..."}`
- **Notes:** Nothing changes until the user accepts it with `accept_rotation`; documents from the new UserID are dropped until then. A second statement naming another new key replaces the first and is announced again; `accept_rotation` takes the `newUserId` shown, so a swap in between is refused. The same statement heard again changes nothing.

### friendRotated

- **Since:** 0.1.0-beta.11
- **Payload:** `oldUserId` `String`; `newUserId` `String`
- **Emitted when:** A friend's rotation was accepted: the friend is known by `newUserId` from now on.
- **Emitted by:** `accept_rotation`
- **Example:** `{"type":"friendRotated","oldUserId":"hh3r...","newUserId":"k5a2..."}`
- **Notes:** `friend_documents` answers to `newUserId` from now on, and `friends.unknown` to `oldUserId`.

### initialSyncComplete

- **Since:** 0.1.0-beta.11
- **Payload:** `dataset` ([`Dataset`](dtos.md#dataset))
- **Emitted when:** The first full pull of that dataset finished on this device: a full pass pulled from an instance that carries it.
- **Emitted by:** `sync_now`, the automatic passes
- **Example:** `{"type":"initialSyncComplete","dataset":"library"}`
- **Notes:** Once ever for each dataset on a device (kept in the `sync.initialPull` setting). A device upgraded from an older build tells each dataset at its next full pass. `sync_status().initialPullDone` has the same facts.

### resync

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** none
- **Emitted when:** Events were lost, so read again whatever is on screen.
- **Emitted by:** the engine
- **Example:** TODO
- **Notes:** A receiver more than 256 events behind gets `RecvError::Lagged`; treat it the same.

### shutDown

- **Since:** 0.1.0-beta.5 or earlier
- **Payload:** none
- **Emitted when:** The engine shut down. Always the last event.
- **Emitted by:** `shutdown`
- **Example:** `{"type":"shutDown"}`
- **Notes:** -

### remotesChanged

- **Since:** 0.1.0-beta.9
- **Payload:** -
- **Emitted when:** A sync instance was added, changed, removed, or its status or its process's state changed.
- **Emitted by:** `add_remote`, `update_remote`, `rename_remote`, `set_remote_datasets`, `remove_remote`, the sidecar's `statusChanged`, a process's life
- **Example:** `{"type":"remotesChanged"}`
- **Notes:** Read `remotes` again.

### extensionProcessChanged

- **Since:** 0.1.0-beta.9
- **Payload:** `id` `String`; `state` (`starting`, `running`, `backoff`, `failed`, `stopped`); `restarts` `u32`; `message` `Option<String>`
- **Emitted when:** The long-lived process of a `Remote` or `Service` extension changed state.
- **Emitted by:** the process supervisor
- **Example:** `{"type":"extensionProcessChanged","id":"Vault","state":"backoff","restarts":0,"message":"exited: exit code: 1"}`
- **Notes:** `restarts` counts the starts after the first. `message` says why for `backoff` and `failed`; for a crash loop or a protocol mismatch it starts with `extension.crashLoop` or `extension.protocolMismatch`. Never holds call params. [`extension_processes`](engine/extensions.md#extension_processes) lists the current states.

### extensionNotification

- **Since:** 0.1.0-beta.9
- **Payload:** `id` `String`; `method` `String`; `params` `Value`
- **Emitted when:** A process sent a notification the engine does not handle itself, or `authorized`. For a `Service` every notification except `log` (which only reaches the engine log), including `progress`, is forwarded.
- **Emitted by:** the process supervisor
- **Example:** `{"type":"extensionNotification","id":"Vault","method":"authorized","params":{"remoteId":"...","ok":true}}`
- **Notes:** At most 20 a second and 64 KiB of params for each extension; the excess is dropped with the diagnostic `extension.notificationDropped`. Forwarded in the order the process sent them; string values are scrubbed of the extension's secrets and host params.
