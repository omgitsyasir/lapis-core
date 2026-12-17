# Lapis user identity, v1

Since 0.1.0-beta.11. The formats of a standalone user identity: the UserID, signed documents,
device certificates and the device list, the join mailbox, the recovery kit, and the public
documents a user publishes to friends (profile, presence, stats, avatars, key rotation), and the
friend records, invites and messages. They are
normative for every implementation that reads or writes them; the engine API that uses them is
in [../../docs/reference/engine/identity.md](../../docs/reference/engine/identity.md), and how the
ops travel is in [lapis-sync.md](lapis-sync.md) §3.9 and §6.8. Test vectors are in
[fixtures/identity/](fixtures/identity/): every vector below is a file there, and the domain tests
load those files, so this text and the code cannot drift apart.

**0.1.0-beta.12: one install is one identity.** The engine offers one identity per data
directory and friends that are local to it. The `identity`, `friends` and `joinMailbox` datasets
are not synced (`lapis-sync.md` §6.8). The join mailbox (§6), the recovery kit (§7),
`ownPresence` (§10.2), relay (§13.3), key rotation (§14 and §16.6), device revocation, device
lists and certificates for more than one device are deferred to 0.6.0: their formats and
fixtures stay here, and no engine call writes, sends or takes them.

A user identity is one Ed25519 key pair. The secret key lives only in the OS keychain of the
devices that hold it (and in a recovery kit the user keeps); it is never in `records.db`, the op
log, a log or an event. Everything else here is public or sealed.

## 1. Conventions

- Integers in a binary layout are little endian.
- JSON documents are the exact bytes that were signed. A reader never re-serializes a payload to
  check a signature.
- Times are Unix milliseconds (`...Ms`, 64-bit signed).
- A *serial* is 16 lower-case hex digits from 64 random bits, kept as a string so that JavaScript
  hosts never round it.

## 2. Text encodings

**Base32** is RFC 4648 §6 without padding. Encoding writes upper or lower case as the field says.
Decoding ignores case, spaces and `-`, refuses any other character (`0`, `1`, `8`, `9`, `=` and so
on) and refuses trailing bits that are not zero. Vectors (`fixtures/identity/base32.json`, from RFC
4648 §10 with the padding removed): `""` is `""`, `f` is `MY`, `fo` is `MZXQ`, `foo` is `MZXW6`,
`foob` is `MZXW6YQ`, `fooba` is `MZXW6YTB`, `foobar` is `MZXW6YTBOI`.

**base64url** is RFC 4648 §5 without padding. Decoding refuses `=`, `+`, `/`, whitespace and
trailing bits that are not zero. Vectors (`fixtures/identity/base64url.json`): `f` is `Zg`, `fo`
is `Zm8`, `foo` is `Zm9v`, `foobar` is `Zm9vYmFy`, and the bytes `fb ff` are `-_8`.

## 3. UserID and fingerprint

`UserID = Base32(SHA-256(public key))`, lower case, no padding: 52 characters of `[a-z2-7]`, where
the public key is the 32-byte Ed25519 public key. The *fingerprint* is the first 4 characters in
upper case, for people to compare. Parsing a UserID takes exactly 52 characters of `[a-z2-7]`;
upper case is refused.

Vector (`fixtures/identity/user-id.json`), the public key of RFC 8032 §7.1 TEST 2,
`3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c`:

```
userId      hh3rhufgiqst6bcssqq3t5i3tmejphiiffmvtrhttehomf7vcopq
fingerprint HH3R
```

## 4. Signed envelope

Every identity document that travels is a `SignedEnvelope`:

```json
{"kind": "deviceCertificate", "userId": "<UserID>", "payload": "<base64url>", "sig": "<base64url>"}
```

- `kind` is 1 to 32 ASCII letters and digits, starting with a letter. Kinds in v1:
  `deviceCertificate`, `deviceRevocation`, `deviceList`, and the document kinds of §8 to §14.
- `payload` is base64url of the exact JSON bytes of the document.
- `sig` is base64url of the 64-byte Ed25519 signature over the **signing bytes**:

```
"lapis-doc-v1" 0x00 kind 0x00 payload-bytes
```

  That is the 12 ASCII bytes of `lapis-doc-v1`, a NUL, the kind's bytes, a NUL, then the payload
  bytes. Binding the kind keeps a signature from being used for another purpose, and no canonical
  JSON is needed.
- A reader checks that `userId` is the SHA-256 form of the public key it verifies with, verifies
  the signature strictly (no malleable encodings), and only then reads the payload.
- The serialized envelope is at most **34 KiB** (34816 bytes); a larger one is refused. Around
  an empty payload, an envelope with a 32-character `kind` takes 215 bytes, so a payload of at
  most **25,950 bytes** ((34816 - 215) / 4 * 3) fits whatever its kind.

Vector (`fixtures/identity/envelope.json`): a `deviceCertificate` envelope signed with the RFC 8032
§7.1 TEST 2 secret key (a published test key: never use it for anything else). The file lists the
payload JSON, the signing bytes in hex and the signature in hex, so a third party can verify it
with the public key above.

## 5. Device documents

All payloads are JSON objects with camelCase members.

**`userKey` record** (the value of a `userKey` op, entity = the UserID, not signed: the UserID is
its own check):

```json
{"userId": "<UserID>", "publicKey": "<base64url of 32 bytes>", "createdAtMs": 1700000000000}
```

`userId` must be the SHA-256 form of `publicKey`. If several `userKey` ops that count disagree,
the earliest `createdAtMs` is the key; a key the device holds comes first.

