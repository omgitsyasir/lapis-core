# Lapis sync, v1

How engines on several devices keep one library in step, and how `Remote` and `Service`
extensions plug in. Status: **agreed v1** (P4-core-01..07; contract `p4-sync-remote-service`), implemented from `0.1.0-beta.9`; reference entries
for every name below go into `docs/reference/` with the implementation.

A **device** is one engine with its own data folder and `engine.deviceId` (a UUID). A **remote
instance** (`remoteId`) is one configured transport served by a `Remote` extension; one extension
may serve many (two buckets, one device group). Devices exchange **ops** (one change each) and
content-addressed **blobs**, never rows or files. Every merge rule is commutative, associative and
idempotent, so ops may arrive in any order, any number of times, through any remote.

## 1. Data model split (P4-core-01)

`GameEntity` stays the DTO hosts bind to. In storage it splits into **`GameRecord`** (shared,
synced, keyed by the game's `id`) and **`DeviceInstall`** (this device only, never synced, keyed
by `gameId`). Derived fields are computed after the merge, as today.

| `GameEntity` field | Part | Sync rule |
| :--- | :--- | :--- |
| `id` | record | the entity id; immutable |
| `canonicalId` | record | LWW (§3.1); see also §3.7 |
| `title` | record | LWW |
| `state`, `stateDetail`, `installDir`, `installOrigin`, `installSizeBytes`, `treeHash`, `version` | install | - |
| `availableVersion`, `versionCheck` | install | - (a provider cache; each device asks again) |
| `dlc[]`: `canonicalId`, `name`, `description`, `owned`, `sizeBytes`, `releasedOn` | record | LWW on the whole list, without the install fields |
| `dlc[]`: `installed`, `activeOverride` (and derived `active`) | install | - |
| `sources` | record | LWW |
| `metadata` | record | LWW |
| `artwork` | record | LWW; every image's `localPath`/`thumbPath` is stripped (device cache) |
| `actions` | record | LWW; a received action is **pending** on each device until accepted there (§8) |
| `scripts` | install | - (never synced: a script from another device is code; §8) |
| `roms` | record | LWW |
| `savePaths`, `achievementSources`, `configPaths` | record | LWW per list (portable rules) |
| `suggestedSavePaths`, `suggestedConfigPaths` | install | - (a hint cache; each device asks its own providers) |
| `configProfiles` | own entity `configProfile` | §3.5 |
| `playtime` | own entity `playtime` | §3.2 |
| `overlay` (layers), the overlay binding, `probe`, `processor`; new: accepted action fingerprints (§8) | install | - |
| `capabilities`, `effective`, and new `sync`, `aliases` (§5.1) | derived | never stored, never synced |
| `user.<field>` | record | LWW **per field** (`/user/favorite`, `/user/tags`, ...) |
| `user` media overrides (`icon`, `cover`, `background`, `logo`, `screenshots`, `trailers`) | record | LWW per field; `Local { path }` travels as a blob reference (§4) |

Also synced: achievements (§3.3), play sessions (§3.4), save history (§3.6), devices (§3.7) and, from
0.1.0-beta.11, the user identity (§3.9). Not
synced: stats, diagnostics, transfers, extensions, extension config, settings.

Migration: one `games` row becomes one `game_records` row (the record document) and one
`device_installs` row. Every existing value is written as an op from this device with the HLC of
the migration (§2.2), so a first sync sends the full library.

## 2. Op log (P4-core-02)

### 2.1 Op shape
```json
{"opId":"6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11/0001797328800000-000003","schema":1,
 "hlc":"0001797328800000-000003","deviceId":"6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11",
 "kind":"game","entity":"0b7d9a3c-2f4e-4d61-9a8b-5c3e1f2a4b6d","field":"/user/favorite","value":true}
```

| Field | Type | Meaning |
| :--- | :--- | :--- |
| `opId` | string | `<deviceId>/<hlc>`; unique, as a device's HLC never repeats. Ops are de-duplicated by it |
| `schema` | integer | the op schema; `1` here (§9) |
| `hlc` | string | hybrid logical clock (§2.2) |
| `deviceId` | string | the device that wrote it |
| `kind` | string | entity kind (§3) |
| `entity` | string | entity id within the kind, ≤ 512 bytes |
| `field` | string | JSON pointer into the entity's document; `""` is the entity itself |
| `value` | any | the new value; absent when `tombstone` is set |
| `tombstone` | `true` | optional; the entity (`field: ""`) or the field was deleted |

Limits: an op's JSON ≤ 256 KiB; a batch ≤ 2000 ops and ≤ 4 MiB. Larger content goes in a blob.
A delete is `{..., "kind":"configProfile", "entity":"5a0e...", "field":"", "tombstone":true}`.

### 2.2 Hybrid logical clock

Format: `<wall>-<counter>`, where `<wall>` is Unix milliseconds as 16 decimal digits, zero-padded,
and `<counter>` is 6 decimal digits. String order is clock order.
`0001797328800000-000003` is 2026-12-15T10:00:00.000Z, counter 3.

Each device keeps `(l, c)`, persisted in `records.db` before an op using it is committed.

- **Local op:** `pt = now()`. If `pt > l` then `l = pt, c = 0`, else `c = c + 1`. The op gets
  `(l, c)`. When `c` would pass 999999, take the next millisecond: the wall moves to `l + 1` with `c = 0` logically, without waiting, and a later `pt` catches up.
- **Received op `(lm, cm)`:** `l' = max(l, lm, pt)`; `c'` is `max(c, cm) + 1` if
  `l' == l == lm`, else `c + 1` if `l' == l`, else `cm + 1` if `l' == lm`, else `0`.
- **Skew guard:** a received `lm` more than 5 minutes ahead of `pt` is stored and merged as
  written, but the local clock moves at most to `pt + 5 min`; diagnostic `sync.clockSkew` once per
  device per day.

Total order between two ops: `(hlc, deviceId)` compared as strings; the greater wins.

**What appends ops.** Every engine call or internal path that changes a synced value appends its ops in the **same
SQLite transaction** as the change: adding, editing, deleting a game (`add_*`, `set_*`, metadata
refresh, probe-accepted rules), user details, artwork overrides, config profiles, a play session's
end, playtime totals, achievement reports (IPC, ingest, provider), save snapshots and labels, and
conflict resolution. One call that changes several fields appends one op per field. A write that
leaves a value as it was appends nothing. `apply_changes` and pulled ops never append new ops,
except the re-add and alias ops of §3.1/§3.7.

**Storage.** Table `sync_ops(seq PRIMARY KEY, op_id UNIQUE, hlc, device_id, kind, entity,
field, schema, op /* JSON exactly as received */, from_remote, applied)`; `seq` is local and orders
pushes. A single-row table `sync_clock` holds `(l, c)`, the op device id and the backfill flag. Per remote instance the engine keeps `pushed_seq` and the pull `cursor`.

**Compaction.** An op is removable when (a) a later op replaces it under its kind's rule (§3: LWW on the same
`kind`+`entity`+`field`, or the same `entity` for per-device and per-profile values) and (b) every
remote instance that carries its dataset has `pushed_seq ≥ seq`. Compaction runs after a sync pass
at most once an hour and deletes removable ops. Never removed: tombstones, `session`, `saveNode`
and `alias` ops, and ops this engine cannot apply (§9). `export_changes` from an old version
vector then returns the surviving (latest) ops, which merge to the same state.

