# Lapis user identity, v1

Since 0.1.0-beta.11. The formats of a standalone user identity: the UserID, signed documents,
device certificates and the device list, the join mailbox, and the recovery kit. They are
normative for every implementation that reads or writes them; the engine API that uses them is
in [../../docs/reference/engine/identity.md](../../docs/reference/engine/identity.md), and how the
ops travel is in [lapis-sync.md](lapis-sync.md) §3.9 and §6.8. Test vectors are in
[fixtures/identity/](fixtures/identity/): every vector below is a file there, and the domain tests
load those files, so this text and the code cannot drift apart.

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
  `deviceCertificate`, `deviceRevocation`, `deviceList`.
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
- The serialized envelope is at most **34 KiB** (34816 bytes); a larger one is refused.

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

`userId` must be the SHA-256 form of `publicKey`. If several `userKey` ops disagree, the earliest
`createdAtMs` is the key.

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

## 8. Fixtures

| File | Holds |
| :--- | :--- |
| `base32.json` | the RFC 4648 vectors in both cases |
| `base64url.json` | the RFC 4648 vectors in the URL alphabet, and what is refused |
| `user-id.json` | the public key, UserID and fingerprint of §3 |
| `envelope.json` | a signed `deviceCertificate` envelope with its signing bytes and signature |
| `join-code.json` | a request id, a join key and the code of §6 |
| `kit-v1.json` | a recovery kit made with low parameters, its bytes and text |