**Which `userKey` records count** (since 0.1.0-beta.12). Nothing signs the record, and
0.1.0-beta.11 stored one pulled from an instance that carried no private datasets. A record that
came through such an instance is kept *unvetted*: it counts only while the device's keychain holds
its key and there is no other record of that UserID that is vetted. An unvetted record is never
pushed or exported, and a joining device that holds only unvetted copies writes its own.

Upgrading marks every `userKey` record pulled from an instance that was not opted in with
`syncPrivateDatasets`. Whether an instance encrypts was not stored, so end-to-end encrypted and
removed instances are included. The pull cursor of each instance that delivered a marked record is
forgotten, and a pull from an instance that carries `identity` vets the record again. Such an
instance is trusted for these records: a copy it already holds, whoever wrote it there
(0.1.0-beta.11 pushed on what it had pulled elsewhere), is not told apart from the user's own.

**Device certificate** (payload of a `deviceCertificate` envelope; the op's entity is
`<userId>/<deviceId>`):

```json
{"userId": "<UserID>", "deviceId": "<id>", "transportIds": [{"kind": "providera", "id": "abc"}],
 "issuedAtMs": 1700000000000, "serial": "0123456789abcdef"}
```

A certificate carries no device name or type. `deviceId` is 1 to 128 bytes. A device re-issues its
certificate (same serial, newer `issuedAtMs`) when its transport ids change.

**Transport ids.** At most 8 per certificate. `kind` matches `^[a-z][a-z0-9.-]{0,31}$`; `id` is 1
to 128 UTF-8 bytes. Duplicates are removed and the list is sorted by `(kind, id)` (bytewise on the
kind, then the id). More than 8, a bad kind or an id of another length is refused.

**Certificate size.** A certificate payload is signed only when it serializes to at most **448
bytes**, JSON escapes included; ids that would put it over are refused like any other bad set
(`identity.invalidTransportIds`) and change nothing. So the certificates of 32 devices always fit
one `deviceList` envelope (34,505 bytes at the cap, with 12 revoked serials). In practice that is
one transport id of up to 128 bytes, or two of about 100 bytes with short kinds. Only the writer
checks it: a reader and the set-merge take a larger certificate. Data written by 0.1.0-beta.11 is
unaffected, since that release never sets transport ids.

**Device revocation** (payload of a `deviceRevocation` envelope; entity `<userId>/<serial>`):

```json
{"userId": "<UserID>", "deviceId": "<id>", "serial": "0123456789abcdef", "revokedAtMs": 1700000000000}
```

It voids the certificate with that serial. Revocations only grow. Tombstones of identity kinds are refused; the newest verifying version wins, so a newer op that does not verify hides nothing.

**Device list** (payload of a `deviceList` envelope):

```json
{"userId": "<UserID>", "version": "<HLC text>", "createdAtMs": 1700000000000,
 "certificates": [<deviceCertificate envelopes>], "revoked": ["<serial>", ...]}
```

`version` is the clock of the newest identity op the list was built from. A user has at most 32
live certificates. If the document would exceed 34 KiB, the oldest revoked serials are left out of
the document (never out of the ops); a revoked device has no live certificate anyway.

**Set-merge.** Merging two device lists (both already verified) gives: the union of the
certificates, keeping per `deviceId` the one with the greatest `issuedAtMs` (a tie: the larger
serial); the union of `revoked`; then every certificate whose serial is revoked is dropped;
`version` is the larger clock; `createdAtMs` is the smaller. The merge is commutative, associative
and idempotent. In the op log the same rule is applied per op: the newest `deviceCertificate` per
entity, and a `deviceRevocation` per serial. A device joining on one side and another being revoked
on the other, at the same time, both survive the merge.

## 6. Join mailbox

A new device joins an existing identity through two ops of the `joinMailbox` dataset, which every
instance carries. Nothing in a record is secret in the clear.

**`joinRequest`** (entity = `requestId`, a lower-case UUID; the value, or a tombstone):

```json
{"requestId": "<uuid>", "deviceId": "<id>", "joinKey": "<base64url of an X25519 public key>",
 "name": "<1 to 128 bytes>", "os": "<1 to 32 bytes>", "createdAtMs": 0, "expiresAtMs": 0}
```

`name` and `os` are trimmed and have no control characters. The record never has a code member.
A request lives 15 minutes (`expiresAtMs = createdAtMs + 900000`). The joiner keeps the one-time
X25519 secret in its keychain; the engine limits a device to 3 open requests and the user to 10
in all.

**`joinGrant`** (entity = `requestId`; the value, or a tombstone):

```json
{"requestId": "<uuid>", "sealed": "<base64url>", "certificate": <envelope>, "deviceList": <envelope>}
```

`certificate` is the new device's certificate (new serial, `transportIds` empty) and `deviceList`
the signed list at that time.

**Code.** The joiner shows, and the approving user types, a 50-bit code. It is the first 50 bits of

```
BLAKE3("lapis-join-v1" 0x00 requestId-UTF-8 joinKey-bytes)
```

written as 10 upper-case Base32 characters, formatted `XXXXX-XXXXX`. Comparing ignores case,
spaces and `-` and always compares the whole normalized strings. Vector
(`fixtures/identity/join-code.json`): `requestId` `00000000-0000-4000-8000-000000000001` with the
`joinKey` bytes `01 02 ... 20` gives **`FNAUJ-5HXTO`**.

**Seal.** `sealed` is base64url of 104 bytes: the ephemeral X25519 public key (32) || a 24-byte
nonce || the XChaCha20-Poly1305 ciphertext of the 32-byte user secret key with its 16-byte tag
(48). The AEAD key is `BLAKE3-derive-key("lapis-join-v1 seal", sharedSecret || ephemeralPublic ||
joinKey)`, so the raw Diffie-Hellman output is never a key; the associated data is `requestId` as
UTF-8. An all-zero shared secret (a low-order join key) is refused.

