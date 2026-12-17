# Engine: User identity

Entry format: [README](../README.md#doc-standard). The user identity (`protocol/v1/lapis-identity.md`) is one Ed25519 key that belongs to a person, not to a device. It lives only in the engine's `SecretStore` (the OS keychain by default), as service `lapis-identity`, account `user-key`; `records.db` and the op log never hold it. What is synced is the public part: a `userKey` op and one signed certificate for each device that holds the key. Opening the engine creates nothing and touches neither the keychain nor the op log for identity. A device gets the identity by [`create_identity`](#create_identity), by [`restore_identity`](#restore_identity) from a recovery kit, or by joining through a device that already has it ([`begin_join`](#begin_join)). Every call here runs on its own task. Source: `crates/lapis-engine/src/user_identity/`.

Calls that need an identity fail with `identity.none` when this device has none, and with `identity.revoked` after another device revoked it or rotated the user key ([`rotate_user_key`](documents.md#rotate_user_key)). The datasets `identity` and `joinMailbox` that carry these ops are described in `protocol/v1/lapis-sync.md` §6.8: `identity` is pushed only to end-to-end encrypted instances or ones with `set_remote_private_datasets`.

## Identity

### identity

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<IdentityState>`
- **Errors:** `identity.keychain`
- **Events:** -
- **Example:** `identity().await?` -> `{ state: "ready", userId, fingerprint: "HH3R", createdAt, deviceId, devices: [ ... ] }`
- **Notes:** `{state: "none"}` when nothing is recorded, when another device revoked this one or rotated the key, or when the ops name a key this device does not hold. `ready` needs all of: the key in the keychain, its public key equal to the one the `userKey` op names, and a live certificate for this device. The keychain is read only when an identity is recorded, so a device that never had one never touches it. `devices` is the devices holding a live certificate, this one first; one whose `device` record has not arrived yet is left out until it does. Ops that do not verify are skipped and noted once as `identity.badSignature`.

### create_identity

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<IdentityState>`
- **Errors:** `identity.exists`, `identity.keychain`
- **Events:** `identityChanged`, `devicesChanged`
- **Example:** `create_identity().await?`
- **Notes:** Makes the key from OS randomness and keeps it in the keychain first; then, in one store write, the `userKey` op (UserID, public key, creation time) and this device's certificate (a random serial, the transport ids set so far). If the write fails the key is deleted again, and when the keychain fails nothing is written. Clears the `identity.revoked` marker. Not allowed while this device is ready; a device that holds some other, uncertified key makes a new identity.

### restore_identity

- **Since:** 0.1.0-beta.11
- **Params:** `kit: String`, `passphrase: String`
- **Result:** `Result<IdentityState>`
- **Errors:** `identity.exists`, `identity.badKit`, `identity.keychain`
- **Events:** `identityChanged`, `devicesChanged`
- **Example:** `restore_identity(kit.text, "correct horse battery staple".into()).await?`
- **Notes:** `kit` is the text form (case, spaces and dashes ignored, checksum checked) or the base64url of the bytes. The key derivation reads its cost from the kit's header, after checking it against the format's bounds. A wrong passphrase and a damaged kit are both `identity.badKit`. Stores the key, then writes the `userKey` op (with the creation time from the kit) and a new certificate for this device; the older certificates and revocations arrive by sync. Clears the `identity.revoked` marker, so a revoked device can be restored.

### export_recovery_kit

- **Since:** 0.1.0-beta.11
- **Params:** `passphrase: String`
- **Result:** `Result<RecoveryKitDto>`
- **Errors:** `identity.none`, `identity.revoked`, `identity.weakPassphrase`, `identity.keychain`
- **Events:** -
- **Example:** `export_recovery_kit("correct horse battery staple".into()).await?`
- **Notes:** The passphrase has at least 12 characters (Unicode scalar values). A random salt and nonce are made for each kit; the key derivation is Argon2id with `EngineConfig::kit_kdf` (the contract's 64 MiB, 3 passes, 1 lane unless a host sets less; the kit records what was used, so any kit restores anywhere). The engine keeps and logs nothing of the kit or the passphrase. Takes about a second at the contract's cost.

### revoke_device

- **Since:** 0.1.0-beta.11
- **Params:** `device_id: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `identity.revoked`, `sync.thisDevice`
- **Events:** `deviceRevoked`, `devicesChanged`
- **Example:** `revoke_device(&other).await?`
- **Notes:** Writes a signed `deviceRevocation` for the device's current certificate serial; revocations only grow, so nothing is tombstoned and a device that joins again gets a new serial. Revoking this device is `sync.thisDevice`. A device with no live certificate is left as it is (no write, no event). The revoked device finds out when the op reaches it: it deletes its key from the keychain, sets the `identity.revoked` marker and sends `identityChanged` (`none`) and `deviceRevoked` for itself. A revocation can't be undone; restoring a kit on that device certifies it again.

## Joining another device

A device with no identity asks for one through the `joinMailbox` dataset, which every sync instance carries; a ready device grants it. The carrier authenticates the joining device (whoever can sync with the user can ask), and the user is the second factor: the joining device shows a code and the user types it on the approving one. The code is computed on both sides from the request and appears only in the result of `begin_join`, never in `join_requests`, an event or a synced record. Details: `protocol/v1/lapis-identity.md` §6.

### begin_join

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<JoinRequestDto>`
- **Errors:** `identity.exists`, `join.tooMany`, `identity.keychain`
- **Events:** -
- **Example:** `begin_join().await?` -> `{ requestId, deviceId, joinKey, code: "FNAUJ-5HXTO", name, os, createdAtMs, expiresAtMs }`
- **Notes:** Makes a one-time X25519 key from OS randomness, keeps its secret in the keychain as account `join/<requestId>` first, then writes the `joinRequest` op. `name` is this device's sync name and `os` its record's. The request lives 15 minutes. At most 3 open requests of this device and 10 in all, expired ones not counted, else `join.tooMany`. The returned `code` is the only place a code appears: show it to the user. Before it counts, this device removes its own expired requests.

### join_requests

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<Vec<JoinRequestInfo>>`
- **Errors:** `identity.none`, `identity.revoked`
- **Events:** -
- **Example:** `join_requests().await?`
- **Notes:** The open requests of other devices, oldest first: well formed, not expired, not granted, and within the limits (of each device the newest 3, of all the newest 10; the oldest extra ones are ignored). No code. Times are Unix epoch milliseconds. The host is told of each new one by `joinRequested`.

### approve_join

- **Since:** 0.1.0-beta.11
- **Params:** `request_id: &str`, `code: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `identity.revoked`, `identity.joinExpired`, `join.stale`, `join.codeMismatch`, `join.cancelled`, `join.tooMany`, `identity.badGrant`
- **Events:** `devicesChanged`, `identityChanged`
- **Example:** `approve_join(&request.request_id, "fnauj5hxto").await?`
- **Notes:** `code` is what the user read off the joining device; case, spaces and dashes are ignored. An unknown or expired request (or one of the oldest extras of a device) is `identity.joinExpired`; a request already granted, rejected, used or cancelled, or one this device saw expire, be used or be rejected in the last 24 hours, is `join.stale`. A wrong code is `join.codeMismatch` and changes nothing; the second wrong code for the request cancels it (a tombstone) and is `join.cancelled` with `data.reason` `"codeMismatch"`, after which the request is `join.stale` and the joining device must call `begin_join` again. When two open requests have the same code, both are refused with `join.codeMismatch` (not counted as a wrong code). With 32 live devices it is `join.tooMany`. Otherwise it writes the new device's certificate (a new serial, no transport ids) and the `joinGrant`: the user key sealed to the request's one-time key, the certificate and the signed device list, in one write. A request whose join key is a low-order point is `identity.badGrant`.

### reject_join

- **Since:** 0.1.0-beta.11
- **Params:** `request_id: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `identity.revoked`, `identity.joinExpired`, `join.stale`
- **Events:** -
- **Example:** `reject_join(&request.request_id).await?`
- **Notes:** Deletes the request (a tombstone) and remembers it as ended for 24 hours. An unknown request is `identity.joinExpired`; one already answered is `join.stale`. The joining device then finds its request gone: its `complete_join` is `identity.joinExpired`.

### complete_join

- **Since:** 0.1.0-beta.11
- **Params:** `request_id: &str`
- **Result:** `Result<IdentityState>`
- **Errors:** `identity.exists`, `identity.joinExpired`, `identity.badGrant`, `identity.keychain`
- **Events:** `identityChanged`, `devicesChanged`
- **Example:** `complete_join(&request.request_id).await?`
- **Notes:** The joining device does this by itself when the grant syncs in; a host calls it after a restart, or to check. `{state: "none"}` while no grant has arrived. No own request with that id, or an expired one, is `identity.joinExpired` and removes the one-time key. Grants are tried lowest clock first; one counts when it opens with the one-time key, its certificate names this device and is signed by the key inside, and the signed device list verifies, names the same user and holds that certificate. Any other grant is skipped (`identity.badGrant` when none counts, logged as a diagnostic when it was tried by itself). It then stores the user key, writes the `userKey` op (unless the log holds a version of it that verifies: a garbled op for the same entity, however new, never counts as held), the certificate, the live certificates of the list that the log lacks (an entity counts as held only through a version that verifies under the granted key and names that entity), and tombstones the request and its grants, deletes the one-time key, clears the revoked marker and emits `identityChanged {state: ready}`. The revoked serials of the list are not written as ops: they are serials, not signed revocations, and reach this device through sync. Grants for a request already completed are ignored.
