# Engine: Sync instances

Entry format: [README](../README.md#doc-standard). An instance is one configured use of a `Remote` extension (`protocol/v1/lapis-sync.md` §5.2, §6). Its secrets live in the OS keychain; every call here runs on its own task. [`extension_call`](extensions.md#extension_call) calls an instance's `authorize`, `test`, `unlock`, `lock`, `status` and `x.*` methods. Source: `crates/lapis-engine/src/remote_api.rs`, `remote_edit.rs`.

## Instances

### add_remote

- **Since:** 0.1.0-beta.9
- **Params:** `extension_id: &str`, `config: Value`, `name: Option<String>`
- **Result:** `Result<RemoteDto>`
- **Errors:** `extension.notFound`, `sync.notARemote`, `sync.invalidRemoteConfig`, `extension.secretStoreUnavailable`, `extension.notRunning`
- **Events:** `remotesChanged`, `extensionProcessChanged`
- **Example:** `add_remote("Vault", json!({"bucket": "b", "token": "..."}), None).await?`
- **Notes:** Checks `config` against the extension's `instanceSchema`, stores it without secrets (secret fields go to the keychain under `/remotes/<remoteId><pointer>`), starts the extension's process when it has none (`initialize`, then `configure` for every instance) and asks `status`. `sync.notARemote` is also returned for a disabled extension or one with `maxInstances` instances. `sync.invalidRemoteConfig` carries `data.paths`, from the schema or from the sidecar's `remote.invalid-config`; nothing is kept then. A status of `authRequired` or `locked` is a normal result. `name` defaults to the extension's name.

### update_remote

- **Since:** 0.1.0-beta.9
- **Params:** `remote_id: &str`, `config: Value`
- **Result:** `Result<RemoteDto>`
- **Errors:** `sync.remoteNotFound`, `sync.invalidRemoteConfig`, `extension.secretStoreUnavailable`
- **Events:** `remotesChanged`
- **Example:** `update_remote(&id, json!({"bucket": "b2"})).await?`
- **Notes:** Replaces the config and sends `configure` again. Secrets follow `set_extension_config`: a string sets, `null` clears, an absent field keeps. When the sidecar refuses the config the old config and secrets are kept. An instance that waited for the user (see [Automatic passes](sync.md#automatic-passes)) is tried again within seconds.

### rename_remote

- **Since:** 0.1.0-beta.9
- **Params:** `remote_id: &str`, `name: &str`
- **Result:** `Result<RemoteDto>`
- **Errors:** `sync.remoteNotFound`, `sync.invalidRemoteConfig`
- **Events:** `remotesChanged`
- **Example:** `rename_remote(&id, "Home").await?`
- **Notes:** The name is trimmed, 1 to 128 bytes, without control characters; a refusal has `data.paths` `['/name']`.

### set_remote_datasets

- **Since:** 0.1.0-beta.9
- **Params:** `remote_id: &str`, `datasets: Vec<Dataset>`
- **Result:** `Result<RemoteDto>`
- **Errors:** `sync.remoteNotFound`, `sync.invalidRemoteConfig`
- **Events:** `remotesChanged`
- **Example:** `set_remote_datasets(&id, vec![Dataset::Saves]).await?`
- **Notes:** A non-empty subset of the datasets its extension carries, de-duplicated and kept in `Dataset::ALL` order; a refusal has `data.paths` `['/datasets']`.

### remotes

- **Since:** 0.1.0-beta.9
- **Params:** -
- **Result:** `Result<Vec<RemoteDto>>`
- **Errors:** -
- **Events:** -
- **Example:** `remotes().await?`
- **Notes:** Every instance, oldest first. `status` is the sidecar's own while its process runs; else `error` with `extension.disabled`, `extension.notRunning`, `extension.crashLoop` or `extension.protocolMismatch`. Statuses are kept in memory only.

### remove_remote

- **Since:** 0.1.0-beta.9
- **Params:** `remote_id: &str`
- **Result:** `Result<()>`
- **Errors:** `sync.remoteNotFound`
- **Events:** `remotesChanged`, `extensionProcessChanged`
- **Example:** `remove_remote(&id).await?`
- **Notes:** Sends `forget` (best effort, 10 s), stops syncing, deletes the row, its sync state, unpushable list, keychain entries and staging folders, and ends the extension's process when it was the last instance. What was synced stays.