**Flow and rules.** The joining device makes a one-time X25519 key pair, keeps the secret in its
keychain and writes the `joinRequest`. The approving device (one that holds the identity)
recomputes the code from the record and compares what the user typed. The joiner's device name and
OS are self-reported; the carrier is what authenticates it.

- A wrong code is refused and changes nothing; the **second** wrong code for a request deletes it
  (a tombstone) and is refused with its own code, `join.cancelled` (`data.reason`
  `"codeMismatch"`). Later calls for the request are `join.stale`.
- A device remembers for 24 hours the requests it saw expire, be granted or be rejected (`join.stale`);
  a request deleted in the op log stays ended. Two open requests with the same code are both
  refused with `join.codeMismatch`.
- A device has at most 3 open requests and the mailbox at most 10; `begin_join` fails with
  `join.tooMany` beyond that, and a receiver ignores the oldest extra ones (neither announced nor
  approvable). A 33rd live device is refused with `join.tooMany`.
- Approving writes in one step the new device's certificate (a new serial, no transport ids) and
  the `joinGrant`. The joiner completes by itself when the grant arrives: it opens the first grant
  (lowest clock) whose certificate names it and verifies against the key inside, and whose signed
  device list verifies and holds that certificate; it stores the key, writes the `userKey` record
  (if it has none), its certificate and the live certificates of the list it lacks, deletes the
  request and the grants (tombstones) and the one-time key. A grant that does not open is skipped.
- Records expire after 15 minutes by the engine's clock. Each device deletes only the expired
  records it wrote itself (its requests, its grants), so two devices never race.

## 7. Recovery kit

A kit is 115 bytes (at most 128):

| Offset | Size | Field |
| ---: | ---: | :--- |
| 0 | 12 | magic `lapis-kit-v1` |
| 12 | 1 | KDF id, `1` = Argon2id version 0x13 |
| 13 | 4 | `m` cost in KiB, u32 |
| 17 | 1 | `t` cost, u8 |
| 18 | 1 | `p` cost, u8 |
| 19 | 16 | salt |
| 35 | 24 | nonce |
| 59 | 56 | XChaCha20-Poly1305 ciphertext (40 bytes) and tag (16 bytes) |

- The plaintext is the 32-byte user secret key followed by `createdAtMs` as i64.
- The key is `Argon2id(passphrase, salt, m, t, p)` with a 32-byte output. Kits written today use
  `m = 65536` (64 MiB), `t = 3`, `p = 1`.
- The associated data is the 59 header bytes (magic through nonce), so the parameters cannot be
  changed without failing the tag.
- A reader checks the header **before** any KDF runs: exact length 115, the magic, KDF id 1,
  `m` 8 to 1048576 KiB, `t` 1 to 10, `p` 1 to 4. Anything else is not a kit. A wrong passphrase and
  a damaged kit are not told apart.
- The passphrase has at least 12 characters (Unicode scalar values) when a kit is made.

**Text form.** Base32 upper case of the 115 bytes (184 characters) plus a 4-character checksum,
all in groups of 4 joined by `-`: 188 characters, 234 with the dashes. The checksum is the first 20
bits of `BLAKE3("lapis-kit-check-v1" 0x00 kit-bytes)` as 4 Base32 characters. Parsing ignores case,
spaces and `-` and refuses a text whose checksum does not match. The raw bytes are accepted too,
as base64url. The 188 characters fit a QR code of version 10 at error level M in alphanumeric
mode (311 characters).

Vector (`fixtures/identity/kit-v1.json`): the passphrase `correct horse battery` with `m = 8`,
`t = 1`, `p = 1` (low, so tests run fast), a fixed salt and nonce and the RFC 8032 TEST 2 secret
key as the user key. The file lists the derived key, the exact bytes (hex and base64url) and the
text form.

## 8. Public documents: common rules

Since 0.1.0-beta.11. A user publishes a few signed documents. They use the envelope of §4, with
these kinds:

| Kind | Where it lives | Notes |
| :--- | :--- | :--- |
| `profile` | op `profile` (entity: the UserID) and a message | §9 |
| `identitySettings` | op `identitySettings` (entity: the UserID) | §9.2, never sent to friends |
| `keyRotation` | op `keyRotation` (entity: the old UserID) and a message | §14 |
| `presence` | message only | §10 |
| `stats` | message only | §11 |
| `avatarChunk` | message only | §12 |
| `ownPresence` | message to the own devices only | §10.2 |
| `revokedTokens`, `friendToken`, `relayRequest` | message only | §13 |

The three that are ops belong to the `identity` dataset and so travel only through end-to-end
encrypted instances; a reader takes, per entity, the **newest version whose signature verifies**
(`lapis-sync.md` §3.9). Messages are never stored in the op log.

Every payload is a JSON object with camelCase members and begins with `version` and `issuedAtMs`:

- `version` is the 23-character text of a hybrid logical clock (`<wall:16 digits>-<counter:6
  digits>`, `lapis-sync.md` §2.2), taken from the engine's clock, so it only goes up across
  restarts and, once their ops merge, across the user's devices. String order is clock order.
- `issuedAtMs` is the issuing device's wall clock.
- A receiver keeps only the newest version of each kind per user. An equal or older version is
  stale: it changes nothing.
