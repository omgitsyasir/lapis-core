# Merging received ops

How `lapis-store` turns the ops of other devices into local state (`protocol/v1/lapis-sync.md`
§3). Not checked by `just docs-check`. Entry format: [README](README.md#doc-standard).

The merge is a function of the set of ops: any order, any batching and any repetition of the same
ops gives the same state. An op's order is `(hlc, deviceId)`, the greater wins. The winner among
the ops of an entity is taken over the ops this engine can apply, whether or not they were applied
before, so one that waited can never change what an earlier pass decided. Applying writes no op for
a value that arrived from elsewhere (no echo); the only ops it appends are the `""` create that
keeps a deleted game installed here and the `alias` ops of [Alias rules](#alias-rules).

## Calls

### Store::receive_batch

- **Since:** 0.1.0-beta.9
- **Params:** `ops: &[serde_json::Value]`
- **Result:** `Result<(ReceivedOps, MergeReport)>`
- **Errors:** database errors only; a malformed op is in `ReceivedOps.rejected`, an op that can't apply is in the report
- **Events:** -
- **Example:** `let (stored, report) = store.receive_batch(&ops)?;`
- **Notes:** Stores the batch (`append_received`) and applies every unapplied op, not only these, in one write transaction: all of it happens or none. An op whose record, ancestry or finished game is missing stays unapplied and is retried by any later call.

### Store::apply_pending

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** `Result<MergeReport>`
- **Errors:** database errors only
- **Events:** -
- **Example:** `let report = store.apply_pending()?;`
- **Notes:** The apply pass alone, for the ops that are stored and not applied: at open, and after a game exits (its config profiles wait for that).

### MergeReport

- **Since:** 0.1.0-beta.9
- **Fields:** `applied`, `deferred` (counts); `invalid: Vec<InvalidOp { op_id, reason }>`; `dropped: Vec<DroppedValue { game_id, field, reason }>`; `changed_games`, `removed_games`, `waiting_games` (sets of game ids); `kept_deletes: Vec<Uuid>`; `aliased: Vec<(Uuid, Option<Uuid>)>`; `conflicts_detected`, `conflicts_cleared: Vec<String>`; `fast_forwards: Vec<FastForward { game_id, node, own_head }>`; `profiles_changed`, `media_changed` (sets of game ids); `devices_changed: bool`; since 0.1.0-beta.11 `identity_changed`, `join_mailbox_changed: bool` (an identity op, or a mailbox op, was applied); since 0.1.0-beta.10 `game_settings_changed: BTreeSet<(Uuid, String)>` (game, lowercased extension id), `extension_configs_changed`, `host_settings_changed` (sets of lowercased ids and host names)
- **Used by:** `Store::receive_batch`, `Store::apply_pending`; `MergeReport::absorb(more)` (since 0.1.0-beta.10) adds the counts, lists and sets of another report
- **Example:** `report.changed_games` are the games whose rows changed.
- **Notes:** Covers one pass. `deferred` and `invalid` list every op still unapplied, so they repeat in each pass until the op is gone for good. `conflicts_detected` and `fast_forwards` come from the [save rules](#save-history-rules), `media_changed` and `dropped` from the [media rule](#media-rule).

### Store::write_identity_op

- **Since:** 0.1.0-beta.11
- **Params:** `kind: OpKind` (one of `UserKey`, `DeviceCertificate`, `DeviceRevocation`, `JoinRequest`, `JoinGrant`), `entity: &str`, `change: OpChange`
- **Result:** `Result<SyncOp>`: the op that was appended, with this device's id and clock
- **Errors:** `StoreError::Op` for any other kind or a bad op
- **Events:** -
- **Example:** `store.write_identity_op(OpKind::JoinRequest, &request_id, OpChange::Tombstone)?;`
- **Notes:** The field is always `""`. The op is marked applied, like every local op. `Store::write_identity_ops` appends several in one transaction, all or none.

### Store::identity_ops

- **Since:** 0.1.0-beta.11
- **Params:** `kind: OpKind` (an identity kind)
- **Result:** `Result<Vec<IdentityOpRow { entity, hlc, device_id, value: Option<Value>, unvetted: bool }>>`
- **Errors:** `StoreError::Op` for another kind
- **Events:** -
- **Example:** `let certificates = store.identity_ops(OpKind::DeviceCertificate)?;`
- **Notes:** Per entity, the newest op by `(hlc, deviceId)` among the ops this build can apply, from any source; a tombstone gives `value: None`. A tombstone of a signed kind (`userKey`, `deviceCertificate`, `deviceRevocation`, `profile`, `identitySettings`, `keyRotation`) is refused by merge (`OpKind::is_signed`) and by `write_identity_op`; only the mailbox kinds have tombstones. `Store::identity_all_versions(kind)` returns every well formed version of every entity, oldest first: the engine takes the newest one that verifies. Since 0.1.0-beta.12 `unvetted` is set on a `userKey` op that came through an instance not carrying `identity`: the engine counts it only for a key this device holds ([lapis-identity.md](../../protocol/v1/lapis-identity.md) §5). Read every version, not only the newest of an entity, before trusting a `userKey`. `Store::newest_identity_hlc()` is the greatest clock of an op of the `identity` dataset (a `userKey`, certificate, revocation, `profile`, `identitySettings` or `keyRotation`), or `None`.

### Store::aliases

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** `Result<BTreeMap<Uuid, Uuid>>` (alias id to the record it follows)
- **Errors:** database errors only
- **Events:** -
- **Example:** `let aliases = store.aliases()?;`
- **Notes:** Reads `game_aliases`. Rows keep their own game id. `Store::games`, `game`, `play_intervals` and `achievements` follow the aliases when they read ([`game_aliases`](store.md#game_aliases) in the store reference); this call does not.

### Store::split_alias

- **Since:** 0.1.0-beta.9
- **Params:** `alias_id: Uuid`
- **Result:** `Result<Uuid>` (the record it followed)
- **Errors:** `NotFound` (`alias`) when the record follows none
- **Events:** -
- **Example:** `let survivor = store.split_alias(alias_id)?;`
- **Notes:** Appends `{"into": null, "apartFrom": <survivor>}`; the pair is never merged again, on any device, whatever the order the ops arrive in.

### Store::save_conflicts

- **Since:** 0.1.0-beta.9
- **Params:** `game: Option<Uuid>` (`None`: every game)
- **Result:** `Result<Vec<SaveConflict { id, game_id, heads, detected_at }>>`
- **Errors:** database errors only
- **Events:** -
- **Example:** `let open = store.save_conflicts(Some(game_id))?;`
- **Notes:** Reads `save_conflicts`. A conflict is never resolved by the merge: it goes away when a merge node makes one history of the heads (reported in `conflicts_cleared`).

### Store::save_merge_state

- **Since:** 0.1.0-beta.9
- **Params:** `game: Uuid`
- **Result:** `Result<HeadsOutcome>`: `NoHeads`, `Waiting { missing }`, `Single { node }` or `Conflict { id, heads }`
- **Errors:** database errors only
- **Events:** -
- **Example:** `let state = store.save_merge_state(game_id)?;`
- **Notes:** Computed from the op log, so it also sees heads that are not applied yet. `Waiting` lists the nodes whose ops have not arrived.

### Store::refresh_save_state

- **Since:** 0.1.0-beta.9
- **Params:** `game: Uuid`
- **Result:** `Result<MergeReport>` (`conflicts_detected`, `conflicts_cleared`, `fast_forwards`, `applied`, `deferred`)
- **Errors:** database errors only
- **Events:** -
- **Example:** `let report = store.refresh_save_state(game_id)?;`
- **Notes:** The same recompute as the apply pass, for one game, in its own write transaction: call it after a local save moved this device's head. It applies the game's unapplied heads when the graph is complete. Appends nothing.

### Store::set_media_sizes

- **Since:** 0.1.0-beta.9
- **Params:** `sizes: &BTreeMap<String, u64>` (media path to size in bytes)
- **Result:** `Result<bool>` (any record changed)
- **Errors:** `Busy` when a record to change belongs to a running game, database errors
- **Events:** -
- **Example:** `store.set_media_sizes(&BTreeMap::from([(path, 4096)]))?;`
- **Notes:** Fills `sizeBytes` of every `Local` user media override that has none and whose path is listed, through the normal record write: the field's op value turns from a path into a [blob reference](#media-rule), once. `Store::local_media()` lists every `Local` override with its game and size.

### materialize_profiles

- **Since:** 0.1.0-beta.9
- **Params:** `store: &Store`, `data_dir: &Path`, `blobs: &BlobStore` (`lapis-saves`)
- **Result:** `Result<MaterializeReport { written, missing, pruned }>`
- **Errors:** `SavesError::Fs`, `SavesError::Store`
- **Events:** -
- **Example:** `materialize_profiles(&store, &data_dir, &BlobStore::in_data_dir(&data_dir))?;`
- **Notes:** For each received profile file (`sync/<profileId>/<blob>`) that is not under `config-profiles/<game>/` yet, copies the blob there (atomic, hash checked after; a bad copy is removed and counted missing). A file that exists is left as it is, even if a session edited it: publishing hashes it anew. Then removes regular files under `config-profiles/<game>/sync/<profileId>/` that no profile file names; links, folders and anything outside `sync/` stay. The engine calls it at open.

### Store::game_extension_settings

- **Since:** 0.1.0-beta.10
- **Params:** `game_id: Uuid`, `extension_id: &str` (any case)
- **Result:** `Result<Map<String, Value>>`: only the keys that are set
- **Errors:** `StoreError::NotFound { entity: "game" }` unless the game is stored; `StoreError::Op` for an extension id that can't be an entity
- **Events:** -
- **Example:** `let set = store.game_extension_settings(game, "example-presence")?;`
- **Notes:** No table: for each field of `<game>/<lowercased id>` the newest op among the ops this build can apply decides, a `Set` is a key and a `Tombstone` is none. Keys and values merged from newer versions are included.

### Store::set_game_extension_settings

- **Since:** 0.1.0-beta.10
- **Params:** `game_id: Uuid`, `extension_id: &str`, `values: &Map<String, Value>`
- **Result:** `Result<SettingsWrite>`
- **Errors:** as `Store::game_extension_settings`
- **Events:** -
- **Example:** `let write = store.set_game_extension_settings(game, "example-presence", &values)?;`
- **Notes:** Replaces the whole set in one transaction: a `Set` op for each added or changed key, a `Tombstone` for each removed one, nothing for an unchanged one; `{}` removes every key. Keys with no field (the empty key) are skipped. No schema is checked here.

### SettingsWrite

- **Since:** 0.1.0-beta.10
- **Fields:** `values: Map<String, Value>` (the whole map now), `changed: bool` (whether any op was written)
- **Used by:** `Store::set_game_extension_settings`, `Store::set_host_settings`
- **Example:** `if write.changed { /* tell the host */ }`
- **Notes:** `changed` is false for a write that left the map as it was.

### Store::host_settings

- **Since:** 0.1.0-beta.10
- **Params:** `host: &str` (`^[a-z][a-z0-9.-]*$`, 1 to 64 bytes)
- **Result:** `Result<Map<String, Value>>`
- **Errors:** `StoreError::Op` for a bad host name
- **Events:** -
- **Example:** `let theme = store.host_settings("desktop")?.get("theme").cloned();`
- **Notes:** Read from the `hostSettings` ops of the entity like game settings.

### Store::set_host_settings

- **Since:** 0.1.0-beta.10
- **Params:** `host: &str`, `changes: &BTreeMap<String, Option<Value>>`
- **Result:** `Result<SettingsWrite>`
- **Errors:** `StoreError::Op` for a bad host name
- **Events:** -
- **Example:** `store.set_host_settings("desktop", &[("theme".into(), Some(json!("dark")))].into())?;`
- **Notes:** `None` removes a key (a tombstone), `Some(v)` sets it (`null` is a value). Ops only for keys that change, in one transaction. The limits (256 keys, 16 KiB per value) are the engine's to check.

## Rules

### Op classes

- **Since:** 0.1.0-beta.9
- **Shape:** apply, deferred, invalid
- **Owner:** `merge_classify.rs`
- **Notes:** A newer `schema` or an unknown `kind` is deferred (kept for a build that knows it). A field the kind does not allow, a value that does not parse as its kind's value, or a writer who may not write it (playtime, achievement progress, sessions and save heads only by the device they name; a `device` entry only by that device; a save node whose id is not the hash of its content) is invalid. Both stay `applied = 0` for good, never take part in a winner, and are reported each pass.

### Library rule

- **Since:** 0.1.0-beta.9
- **Shape:** `game` ops, `""` and `/<field>`
- **Owner:** `merge_game.rs`, `merge_game_doc.rs`
- **Notes:** A record is live when its newest `""` create is newer than its newest `""` tombstone. Each field takes the newest field op newer than the tombstone, or the field's value in the newest create when that is newer; a field tombstone removes it. A field of the local document that no op names is kept, and one whose value only differs in device cache paths (`localPath`, `thumbPath`) is left byte for byte. A refused value (the record would not deserialize, `/title` blank, `/user/*` failing the checks of a local edit) is dropped and reported in `dropped`; the local value stays and the op counts as applied. A record without a valid `canonicalId` or `title` is not stored and is reported in `waiting_games`. A deleted record that has files or a transfer here is not removed: one `""` create of its current fields is appended (`kept_deletes`). Otherwise it is removed with what hangs on it, and its dependent ops become unapplied so that a later create brings them back. A stored record has no install row until something installs it.

### Playtime, achievement and session rules

- **Since:** 0.1.0-beta.9
- **Shape:** `playtime`, `achievement`, `achievementDefinitions`, `session` ops
- **Owner:** `merge_datasets.rs`, `merge_sessions.rs`
- **Notes:** Playtime of a device is merged into its `playtime_totals` row with max of counts, earliest first and latest last (`merge_rows_in`, no op). Achievement progress merges into that device's `achievement_unlocks` row with `AchievementProgress::merge`; it needs no definition. Definitions are the newest list; when the local list says the same without its icon caches, nothing changes. A session of another device is inserted once with its intervals and never counted into the totals; a session row of this device that already exists is left as it is. All four need the game's record here: otherwise the op stays unapplied (`deferred`) and applies in the pass after the record arrives.

### Config profile rule

- **Since:** 0.1.0-beta.9
- **Shape:** `configProfile` ops
- **Owner:** `merge_profiles.rs`
- **Notes:** The newest op per profile id decides: a set puts the profile into `configProfiles` of the game it names (and takes it from any other game); a `""` tombstone removes it. A file with a blob is stored as `sync/<profileId>/<blob>`; one without keeps this record's entry for the same `livePath`, else what the newest earlier op carried for it, else is left out. A profile of a game that is running (Running or Suspended), or a profile for a game not stored here, stays unapplied until `apply_pending` finds otherwise. `note_config_profiles` reads such a file's blob and size from the newest op, so a received profile is not sent back.

### Alias rules

- **Since:** 0.1.0-beta.9
- **Shape:** `alias` ops, `game_aliases`
- **Owner:** `merge_alias.rs`
- **Notes:** After a record is created or its `canonicalId` changes here, the other stored records with the same canonical id (case-insensitive; not `local` or `lapis-tree-v1`) are found; the smallest id (string order) survives and each other gets `{"into": <survivor>}`, unless it already follows it or the pair was split apart (an `apartFrom` in an op of either record, whatever its order). A record's alias is its newest alias op, ignored when its `into` names a record the entity was ever split from. Two devices that both detect it write the same value. Received `alias` ops are applied the same way and reported in `aliased`.

### Save history rules

- **Since:** 0.1.0-beta.9
- **Shape:** `saveNode`, `saveLabel`, `saveHead` ops, `save_conflicts`
- **Owner:** `merge_saves.rs`, `save_conflicts.rs`, `lapis_domain::save_dag`
- **Notes:** A `saveNode` needs no game: it is applied at once and lives in the op log. A `saveLabel` takes the newest value onto every local `save_lineage` row of that node (no op; the game is reported in `changed_games`). Heads are reduced per game (when the record is stored here) over the newest `saveHead` of each device and every valid node of the game: a head that is part of another's history drops out, sibling merge nodes (the same two or more parents) collapse to the newest, and what is left is one history or a conflict. A head or ancestor whose node has not arrived makes the graph `Waiting`: the game's head ops stay unapplied (`deferred`), no conflict is recorded or cleared, and any later pass tries again. A conflict is stored once under `sc_` and 32 hex of the BLAKE3 of the game id and the sorted heads (exact bytes in `lapis-sync.md` §3.6); other conflicts of the game are cleared. One history clears them all. When the single newest node is not this device's own head, a `FastForward { game_id, node, own_head }` is reported: nothing is restored, written or resolved here.

### Settings map rule

- **Since:** 0.1.0-beta.10
- **Shape:** `gameExtensionSettings`, `extensionConfig`, `hostSettings` ops, field `/<key>`
- **Owner:** `merge_settings.rs`, `synced_settings.rs`, `extension_configs.rs`
- **Notes:** Last writer per `(kind, entity, field)`; every op is applied at once (none waits for a record) and no value is checked against a schema, `null` included, so unknown keys pass through. Classification only checks the entity (a game id and a lowercased extension id; a lowercased extension id; a host name) and that the field is one key. `game_settings_changed` and `host_settings_changed` list an entity only when an op applied in the pass is the winner of its field, so an older op reports nothing. For `extensionConfig` the winners are written into the `extension_configs` row (kept for an extension that isn't installed, created under the lowercased id when missing) and the id is in `extension_configs_changed` only when the row changed. A game's settings are kept when the game is deleted. Local writes append the ops with `write_settings_in`; `config_ops_in` gives each top-level key of a pre-existing config row without an op one, at every open.

### Identity rule

- **Since:** 0.1.0-beta.11
- **Shape:** `userKey`, `deviceCertificate`, `deviceRevocation`, and since the second part of 0.1.0-beta.11 `profile` and `identitySettings` (entity: the UserID) and `keyRotation` (entity: the old UserID) (dataset `identity`), `joinRequest`, `joinGrant` (dataset `joinMailbox`); field `""`
- **Owner:** `merge_classify.rs`, `identity_ops.rs` (`apply_identity`)
- **Notes:** Applied when the entity is 1 to 512 bytes and the field is empty; any other field is invalid. Applying marks the op applied and sets `identity_changed` or `join_mailbox_changed`: no table is written, the state is read from the op log (`Store::identity_ops`), as for `device`. The store never checks a signature or a sealed value; the engine verifies on read. Tombstones of the signed kinds (`OpKind::SIGNED_KINDS`) are invalid. Rules (`protocol/v1/lapis-sync.md` §3.9): the newest certificate per device, grow-only revocations, the newest verifying version of a `profile`, `identitySettings` or `keyRotation` per entity (never a tombstone), mailbox records deleted by a tombstone once used. `op_blob_refs` reads `avatar.hash` from the envelope payload of a `profile` op, so the avatar blob syncs and is a GC root (`blob_roots`) and a wanted blob (`wanted_blobs`).

### Media rule

- **Since:** 0.1.0-beta.9
- **Shape:** `/user/{icon,cover,background,logo,screenshots,trailers}` field values
- **Owner:** `lapis_domain::media_ref`, `merge_game.rs`
- **Notes:** `MediaOverride::Local` has an optional `sizeBytes`. In an op value a `Local` named `<gameId>/user/<blob>.<ext>` with a size is the reference `{"blob","sizeBytes","mediaType"}`; one without a size, or any other name, stays a `Local` and receivers drop it (`dropped`). Media types: png `image/png`, jpg and jpeg `image/jpeg`, webp `image/webp`, gif `image/gif`, ico `image/x-icon`. On apply a reference becomes `Local { path: "<gameId>/user/<blob>.<ext>" }` (jpeg arrives as `.jpg`) and the game is reported in `media_changed`; a reference with an unknown media type or a received `Local` is refused and the field is dropped. The file is written from the blob store by the engine (`materialize_media`) once the blob is there, and until then the override names a file that is not present yet. Blobs of `Local` overrides are GC roots.
