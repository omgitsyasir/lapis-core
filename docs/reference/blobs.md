# Blob store

The content-addressed store behind saves and config profiles
([`protocol/v1/lapis-sync.md`](../../protocol/v1/lapis-sync.md) §4). It lives in `lapis-fs`
(`BlobStore`); `lapis-saves` and the engine fill and collect it. Nothing in it is a public engine
method: hosts see its effects through the ops it adds to the [store](store.md) and the files it
holds in the data folder.

## Blobs

### Blob store layout

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** `<data_dir>/blobs/<first 2 hex>/<64 hex>` holds a blob; `<data_dir>/blobs/.incoming/<uuid>` a blob being written
- **Errors:** `BlobCorrupt` when a blob's bytes do not hash to its name, `InvalidBlobName` for a name that is not 64 lowercase hex digits (both `FsError`, code `internal`)
- **Events:** -
- **Example:** `BlobStore::in_data_dir(data_dir).put_file(&path)?` returns `(hex, size)`
- **Notes:** A blob is named by the BLAKE3-256 of its content. It is written once: the bytes go to `.incoming/` and are hashed while they are written, then the file is renamed into place. A blob that exists intact is never rewritten (its modification time is refreshed, which starts its [GC](#blob-gc) grace period over); a damaged one is replaced by the next put of the same content. Reads that matter (`read_verified`, a restore) hash the file again. `receive(path, expected)` takes a file somebody else wrote into `.incoming/`, hashes it, and on a mismatch deletes it and returns `BlobCorrupt`. Older `save-snapshots/<game>/blobs/*` files move into the store at the first open (`adopt`: a file that does not hash to its name stays where it is). The profile folders `config-profiles/<game>/` stay the working copies a swap reads and writes; their bytes are hashed into the store whenever a `configProfile` op is written (`set_config_profiles`, after a session wrote its edits back, and at every open).

### Blob reference

- **Since:** 0.1.0-beta.9
- **Fields:** `blob: String` (64 hex), `sizeBytes: u64`, `mediaType: Option<String>` (omitted when absent)
- **Used by:** `configProfile` op values (`files[]`) and user media fields (`/user/icon`, `cover`, `background`, `logo`, `screenshots`, `trailers`)
- **Example:** `{"blob":"a3f1...","sizeBytes":812}`
- **Notes:** `lapis_domain::BlobRef`. A media override travels as `{"blob","sizeBytes","mediaType"}` and is written back as `Local { path: "<gameId>/user/<blob>.<ext>" }` ([Media rule](merge.md#media-rule)). A copy the engine makes (`set_user_details`) is also put into the blob store and its size recorded; copies made earlier are adopted at open (`adopt_media`), and the files of received references are written from the store at open (`materialize_media`). The blob of every `Local` override is a [GC](#blob-gc) root.

## Save history

### Save manifest

- **Since:** 0.1.0-beta.9
- **Fields:** `files: [{rule, path, size, blake3, category?}]`
- **Used by:** the `manifest` of a [save node](#save-node)
- **Example:** `{"files":[{"blake3":"d09f...","path":"slot1.sav","rule":"{InstallDir}/save","size":1024}]}`
- **Notes:** Stored as a blob in canonical JSON (keys sorted by UTF-8 bytes, no whitespace), files ordered by rule, path, category. `rule` is the snapshot's rule key string (the portable path a location resolves from, or `{EmulatorSaves}` for the emulator folder), not an index: an index shifts when rules are edited. `path` is below the rule's folder, empty when the rule names the file. `category` is `config` or `emulator` and is omitted for saves. Each file is a blob. The `saves:blake3:` fingerprints and `save-snapshots/<game>/snapshots/<hex>.json` are unchanged and still drive restores.

### Save node

- **Since:** 0.1.0-beta.9
- **Fields:** id = BLAKE3 hex of the canonical JSON of `{gameId, manifest, parents}` (parents sorted, without repeats); value `{gameId, parents, manifest, deviceId, savedAt, sizeBytes, playtimeSeconds, reason}`
- **Used by:** `saveNode`, `saveLabel` and `saveHead` ops; `save_lineage.node_id`
- **Example:** `{"kind":"saveNode","entity":"c41e...","field":"","value":{"gameId":"0b7d...","parents":["77aa..."],"manifest":"d09f...","deviceId":"6f1c...","savedAt":"2026-12-15T10:00:05Z","sizeBytes":1048576,"playtimeSeconds":3600,"reason":null}}`
- **Notes:** Every new save this device records locally appends one `saveNode` (once per node id) and, when it is the device's newest save of the game, one `saveHead` `{"node": "<hex>"}` for entity `<gameId>/<deviceId>`; a save that carries a name also appends `saveLabel` `{"label": "..."}`. `parents` is the node of the parent save (`parent_save_id`). All are appended in the transaction that records the save. Saves of other devices or providers get nothing. Received nodes, labels and heads are applied by the merge ([Save history rules](merge.md#save-history-rules)).

## Garbage collection

### Blob GC

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** `SweepReport { kept, deleted, deleted_bytes, failed }` (internal)
- **Errors:** a failed run is ignored and tried again at the next one
- **Events:** -
- **Example:** -
- **Notes:** Mark and sweep, 60 seconds after open and then every 24 hours, on a blocking thread that holds the engine gate; it ends at shutdown. Roots: the manifest of every `save_lineage` row and each device's newest `saveHead` node, every file those manifests list, the files of live `configProfile` values, the blob of every `Local` user media override, and everything the `save-snapshots/*/snapshots/*.json` of older saves name. A blob not in the roots is deleted only when its last write or reuse is 24 hours old or more; `.incoming/` and any other name are never touched. The blobs (and the files of the manifests) that ops refer to which are not yet pushed to every sync instance carrying their dataset, and did not come from it, are roots too (`Store::unpushed_blob_roots`): a blob survives a sweep until every instance has the op, even when nothing else names it. An instance that was removed, or does not carry the dataset, holds nothing back. Space freed by an uninstall (which deletes the history rows) or a removed profile is therefore returned by the next run, not at once.

## Materialising

### Received profile files

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** files `config-profiles/<game>/sync/<profileId>/<blob>`
- **Errors:** a blob that is not in the store yet is counted missing and tried again at the next open
- **Events:** -
- **Example:** a received profile file with stored path `sync/6f1c.../a3f1...`
- **Notes:** `lapis_saves::materialize_profiles` ([merge.md](merge.md#materialize_profiles)) writes them from the blob store at open and prunes `sync/` files no profile names. A swap reads them like any profile copy.