- A document is refused when `issuedAtMs` is more than 10 minutes (600000 ms) ahead of the
  receiver's clock, **and** when the wall time of its `version` is: else one hostile document with
  version `9999999999999999-999999` would pin the cache for ever. Exactly 10 minutes ahead is
  accepted. The refusal names the member (`/issuedAtMs` or `/version`).
- Members a reader does not know are dropped before the document is stored or shown. A relay
  hands over the signed original, never the stored form.
- Text members refuse control characters and bidirectional controls (U+202A to U+202E, U+2066 to
  U+2069, U+200E, U+200F, U+061C); they are refused, never stripped, and the whole document is
  refused with the paths of every member at fault (JSON Pointers, RFC 6901).
- Every limit is in **bytes** of UTF-8 unless it says characters.
- Sizes: the payload is at most **25,000 bytes**, so that its base64url form and the envelope
  members stay within the **34 KiB** (34816 bytes) of §4 (a payload of exactly 25,000 bytes in the
  longest kind is 33,528 bytes serialized); anything handed to a transport, a `forward` wrapper
  included, is at most **46 KiB** (47104 bytes), which is 62,806 base64 characters.
  `fixtures/identity/documents/wire-limits.json` lists these numbers and the sizes of the worst
  cases.

## 9. Profile and identity settings

### 9.1 `profile`

```json
{"version": "...", "issuedAtMs": 1700000000000, "displayName": "Ada", "statusText": "",
 "avatar": {"hash": "<BLAKE3 hex>", "format": "png", "size": 336}, "accent": "#3366cc",
 "storeIds": [{"namespace": "providera", "id": "12345"}], "relay": {"profile": true, "stats": true}}
```

- `displayName`: 1 to 64 bytes after trimming. `statusText`: 0 to 140 characters and at most
  560 bytes. `accent`: `#rrggbb` in either case (stored in lower case). All three refuse
  control and bidirectional characters.
- `avatar` (optional) names the avatar: `hash` is the BLAKE3 of the file as 64 lower-case hex
  digits, `format` is `png` or `webp`, `size` the bytes. The bytes themselves never are in the
  profile: they travel as `avatarChunk` (§12) and sync between own devices as a blob.
- `storeIds`: at most 16 entries; `namespace` matches `^[a-z][a-z0-9.-]{0,31}$`; `id` is 1 to 128
  bytes. They default to empty and are carried over on every re-publication.
- `relay` is copied from the identity settings (§9.2): what a relay may hand over (§13).
- A profile is published by every device that edits it, so its members are always read from the
  newest verifying profile and the newest verifying `identitySettings`, never from a device-local
  value.

A device that finds a newest profile whose `relay` differs from the newest settings publishes the
profile again with the settings' value. It does so only when the newest settings signed by the
user key are ones it can read and its new version would be both newer than that profile and
within the 10 minutes it accepts itself, so devices never take turns.

### 9.2 `identitySettings`

```json
{"version": "...", "issuedAtMs": 1700000000000, "deviceVisibility": "type",
 "relay": {"profile": true, "stats": true}}
```

`deviceVisibility` is `type`, `name` or `hidden` (§10.1). The defaults, when no verifying
document exists, are `type` and relay on for both. The settings are a signed op, not a
device-local value, so that a device with a stale value cannot overwrite a newer one when it
edits the profile. The document never leaves the own devices.

## 10. Presence

### 10.1 `presence`

One document per user, never one per device:

```json
{"version": "...", "issuedAtMs": 1700000000000, "state": "inGame",
 "game": {"canonicalId": "providera:100", "name": "Example Game"}, "lastSeenMs": 1700000000000,
 "devices": [{"type": "linux", "state": "inGame", "game": {"canonicalId": "...", "name": "..."}}]}
```

- `state` is `online` or `inGame`. There is **no offline document**: a device that goes offline
  publishes nothing, and friends show "last seen" from `lastSeenMs` once no direct contact or fresh
  document arrives. `lastSeenMs` equals `issuedAtMs`.
- `game` names a game only by its canonical id and a name of at most 128 bytes; never a local id.
- `devices` is present only with visibility `type` or `name`: one entry per online device, at most
  32, with `type` (the device's operating system) and, with `name` only, `name` (at most 128
  bytes). Entries carry no device id. With `hidden` the member is absent, so friends never learn
  how many devices are online.
- A run with the attribute `private` = `true` counts as `online` with no `game`, in the merged
  state and in its entry. So does a run of a game the user hid (a sender's choice that a receiver
  cannot tell from a private run).
- **Merging:** the user is `online` if any device is online; `inGame` iff some device has a
  non-private run, with the game of the run that started last. Any online device publishes the
  merged document from what it knows; receivers keep the newest version.
- **Rate:** at most one presence per 5 seconds (the first at once, then one trailing), at most one
  `stats` per 60 seconds, and both every 15 minutes while online. A `presence` that differs from
  the last one published only in `version`, `issuedAtMs` and `lastSeenMs` is not sent, except by
  the 15-minute timer and in a hello; so is a `stats` that differs from the last one only in
  `version` and `issuedAtMs` (since 0.1.0-beta.12). Nothing is published before the identity is
  ready.
- **One sender** (since 0.1.0-beta.12): a friend takes few documents a minute from all of a
  user's devices together, so `presence` is sent to friends only by the device with the lowest
  device id among itself and the own devices whose `ownPresence` it received in the last 5
  minutes. Another device keeps the document (a hello carries it) and, if what changed has not
  reached the friends and it has heard nothing from a lower device since, sends it once those 5
  minutes have passed.

### 10.2 `ownPresence`

The state of one device, sent to the user's other devices only (never through an instance):

