# Engine: User identity

Entry format: [README](../README.md#doc-standard). The user identity (`protocol/v1/lapis-identity.md`) is one Ed25519 key, and since 0.1.0-beta.12 one install is one identity: the key is made on a data directory and used only there. It lives only in the engine's `SecretStore` (the OS keychain by default), as service `lapis-identity`, account `user-key/<deviceId>`, where `deviceId` is the data directory's own, so two data directories of one OS user never share or overwrite an entry. A data directory that 0.1.0-beta.11 made an identity in still reads the fixed account `user-key` when its own records name the key there, and never writes it. `records.db` holds the public part only: a `userKey` op and this device's signed certificate, neither of which is synced. Opening the engine creates nothing and touches neither the keychain nor the op log for identity. Every call here runs on its own task. Source: `crates/lapis-engine/src/user_identity/`.

Calls that need an identity fail with `identity.none` when this device has none. Joining another device, key rotation, device revocation and the recovery kit are not offered; they are deferred to 0.6.0.

## Identity

### identity

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<IdentityState>`
- **Errors:** `identity.keychain`
- **Events:** -
- **Example:** `identity().await?` -> `{ state: "ready", userId, fingerprint: "HH3R", createdAt, deviceId }`
- **Notes:** `{state: "none"}` when nothing is recorded or when the records name a key this data directory does not hold. `ready` needs all of: the key in the keychain, its public key equal to the one the `userKey` op names, and a certificate for this device. The keychain is read only when an identity is recorded, so a device that never had one never touches it. Ops that do not verify are skipped and noted once as `identity.badSignature`.

### create_identity

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<IdentityState>`
- **Errors:** `identity.exists`, `identity.keyMissing`, `identity.keychain`
- **Events:** `identityChanged`
- **Example:** `create_identity().await?`
- **Notes:** Makes the key from OS randomness and keeps it in the keychain first; then, in one store write, the `userKey` op (UserID, public key, creation time) and this device's certificate (a random serial, the transport ids set so far). If the write fails the key is deleted again, and when the keychain fails nothing is written. Not allowed while this device is ready. When identity records exist but the keychain does not hold the key they name, the call is refused with `identity.keyMissing` and nothing is written: a new identity never replaces a recorded one.