## 3. Merge rules per dataset (P4-core-03)
| Kind | `entity` | `field` | Dataset | Rule |
| :--- | :--- | :--- | :--- | :--- |
| `game` | game id | `""`, `/title`, `/metadata`, `/user/<f>`, ... (§1) | `library` | LWW per field |
| `alias` | game id | `""` | `library` | set once (§3.7) |
| `playtime` | `<gameId>/<deviceId>` | `""` | `playtime` | per-device grow-only |
| `achievementDefinitions` | game id | `""` | `achievements` | LWW |
| `achievement` | `<gameId>/<apiName>` | `/devices/<deviceId>` | `achievements` | union, earliest unlock |
| `session` | session id | `""` | `history` | append-only set |
| `configProfile` | profile id | `""` | `configProfiles` | LWW |
| `saveNode` | save id | `""` | `saves` | immutable DAG node |
| `saveLabel` | save id | `""` | `saves` | LWW |
| `saveHead` | `<gameId>/<deviceId>` | `""` | `saves` | per-device LWW, then DAG (§3.6) |
| `device` | device id | `""` | `library` | LWW, own device only |
| `gameExtensionSettings` | `<gameId>/<extensionId>` (id lowercased) | `/<key>` (RFC 6901 token) | `library` | LWW per key (§3.8) |
| `extensionConfig` | `<extensionId>` (lowercased) | `/<key>` | `library` | LWW per key (§3.8) |
| `hostSettings` | host name (`^[a-z][a-z0-9.-]*$`, 1 to 64 bytes) | `/<key>` | `library` | LWW per key (§3.8) |
| `userKey` | user id | `""` | `identity` | LWW; the earliest `createdAtMs` is the key (§3.9) |
| `deviceCertificate` | `<userId>/<deviceId>` | `""` | `identity` | newest certificate per device (§3.9) |
| `deviceRevocation` | `<userId>/<serial>` | `""` | `identity` | grow-only set (§3.9) |
| `profile` | user id | `""` | `identity` | newest version that verifies (§3.9) |
| `identitySettings` | user id | `""` | `identity` | newest version that verifies (§3.9) |
| `keyRotation` | old user id | `""` | `identity` | newest version that verifies (§3.9) |
| `friend` | `<userId>/<field>` | `""` | `friends` | LWW per field (§3.10) |
| `friendToken` | token id | `""` | `friends` | newest version that verifies (§3.10) |
| `invite` | invite id | `""` | `friends` | a used or cancelled version wins (§3.10) |
| `revokedTokens` | user id | `""` | `friends` | newest version that verifies (§3.10) |
| `joinRequest` | request id (lower-case UUID) | `""` | `joinMailbox` | written once, then a tombstone (§3.9) |
| `joinGrant` | request id | `""` | `joinMailbox` | written once, then a tombstone (§3.9) |

An op whose `kind` is unknown, or whose `field` is not allowed for its kind, is kept but not
applied (diagnostic `sync.invalidOp`, once per batch). Winners are taken among the ops the engine
can apply: an op that is kept but not applied never wins. An op that depends on a record (playtime,
achievements, definitions, sessions, config profiles, save heads) waits until the record exists
here; a received delete makes the dependents of the game wait again, so that a later create brings
them back.

### 3.1 Library fields: LWW

For each `(entity, field)` the op with the greatest `(hlc, deviceId)` wins. `field: ""` with a
value creates the record (value: `{}` or the full record document on creation); a `""` tombstone
deletes it. A delete wins over field ops with a lower order; field ops with a higher order are
kept but stay hidden until a later `""` create. A received value that fails validation (§8) drops
that field, not the op: the local value stays. A received game tombstone for a game **installed
here** does not remove it: the engine appends a new `""` create (diagnostic `sync.deleteKept`), so
the install wins.

### 3.2 Playtime: per-device grow-only

The value is one `DevicePlaytime` `{seconds, sessions, firstPlayed, lastPlayed}`. Only the device
named in `entity` writes it; an op whose `deviceId` differs is ignored. Apply is
`PlaytimeLedger::merge` (max of counts, earliest first, latest last). Totals are the sum over
devices, so nothing double counts. `user.playtimeSecondsOverride` stays a separate LWW field.

### 3.3 Achievements: union with earliest unlock

`achievement` values are one device's `AchievementProgress` `{unlockedAt, current, max}`, applied
with `AchievementProgress::merge` into that device's row of `achievement_unlocks`. The shown
progress is the merge of every device's row: unlocked if any device unlocked it, at the earliest
time. Unlocks need no definition (they may arrive first). `achievementDefinitions` holds the whole
list, LWW, with local icon paths forgotten (`forget_local_icons`). An unlock first learnt through
sync does **not** emit `achievementUnlocked` to running games; it emits `gameChanged`.

### 3.4 Play history: append-only set

A `session` is written once the session has ended:
```json
{"gameId":"0b7d...","deviceId":"6f1c...","startedAt":"2026-12-15T09:00:00Z","endedAt":"2026-12-15T10:00:00Z",
 "estimated":false,"appId":"70","intervals":[["2026-12-15T09:00:00Z","2026-12-15T10:00:00Z"]]}
```

Sessions are never deleted and never merged with each other. Only the owning device may write a
session again (to correct an estimated end); between its ops LWW applies. Open and abandoned
sessions are not sent.

### 3.5 Config profiles: LWW

One op per profile holds the whole profile; each file's `storedPath` becomes a blob reference:
```json
{"gameId":"0b7d...","name":"Deck","target":{"type":"device","deviceId":"9e2a..."},
 "files":[{"livePath":"%APPDATA%/Game/settings.ini","blob":"a3f1...64 hex","sizeBytes":812}]}
```

A file whose stored copy does not exist yet carries only `livePath`; receivers keep what they
have for it until a later op carries the blob. Deleting a profile is a `""` tombstone. A profile active (swapped in) here when a newer version
arrives is updated after the swap ends. A received file is stored here as `sync/<profileId>/<blob>`
and written from the blob store; a profile of a running game waits for the game to exit.

### 3.6 Saves: content-addressed DAG

A **save node** is one save state. Its id is the BLAKE3-256 hex of the canonical JSON (keys
sorted, no spaces) of `{gameId, manifest, parents}` with `parents` sorted.
```json
{"kind":"saveNode","entity":"c41e...64 hex","field":"","value":{
  "gameId":"0b7d...","parents":["77aa...64 hex"],"manifest":"d09f...64 hex",
  "deviceId":"6f1c...","savedAt":"2026-12-15T10:00:05Z","sizeBytes":1048576,"playtimeSeconds":3600,"reason":null}}
```

`manifest` is a blob: canonical JSON `{"files":[{"rule":"{InstallDir}/save","path":"slot1.sav",
"size":1024,"blake3":"<hex>"}]}`, files ordered by `rule`, `path`, `category`; each file is a blob.
`rule` is the snapshot's rule key string (the portable path a save location resolves from, or
`{EmulatorSaves}` for the emulator folder) and not an index into the rule lists, because an index
shifts when rules are edited and has no slot for the emulator folder. An optional `"category"`
(`"config"` or `"emulator"`) is present for files that are not saves. `playtimeSeconds` is the
device's playtime for the game when it saved (for the conflict dialog and the snapshot browser).
Nodes never change.

Value shapes of the other two kinds:
| `kind` | `entity` | `value` |
| :--- | :--- | :--- |
| `saveLabel` | the node id | `{"label": "Before the boss"}`; `{"label": null}` takes the name away (a value, not a tombstone) |
| `saveHead` | `<gameId>/<deviceId>` | `{"node": "<64 hex>"}`: the node each device's live saves are at, written only by that device |

`saveLabel` is LWW per node.

**Heads.** For one game, take every device's `saveHead`, drop any head that is an ancestor of
another (or equal to it). A node whose ancestry is not fully known yet makes the game wait; no
conflict is raised on partial data (nodes are pushed before heads, §6.6).

- **One head left:** fast-forward. On a device where the game is installed and not running, and
  whose live saves still equal its own head (no change since its last snapshot), the engine
  restores the new head through the existing restore path (with its safety copy), then writes its
  own `saveHead`. If the live saves changed, it snapshots them first: that new node is a second
  head, and so a conflict.
- **Several heads left:** a **conflict**. Its id is `sc_` + the first 32 hex of BLAKE3 of
  `gameId` and the sorted head ids joined by `\n`, so every device names it the same: the hashed
  bytes are the game id in lowercase hyphenated form, then `\n` and a head id for each head in
  sorted order, with no trailing newline (`<gameId>\n<head1>\n<head2>`). It is listed
  by `list_conflicts` and emits `conflictDetected` once per device. Nothing is restored until it
  is resolved.

**Resolving** (`resolve_conflict`) writes a merge node whose `parents` are all the conflict's
heads, then moves this device's head to it:
| `choice` | Merge node's `manifest` | Also |
| :--- | :--- | :--- |
| `keepLocal` | this device's head's | - |
| `keepRemote` | the other head's (the newest by `savedAt` when there are several) | restored to disk |
| `keepBoth` | this device's head's | every other head stays in the history with `conflict: true` and label `"<device name>, <savedAt>"`, restorable later |