```json
{"version": "...", "issuedAtMs": ..., "deviceId": "<id>", "state": "online",
 "game": {"canonicalId": "...", "name": "..."}, "runStartedAtMs": ..., "private": false}
```

`game`, `runStartedAtMs` and `private` are optional. A device reports only itself, and the
receiver accepts the message only for a device with a live certificate. Each device's newest
message is kept in memory and counts for 20 minutes after its `issuedAtMs` (the 15-minute timer
and 5 minutes of grace).

## 11. Stats

```json
{"version": "...", "issuedAtMs": ..., "totalSeconds": 4500,
 "games": [{"canonicalId": "providera:100", "name": "Example Game", "seconds": 3600,
            "lastPlayedMs": 1699999940000, "achievements": {"unlocked": 4, "total": 20},
            "rare": [{"id": "ACH_RARE", "name": "Rare One", "percent": 2.5}]}],
 "recent": ["providera:100"]}
```

- At most 200 games sorted by `seconds` (ties by canonical id), names of at most 96 bytes, ids of
  at most 128 bytes, at most 5 `rare` unlocks per game (names of at most 64 bytes, `percent` below
  15; the member is absent when no provider knows a rarity), and at most 10 ids in `recent`.
- A game is named by its canonical id only. Hidden games and games with no playtime are left out;
  `totalSeconds` leaves out hidden games too, so it does not give their time away.
- The numbers are the user's own claims and are never verified against anything.
- A document over 25,000 payload bytes is trimmed by dropping the **least played** games, one at
  a time, until it fits; `totalSeconds` still counts the dropped games.

## 12. Avatars

- An avatar is a PNG or a still WebP of at most **256 KiB** and at most **512 by 512** pixels. It
  is checked **without decoding any pixel**: the size, then the header.
  - PNG: the 8-byte signature, then a first chunk of length 13 and type `IHDR`; the width and
    height are the next two big-endian 32-bit integers; 0 or over 512 is refused.
  - WebP: `RIFF`, the size (it must equal the file length minus 8), `WEBP`, then the first chunk:
    `VP8 ` (start code `9d 01 2a`, 14-bit width and height), `VP8L` (signature `0x2f`, 14-bit
    width minus 1 and height minus 1) or `VP8X` (24-bit width minus 1 and height minus 1 at
    offset 24; the animation flag is refused). Any other first chunk is refused.
  - Reasons for a refusal: `badMagic`, `tooLarge`, `dimensions`, `truncated` (also a RIFF size
    larger than the file, or a chunk larger than the rest), `unsupported` (animated or unknown
    WebP) and `hashMismatch` (§12.2). A RIFF size smaller than the file is `badMagic`.
- The avatar's name is the BLAKE3 hash of its bytes. Between a user's own devices the bytes sync
  as a blob named by the hash and referenced by the `profile` op (`lapis-sync.md` §4).

### 12.1 The chunk frame

An avatar reaches friends as up to **12** `avatarChunk` messages (an avatar of 256 KiB is 11),
each carrying at most **24,576** raw bytes. The payload of an `avatarChunk` is **not** pure JSON:

```
<compact JSON header> 0x0A <raw chunk bytes>
```

The header is `{"version": "...", "issuedAtMs": ..., "hash": "<64 hex>", "index": 0, "count": 1}`
(so "every payload begins with `version` and `issuedAtMs`" still holds), has no newline, and the
signature covers these exact bytes. The first `0x0A` ends the header; the raw bytes may contain
more. Bytes inside a JSON member would be base64url-encoded twice (once in the member, once in
`payload`) and 24 KiB of data would no longer fit 34 KiB; with one layer, 24,576 raw bytes make a
chunk envelope of about 33.1 KB. `fixtures/identity/documents/avatar-chunk.json` is an example.

### 12.2 Assembly

- A receiver buffers chunks per `(user, hash)`, in any order, whether or not the profile that names
  the hash is known yet. It keeps one open hash per user (a newer replaces it), ignores duplicates,
  and drops the buffer when `index` or `count` disagrees with the first chunk.
- A buffer older than **10 minutes** is thrown away (an incomplete avatar never is kept).
- When all chunks are there: the total is at most 256 KiB, its BLAKE3 equals the hash, the header
  check of §12 passes, **and** the user's newest cached profile names exactly that hash. The check
  repeats when a profile is stored, so chunks that arrived first complete once their profile does.
- The sender pushes the chunks right after a profile publication that names another avatar than
  the profile before it (since 0.1.0-beta.12; before, after each that names one) and with the
  publication it gives a new friend; there is no request message, so a friend who missed them
  gets the avatar with the next such publication. A changed profile is published alone or with
  its chunks only: the other documents would use up the receiver's limit (§13.4).

A receiver keeps at most one buffer for each user and 64 in all (the oldest makes room); a chunk
of another hash replaces the buffer unless its `version` is older.

## 13. Wrappers, relay and rate limits

### 13.1 What a transport carries

A message is the JSON of a signed envelope (at most 34 KiB), or one of two **unsigned** wrappers.
A body over **47,104 bytes** is refused before it is read.

```json
{"kind": "forward", "to": "<UserID>", "message": "<base64url of the complete wire bytes>"}
{"kind": "lastSeen", "about": "<UserID>", "lastSeenMs": 1700000000000}
```

`forward` asks an own device to deliver a message to a friend's devices; the inner message is
signed and the carrier is the authenticated own-device group, so a forwarder cannot change it and
the wrapper needs no signature (a signed wrapper around a maximum envelope would be 61.9 KB, over
the cap; the plain one is about 46.6 KB, within it). The inner message is at most 34 KiB. A
`forward` from anyone but an own device is ignored.

