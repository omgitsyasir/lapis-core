# Error codes: Identity

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

`identity.` and `join.` codes come from the user identity (`protocol/v1/lapis-identity.md`,
[engine/identity.md](../engine/identity.md)). No message holds a key, a passphrase or a join code.

## `identity.`

### identity.none

- **Since:** 0.1.0-beta.11
- **Meaning:** The call needs a user identity on this device and there is none, or this device is not certified (it holds no live certificate or lacks the key).
- **Returned by:** the signed document and friend calls
- **Notes:** `identity()` itself never fails with it: it says `{state: none}`.

### identity.exists

- **Since:** 0.1.0-beta.11
- **Meaning:** This device already has a user identity.
- **Returned by:** `create_identity`
- **Notes:** Nothing was written.

### identity.keyMissing

- **Since:** 0.1.0-beta.12
- **Meaning:** Identity records exist in this data directory, but the keychain does not hold the key they name.
- **Data:** -
- **Retry:** Only after the keychain entry is back
- **Returned by:** `create_identity`
- **Notes:** Nothing was written. A new identity never replaces a recorded one.

### identity.keychain

- **Since:** 0.1.0-beta.11
- **Meaning:** The system keychain could not be used to keep, read or delete the user key.
- **Returned by:** `create_identity`, `identity` and the calls that need the key
- **Notes:** Nothing is written when keeping the key fails. The message is the keychain's own and never holds a secret.

### identity.invalidTransportIds

- **Since:** 0.1.0-beta.11
- **Meaning:** A device's transport ids are not valid: more than 8, a `kind` not matching `^[a-z][a-z0-9.-]{0,31}$`, or an `id` that is not 1 to 128 bytes; or the ids would put this device's certificate over 448 bytes (one id of up to 128 bytes, or two of about 100, fits).
- **Returned by:** none of the public calls yet: the engine's internal transport-id update, which a later release wires to a sidecar
- **Notes:** The previous ids stay.

### identity.badSignature

- **Since:** 0.1.0-beta.11
- **Meaning:** Received identity ops did not verify (a signature, a UserID that does not belong to the key, a certificate filed under another entity) and were skipped.
- **Returned by:** a `diagnostic` log entry (warning)
- **Notes:** Logged when the number of skipped ops changes, not on every read. Source: `lapis-engine/src/user_identity/mod.rs`.

## `join.`