Heads with the same set of two or more parents are sibling merge nodes and count as one: the one
with the greatest `(hlc, deviceId)` of its `saveNode` op stands for them. A game whose head or
any ancestor of a head has no `saveNode` op here yet is **waiting**: the game's `saveHead` ops stay
unapplied and no conflict is recorded or cleared until the node arrives. A game that has no
record here waits for the record too. A fast-forward is only reported to the host as a candidate
(the new head and this device's own); the engine that merges does not restore anything.

Because the merge node has every head as a parent, the conflict disappears on every device that
receives it. Two devices resolving the same conflict at once write two merge nodes with the same
parents; such siblings are not a new conflict: the one whose op has the greater `(hlc, deviceId)`
wins automatically.

Existing save history migrates into nodes from this device (`parent_save_id` becomes `parents`),
and its newest state becomes this device's `saveHead`.

### 3.7 Two records for one game

Two devices may add the same game separately and get two ids. Records are merged **only on
provider ids**: when a record arrives whose `canonicalId` equals (case-insensitive) that of a
different live record, and its namespace is not a host-made one (`local`, `lapis-tree-v1`), the
record with the smaller id (string order) survives and the engine appends `{"kind":"alias",
"entity":"<larger id>","field":"","value":{"into":"<smaller id>"}}`. Host-made ids never alias.
An alias is a view: rows keep their own game id and reads follow the alias, so ops naming the
alias id show on the survivor, and `split_alias` (§5.1) undoes it on every device by writing
`{"into": null, "apartFrom": "<survivor>"}` (LWW). A pair split apart is never merged again: an `apartFrom` in an alias op of either
record, whatever its order against a racing `into`, keeps them apart. The survivor is the smallest
id among the live records of the group. **Display rule:** reads show a group as its survivor
(`GameEntity.aliases` lists the others), unless only an alias of the group is installed on this
device, in which case that record is shown; a record installed here is never hidden. Playtime,
play sessions and achievements are the union over the group, and `game(alias_id)` returns the
group's game.

**Devices.** `device` values are `{"name": "Living room PC", "os": "windows", "lastSyncAt": "..."}`,
written by that device only (`set_device_name`, the OS at open, `lastSyncAt` at most hourly), or
tombstoned by `forget_device` elsewhere. `devices()`, conflict sides, save nodes and per-device
playtime show the name.

### 3.8 Settings maps: LWW per key

Since 0.1.0-beta.10. Three kinds carry a map of settings, one op per key: a game's settings for an
extension (`gameExtensionSettings`), an extension's non-secret config (`extensionConfig`) and a
host's own settings (`hostSettings`). The `field` is one RFC 6901 reference token: `/` and the key
with `~` written `~0` and `/` written `~1`, so the key `a/b` is `/a~1b`. A key is 1 to 128 bytes;
the empty key has no field and never syncs. For each `(kind, entity, field)` the op with the
greatest `(hlc, deviceId)` wins: a `Set` winner is a key with that value, a `Tombstone` winner is
a key that is not there. `null` is a value, not a removal. A write changes the map by ops for
the keys that were added or changed and tombstones for the keys that were removed, never for an
equal key.

- Received values are never checked against a schema: a newer build may know keys, or accept
  values, that this one doesn't. Such a key is kept, synced onward and given to hosts as it is
  (version skew, §9). Only a local write is checked, and only for the keys it changes.
- `gameExtensionSettings` needs no record of the game: the map is read from the ops, and it is
  kept when the game is deleted and comes back with a create of the same id. Aliases don't move
  it.
- `extensionConfig` carries the non-secret keys only: secrets never leave the device. A
  received config is kept for an extension that isn't installed and applies once it is.
- `hostSettings` hold at most 256 keys and 16 KiB per value as JSON. The host decides which keys
  it syncs and whether the user may switch that off; core never reads them.
- A pre-0.1.0-beta.10 peer keeps these kinds as unknown ones: it stores them, doesn't apply
  them and forwards them (§9).

### 3.9 Identity and the join mailbox

Since 0.1.0-beta.11. Five kinds carry a user's identity, and three more (`profile`,
`identitySettings`, `keyRotation`, below) carry the documents the user publishes (`protocol/v1/lapis-identity.md`). The
store keeps them like any op and applies them by marking them applied; what they mean is read from
the op log by the engine, which checks every signature and skips an op that does not verify.

- `userKey` (entity: the UserID) holds the public key and `createdAtMs`. If several differ, the
  earliest `createdAtMs` among those that count is the key (`lapis-identity.md` §5).
- `deviceCertificate` (entity `<userId>/<deviceId>`) holds a signed envelope. Per device the
  newest certificate (greatest `issuedAtMs`, then the larger serial) is live, unless its serial is
  revoked.
- `deviceRevocation` (entity `<userId>/<serial>`) holds a signed envelope. Revocations only grow:
  tombstones of the identity kinds (`userKey`, certificates, revocations) are refused, a revoked
  serial stays revoked, and a reader takes, per entity, the newest version that verifies: an op
  that does not verify never hides a signed one.
- `joinRequest` and `joinGrant` (entity: the request id) are mailbox records. A device deletes the
  ones it wrote, with a tombstone, once they are used or expired. A mailbox record never holds a
  secret in the clear: the one-time key that opens a grant stays on the joining device and the user
  key in a grant is sealed to it.
- `profile` (entity: the UserID), `identitySettings` (entity: the UserID) and `keyRotation`
  (entity: the old UserID) hold a signed envelope (`lapis-identity.md` §8 to §14). They are signed
  kinds like the three above: a tombstone is refused, and a reader takes, per entity, the newest
  version that verifies. A `profile` op that names an avatar refers to a blob (§4).
- All eight take `field: ""`; any other field makes the op invalid. A tombstone is the delete of a
  mailbox record.
- Datasets: `identity` and `joinMailbox`. Since 0.1.0-beta.12 neither is synced (§6.8), and
  neither is ever in a list a user or a manifest chooses.
- A pre-0.1.0-beta.11 peer keeps these kinds as unknown ones: it stores them, doesn't apply them
  and forwards them (§9).

### 3.10 Friends

Since 0.1.0-beta.12 the `friends` dataset is not synced (§6.8): these ops stay on their device.

Since 0.1.0-beta.12. The `friends` dataset holds who the user's friends are. It is private (§6.8).

- `friend` is unsigned. Its entity is `<userId>/<field>`, where `field` is `state`, `nickname`,
  `addedAtMs`, `deviceList`, `certificate`, `tokenForThem`, `tokenFromThem`, `publicKey`,
  `pairTransport`, `blocked`, `deferredUntilMs`, `deferredTransports`, `helloAtMs` or
  `rotatedAtMs` (`lapis-identity.md` §16.1), and each entity is last-writer-wins on its own, so
  two devices that change different fields both keep their change. A tombstone clears the field;
  a user with neither `state` nor `blocked` has no record. Removing a record writes a tombstone
  for every field but the ones §16.1 keeps. A value without the field's shape, or an entity of
  another form, makes the op invalid; a field this build does not know is held back like an
  unknown kind (§9).