A receiver goes in this order: the rate limit (§13.4), the size and the wire form, the signer (a
user it knows; a signer it does not know is left alone and nothing is kept), the signature, the
checks of the kind, the version. A document whose `userId` is not the user of the authenticated
peer is a relayed copy (§13.3); a `keyRotation` is taken from any peer, since both its signatures
prove it. An `ownPresence` counts only from the certified own device it names.
`lastSeen` is the only form in which a relay passes on presence (§13.3).

### 13.2 Friend tokens

A `friendToken` envelope is signed by its issuer: `{"issuer": "<UserID>", "holder": "<UserID>",
"tokenId": "<32 lower-case hex digits>", "issuedAtMs": ...}`. The token id is 128 random bits.
`revokedTokens` (`{"version", "issuedAtMs", "ids": [...]}`) lists at most 500 distinct token ids
the issuer no longer honours; the newest version counts. A revocation adds to the ids of every
earlier list and drops those of tokens over a year old. When a merge brings signed friend data
(`friendToken`, `invite`, `revokedTokens`) from another own device and the newest list lacks a
revoked id, a new list with all of them is written; a list lacking none is not rewritten. The
newest list is then sent to the friends, once per version.

### 13.3 Relay

Device R may give user X's documents to asker A only when **all** of these hold:

1. A sent a `relayRequest` (`{"version", "issuedAtMs", "about": "<X>", "token": <the friendToken
   envelope X issued to A>, "kinds": ["profile", "stats", "presence"]}`, one to three distinct
   kinds, signed by A) and the UserID of R's authenticated peer is A's, which is also the token's
   `holder`;
2. the token verifies with X's key, names X as `issuer`, is at most one year old and is dated at
   most 10 minutes ahead of R's clock;
3. its `tokenId` is not in X's newest cached `revokedTokens` (none cached is not revoked);
4. X's newest cached `profile.relay` allows the kind (`profile` for the profile, `stats` for
   stats); with no cached profile nothing is relayed.

R then sends X's **original signed envelopes**, one message each, which A verifies with X's own
key like any other, so a relay can only hand over an old copy and that copy loses to a newer
version. **Presence** is never relayed as a document: R sends `lastSeen` with the time of its
cached presence, which A accepts only against an outstanding request (kept 10 minutes), caps at
its own now, and only ever uses to raise a last-seen time; it never says online. On a presence
received directly it changes that time alone, and a direct presence delivered later is not stale
because of it. A relayed document is accepted only for a known user and an outstanding request.

### 13.4 Rate limits

Per sending peer, in a sliding 60-second window: at most **10 documents** (`profile`, `presence`,
`stats`, `keyRotation`, `revokedTokens` and relayed copies of them) and at most **30 messages** in
all (the documents plus `avatarChunk`, `ownPresence`, `relayRequest`, `lastSeen` and `forward`).
`avatarChunk` counts as a message only. The rest is dropped silently. Messages of the own devices
have a bucket of their own, and all senders the receiver does not know share one.

## 14. Key rotation

A `keyRotation` envelope is signed by the **old** key (`userId` = the old UserID):

```json
{"version": "...", "issuedAtMs": ..., "oldUserId": "<UserID>", "newUserId": "<UserID>",
 "newPublicKey": "<base64url of 32 bytes>", "atMs": ..., "accept": <SignedEnvelope>}
```

`accept` is an envelope of kind `keyRotationAccept`, signed by the **new** key, over
`{"oldUserId": "...", "newUserId": "...", "atMs": ...}` with the same values: both keys sign the
rotation without a two-signature envelope. A reader accepts it only when both signatures verify,
`newUserId` is the SHA-256 form of `newPublicKey`, the two UserIDs differ, and `accept`'s `userId`
is the new one.

- As an op, the entity is the old UserID; the new key's own ops (`userKey`, certificates,
  `profile`, `identitySettings`) are written with it.
- **No rotation of a key is preferred.** Two verified statements for one old UserID may name
  different keys (a fork): two devices rotated before hearing of each other, or someone else who
  holds the old key signed one. The signed `version` decides nothing here, because the signer
  writes it. Among the user's own devices:
  - A device that holds the old key treats it as replaced once any verified statement names it:
    it deletes the key, is revoked and rejoins. The user picks the successor by choosing which
    device approves the join.
  - A device that holds a key a verified statement names keeps it and stays ready, and so for
    keys rotated onward from it. A competing statement never deletes, parks or replaces a held
    key, whatever its `version`.
  - The device reports the diagnostic `identity.rotationConflict` once per competing new UserID
    and run. Ops of the competing identity count as superseded, not as failing to verify.
  - A fork leaves two separate identities until the user settles it. A device leaves its
    identity only when another device of that identity revokes it (§5), and can then join
    through the one the user keeps.
- A device that restored the old key from a recovery kit made before the rotation sees the
  rotation after its next merge and is revoked the same way.
- The publication sent at the rotation, and the one in a hello, start with the `keyRotation`
  statements that lead to the current key (the newest four, oldest first), so that a friend who
  was away is told with the next hello. A changed profile does not repeat them.
- A friend that sees a verified rotation of a user it knows stores it as pending and tells the
  user; documents signed by the new key are not trusted until the user accepts the rotation. The
  confirmation names the new UserID the user was shown and is refused (`friends.rotationMismatch`)
  when another statement replaced it; this adds a parameter to the contract's `accept_rotation`.
  A statement heard again, or after it was accepted, changes nothing and is not an error.
- A friend keeps the newest pending statement of a user, and a holder of a compromised old key
  can sign statements too. Before accepting, the user should confirm the new fingerprint with the
  friend outside Lapis (in person, or by a channel that key does not control).

