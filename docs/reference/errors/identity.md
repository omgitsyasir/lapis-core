# Error codes: Identity

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

`identity.` and `join.` codes come from the user identity (`protocol/v1/lapis-identity.md`,
[engine/identity.md](../engine/identity.md)). No message holds a key, a passphrase or a join code.

## `identity.`

### identity.none

- **Since:** 0.1.0-beta.11
- **Meaning:** The call needs a user identity on this device and there is none, or this device is not certified (it holds no live certificate or lacks the key).
- **Returned by:** `export_recovery_kit`, `revoke_device`, the join calls that need an identity
- **Notes:** `identity()` itself never fails with it: it says `{state: none}`. After another device revoked this one the code is `identity.revoked` instead.

### identity.exists

- **Since:** 0.1.0-beta.11
- **Meaning:** This device already has a user identity.
- **Returned by:** `create_identity`, `restore_identity`, `begin_join`, `complete_join`
- **Notes:** Nothing was written.

### identity.joinExpired

- **Since:** 0.1.0-beta.11
- **Meaning:** The join request is unknown, older than 15 minutes, or not one this device may approve (one of the oldest extras of a device).
- **Returned by:** `approve_join`, `reject_join`, `complete_join`
- **Notes:** Judged by the engine's clock against the request's `expiresAtMs`. The first call that sees a request expire gets this code; later ones get `join.stale`. `complete_join` also deletes the one-time key.

### identity.badGrant

- **Since:** 0.1.0-beta.11
- **Meaning:** A join grant could not be opened or does not name this device, or its documents do not verify.
- **Returned by:** `complete_join`; a `diagnostic` log entry when the grant arrives on its own
- **Notes:** Other grants for the request are still tried.

### identity.badKit

- **Since:** 0.1.0-beta.11
- **Meaning:** The recovery kit could not be read or opened: wrong format, wrong checksum, damaged, or the wrong passphrase.
- **Returned by:** `restore_identity`
- **Notes:** A wrong passphrase and a damaged kit are not told apart. A header asking for more key-derivation work than the format allows is refused before any work is done.

### identity.weakPassphrase

- **Since:** 0.1.0-beta.11
- **Meaning:** The passphrase for a recovery kit has fewer than 12 characters.
- **Returned by:** `export_recovery_kit`
- **Notes:** Counted in Unicode scalar values, not bytes.

### identity.revoked

- **Since:** 0.1.0-beta.11
- **Meaning:** Another device of the user revoked this device's certificate, or rotated the user key (`rotate_user_key`) while this device still held the old one; the key was deleted from the keychain.
- **Returned by:** every call that needs an identity, in place of `identity.none`
- **Notes:** Until `create_identity`, `restore_identity` or a completed join clears the device-local `identity.revoked` marker. After a rotation, join again through the device that rotated the key; when two did ([`identity.rotationConflict`](#identityrotationconflict)), the one that approves the join decides which key this device gets.

### identity.keychain

- **Since:** 0.1.0-beta.11
- **Meaning:** The system keychain could not be used to keep, read or delete the user key.
- **Returned by:** `create_identity`, `restore_identity`, `identity` and the calls that need the key
- **Notes:** Nothing is written when keeping the key fails. The message is the keychain's own and never holds a secret.

### identity.invalidTransportIds

- **Since:** 0.1.0-beta.11
- **Meaning:** A device's transport ids are not valid: more than 8, a `kind` not matching `^[a-z][a-z0-9.-]{0,31}$`, or an `id` that is not 1 to 128 bytes.
- **Returned by:** none of the public calls yet: the engine's internal transport-id update, which a later release wires to a sidecar
- **Notes:** The previous ids stay.

### identity.badSignature

- **Since:** 0.1.0-beta.11
- **Meaning:** Received identity ops did not verify (a signature, a UserID that does not belong to the key, a certificate filed under another entity) and were skipped.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** Logged when the number of skipped ops changes, not on every read. Source: `lapis-engine/src/user_identity/mod.rs`.

### identity.rotationConflict

- **Since:** 0.1.0-beta.11
- **Meaning:** Verified rotations replaced one user key by different new keys: two devices rotated before hearing of each other, or someone else who holds the old key signed one. The user now has two separate identities until they settle it.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** A device that holds one of the new keys (or a key rotated onward from it) keeps it and stays ready. Logged once per competing new UserID per engine run; the message holds no key or document content. To settle it, the user picks an identity: another device of the other identity revokes each of its devices with `revoke_device`, and each then joins through the kept one. No call makes a device leave its identity by itself. A user who did not make the other rotation should treat the old key as compromised and confirm the new fingerprint with friends outside Lapis. Source: `lapis-engine/src/user_identity/mod.rs`.

## `join.`

### join.codeMismatch

- **Since:** 0.1.0-beta.11
- **Meaning:** The code typed on an approving device is not the one the joining device shows, or two open requests have the same code.
- **Returned by:** `approve_join`
- **Notes:** Nothing was changed. A second wrong code for the same request cancels it: that call is `join.cancelled`. Two open requests with the same code are both refused with this code and are not counted.

### join.cancelled

- **Since:** 0.1.0-beta.11
- **Meaning:** The second wrong code for a join request: the request was cancelled.
- **Returned by:** `approve_join`
- **Data:** `{"reason": "codeMismatch"}`
- **Notes:** The request is deleted. Later calls for it are `join.stale`, and the joining device calls `begin_join` again. Hosts need not count tries.

### join.stale

- **Since:** 0.1.0-beta.11
- **Meaning:** The join request was already granted, rejected, cancelled or used.
- **Returned by:** `approve_join`, `reject_join`
- **Notes:** Nothing was written. A device remembers the requests it saw end for 24 hours; one deleted in the op log stays stale for good.

### join.tooMany

- **Since:** 0.1.0-beta.11
- **Meaning:** Too many open join requests (3 for one device, 10 in all), or the identity already has 32 live devices.
- **Returned by:** `begin_join`, `approve_join`
- **Notes:** Expired requests do not count.