- `friendToken` (entity: the token id), `invite` (entity: the invite id) and `revokedTokens`
  (entity: the issuer's UserID) hold signed envelopes. They are signed kinds like those of §3.9:
  a tombstone is refused, and a reader takes, per entity, the newest version that verifies. For
  `invite` a verified `used` or `cancelled` version wins over every `open` one, whatever their
  versions.
- A peer older than 0.1.0-beta.12 keeps these kinds as unknown ones (§9).

## 4. Blob store (P4-core-04)

A blob is named by the BLAKE3-256 of its **plaintext** content, 64 lowercase hex digits, no
prefix. It is immutable; the same bytes are one blob everywhere. A blob synced in v1 is at most
256 MiB (or the instance's `remote.maxBlobBytes`); a larger one stays local and is not pushed to
that instance (`sync.blobTooLarge`).

```text
<data_dir>/blobs/<first 2 hex>/<64 hex>        content
<data_dir>/blobs/.incoming/<uuid>              a blob being written: hashed, then renamed in
```

Snapshots, config profile copies and user media overrides all store their bytes here (migration
moves `save-snapshots/<game>/blobs/*`, which are already BLAKE3-named, and hashes the others;
user media overrides are adopted at open). Config profile copies also stay as the
working copies a swap reads and writes under `config-profiles/<game>/`; their bytes are hashed
into the store whenever a `configProfile` op is written. A
blob written locally is verified by hashing while writing; a blob received is hashed again before
the rename, and a mismatch is discarded (`sync.blobCorrupt`).

**References.** A value that pointed at an engine file carries `{"blob": "<hex>", "sizeBytes": n}` and, for media,
`"mediaType": "image/png"`. On apply, the engine materialises it (for example
`MediaOverride::Local { path: "<gameId>/user/<hex>.png" }`) once the blob is present; until then
the field shows as missing and the blob is fetched by the next pass.

A `Local` user media override is sent as a reference only when its file is a blob copy: its path
is `<gameId>/user/<blob>.<ext>` and its `sizeBytes` is known. The media types are `image/png`
(png), `image/jpeg` (jpg, jpeg; received as `.jpg`), `image/webp`, `image/gif` and `image/x-icon`
(ico). A `Local` without `sizeBytes`, or named otherwise, travels as it is and receivers drop the
field (§8); a reference with another media type is dropped the same way.

**Avatar blobs.** Since 0.1.0-beta.11 a `profile` op (§3.9) names the avatar of the user's profile:
the `avatar.hash` in the payload of its envelope is the blob. The name is read without verifying
the signature, as it is only a reference: the blob is checked by its hash on arrival and by the
image header check (`lapis-identity.md` §12) before it is used. Every own device fetches these
blobs, so a newly joined device has the avatar. Friends' avatars are never blobs of an op: they
arrive as chunks and are kept in the blob store without an op.

**What is fetched.** A device fetches the blobs of: save heads (and their manifests) of games installed here, the
config profiles of those games, user media of every game, and the avatar blobs named by the
user's own `profile` ops. Applied ops emit `gameChanged`. A device may keep more by its
setting `sync.keepAllBlobs` (an always-on device keeps everything). Other blobs are fetched on
demand (restoring an older save, opening a profile).

**Garbage collection.** Mark and sweep, at open (after 1 min) and daily. Roots: every save node kept by the
local save history retention, every device's head for games installed here, live config profiles,
media overrides in live records, the avatars of every own `profile` op and of every friend, blobs referenced by ops not yet pushed to every remote (from
P4-core-06, when remotes exist), and `.incoming/`. A blob that is reused or written again starts
its 24 hours over. Unmarked blobs older than 24 hours are deleted. The engine never asks a remote to
delete a blob in v1.

## 5. Engine API (P4-core-05)

All are `async` on `LapisEngine`, return `Result<_>` with the codes in §5.4, and are listed in
`docs/reference/engine/sync.md`.

### 5.1 Sync, devices, saves across devices
| Method | Result |
| :--- | :--- |
| `sync_status()` | `SyncStatusDto` |
| `export_changes(since: VersionVector, limit: Option<u32>)` | `ChangeBatch` |
| `apply_changes(batch: ChangeBatch)` | `ApplyReport` |
| `list_conflicts(game_id: Option<Uuid>)` | `Vec<SyncConflictDto>` (wire shape `ConflictDto` below; the Rust type is named apart from the extension registry's `ConflictDto`) |
| `resolve_conflict(id: &str, choice: ConflictChoice)` | `ResolveResult { saveId }` |
| `sync_now(remote_id: Option<&str>)` | `SyncPassReport` (when every pass started has ended) |
| `devices()` | `Vec<DeviceDto>` |
| `set_device_name(name: &str)` | `()` |
| `forget_device(device_id: &str)` | `()` |
| `save_nodes(game_id: Uuid)` | `Vec<SaveNodeDto>` (newest first) |
| `fetch_save(game_id: Uuid, save_id: &str)` | `()` (when every blob of the node is local) |
| `split_alias(alias_id: Uuid)` | `GameEntity` (the record that was merged away, now apart) |
| `pending_actions(game_id)`, `accept_actions(game_id, ids)`, `reject_actions(game_id, ids)` | §8 |

`VersionVector` is `{"<deviceId>": "<hlc>"}`: the newest op per device already held; `{}` means
everything. `batchId` is a lowercase UUID. `export_changes`/`apply_changes` let a host carry ops
without a `Remote` (tests, a custom transport); blobs then move only through remotes. `deferred`
counts ops kept but not applied (newer schema, unknown kind, waiting for ancestry). A batch with
any malformed op, another op schema, over 2000 ops or over 4 MiB is refused whole (`sync.invalidBatch`)
and nothing is stored; ops that a merge finds invalid (`sync.invalidOp`) are counted in `deferred`.

`initialPullDone` (since 0.1.0-beta.11) has a key for every dataset of §3, `true` once a full pass
pulled from an instance that carries it and ended Ok, on this device; `initialSyncComplete` (§5.3) is
sent once ever for each. It is kept device-locally (`sync.initialPull`); a device upgraded from
an older build starts with every value `false` and sets them at its next full pass. A pass that
was refused at the status call, or failed while pulling, sets nothing.

```json
// ChangeBatch
{"batchId":"2d9c6b1e-0a43-4f7e-8b52-1c0d9e7f3a21","schema":1,"ops":[ ... ],
 "next":{"6f1c...":"0001797328800000-000003"},"more":false}
// ApplyReport
{"applied":12,"duplicates":3,"deferred":1,"conflicts":["sc_0f3a..."],"missingBlobs":2}
// SyncStatusDto
{"state":"idle","deviceId":"6f1c...","clock":"0001797328800000-000003","pendingOps":0,
 "lastSyncAt":"2026-12-15T10:00:09Z","conflicts":0,"missingBlobs":0,
 "initialPullDone":{"library":true,"playtime":true,"achievements":true,"history":true,"configProfiles":true,"saves":true},
 "remotes":[ /* RemoteDto */ ]}
// ConflictDto
{"id":"sc_0f3a...","dataset":"saves","gameId":"0b7d...","detectedAt":"2026-12-15T10:00:09Z",
 "sides":[{"side":"local","saveId":"c41e...","deviceId":"6f1c...","deviceName":"Desk PC","savedAt":"2026-12-15T09:58:00Z","sizeBytes":1048576,"playtimeSeconds":3600},
          {"side":"remote","saveId":"9b02...","deviceId":"9e2a...","deviceName":"Deck","savedAt":"2026-12-15T09:40:00Z","sizeBytes":1047552,"playtimeSeconds":2400}]}
// DeviceDto
{"deviceId":"9e2a...","name":"Deck","os":"linux","isThisDevice":false,"lastSeenAt":"2026-12-15T09:40:00Z","lastSyncAt":"2026-12-15T09:41:00Z","via":["3c1d..."]}
// SaveNodeDto
{"saveId":"9b02...","parents":["77aa..."],"deviceId":"9e2a...","deviceName":"Deck","savedAt":"2026-12-15T09:40:00Z",
 "label":null,"reason":null,"sizeBytes":1047552,"playtimeSeconds":2400,"conflict":false,"isHead":true,"headOf":["9e2a..."],"blobsLocal":false}
// GameEntity.sync (derived, never stored)
{"state":"pending","lastSyncedAt":"2026-12-15T09:41:00Z","pendingOps":3}
```

- `SyncStatusDto.state`: `disabled` (no instance), `idle`, `syncing`, `offline`, `error`; `remotes`
  holds each `RemoteDto` with its last `status`, including `usedBytes`/`quotaBytes`.
- `SaveNodeDto.conflict` is true for a node that is a parent of a merge node whose manifest
  differs from it (a side that lost), and for a local state a restore set aside.
- `resolve_conflict` keeps as `local` this device's own head, else (this device has no head
  among the conflict's) the newest head by `savedAt`; `keepRemote` is then the newest of the
  others. `keepRemote` on a game that is not installed here only records the merge node.
- `set_device_name` trims the name and takes 1 to 128 bytes without control characters, else
  `sync.invalidDeviceName`. `EngineError` gains `data: Option<Value>`, serialized only when set
  (`sync.blobMissing`: `{"retryable"}`; `sync.remoteFailed`: `{"code"}`).
- `ConflictChoice` is `keepLocal`, `keepRemote` or `keepBoth` (§3.6); refused while the game runs
  (`game.running`). `playtimeSeconds` is that device's playtime for the game when it saved.
- **Devices.** `devices()` lists every device with a live `device` record, this one first.
  `lastSeenAt` is the wall time of its newest op held here; `lastSyncAt` is what it last wrote in
  its record (it updates it at most once an hour); `via` lists the instances its ops came
  through. `forget_device` tombstones another device's record so it stops showing (its data
  stays); the device reappears if it writes again. Forgetting this device is `sync.thisDevice`.
  Changes emit `devicesChanged`.
- **Per-game state.** `GameEntity.sync` is `notSynced` (no instance carries the game's datasets),
  `synced`, `pending` (local ops not yet pushed to every instance; `pendingOps` counts them),
  `syncing`, or `conflict`. It is recomputed from the op log, so it survives a restart, and its
  changes emit `gameChanged`.
- **Saves across devices.** `save_nodes` lists the game's DAG nodes from every device.
  `blobsLocal` says whether the manifest and every file are here. `restore_saves` of a node that is
  not local fetches it first (events `saveFetchProgress {gameId, saveId, bytesDone, bytesTotal}`);
  `fetch_save` does only that. If no instance can deliver a blob: `sync.blobMissing`, with
  `data.retryable` true when one answered `remote.blob-unavailable`.
- **Playtime per device.** `PlaytimeLedger.devices` is keyed by `deviceId` (join with
  `devices()`). `playtime_days` gains `device_id: Option<&str>`; by default it counts the synced
  sessions of every device.
- **Aliases.** `GameEntity.aliases` (derived) lists ids merged into the game (§3.7).
  `split_alias(alias_id)` writes `{"into": null, "apartFrom": "<survivor id>"}` for the alias, so
  the two records show apart on every device and are never merged again.

### 5.2 Remote instances and extension calls
| Method | Result |
| :--- | :--- |
| `add_remote(extension_id, config: Value, name: Option<String>)` | `RemoteDto` |
| `update_remote(remote_id, config: Value)` | `RemoteDto` |
| `rename_remote(remote_id, name: &str)` | `RemoteDto` |
| `set_remote_datasets(remote_id, datasets: Vec<Dataset>)` | `RemoteDto` |
| `set_remote_private_datasets(remote_id, on: bool)` | `RemoteDto` (since 0.1.0-beta.11; §6.8) |
| `remotes()` | `Vec<RemoteDto>` |
| `remove_remote(remote_id)` | `()` |
| `extension_call(id, method, params: Value)` | `Value` |
| `extension_processes()` | `Vec<ExtensionProcessDto>` (`{id, kind, state, restarts, message?}` of every running or failed process) |

```json
// RemoteDto
{"remoteId":"3c1d7f52-9b6e-4d0a-a1f8-2e7c5b9d0f44","extensionId":"example-remote-store",
 "name":"My bucket","datasets":["library","playtime","achievements","history","configProfiles","saves"],
 "config":{"bucket":"games","region":"eu-west-1","accessKeyId":"AKIA..."},
 "secretsSet":["/secretAccessKey"],"secretStoreAvailable":true,"lastSyncAt":null,
 "status":{"state":"ok","usedBytes":104857600,"quotaBytes":5368709120}}
```

- `add_remote` checks the extension is an enabled `Remote` (and under `remote.maxInstances`),
  validates `config` against `remote.instanceSchema` (the `configSchema` subset and rules; secret
  pointers may sit in nested objects), picks a UUID `remoteId`, stores the config **without**
  `format: "secret"` fields in table `sync_remotes` and the secrets in the keychain (service
  `lapis-extension/<id>`, account `/remotes/<remoteId><pointer>`), sends `configure`, then
  `status`, and returns the instance with that first status. Only a `configure` error fails the
  add (nothing is kept): `remote.invalid-config` becomes `sync.invalidRemoteConfig` with
  `data.paths` (JSON pointers of the bad fields). `authRequired` or `locked` is a normal result.
  When the extension's process cannot be started the add fails with `extension.notRunning` and
  nothing is kept.
- `name` is the user's display name for the instance, 1–128 bytes, default the extension's name;
  it is shown over games (§5.5), so hosts must not fill it with config values. An invalid name
  or dataset list (`rename_remote`, `set_remote_datasets`, `add_remote`) is refused with
  `sync.invalidRemoteConfig` and `data.paths` `["/name"]` or `["/datasets"]`.
- `RemoteDto.status` is the sidecar's own while its process runs. While none runs it is
  `{state: "error", code}` with `extension.disabled` (the extension is disabled),
  `extension.crashLoop` (it failed for good) or else `extension.notRunning`. It is never stored.
- `update_remote` follows `set_extension_config`'s secret rules (string sets, `null` clears,
  absent keeps) and sends `configure` again. `datasets` default to all the extension supports.
  `secretStoreAvailable` is as in `extension_config`.
- `remove_remote` sends `forget` (best effort) and deletes the instance's keychain entries, row,
  cursor and counters; the process stops with the extension's last instance. Uninstalling the
  extension removes all its instances the same way. Data on the remote stays there: in v1 remotes only grow, and `status`
  reports their usage. The sidecar method name `compact` is reserved for a later version.
- `extension_call(id, method, params)` sends one request to the running sidecar of extension `id`
  (starting it if enabled) and returns its `result`. For a `Remote`: `authorize`, `test`,
  `unlock`, `lock`, `status` (all with `params.remoteId` naming an instance of that extension) and
  methods starting with `x.` (`remoteId` optional); the sync methods are the engine's. For a
  `Service`: any method but `initialize`, `shutdown` and names starting `$/`. Params and results
  are never logged or stored. Time limit: 60 s. Beyond that:
  - `params` must be an object (`null` is read as `{}`); a method name is 1 to 128 bytes without
    control characters. Anything else is `extension.callNotAllowed` and nothing is sent.
  - A `remoteId` that is not an instance of extension `id` is `sync.remoteNotFound`; a missing
    one (for the five named methods) is `extension.callNotAllowed`.
  - A `Remote` started for an `extension_call` that has no instance (an `x.*` call) runs until
    it is disabled, uninstalled, updated or the engine shuts down.
  - The members of the host's params (`set_extension_host_params`) are merged into `authorize`
    called this way, as into the engine's own (they win over same-named members of `params`).
  - A successful `unlock`, `lock` or `test` makes the engine ask `status` of that instance
    (best effort) and store it; a `status` result is stored like a `statusChanged`.
  - An answer (result or error) to a call naming an instance ends that instance's wait for the
    user (§6.6).

### 5.3 Events
| Event | Payload |
| :--- | :--- |
| `syncStateChanged` | `{state, remoteId?, gameIds?, datasets?, error?: {code, message}}`; `state`: `syncing`, `synced`, `idle`, `offline`, `error`, `authRequired`, `locked`, `degraded` |
| `conflictDetected` | `{conflictId, dataset: "saves", gameId}` |
| `conflictResolved` | `{conflictId, gameId, saveId, byDeviceId}` |
| `initialSyncComplete` | `{dataset}` (since 0.1.0-beta.11: the first full pull of that dataset finished on this device; once ever per dataset; `sync_status().initialPullDone`) |
| `identityChanged` | `{state: none\|ready}` (since 0.1.0-beta.11, `lapis-identity.md`) |
| `remotesChanged`, `devicesChanged` | `{}` (an instance or device was added, changed, removed) |
| `saveFetchProgress` | `{gameId, saveId, bytesDone, bytesTotal}` |
| `extensionNotification` | `{id, method, params}` (§7) |
| `extensionProcessChanged` | `{id, state: starting\|running\|backoff\|failed\|stopped, restarts, message?}` |
| `gameExtensionSettingsChanged` | `{gameId, extensionId}` (since 0.1.0-beta.10: a game's settings for an extension changed here, or a received op for one won) |
| `hostSettingsChanged` | `{host}` (since 0.1.0-beta.10: a host's settings changed here, or a received op won) |
| `extensionConfigChanged` | `{id}`; since 0.1.0-beta.10 also when a merge changed the stored config of an installed extension, after which its running process is restarted |

### 5.4 Error codes
| Code | Meaning |
| :--- | :--- |
| `sync.remoteNotFound` | no instance with that `remoteId` |
| `sync.notARemote` | the extension is not of kind `Remote`, is disabled, or has `maxInstances` instances |
| `sync.invalidRemoteConfig` | `config` fails `instanceSchema` or `configure`; `data.paths` lists the fields |
| `sync.conflictNotFound` | unknown or already resolved conflict |
| `sync.blobMissing` | a resolution, restore or fetch needs a blob no instance delivered |
| `sync.invalidBatch` | `apply_changes` batch over the limits or not an op batch |
| `sync.remoteFailed` | a sync pass failed; `error.code` is the remote's code, unchanged |
| `sync.thisDevice` | `forget_device` named this device |
| `sync.invalidDeviceName` | `set_device_name` got an empty or too long name, or one with control characters |
| `sync.notAnAlias` | `split_alias` named a game that was not merged |
| `sync.actionNotPending` | `accept_actions`/`reject_actions` named an action that is not pending |
| `launch.actionPending` | the action came from another device and is not accepted here (§8) |
| `extension.notRunning` | the sidecar could not be started, or stopped during the call |
| `extension.callNotAllowed` | that method may not be called through `extension_call` |
| `extension.callFailed` | the sidecar answered an error; `data` holds its `{code, message, data}` |
| `extension.callTimeout` | no answer within the time limit |
| `extension.protocolMismatch` | `initialize` answered a `protocolVersion` the engine does not know |
| `extension.noGameSettings` | `set_game_extension_settings` for an extension that declares no `gameSettingsSchema` |
| `extension.invalidGameSettings` | a changed game setting fails `gameSettingsSchema`, or is not one of its properties; `data.paths` lists the JSON pointers |
| `settings.tooLarge` | host settings over 256 keys (`data.paths: ["/"]`) or a value over 16 KiB (`["/<key>"]`) |
| `settings.invalid` | a host name outside `^[a-z][a-z0-9.-]*$` (`["/host"]`), or a key that is empty, over 128 bytes or has a control character (`["/<key>"]`) |

Diagnostics: `sync.blobCorrupt` (a received blob did not hash to its name), `sync.blobTooLarge`
(a blob over an instance's limit is not pushed there), `sync.invalidOp`, `sync.clockSkew`,
`sync.deleteKept`, `sync.unsafeValueDropped`, `sync.actionsPending`,
`extension.notificationDropped`, `extension.crashLoop`. `extension.notFound`,
`extension.disabled`, `extension.secretStoreUnavailable` and `game.running` keep their meaning.

**Capabilities.** `CapabilityContext.sync_remote` is true when at least one remote instance of an
enabled `Remote` extension exists (its `configure` succeeded) and carries `saves`. `can_sync_saves`
is then true for games installed here, as before. Server flags are unchanged (P2-core-02).

### 5.5 IPC notifications for a run (IPC 1.2, additive; `protocolVersion` stays 1)

A running game's own connections receive, for **that game only**:

```
< {"jsonrpc":"2.0","method":"syncStateChanged","params":{"state":"synced","dataset":"saves","remote":"My bucket"}}
< {"jsonrpc":"2.0","method":"syncStateChanged","params":{"state":"error","dataset":"saves","code":"remote.auth-required"}}
< {"jsonrpc":"2.0","method":"conflictDetected","params":{"dataset":"saves","conflictId":"sc_0f3a..."}}
```

| Param | |
| :--- | :--- |
| `state` | `syncing`, `synced`, `error` or `offline` (`authRequired`, `locked` are sent as `error`; `degraded` as `synced`) |
| `dataset` | `library`, `playtime`, `achievements`, `history`, `configProfiles` or `saves` |
| `remote` | the instance's display name (`RemoteDto.name`, ≤ 128 bytes); never a URL, path or config value |
| `code` | with `error` only: the stable code (`remote.*`, `sync.*`); never raw text |

Each is left out when not known, never `null`. `syncStateChanged` is sent only on a change of
`state` per `dataset` (no repeated `syncing`), at most one per second per connection and
dataset (a state inside the second is held and sent when it ends, replacing the one held); the
final state of a pass is always sent, and what is held goes out before the connections close. Both may arrive during the run.
The engine always sends `dataset` in `syncStateChanged`, never leaves it out; a consumer that meets
a notice without one treats it as not about saves.

**On arrival** (IPC 1.3, Since 0.1.0-beta.10). A connection that has just said `hello` is told,
right after the answer and before any other notification, the current `syncStateChanged` of each
dataset of its run whose last told state is `syncing`, `error` or `offline`, in the order of the
dataset names. A `synced` dataset is the quiet default and is not told. Each counts as a send in
the once-a-second limit of its run and dataset. A companion that connects in the middle of a pass
thereby sees it.

**After exit.** The post-exit save sync (§6.6) is part of the clean-up after the game; it is
capped at **10 s** from the game's exit. Within it the run's connections may receive
`syncStateChanged` for `saves` (`syncing`, then `synced`, `error` or `offline`) and
`conflictDetected`; nothing else is sent after exit. The connections close when the clean-up ends.
A sync still running at the cap continues in the background, reported only by engine events.

**Companion timing** (replaces the 5 s rule of [lapis-companion.md](lapis-companion.md)
§Lifecycle): a companion is kept at least 5 s after the run's connections close when they close
within 10 s of the game's exit (the post-exit sync is capped at 10 s), and is killed no later than
15 s after the exit; a clean-up past 10 s shortens the time after the close, to none past 15 s. Without a post-exit sync the connections close as before, so
the deadline is unchanged in practice.

## 6. `Remote` sidecar protocol (P4-core-06)

### 6.1 Manifest
```json
{"schemaVersion":2,"id":"example-remote-store","kind":"Remote","provides":["remote:store"],
 "entryPoints":["bin/remote.exe"],"platforms":["windows"],
 "remote":{"protocol":1,"datasets":["library","playtime","achievements","history","configProfiles","saves"],
   "maxInstances":8,"maxBlobBytes":268435456,
   "instanceSchema":{"type":"object","required":["bucket"],"properties":{"bucket":{"type":"string"},
     "secretAccessKey":{"type":"string","format":"secret"}}}}}
```

A package has exactly **one** `kind` (an extension that also acquires games ships its Remote as a
second package). Optional: `remote.datasets` (default all), `maxInstances` (default unlimited),
`maxBlobBytes` (default and maximum 256 MiB). `remote`/`service` join the schema with the code.

Since 0.1.0-beta.11: optional `remote.encryption`, `"none"` (default) or `"endToEnd"`. A manifest
declares `endToEnd` only when every instance encrypts before anything leaves the device (a store
remote that requires `unlock`, or a peer-to-peer device group). It decides whether the private
datasets may be pushed to its instances (§6.8). `remote.datasets` may not list `identity` or
`joinMailbox`: they are implicit, and a manifest that lists one is refused (`remote.datasets can't
list 'identity'`). When absent, `remote.datasets` means the six selectable datasets.

Since 0.1.0-beta.12: `remote.encryption` may be `"perInstance"`, for a remote whose instances
differ (a store whose own format file decides whether it is encrypted). Each instance then says in
its `status` (§6.4) what it is: `encryption: "endToEnd"` once it has verified that its format
encrypts, else `"none"` or nothing. Core counts it as `none` until its **latest** status says
`endToEnd`, so the sidecar puts `encryption` into every `status` result and `statusChanged` once it
knows it, and should not report `ok` before. For such a remote the per-instance opt-in
`syncPrivateDatasets` has no effect (§6.8). For a manifest of `none` or `endToEnd` the member is
ignored.

### 6.2 Process model: long-lived

One process per enabled `Remote` extension, serving all its instances; every instance call names
its `remoteId`. It is started when the extension has an instance (or for an `extension_call`) and
runs until the extension is disabled, its last instance is removed, or the engine shuts down. Why
not one process per operation, as other sidecars: an OAuth loopback flow lives between
`authorize` and `authorized`; an unlocked key is held between calls (it may also be kept in the
keychain, §6.7); a peer-to-peer remote holds a subscription to learn of peers' pushes
(`remoteChanged`); and a pass makes many small calls that reuse connections and tokens.

The environment, working directory, data folder, `LAPIS_EXTENSION_CONFIG`,
`LAPIS_EXTENSION_SECRETS` (extension-level secrets only) and kill-tree rules are those of
[lapis-extension-sidecar.md](lapis-extension-sidecar.md), plus `LAPIS_EXTENSION_KIND=Remote`.
Since those are read at start, **a change of the extension's config or secrets restarts the
process** (`shutdown`, then `initialize` and every `configure`). Facts a host knows (an address,
a socket path) reach the extension through its `configSchema`, never as files in its data folder.
After any restart the engine sends `initialize` and every instance's `configure` before any other
call. Supervision is in §7. On stamping, the sidecar protocol's "long-lived daemons are out of
scope" and "`Remote`/`Service` are not run" lines are updated.

### 6.3 Framing

JSON-RPC 2.0, one object per line, as in the sidecar protocol, with these differences:

- The engine sends requests with increasing integer ids; up to 8 may be in flight. Responses may
  come in any order. A response to an unknown id, a request from the sidecar or a non-JSON line
  is a protocol error: the process is killed and restarted (§7).
- stdout lines are limited to 8 MiB. Notifications from the sidecar may come at any time (§6.5).
- `{"jsonrpc":"2.0","method":"$/cancel","params":{"id":7}}` from the engine: give up request 7
  (answer it with an error, or not at all).
- `shutdown` (notification from the engine): exit within 10 s, then the tree is killed.

Errors are JSON-RPC `-32000` with `data.code` matching `^[a-z0-9][a-z0-9._-]{0,63}$` and
`data.retryable` (default `false`), as in the sidecar protocol. The engine acts on these codes:

| `data.code` | Engine does |
| :--- | :--- |
| `remote.unknown-instance` | sends `configure` again, then retries once |
| `remote.invalid-config` | fails `add_remote`/`update_remote` (`data.paths`), else state `error` |
| `remote.auth-required`, `remote.locked`, `remote.secret-store-unavailable` | stops the pass; waits for the user |
| `remote.wrong-passphrase`, `remote.not-initialized`, `remote.already-initialized` | `unlock` failed (§6.4) |
| `remote.offline` | stops the pass; retries with backoff |
| `remote.cursor-expired` | pulls again from `null` |
| `remote.blob-unavailable` | not there **yet**: tries other instances, then a later pass |
| `remote.blob-not-found` | this instance will never have it; tries other instances |
| `remote.too-large` | marks the blob unpushable to this instance (`sync.blobTooLarge`); no retry |
| `remote.quota-exceeded` | stops pushing blobs to this instance for the pass; its ops are still pushed, then the pass ends in `error` |
| `remote.failed` and any other valid code | a failed pass; passed through unchanged |

Backoff (§6.6) applies to an error with `retryable: true` and to `remote.offline`; any other
error waits for `update_remote`, `extension_call`, `statusChanged` or `sync_now`. `-32601` means
the extension does not implement the method.

### 6.4 Methods (engine to sidecar)
| Method | Params | Result | Time limit |
| :--- | :--- | :--- | :--- |
| `initialize` | `{protocolVersion: 1, kind: "Remote", deviceId, engineVersion, remoteIds: [..], hostParams: {..}}` | `{protocolVersion: 1}` | 10 s |
| `configure` | `{remoteId, config, secrets: {"<pointer>": "<value>"}}` | `{}` | 60 s |
| `forget` | `{remoteId}` | `{}` | 10 s |
| `authorize` | `{remoteId}` | `{authUrl}` | 60 s |
| `test` | `{remoteId}` | `{ok: bool, message?}` | 60 s |
| `unlock` / `lock` | `{remoteId, passphrase, create: bool}` / `{remoteId}` | `{}` | 60 s / 10 s |
| `status` | `{remoteId}` | `Status` | 30 s |
| `pushOps` | `{remoteId, batchId, ops: [Op]}` | `{accepted: u32}` | 120 s |
| `pullOps` | `{remoteId, cursor: string \| null, limit: u32}` | `{ops: [Op], cursor: string, more: bool}` | 120 s |
| `hasBlobs` | `{remoteId, hashes: [hex]}` (≤ 1000) | `{present: [hex]}` | 60 s |
| `putBlob` | `{remoteId, hash, sizeBytes, path}` | `{}` | 30 min |
| `getBlob` | `{remoteId, hash, path}` | `{sizeBytes}` | 30 min |

- `configure` carries the instance's config (secrets removed) and its engine-held secrets
  (`format: "secret"` fields of `instanceSchema`, pointers relative to the instance); sent after
  `add_remote`/`update_remote` and after each start. It must succeed for a valid config that has
  no token or key yet (the state is then `authRequired` or `locked`); it fails only with
  `remote.invalid-config` and `data.paths`. A sidecar may answer a second instance it can't serve
  with `remote.invalid-config`. `forget`: delete what the sidecar stored for the instance (its
  keychain entries, caches; for a group, only local state). A sidecar may also delete state of any
  `remoteId` not in `initialize.remoteIds`.
- `authorize` starts an interactive flow and returns the URL the host opens; when it ends the
  sidecar sends `authorized`. A flow times out after 10 min (`authorized {ok: false}`); a second
  `authorize` replaces the first; a restart drops it silently.
- `unlock` hands over the encryption passphrase (D7), passed through from `extension_call`, never
  stored or logged by the engine. `create: true` sets up encryption on an empty remote (the host
  asks for the passphrase twice) and fails with `remote.already-initialized` if it is set up;
  `create: false` fails with `remote.not-initialized` on an empty one. `lock` forgets the key and
  keeps the instance.
- `Status` is `{state, code?, action?, message?, usedBytes?, quotaBytes?, detail?, encryption?}`:
  - `state`: `ok`; `degraded` (the pass runs, part of the remote is down, e.g. some peers
    offline); `offline` (unreachable now); `authRequired`; `locked`; `error`;
  - `code`: a stable code (§6.3 pattern); `action`: what the user should do: `authorize`,
    `editConfig`, `unlock` or `create`;
  - `usedBytes`/`quotaBytes`: usage, whenever the remote can tell; shown per instance;
  - `detail`: an opaque object ≤ 16 KiB, forwarded to hosts unchanged (per-peer views, ...);
  - `encryption`: `none` or `endToEnd`, what an instance of a `perInstance` remote is (§6.1,
    since 0.1.0-beta.12; fixtures `status/ok-endToEnd.json`, `status/ok-none.json`). Any other
    value is dropped.
  The same shape is used by `statusChanged` and `RemoteDto.status`. A sidecar that cannot reach
  the OS keychain reports `error` with `remote.secret-store-unavailable`, not `locked`.
- `pushOps` is **idempotent by `batchId`** (a lowercase UUID). The engine re-sends a `batchId`
  only with exactly the same ops; a re-batch gets a new id (duplicates are removed by `opId`). A
  remote stores each op's JSON text as received, or an equal JSON value if it must re-encode; it
  may read `opId`, `deviceId`, `hlc` and `kind` for its own indexing.
- Since 0.1.0-beta.12 an op of a private dataset (§6.8) is pushed with the extra member
  `private: true`. An instance of a `perInstance` remote that is not encrypted end to end refuses
  such a `pushOps` with `remote.not-encrypted` (`pushOps/private.json`); core passes the code on
  like any other failed pass. The member is part of the op JSON and may come back in `pullOps`.
- `pullOps` returns ops written since `cursor` (`null`: from the beginning), in any order, and a
  new **opaque** cursor: printable ASCII, 1 byte to 64 KiB (`""` is invalid), stored and passed
  back unchanged. A page holds at most `limit` ops (the engine sends 2000) and 6 MiB of op JSON,
  except that a page may always hold one whole batch as it was pushed; fewer ops with
  `more: true` is fine. Ops the engine already holds are de-duplicated. A remote may compact its
  storage if a pull from any cursor it issued still yields, for every `(kind, entity, field)`,
  the newest op written after that cursor; else `remote.cursor-expired`. Ops pulled from an
  instance are never pushed back to it (a remote that wants relaying does it itself).
- `hasBlobs` answers for **plaintext** BLAKE3 hashes, however the remote names objects.
- `putBlob` reads the file at `path` (in `up/`, §6.6), which hashes to `hash`. It is
  **idempotent by hash**: a blob already stored is success. The sidecar must not change the file;
  it may hard-link it. The engine never sends a blob over `maxBlobBytes`.
- `getBlob` writes the plaintext to `path`, which does not exist yet; it may write a temporary file
  in `down/` and rename it. After answering, or once cancelled, it must not touch `path`; the
  engine verifies the hash and deletes `path` after a failure.
- During `putBlob`/`getBlob` the sidecar may send `progress {requestId, bytesDone, bytesTotal?}`
  (`requestId` = the JSON-RPC id), at most 4 per second per request.

```
> {"jsonrpc":"2.0","id":14,"method":"pullOps","params":{"remoteId":"3c1d...","cursor":"b:000417","limit":2000}}
< {"jsonrpc":"2.0","id":14,"result":{"ops":[{"opId":"9e2a.../0001797328500000-000000","schema":1, ...}],"cursor":"b:000418","more":false}}
> {"jsonrpc":"2.0","id":15,"method":"unlock","params":{"remoteId":"3c1d...","passphrase":"...","create":false}}
< {"jsonrpc":"2.0","id":15,"error":{"code":-32000,"message":"remote.not-initialized","data":{"code":"remote.not-initialized","retryable":false}}}
```

### 6.5 Notifications (sidecar to engine)
| Method | Params | Engine does |
| :--- | :--- | :--- |
| `authorized` | `{remoteId, ok: bool, message?}` | refreshes `status`; forwards as `extensionNotification` |
| `remoteChanged` | `{remoteId}` | schedules a pull for that instance (§6.6) |
| `statusChanged` | `{remoteId, ...Status}` | updates `RemoteDto.status`; `syncStateChanged`, `remotesChanged` |
| `progress` | §6.4 | progress of the running pass, `saveFetchProgress` |
| `log` | `{line}` | engine log, cut to 8 KiB |
| anything else | any | forwarded as `extensionNotification` |

### 6.6 Staging, order of a pass, scheduler

**Staging:** `<extension data>/.lapis/staging/<remoteId>/up/` (blobs to upload, read-only for the
sidecar; the engine may hard-link into it) and `.../down/` (fetched blobs), emptied after each
pass and at open. **A pass** for one instance (one at a time per instance; instances run in parallel):

1. `status`; unless `ok` or `degraded`, stop and report it (`syncStateChanged` with that state).
2. `pullOps` from the stored cursor until `more: false`; apply each page (without the private
   datasets the instance does not carry, §6.8), then store its cursor.
3. `getBlob` for missing blobs the device needs (§4), installed games' save heads first.
4. For ops pending for this instance (`seq > pushed_seq`, of its datasets, not pulled from this
   same instance): `hasBlobs` for the blobs they reference, `putBlob` the absent ones, **then**
   `pushOps` in batches (save nodes before heads), advancing `pushed_seq` after each. A blob that
   is unpushable there does not hold back its ops.

Ops pulled from one instance are pushed to every other instance, so remotes relay for each other.

**Scheduler.** A pass for every instance starts **on change** (10 s after the last op the log
gained, at most 60 s after the first; ops received by a pass count, so remotes relay); **on game exit**, at once, for that game's saves only (snapshot, nodes,
head, blobs), then a full pass (the post-exit sync of §5.5); **periodically**, every
`sync.intervalMinutes` (setting, default 15, 1 to 1440); **on `remoteChanged`**, within 2 s, coalesced; and
at open, when connectivity returns, and on `sync_now`. Retries after 30 s, doubling up to 30 min,
follow §6.3.

### 6.7 Encryption and secrets

- **Encryption is the remote's job** (D7). The engine hands over plaintext ops and blobs; a remote
  encrypts before storing and may name objects by a keyed hash. Hashes in this protocol are always
  plaintext BLAKE3-256 hex. Without a usable key the remote reports `locked`.
- **Secrets are never persisted by the engine** outside the OS keychain: `format: "secret"` values
  of `configSchema` and `instanceSchema` never reach `records.db`, `extension-config.json`, logs,
  events or `RemoteDto` (only `secretsSet`). They reach the sidecar through
  `LAPIS_EXTENSION_SECRETS` (extension level) and `configure.secrets` (instance level).
- Secrets the sidecar obtains or derives itself (OAuth refresh tokens, a derived key) are its own:
  it may keep them in the OS keychain keyed by `remoteId`, and deletes them on `forget`.

### 6.8 Private datasets

A dataset is *private* when it holds material that must not be readable by whoever stores it:
`identity` and `friends`. `joinMailbox` is not, because its secret part is sealed.

**Since 0.1.0-beta.12 `identity`, `friends` and `joinMailbox` are not synced.** One install is
one identity and its friends are local to it. An op of one of these datasets is never pushed,
exported, pulled or applied: not from an instance, not from `apply_changes`, whatever the
manifest's `remote.encryption`, the status or `syncPrivateDatasets` say. Such a received op is
not stored either, so no row from a remote can become a friend, a block, a friend token or an
identity record. Upgrading deletes the rows of those kinds that 0.1.0-beta.11 stored from a
remote. They are never in an instance's dataset list or a manifest's; a list that names them is
`sync.invalidRemoteConfig` (`/datasets`). The members `syncPrivateDatasets`, `private` (on a
pushed op) and `perInstance` stay readable and have no effect on what moves.

When an instance newly carries a dataset (`set_remote_datasets` adds one), its `pushed_seq` is
set back to 0 in the same write as the change and the instance is woken, so the history of that
dataset is pushed. Re-pushing is safe: ops are de-duplicated by `opId` and a blob already stored
is success (§6.6). Narrowing the list moves nothing.

## 7. `Service` kind (P4-core-07)

A long-running sidecar for anything a host wants running beside the engine (a daemon bridge, a
watcher). The manifest has `"kind":"Service"`, `provides: ["service:<key>"]`, its entry points and
an optional `"service": {"start": "open" | "demand", "events": [...]}` (`start` defaults to
`open`). A Service needs `schemaVersion` 2 and at least one entry point; one that does not is
listed as unusable and never started. `events` names (`^[a-z][A-Za-z0-9.]{0,63}$`) select
engine-to-service notifications, sent as method `event` with params `{type, ...}`. Since
0.1.0-beta.10 the engine sends nine (`runStarted`, `runEnded`, `runPidsChanged`,
`runAttributesChanged`, `richPresence`, `achievementUnlocked`, `statsUpdated`, `gameChanged`,
`gameExtensionSettingsChanged`) to a Service that holds the `library` permission; other names are
ignored and said so once in the log, as is a list of events without the permission. The events,
the 20 a second limit with coalescing, the 1024-event queue with `eventsDropped {count}`, the
catch-up after `initialize` and the requests `getGame` and `getPresenceText` are in
[lapis-extension-sidecar.md](lapis-extension-sidecar.md).

It uses §6.2's environment and restart-on-config-change rule and §6.3's framing, with
`initialize {protocolVersion: 1, kind: "Service", deviceId, engineVersion, hostParams}` (no
`remoteIds`) and `shutdown`. It has
no `remoteId`. Hosts reach it only through `extension_call(id, method, params)`; every
notification except `log` is forwarded as engine event `extensionNotification {id, method,
params}`, limited to 20 per second and 64 KiB of params per extension (excess dropped,
`extension.notificationDropped`); that includes `progress` (a Service's `progress` is not
routed to a call). A Service may call the engine only with `getGame` and `getPresenceText`, and only
with the `library` permission (since 0.1.0-beta.10); any other request is answered `-32601`.

**Supervision (Service and Remote).** A Service starts at open (`start: open`) or at the first
`extension_call` (`demand`), when enabled and intact (a Remote as §6.2 says), and stops when
disabled, uninstalled, updated (an updated package's process is stopped and started again with
the new version) or at shutdown. If it exits or breaks the protocol it is restarted after
1 s, 2 s, 4 s, ... up to 5 min; the delay resets after 10 minutes up. Five exits within 10
minutes: state `failed` (`extension.crashLoop`) until it is enabled again or the engine reopens.
Every change emits `extensionProcessChanged`, and `extension_processes()` lists the current
state of every process; in-flight calls fail with `extension.notRunning`.

## 8. Security

- A remote is trusted with the user's data, not with the device. Received values are validated
  like local edits; the invalid part is dropped (`sync.unsafeValueDropped`).
- `scripts`, `processor` and overlay bindings are never synced: they run code.
- **Received launch actions are pending on each device.** A device-only table (`action_marks`,
  never synced; the `DeviceInstall` document is not changed) keeps the fingerprints
  (BLAKE3 of the action's canonical JSON) of the actions accepted or rejected here; an action created or edited
  on this device is accepted here. Any other action in the record (new, or changed by another
  device) is pending: `GameEntity.actions[].pending` is true, launching it fails with
  `launch.actionPending`, and the game gets the diagnostic `sync.actionsPending`.
  `pending_actions(game_id) -> [{actionId, action, fromDeviceId, fromDeviceName?, reason: new|changed}]`;
  `accept_actions(game_id, ids)` accepts them on this device only; `reject_actions(game_id, ids)`
  hides them here (they stay in the shared record for other devices). Nothing runs until the user
  accepts it on that device.
- Save and config paths travel as portable rules and are expanded and checked (too-wide rules
  refused) on each device. A restore writes only where the receiving device's rules point.
- Blobs are verified by hash; ops and blobs are capped in size; a remote cannot make the engine
  read or write outside its staging folder. `extension_call` params and results are never logged
  or stored (they may hold a passphrase). Permissions are not a sandbox, as for every sidecar.

## 9. Versioning and compatibility

- `schema` is `1`; new optional value fields don't change it (unknown fields round-trip). **Ops
  of a newer schema, unknown kind or field are kept and ignored:** stored verbatim, never
  compacted, pushed onward, applied at open once an upgrade knows them.
- The sidecar `protocolVersion` is `1`; an engine refuses a sidecar answering a version it does
  not know (`extension.protocolMismatch`). New methods are additive; a sidecar answers `-32601` to
  methods it does not know, and must ignore unknown params.
- Settings maps (§3.8) are merged without any schema, so a device on a newer version may write
  keys or values this one rejects: they are kept, synced onward and passed to the extension, and a
  local write that leaves them as they are is not refused for them.
- IPC `protocolVersion` stays 1 (the notifications are additive). Remotes store ops opaquely, so
  a remote extension needs no update when `schema` rises.

## Open questions

1. Remotes only grow in v1 (usage is reported); `compact` is reserved. 2. `instanceSchema` is one
flat form; per-backend schemas (`oneOf`, per-kind) are left for later, `configure` validates.