## 15. Fixtures

| File | Holds |
| :--- | :--- |
| `base32.json` | the RFC 4648 vectors in both cases |
| `base64url.json` | the RFC 4648 vectors in the URL alphabet, and what is refused |
| `user-id.json` | the public key, UserID and fingerprint of §3 |
| `envelope.json` | a signed `deviceCertificate` envelope with its signing bytes and signature |
| `join-code.json` | a request id, a join key and the code of §6 |
| `kit-v1.json` | a recovery kit made with low parameters, its bytes and text |
| `documents/profile.json` | a signed `profile` (§9.1) |
| `documents/presence.json` | a signed `presence` with one device entry (§10.1) |
| `documents/stats.json` | a signed `stats` with two games (§11) |
| `documents/identity-settings.json` | a signed `identitySettings` (§9.2) |
| `documents/key-rotation.json` | a `keyRotation` signed by the TEST 2 key with an `accept` signed by the TEST 1 key (§14) |
| `documents/avatar-chunk.json` | an `avatarChunk` whose payload is the frame of §12.1 |
| `documents/avatar-png.json`, `documents/avatar-webp.json` | a PNG header and the three WebP encodings (`VP8`, `VP8L`, `VP8X`) as hex, each with its format, width, height, size and BLAKE3 hash; headers plus junk, never decoded |
| `documents/wire-limits.json` | the limits of §8 and §12 and the sizes of the worst cases |

The signed documents use the RFC 8032 §7.1 TEST 2 key of `envelope.json` (the rotation's new key is
TEST 1). They are generated by the engine's `regenerate_fixtures` test, and the domain tests and
the engine's fixture tests check them, so this text and the code cannot drift apart.

## 16. Friends

Since 0.1.0-beta.12. The formats of the friend records, invites and messages. The ops that
carry them between a user's own devices are in [lapis-sync.md](lapis-sync.md) §3.10.

### 16.1 The record

A record is what a user keeps about another UserID. Each field is its own (`friend`
op, never synced, entity `<userId>/<field>`):

| Field | Value |
| :--- | :--- |
| `state` | `"outgoing"`, `"incoming"` or `"friend"` |
| `nickname` | a string; absent when none |
| `addedAtMs` | 0 or more: when the record was made, last moved to `outgoing` or `friend`, or last renewed by an invite |
| `deviceList` | the newest `deviceList` envelope accepted from them (§16.3) |
| `certificate` | the `deviceCertificate` envelope of the device that sent their newest accepted `hello` |
| `tokenForThem` | `{"tokenId": "<32 lower-case hex digits>"}`: the token issued to them |
| `tokenFromThem` | the `friendToken` envelope they issued (§13.2) |
| `publicKey` | base64url of their 32-byte user key, which hashes to the record's UserID |
| `pairTransport` | `{"kind", "id"}`: the transport pairing gave, for a request of ours |
| `blocked` | `true`: written only by a block, cleared only by an unblock |
| `deferredUntilMs` | 0 or more: until when the removal of their p2p peer is put off (§16.5) |
| `deferredTransports` | the transports of that removal, at most 256, so that a block can still name them |
| `helloAtMs` | 0 or more: `issuedAtMs` of the newest `hello` accepted from them; after a removal, not before it |
| `rotatedAtMs` | 0 or more: when their rotation from this UserID was accepted; at most 64 records carry it |

A record **stands** at `blocked` while `blocked` is set, whatever `state` says, else at its
`state`; with neither there is no record. `blocked` is what `friends()` reports. Removing a
record tombstones every field except `blocked`, `deferredUntilMs`, `deferredTransports`,
`helloAtMs` and `rotatedAtMs`, so a device that had not
heard of a block can neither end it by writing a later `state` nor by removing the record. A
`friend` op whose field this build does not know is held back like an unknown kind
(`lapis-sync.md` §9).

A write nobody chose on the device (a received `hello`) and the write of an accepted invite or
request are compare-and-set: in one transaction, only while the record still stands where it was
read. A `hello` that finds it moved is dropped with nothing written; the invite it used is marked
`used` in that same transaction.

A `publicKey` that does not hash to the UserID of its entity is invalid. A device takes their messages with that key, unless the record is blocked. The devices of a
friend are the live certificates of `deviceList`, or `certificate` alone until a list is held;
when neither names a transport, `pairTransport` is used. A rotation moves the record to the new
UserID and key, without what the old key signed. A block on the new UserID stays; that record
takes neither token, and the old record's token is revoked.

### 16.2 Invites

The payload of an invite is the JSON `{"v": 1, "userId", "secret", "expiresAtMs", "pairing"}`:
`secret` is base64url of 32 random bytes and `pairing` an opaque string of the transport, at
most 2,048 bytes. Its text form is `lapis://friend?v=1&i=<base64url(payload)>`, at most 4,096
bytes. A reader takes the text form or the payload itself. An invite lives 60 to 604,800
seconds.

The synced record of an invite is a signed envelope of kind `invite` with `{"version",
"inviteId", "secretHash", "createdAtMs", "expiresAtMs", "state"}`: `inviteId` is 32 lower-case
hex digits, `secretHash` the SHA-256 of the secret's 32 bytes as 64 hex digits, and `state` is
`open`, `used` or `cancelled`. The secret itself is never stored. `used` and `cancelled` are
final.

### 16.3 Messages

A message handed to a friend transport is the wire bytes of §13.1 in standard base64 (RFC 4648
§4). The sender pads it; a receiver takes it padded or not, and refuses a decoded length over
47,104 bytes.

