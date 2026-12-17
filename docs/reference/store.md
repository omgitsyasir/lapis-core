# Store (`records.db`)

The SQLite database in the data folder (`crates/lapis-store`). Its schema version is SQLite's
`user_version`; a newer database than the build supports fails `open` with `store.unsupportedSchema`.
Migrations are in `crates/lapis-store/src/migrations.rs`. They run with foreign keys off (V20 rebuilds `game_records`, and dropping it must not cascade into its children), `PRAGMA foreign_key_check` must come back empty before the run commits (else the open fails with `Corrupt { column: "foreign_key_check" }`), and foreign keys are on from then. Hosts should use the engine API, not the
tables. Only "Settings keys" is checked by `just docs-check`. Entry format:
[README](README.md#doc-standard); tables and keys use Since · Shape · Owner · Notes.

## Tables

### games

- **Since:** 0.1.0-beta.5 or earlier (migration V1); renamed to `game_records` in 0.1.0-beta.9 (V17)
- **Shape:** as `game_records` plus the install columns that moved to `device_installs`
- **Owner:** `lapis-store`
- **Notes:** No longer exists after V17: see [`game_records`](#game_records) and [`device_installs`](#device_installs). Every foreign key that named `games(id)` names `game_records(id)` now, with the same `ON DELETE` rule.

### game_records

- **Since:** 0.1.0-beta.9 (migration V17; the table `games` of V1 renamed)
- **Shape:** `id` (Uuid, PK), `canonical_id` (not unique since V20; index `game_records_canonical` on `canonical_id COLLATE NOCASE`), `title`, `document` (JSON of the shared record: a `GameRecord`), `created_at`, `updated_at`
- **Owner:** `lapis-store` (`games.rs`, `game_rows.rs`)
- **Notes:** One row per library game: the part that is the same on every device and is synced (`protocol/v1/lapis-sync.md` §1 says which `GameEntity` fields it holds). Playtime, achievements, sessions and saves have their own tables. V17 wrote each former `games` document's record part here, kept unknown keys, and dropped the `state`, `state_detail`, `install_dir`, `install_size_bytes` and `tree_hash` columns. V20 (`0.1.0-beta.9`) rebuilt the table without the unique constraint: two devices may have added one game separately, and both records stay ([Merging received ops](merge.md#alias-rules)). Lookups by canonical id take the smallest `id` first. Received ops write and remove rows here without appending ops ([Library rule](merge.md#library-rule)).

### game_aliases

- **Since:** 0.1.0-beta.9 (migration V20)
- **Shape:** `alias_id` (PK), `into_id`; no foreign key, as either record may come and go
- **Owner:** `lapis-store` (`merge_alias.rs`); read with `Store::aliases`
- **Notes:** The record each aliased record follows, from the newest `alias` op of its entity ([Alias rules](merge.md#alias-rules)). A row only records the decision: rows keep their own game id. Reads follow it (`AliasView`, since 0.1.0-beta.9): `Store::games()` lists a group once and `Store::game(id)` of a hidden member returns the shown one. The shown member is the survivor, unless it is not installed here and an alias is (then the installed alias with the smallest id); a member installed here is never hidden. The shown entity lists the group's other records in `aliases`, its playtime ledger sums the folded records per device (their sessions are distinct), and `play_intervals` and `achievements` union the group's rows under the shown id. No row is rewritten.

### save_conflicts

- **Since:** 0.1.0-beta.9 (migration V20)
- **Shape:** `id` (PK, `sc_` and 32 hex), `game_id` (references `game_records(id)` `ON DELETE CASCADE`), `heads` (JSON array, sorted), `detected_at`; index `save_conflicts_game`
- **Owner:** `lapis-store`
- **Notes:** Written by the save-history merge when the newest heads of the devices diverged and removed when they join again; read with `Store::save_conflicts`. Resolving writes a merge node (`Store::append_merge_save`), which removes the row on every device.

### device_installs

- **Since:** 0.1.0-beta.9 (migration V17)
- **Shape:** `game_id` (PK, references `game_records(id)` `ON DELETE CASCADE`), `state`, `state_detail`, `install_dir`, `install_size_bytes`, `tree_hash`, `document` (JSON of the rest: a `DeviceInstall`), `updated_at`
- **Owner:** `lapis-store` (`games.rs`, `game_rows.rs`)
- **Notes:** What is true of the game on this device only; never synced (`protocol/v1/lapis-sync.md` §1). A game without a row is not installed here and reads as the default `DeviceInstall`; a narrow write creates the row. The columns win over `document` on read. V17 created one row per former `games` row from its columns and install fields.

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

- **Since:** 0.1.0-beta.5 or earlier (migration V1, V5, V11, V19)
- **Shape:** `seq`, `game_id`, `provider`, `save_id`, `parent_save_id`, `device_id`, `saved_at`, `recorded_at`, `note`, `label`, `size_bytes`, `conflict`, `reason`, `node_id`, `manifest`
- **Owner:** `lapis-store`
- **Notes:** The save history. V5 added names, sizes and conflict copies; V11 why a state was pinned (`snapshot_before_update`). V19 (`0.1.0-beta.9`) added `node_id` (the save node, [Save node](blobs.md#save-node)) and `manifest` (the blob holding its manifest, [Save manifest](blobs.md#save-manifest)). Only a row with provider `local` written by this device's op device gets them; others stay NULL. A new such row gets its node, and appends `saveNode` and `saveHead` (plus `saveLabel` when it carries a name), in the same transaction (`Store::append_local_save`); `append_save`, which has no manifest, appends nothing. Rows recorded before V19 get their nodes at the first open (`Store::saves_without_node`, `attach_save_node`), oldest first, once their snapshot loads. `set_save_label` appends one `saveLabel` per affected node when the name changes (clearing is `{"label":null}`); `set_save_reason` appends nothing, as nodes never change. A game's uninstall deletes the rows of its provider; the files they kept are freed by the next [Blob GC](blobs.md#blob-gc).

### game_records.configProfiles

- **Since:** 0.1.0-beta.9
- **Shape:** the `configProfiles` array of the `game_records` document
- **Owner:** `lapis-store`
- **Notes:** Not a synced game field (`protocol/v1/lapis-sync.md` §1): each profile is a `configProfile` op instead (§3.5), `{gameId, name, target, files: [{livePath, blob, sizeBytes}]}`, one per profile id, appended when it differs from the newest op. `Store::set_config_profiles` does it in the transaction that writes the document; `note_config_profiles` does it alone, after a session wrote its edits back and at every open (`ProfileBlobs` carries the blob of each stored copy). A profile removed from the record gets a `""` tombstone; a file whose stored copy does not exist yet carries only `livePath`. Deleting a game does not tombstone its profiles: the game's tombstone hides them.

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
- **Notes:** Each extension's config, validated against its manifest's `configSchema`, with every `format: "secret"` field already stripped: secrets are never stored here (they live in the OS keychain under service `lapis-extension/<lowercased id>`; see [extensions.md](../extensions.md#config)). Not in `settings`. Kept when the extension is uninstalled (like its data folder), so a reinstall finds it. Since 0.1.0-beta.10 each top-level key is also an `extensionConfig` op (the sync log of this row): a local write appends ops for the keys it changes, an upgrade appends one op per key that has none (every open, once), and a merged winner is written into the row, creating it for an extension that isn't installed.

### extension_secrets

- **Since:** 0.1.0-beta.8 (migration V16)
- **Shape:** `id` (case-insensitive), `pointer` (PK together), `updated_at`
- **Owner:** `lapis-store` (`extension_secrets.rs`), written by `lapis-extensions` (`secrets.rs`)
- **Notes:** The keychain accounts (JSON pointers like `/webApiKey`) each extension has stored a secret under in service `lapis-extension/<lowercased id>`: pointers only, never values. A pointer is added when a secret is set and dropped when it is cleared. `uninstall_extension` deletes every recorded account (an OS keychain can't list them), then the rows; when the keychain can't be used the rows stay. Secrets stored before V16 are still found through the schema's secret fields.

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

### sync_ops

- **Since:** 0.1.0-beta.9 (migration V18)
- **Shape:** `seq` (INTEGER PK AUTOINCREMENT; local, orders pushes), `op_id` (unique), `hlc`, `device_id`, `kind`, `entity`, `field`, `schema`, `op` (the op's JSON as written or received), `from_remote`, `applied`; indexes `sync_ops_target (kind, entity, field, hlc)` and `sync_ops_device (device_id, hlc)`; V20 added `sync_ops_value_game` on `(kind, json_extract(op, '$.value.gameId'))` and the partial index `sync_ops_pending` on `applied` where it is 0; V21 added `remote_id` (the sync instance the op was received through; `NULL` for local ops and ops from `apply_changes`) and the index `sync_ops_remote (remote_id, device_id)`
- **Owner:** `lapis-store` (`op_log.rs`, `op_emit.rs`, `op_received.rs`, `op_backfill.rs`); read with `Store::ops_since` / `newest_op_seq`, received ops stored with `Store::append_received`
- **Notes:** The op log of `protocol/v1/lapis-sync.md` §2. No foreign key to `game_records`: ops outlive the records they edit. A store write that changes a synced value appends its ops in the same transaction, one per changed field: game record fields (`/title`, `/user/<f>`, ...) with a `""` create for a new record and a `""` tombstone for a deleted one; this device's `playtime` rows; `achievementDefinitions` when the definitions (without icon paths) change; this device's `achievement` progress; and each ended session as a `session` op (abandoned and open ones write none). Rows of other devices never append ops. An unchanged write appends nothing; a failed write leaves no ops. A local op over 256 KiB fails the write. `localPath` and `thumbPath` of artwork, DLC and achievement icons are never in an op value. Received ops are stored with `from_remote = 1, applied = 0`, de-duplicated by `op_id`, unknown kinds and newer schemas included. `applied = 1` means the op takes part in what the merge decides (local ops are written applied); `applied = 0` means it waits (a newer schema, an unknown kind, a record or ancestry it needs, a game that is running) or can never apply (a field its kind does not allow, a malformed value, a writer who may not write it). Those stay `0` and are never compacted. `Store::receive_batch` stores and applies in one transaction and `Store::apply_pending` applies what is stored ([Merging received ops](merge.md)). A received delete, and `Store::delete_game`, set the dependent ops of the game (playtime, achievements, definitions, sessions, profiles, save heads) back to `0`, so a later create applies them again. `alias` ops are written by the engine when it finds two records of one game (`merge.md`); `device` ops are written by `Store::write_own_device` and `Store::forget_device` (`device_ops.rs`). The first open of a database that has values and no ops (`sync_clock.backfilled = 0`) writes every existing synced value as ops from this device in one transaction, then sets the flag; later opens add nothing.

### sync_clock

- **Since:** 0.1.0-beta.9 (migration V18)
- **Shape:** `id` (always 1), `wall` (Unix ms, `l`), `counter` (`c`), `device_id` (the device ops are written as), `backfilled`
- **Owner:** `lapis-store` (`op_clock.rs`); read with `Store::clock` / `op_device_id`
- **Notes:** The hybrid logical clock `(l, c)` of `protocol/v1/lapis-sync.md` §2.2, updated in the transaction of the op that uses it, so it never repeats or goes back across restarts or a wall clock that moves backwards. When the counter would pass 999999 the wall moves on by one millisecond logically (it never sleeps; a later real time catches up). `device_id` is `EngineConfig.device_id` when the store is opened with one, else `engine.deviceId`.

### sync_remote_state

- **Since:** 0.1.0-beta.9 (migration V21)
- **Shape:** `remote_id` (PK), `pushed_seq` (default 0), `cursor`, `last_ok_at`, `last_error`; since 0.1.0-beta.11 `push_generation` (`INTEGER NOT NULL DEFAULT 0`, migration V24); since 0.1.0-beta.12 `private_skipped` (`INTEGER NOT NULL DEFAULT 0`, migration V28, see [Migrations](#migrations))
- **Owner:** `lapis-store` (`remote_state.rs`); `Store::remote_state`, `set_cursor`, `advance_cursor`, `advance_pushed`, `note_pass`, `forget_remote_state`; since 0.1.0-beta.12 `note_private_skipped`, `restart_for_private` (`remote_private.rs`)
- **Notes:** Where each sync instance stands: ops with a `seq` up to `pushed_seq` were pushed to it (it moves back to 0 only when `set_remote_datasets` or `set_remote_private_datasets` is given `restart_push`, which the engine does when the instance newly carries a dataset; the same transaction increments `push_generation` (for the private datasets it also clears `cursor`, and `advance_cursor(id, cursor, generation)` then changes nothing for a pass that began earlier), and `advance_pushed(id, seq, generation)` changes nothing when the generation is not the current one, so a pass that began before a restart can't skip the history; it returns whether it moved, and a pass that sees `false` ends with `Ok` so the next one pushes from 0), `cursor` is how far its pull got. `Store::pending_for_remote` lists the ops above `pushed_seq` that did not come through the instance itself, of the datasets it carries and of every kind this build does not know (those are passed on); `Store::pending_by_game` counts each op once over a set of instances. A row appears with the first call that names the instance and is removed with it.

### sync_remotes

- **Since:** 0.1.0-beta.9 (migration V22)
- **Shape:** `remote_id` (PK; a lowercase UUID), `extension_id` (the `Remote` extension, matched ignoring case through the index `sync_remotes_extension` on `lower(extension_id)`), `name`, `datasets` (JSON array of dataset names), `config` (JSON, without secrets), `created_at`, `updated_at`; since 0.1.0-beta.11 `sync_private` (`INTEGER NOT NULL DEFAULT 0`, migration V24: whether the instance may carry the private datasets without encrypting; `RemoteRow.sync_private_datasets`)
- **Owner:** `lapis-store` (`remotes.rs`); `Store::insert_remote`, `remotes`, `remote`, `remotes_of`, `update_remote_config`, `rename_remote`, `set_remote_datasets`, `set_remote_private_datasets` (since 0.1.0-beta.11; `StoreError::NotFound` for an unknown id), `delete_remote`
- **Notes:** The sync instances of `protocol/v1/lapis-sync.md` §5.1. Secrets are never here: they are in the OS keychain (`lapis-extension/<lowercased id>`, account `/remotes/<remoteId><pointer>`). A dataset name this build does not know is skipped when read. `delete_remote` removes the instance, its `sync_remote_state` row and its `sync_remote_unpushable` rows in one transaction.

### sync_remote_unpushable

- **Since:** 0.1.0-beta.9 (migration V22)
- **Shape:** `remote_id` (references `sync_remotes(remote_id)` `ON DELETE CASCADE`), `hash` (PK together), `size_bytes`, `marked_at`
- **Owner:** `lapis-store` (`remotes.rs`); `Store::mark_unpushable`, `unpushable`
- **Notes:** Blobs an instance refused as larger than its `maxBlobBytes`: never offered to it again. `Store::unpushed_blob_roots` (`blob_roots.rs`) lists the blobs that pending ops of the instances still refer to, and the engine keeps them from collection.

### presence_text_cache

- **Since:** 0.1.0-beta.10 (migration V23)
- **Shape:** `provider` (the metadata namespace, lower-cased), `external_id` (as the provider gave it), `language` (lower-cased BCP 47; the three form the PK), `document` (JSON of a `PresenceText`), `stored_at_ms` (the engine's clock, Unix ms), `max_age_seconds`
- **Owner:** `lapis-store` (`presence_cache.rs`); `Store::presence_text`, `put_presence_text`
- **Notes:** What metadata providers answered to `presenceText`, for `getPresenceText` and `presence_text`. Device-local: never in the op log, never exported or synced, and no event. `put_presence_text` replaces the row under its key; a document that no longer parses reads as no row. An answer without tokens is kept too (a negative result). A row is fresh while `stored_at_ms` plus `max_age_seconds` is in the future; an older one is still served while a refresh runs.

### document_peers

- **Since:** 0.1.0-beta.11 (migration V25)
- **Shape:** `user_id` (PK; a UserID), `public_key` (the 32 bytes the user's documents verify with), `added_at_ms`
- **Owner:** `lapis-store` (`document_cache.rs`); `Store::put_peer`, `peer_key`, `peers`, `remove_peer`, `rekey_peer`
- **Notes:** The users whose documents are accepted: a UserID is known to the document layer exactly when it has a row. Never synced, never in the op log. The store verifies nothing cryptographic; it keeps what the engine gives it. `put_peer` is idempotent and refuses another key for a known user (a UserID is the hash of its key). `remove_peer` deletes the peer, its documents, its avatar row and a pending rotation in one transaction; the avatar blob stays until collected.

### friend_documents

- **Since:** 0.1.0-beta.11 (migration V25)
- **Shape:** `user_id`, `kind` (`profile`, `presence`, `stats` or `revokedTokens`, checked by the table; the two form the PK), `version` (HLC text), `issued_at_ms`, `received_at_ms`, `via_relay` (0 or 1), `doc` (the sanitized JSON the API reads), `envelope` (the verified original, `NULL` after a re-key)
- **Owner:** `lapis-store` (`document_cache.rs`); `Store::put_document`, `document`, `documents_of`
- **Notes:** The newest accepted document of each kind per user; never synced. `put_document` compares the `version` texts (fixed width, so string order is clock order): an equal or older version is `PutOutcome::Stale` and changes nothing. A presence whose `doc.hint` is true (a relay's last-seen hint) is taken only when it raises `lastSeenMs`: on a direct presence it changes that member alone (version, state and time of receipt stay), on a hint it replaces it. A direct presence always replaces a hint, whatever its version, keeping the later `lastSeenMs`. A document for an unknown user is `NotFound`. `rekey_peer(old, new, key)` moves a user's rows to the new UserID with `envelope` cleared, so they can never be relayed and the first document signed by the new key replaces them.

### friend_avatars

- **Since:** 0.1.0-beta.11 (migration V25)
- **Shape:** `user_id` (PK), `hash` (the BLAKE3 hex of the avatar bytes in the blob store), `received_at_ms`
- **Owner:** `lapis-store` (`document_avatars.rs`); `Store::set_peer_avatar`, `peer_avatar`, `clear_peer_avatar`, `friend_avatar_hashes`, `own_avatar_hashes`, `avatar_known`
- **Notes:** One avatar per user; a new one replaces the row. The hashes are roots of the blob garbage collection (`blob_roots`), together with the avatar hash of every well formed own `profile` op (the store cannot tell which version verifies, so a replaced own avatar stays until the op log is pruned: at most 256 KiB per change). `wanted_blobs` wants only the own avatar hashes: friends' avatars arrive as chunks and are never fetched. `avatar_known(hash)` is true for a friend's row and for a hash an own profile op names, so the engine can serve no other blob.

### pending_rotations

- **Since:** 0.1.0-beta.11 (migration V25)
- **Shape:** `old_user_id` (PK), `new_user_id`, `new_public_key`, `at_ms`, `version`, `seen_at_ms`, `envelope` (the verified `keyRotation` as JSON text)
- **Owner:** `lapis-store` (`document_rotations.rs`); `Store::put_pending_rotation`, `pending_rotation`, `pending_rotations`, `remove_pending_rotation`
- **Notes:** A key rotation a known friend announced and the user has not accepted; it survives restarts and is never synced. The newest `version` wins per old user (an equal or older one is `Stale`). `rekey_peer` deletes the row.

### friend_fields

- **Since:** 0.1.0-beta.12 (migration V26)
- **Shape:** `user_id`, `field` (`state`, `nickname`, `addedAtMs`, `deviceList`, `certificate`, `tokenForThem`, `tokenFromThem`, `publicKey`, `pairTransport`, `blocked`, `deferredUntilMs`, `deferredTransports`, `helloAtMs` or `rotatedAtMs`; the two form the PK), `value` (the JSON value of the field), `hlc` (the clock of the op it came from)
- **Owner:** `lapis-store` (`friends_ops.rs`); `Store::write_friend_fields`, `write_friend_fields_if` (compare-and-set on where the record stands, with an identity op in the same transaction), `friend_fields`, `friend_records`, `remove_friend_record` (leaves `blocked`, `deferredUntilMs`, `deferredTransports`, `helloAtMs` and `rotatedAtMs`), `unblock_friend`, `rekey_friend`; `receive_pulled` in `op_origin.rs` refuses the private datasets an instance does not carry
- **Notes:** A projection of the `friend` ops of `sync_ops` (`protocol/v1/lapis-identity.md` §16.1): one row per field that has a value, decided by the greatest `(hlc, deviceId)`. A tombstone removes the row; a user with no row has no record. Written in the same transaction as the op, here or by a merge. The `friendToken`, `invite` and `revokedTokens` ops have no table: they are read from the op log like the identity ops.

### pending_forgets

- **Since:** 0.1.0-beta.12 (migration V26)
- **Shape:** `seq` (PK, new on each write), `transport_kind`, `transport_id`, `user_id` (unique together with the transport), `cause` (`remove`, `theirs` or `block`), `paired` (pairing gave the transport), `lifts_ms` (the deferral that ends once the user's calls are answered), `at_ms`
- **Owner:** `lapis-store` (`pending_forgets.rs`); `Store::pending_forgets`, `put_pending_forgets`, `remove_friend_record_forgetting` and `block_friend` (the record and the rows in one transaction), `forgets_answered`, `keep_deferral`, `cancel_pending_removes`; `unblock_friend` drops the user's `block` rows
- **Notes:** Not written since 0.1.0-beta.12 (deferred to 0.6.0). The `friend.forgetPeer` calls still to be answered (`protocol/v1/lapis-identity.md` §16.5). Device-local, never synced, no op. A stronger cause (`remove` < `theirs` < `block`) replaces a weaker one, never the reverse.

### action_marks

- **Since:** 0.1.0-beta.9 (migration V21)
- **Shape:** `game_id` (references `game_records(id)` `ON DELETE CASCADE`), `fingerprint` (PK together; BLAKE3 of the canonical JSON of the action without `pending`), `action_id`, `mark` (`accepted` or `rejected`), `marked_at`
- **Owner:** `lapis-store` (`action_marks.rs`); `Store::pending_actions`, `accept_actions`, `reject_actions`
- **Notes:** This device's decision on each launch action; never synced (`protocol/v1/lapis-sync.md` §8). An action with no mark here is pending; one marked `rejected` is hidden from `GameEntity.actions` and stays in the shared record, also across a local edit of the game. A local write marks every action it creates or changes `accepted`; received ops never mark. V21 marked every action of every record that has a `device_installs` row `accepted`. An action edited elsewhere has a new fingerprint and is pending again (reason `changed` when this device had a mark for its id).

### settings

- **Since:** 0.1.0-beta.5 or earlier (migration V1)
- **Shape:** `key` (PK), `value` (text, mostly JSON), `updated_at`
- **Owner:** `lapis-store`
- **Notes:** Key-value settings; the keys are below.

## Migrations

- **V29** (0.1.0-beta.12): deletes every `sync_ops` row with `from_remote = 1` whose kind is of the `identity`, `friends` or `joinMailbox` dataset. 0.1.0-beta.11 stored kinds it did not know from any remote, unapplied, and they would be applied at open.
- **V28** (0.1.0-beta.12): `ALTER TABLE sync_remote_state ADD COLUMN private_skipped INTEGER NOT NULL DEFAULT 0`: set when a pass moved the instance's cursor or `pushed_seq` while it carried no private datasets (device-local, never synced; `Store::note_private_skipped`). `Store::restart_for_private`, for an instance that carries them now, forgets the cursor, restarts the push and clears it, and returns whether it was set ([lapis-sync.md](../../protocol/v1/lapis-sync.md) §6.8). The migration sets it for every instance with `sync_private = 0`, since what each carried before was never stored.
- **V27** (0.1.0-beta.12): `ALTER TABLE sync_ops ADD COLUMN unvetted INTEGER NOT NULL DEFAULT 0`. Sets it on every `userKey` op with `from_remote = 1` and a `remote_id` that is not an instance with `sync_private = 1` (removed and end-to-end encrypted instances included), and forgets the pull cursor of each instance that delivered one ([lapis-identity.md](../../protocol/v1/lapis-identity.md) §5).
- **V26** (0.1.0-beta.12): creates `friend_fields` and the device-local `pending_forgets`, empty. `friend` ops an older build stored unapplied are applied by the next merge pass.
- **V25** (0.1.0-beta.11): creates `document_peers`, `friend_documents`, `friend_avatars` and `pending_rotations`, all empty, local and never synced. No op is written and no key stored: opening an engine creates nothing here.
- **V24** (0.1.0-beta.11): `ALTER TABLE sync_remotes ADD COLUMN sync_private INTEGER NOT NULL DEFAULT 0`. Existing instances stay off. There is no identity table and no secret column: the user key and the one-time join keys are never in `records.db`; identity ops are in the op log (see [Identity rule](merge.md#identity-rule)).

## Sync calls

Added in 0.1.0-beta.9 for the sync API (`protocol/v1/lapis-sync.md` §5); hosts use the engine API.

- **`Store::receive_from(remote_id, ops)`**: `receive_batch` that also records `sync_ops.remote_id` for the new ops, in the same transaction. `receive_batch` is `receive_from(None, ..)`. Since 0.1.0-beta.12 the new `userKey` ops of a named instance are stored `unvetted`; `receive_pulled`, whose caller says what the instance carries, stores them vetted and clears the mark of a `userKey` op that arrives again. Since 0.1.0-beta.12 an op of a dataset that is not synced (`Dataset::is_synced`) is skipped: not stored, not applied.
- **`Store::export_changes(since, limit)`**: up to `min(limit, 2000)` ops and 4 MiB of op JSON newer than a version vector, ordered by `(hlc, deviceId)` so each device's part is a prefix; `next` advances `since` per device, `more` says ops were left out. Stored op text is returned as stored, so unknown kinds, schemas and members round-trip; ops pulled through any instance are exported too. Since 0.1.0-beta.12 ops of the datasets that are not synced are not exported, nor is an `unvetted` `userKey` op.
- **`Store::devices()`, `write_own_device(name, os, last_sync_at)`, `forget_device(id)`**: the `device` ops of §3.8. `write_own_device` keeps what it is not given and appends an op only when the value changes; `forget_device` tombstones another device's record (`StoreError::ThisDevice` for this one). A forgotten device shows again once it writes a new record.
- **`Store::save_nodes(game)`, `save_node(game, node)`**: every valid node of the game's history from any device, newest `savedAt` first, with `head_of` (devices whose current `saveHead` it is), the label (newest `saveLabel`, else the local row's) and `conflict` (a parent of a merge node whose manifest differs, or a conflict copy set aside here).
- **`Store::append_adopted_save(entry, manifest, node)`**: records that this device's saves are now the stored node `node` of another device: a lineage row, this device's `saveHead`, the recomputed save state; no node is created. **`Store::append_merge_save(entry, manifest, parents, labels)`** writes the merge node (all heads as parents), `saveLabel`s for other nodes, this device's head, and recomputes the state; the conflict row goes away.
- **`Store::wanted_blobs()`**: the manifests of every device's current head for games installed here, and the file blobs of those games' config profiles and of media overrides. The files a manifest lists are known once the manifest is local.
- **`AliasView`**: see [`game_aliases`](#game_aliases). `Store::split_alias` is in [Merging received ops](merge.md#alias-rules).

## Document calls

- **`Store::next_version() -> Result<Hlc>`** (0.1.0-beta.11, `version_clock.rs`): ticks and persists the store's op clock without writing an op. Every call returns a clock strictly greater than the last one and than every op this device wrote or received, across restarts; the 23-character text is the `version` of every signed document (`protocol/v1/lapis-identity.md` §8).
- **`PutOutcome`**: `Stored`, or `Stale` for an equal or older version.

## Settings keys

Rows of the `settings` table. `*` stands for the suffix that follows the prefix. Every key is
declared once in the registry, `crates/lapis-domain/src/settings_keys.rs` (one `pub const` spec
each, listed in `ALL_SETTINGS`, with owner, value type and doc); no other key may be written: the
store's settings API (`Store::setting` / `set_setting` / `remove_setting` / `setting_keys`) takes
only `SettingKey<T>` / `SettingName` handles built from those specs. `just docs-check` compares the
registry with the headings below. Values are JSON; a key's spelling never changes.

### sync.initialPull

- **Since:** 0.1.0-beta.11
- **Shape:** JSON array of dataset names (`Vec<String>`): the datasets whose first full pull finished on this device
- **Owner:** registry `SYNC_INITIAL_PULL_KEY`; lapis-engine (`sync_initial.rs`)
- **Notes:** Device-local, never synced. Absent until the first full pass; a device upgraded from an older build starts with none and fills it in at its next pass. Each name is added once.

### identity.transportIds

- **Since:** 0.1.0-beta.11
- **Shape:** JSON array of `TransportId { kind, id }`: at most 8, sorted by `(kind, id)`, no duplicates
- **Owner:** registry `IDENTITY_TRANSPORT_IDS_KEY`; lapis-engine (`user_identity/transport.rs`)
- **Notes:** Device-local. The ids this device's certificate names; they go into the first certificate when an identity is created, and a change re-issues the certificate.

### identity.revoked

- **Since:** 0.1.0-beta.11
- **Shape:** JSON boolean
- **Owner:** registry `IDENTITY_REVOKED_KEY`
- **Notes:** Device-local. Not read or written since 0.1.0-beta.12: device revocation is deferred to 0.6.0.

### friends.toastsInGame

- **Since:** 0.1.0-beta.12
- **Shape:** JSON boolean
- **Owner:** registry `FRIENDS_TOASTS_KEY`; lapis-engine
- **Notes:** Device-local, never synced. Whether friend notices are sent to running games; absent reads as `true`.

### sync.intervalMinutes

- **Since:** 0.1.0-beta.9
- **Shape:** JSON number: whole minutes between two background sync passes, 1 to 1440; anything else reads as 15
- **Owner:** registry `SYNC_INTERVAL_KEY`; lapis-engine (the sync scheduler); `sync_interval_minutes`
- **Notes:** Set it through the settings API; the scheduler reads it before each wait.

### engine.deviceId

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** JSON string: a UUID
- **Owner:** registry `DEVICE_ID_KEY`; lapis-store (`device.rs`, `Store::device_id`); lapis-engine (`open.rs`)
- **Notes:** This device's id, generated once by the store as a lowercase hyphenated UUID v4 unless `EngineConfig.device_id` is set (that one is used as is and not stored). From 0.1.0-beta.9 the store writes its ops as this id: `EngineConfig.device_id` when set, else the stored one (generated on first open).

### engine.ipcEndpoint

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** JSON string: the pipe name or socket path
- **Owner:** registry `IPC_ENDPOINT_KEY`; lapis-engine (`open.rs`)
- **Notes:** Kept so the IPC endpoint stays the same for a data folder.

### host.language

- **Since:** 0.1.0-beta.8
- **Shape:** JSON string: a BCP 47 language tag, as the host gave it
- **Owner:** registry `HOST_LANGUAGE_KEY`; lapis-engine (`host_language.rs`)
- **Notes:** `host_language` / `set_host_language`; absent until the host sets one.

### processor.settings

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** JSON `ProcessorSettings`
- **Owner:** registry `PROCESSOR_SETTINGS_KEY`; lapis-engine, lapis-launch
- **Notes:** `processor_settings` / `set_processor_settings`.

### scripts.settings

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** JSON `ScriptsSettings`
- **Owner:** registry `SCRIPTS_SETTINGS_KEY`; lapis-engine, lapis-launch
- **Notes:** `scripts_settings` / `set_scripts_settings`.

### launch.emulatorSaves

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** JSON `EmulatorSaves`
- **Owner:** registry `EMULATOR_SAVES_KEY`; lapis-engine, lapis-launch
- **Notes:** `emulator_saves_mode` / `set_emulator_saves_mode`.

### overlay.bindings.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `overlay.bindings.<gameId>`: JSON `Vec<OverlayBinding>`
- **Owner:** registry `OVERLAY_BINDINGS_PREFIX`; lapis-engine, lapis-launch
- **Notes:** `set_game_overlays` / `game_overlays`.

### launch.storeIdentity.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.storeIdentity.<platform>` (lowercased): JSON `StoreIdentity`
- **Owner:** registry `STORE_IDENTITY_PREFIX`; lapis-engine, lapis-launch, lapis-transfers
- **Notes:** `set_store_identity` / `clear_store_identity`, read back with `store_identity` / `store_identities` (since 0.1.0-beta.7, which skip the per-game keys); one key per platform so two writers can't lose each other's. `launch.storeIdentity.<platform>@<gameId>` holds what a game reported over IPC.

### launch.run.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.run.<gameId>`: JSON `RunRecord` (`sessionId`, `runtime`, `prefix`, `fingerprint`, `users`, `ipcToken`)
- **Owner:** registry `RUN_RECORD_PREFIX`; lapis-launch (`postexit.rs`, `ipc.rs`)
- **Notes:** What a later engine needs to finish a run it didn't start: snapshot the saves and know the game again on the IPC.

### launch.runAttributes.*

- **Since:** 0.1.0-beta.10
- **Shape:** `launch.runAttributes.<gameId>`: JSON `RunAttributesRecord` (`runId`, `attributes`)
- **Owner:** registry `RUN_ATTRIBUTES_PREFIX`; lapis-launch (`run_attributes.rs`)
- **Notes:** The `runId` and [run attributes](engine/launch.md#run_attributes) of a live run, so that an engine that finds the game still running keeps both. Device-local, never synced. Written once when the run is claimed and then only when the map really changes; removed when the run ends, is forgotten or fails to start, and by an uninstall that removes the record. A run an earlier engine started without it gets a new `runId` and no attributes when the engine opens.

### launch.overlay.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.overlay.<gameId>`: JSON `{ "installDir": <path> }`
- **Owner:** registry `OVERLAY_MARKER_PREFIX`; lapis-launch (`overlays.rs`)
- **Notes:** Marker of overlays applied for a run, removed at the next `open` after a crash.

### launch.suspended.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.suspended.<gameId>`: JSON `Vec<ProcessMark>` (`pid`, `mark`)
- **Owner:** registry `SUSPENDED_PREFIX`; lapis-launch (`suspend.rs`)
- **Notes:** Journal of a suspended game's processes, written before they are frozen and read by recovery at `open`.

### launch.emulator.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `launch.emulator.<system>` (lowercased): JSON `EmulatorTemplate`
- **Owner:** registry `EMULATOR_TEMPLATE_PREFIX`; lapis-engine, lapis-launch (`emulator.rs`)
- **Notes:** `emulator_template` / `set_emulator_template`: how ROMs of the system are run.

### uninstall.cachePaths.*

- **Since:** 0.1.0-beta.5 or earlier
- **Shape:** `uninstall.cachePaths.<gameId>`: JSON `Vec<SavePathRule>`
- **Owner:** registry `CACHE_PATHS_PREFIX`; lapis-engine, lapis-launch
- **Notes:** `set_cache_paths` / `cache_paths`: the folders an uninstall with `caches` may remove.