`hello` is a signed envelope whose payload is `{"issuedAtMs", "to", "publicKey",
"certificate", "token", "inviteSecret"?, "wantsReply"}`: `publicKey` is base64url of the
sender's 32-byte key, `certificate` the `deviceCertificate` envelope of the sending device,
`token` a `friendToken` envelope issued by the sender to `to`, and `inviteSecret` the secret of
the invite being accepted. It carries no profile. A receiver refuses one whose `publicKey` does
not hash to the envelope's `userId`, whose certificate is of another user, or dated over 10
minutes ahead or over 7 days and 10 minutes old; a `hello` that came directly must have come
over a transport of its certificate, and the certificate's payload is at most 448 bytes (§5).

**Replays.** A receiver drops a `hello` whose `issuedAtMs` is not later than that of the newest
it accepted from that user (`helloAtMs`, and what it remembers since), unless it carries the
secret of an open invite of the receiver. A sender never dates two `hello`s alike. Each `hello`
accepted is answered at most once.

**Size.** Its payload is at most 25,950 bytes, what always fits an envelope (§4); with a
certificate at its cap (§5) a `hello` is about 2.3 KB.

Since 0.1.0-beta.12 an engine neither sends nor takes a `deviceList`, a `friendRemove` or a
`forward`.

### 16.4 Becoming friends

The inviter asks its transport for a pairing string, writes the invite and hands over the
payload. The other user's engine refuses a payload that is expired, its own, or of a user it has
blocked; then it pairs, records `outgoing` with `pairTransport` and sends a `hello` with the
`inviteSecret` and `wantsReply: true`, alone: the transport pairing gave is not proven yet. Its
publication (profile, avatar chunks, presence, stats) follows only once the inviter's answering
`hello` has verified. A record that is `friend` already stays one.

The inviter takes a `hello` only when the envelope verifies with the key in it, that key hashes
to the signer, the certificate and the token verify with it, the token is from the signer to
`to`, and `to` is this user (§16.3). A `hello` from a `blocked` user is dropped.

| The `hello` | Record before | Record after | Answer |
| :--- | :--- | :--- | :--- |
| secret of an open, unexpired invite | any but `blocked` | `friend`, invite `used` | `hello`, publication |
| any other | `outgoing` or `friend` | `friend` | `hello`, publication if `wantsReply`; else the publication if the record was `outgoing` |
| any other | none or `incoming` | `incoming` | nothing |

A secret that is used, cancelled, expired or unknown counts as none. An answering `hello` has
`wantsReply: false`. At most 50 records are `incoming`; a further request is dropped with the
diagnostic `friends.tooManyRequests`. An `incoming` record keeps what its first `hello` brought:
a later one changes nothing. A `hello` changes a `friend` record at most once in 10 minutes,
unless the record lacks a certificate or a token; a move to `friend` and an open invite's secret
are not held back. Accepting an `incoming` request sends a `hello` (`wantsReply: false`) and the
publication.

A `hello` counts as a message against the rate limit (§13.4), not as a document.

### 16.5 Removal and blocking

Both are local and at once. Removing a friend or an `outgoing` request revokes the token issued
to them (`revokedTokens` goes to the other friends) and deletes the record and what it cached;
the other user is not told. Declining an `incoming` request sends nothing. Blocking sets
`blocked`, tombstones `state` and both tokens, and drops every message the user signs or carries
before the signature check. Unblocking tombstones every field.

The transport is then asked, once, to forget the user's peers: never for an `incoming` record
(its transports are only its claim) and never a transport of this device. A transport that
another `friend` or `outgoing` record names (`certificate` or `pairTransport`) is left too; what
an `incoming` or `blocked` record names protects nothing. The removed record's own
`pairTransport`, which pairing gave, is forgotten whoever claims it, unless it is this device's.
The request names no `cause`. A call that fails, or finds no transport, is not made again.

### 16.6 Key rotations

Deferred to 0.6.0 (§14).

### 16.7 Delivery

Since 0.1.0-beta.12. The messages of a device go through its friend transport
([sidecar protocol](lapis-extension-sidecar.md#friends-service-with-friends)). The engine holds
at most 256 to be sent and drops one more (`friends.sendDropped`); what is for one user is sent
in order. At most 256 notifications of the transport wait to be taken in; one more is dropped
(`extension.notificationDropped`).

A message goes to every `friend` record, or to one user, over the transports of their
`certificate`, else `pairTransport`, always with `scope: "friend"`. `hello` and `revokedTokens`
are held 7 days; nothing else is held. What reaches nobody is not sent another way.

**Receiving.** The transport names who is sending by the certificates of the friends' records;
where two users claim one transport, the signer of the message is taken. An unknown transport is
nobody, and from it only a `hello` is of use, proven by its own key.

### 16.8 Online and reach

Since 0.1.0-beta.12. Kept in memory, never synced.

A friend is **online** while the transport reports one of their transports connected
(`friend.peerSeen`). A message, `lastSeenAtMs` and a document's `issuedAtMs` make nobody online.
Only a `friend` record is online, checked when read. Removal, block and unblock drop at once what
was known of the user, and nothing is recorded for a blocked or removed user. When the transport
stops, nothing is connected.

`inGame` is the game of the presence the friend published directly, while they are online and
that presence arrived within the last 20 minutes.

A transport is **reached** once `friend.peerSeen` reported it connected, a message came over it
(`friend.received`) or a send to it was `delivered`, since the engine started. A device of a
friend is `direct` when one of its transports was reached.

The host is told with `friendPresenceChanged` of every change of `online` or `inGame`, going
offline included. What running games are told of it, and how often, is in
[lapis-ipc.md](lapis-ipc.md).
