# Writing extensions

An extension is a folder with a manifest and files. An extension program can **acquire** a
game's files, **describe**, search and version-check games
([metadata providers](#metadata-providers)) or run beside one ([companions](#companions)).
An overlay pack changes a game's files while it runs. This page is the guide; the exact rules are in
[package and integrity](../protocol/v1/lapis-extension-package.md),
[sidecar protocol](../protocol/v1/lapis-extension-sidecar.md) and the
[manifest schema](../protocol/v1/lapis-extension.schema.json).

## Package and manifest

```text
<data_dir>/extensions/example-provider/1.0.0/
  lapis-extension.json
  bin/sidecar.exe
```

```json
{
  "schemaVersion": 2,
  "id": "example-provider",
  "version": "1.0.0",
  "kind": "Acquisition",
  "displayName": "Example provider",
  "provides": ["acquisition:example"],
  "permissions": ["network"],
  "platforms": ["windows"],
  "entryPoints": ["bin/sidecar.exe"],
  "files": [{ "path": "bin/sidecar.exe", "size": 123456, "blake3": "<64 hex>" }]
}
```

- The two folder names must equal `id` and `version`.
- **Every** file except the manifest is listed, with its size and BLAKE3. An extra, missing or
  changed file refuses the package, so never write into your own package folder.
- `kind` is `Acquisition`, `MetadataProvider`, `Overlay`, `Companion`, `Remote` or `Service`
  ([Remote](#remote) runs when it has an instance; [Service](#service) runs when it is enabled
  and, if it says `demand`, called).
- A `provides` entry uses the kind's prefix, e.g. `acquisition:<key>`.
- `permissions` are `network`, `server`, `gameFiles` and (since 0.1.0-beta.10) `library`, which
  lets a [Service](#service) hear of runs and read the library. **They are not a sandbox:** an
  enabled program runs with the player's rights.
- `platforms` is `windows`, `linux`, `macos`, or empty for all.
- `schemaVersion` is `2` ([schema](../protocol/v1/lapis-extension.schema.json)). Version 1
  manifests still load (a missing `schemaVersion` reads as 1; any other version is refused),
  see [Manifest versions](#manifest-versions).
- `publisherKey` and `signature`, which version 1 manifests carry, are ignored.

`ExtensionManifest` is `lapis_domain::ExtensionManifest`; call `validate()` on it before
shipping. [`lapis-extpack`](#packaging-and-publishing) fills in `files` for you.

## Packaging and publishing

`lapis-extpack` (crate `crates/lapis-extpack`) makes the zip an install expects and
checks it with the same unpack code `install_extension` runs. Build it with
`cargo build --release -p lapis-extpack`.

```text
lapis-extpack pack --manifest packaging/lapis-extension.linux.json --platform linux \
                   --root staging/linux --out dist [--version 1.2.3]
lapis-extpack verify --zip dist/lapis-extension-linux.zip [--platform linux]
```

- `pack`: the `--manifest`
  template holds `id`, `version`, `kind`, `displayName`, `entryPoints`, `provides` and so on;
  `files` and `platforms` are filled in, and `schemaVersion` is always written as `2`, whatever
  the template says. `--root` is the staging
  tree: every file below it is listed, and links, a root-level `lapis-extension.json` and
  unsafe names are refused. Each entry point must be one of those files. A template whose
  `platforms` is not empty must list `--platform`. The zip is
  `<out>/lapis-extension-<platform>.zip`, byte-identical for the same inputs (manifest first,
  files sorted, fixed timestamps), and is verified before it is put in place. It prints `zip`,
  `sha256` and `blake3`.
- `verify` unpacks the zip into a scratch folder exactly like an install: layout, the exact file
  list, sizes and hashes. `--platform` may be left out only when the package lists exactly one
  platform. On success it prints `ok <id> <version> <platform>`.
- `help` (or `--help`, `-h`) prints the usage.

`--version` must be semver, and `--out` may not be inside `--root`. Entry points are packed as
executable, and so is any staged file that already has its execute bit. Exit codes: 0 on
success, 1 on a failure, 2 on a usage error.

### Release workflow

Extension repositories can call the reusable workflow
`.github/workflows/extension-release.yml`. It builds `lapis-extpack` from `core-ref`, packs
and verifies one zip per platform from the staging artifacts your build job uploaded, and
creates or updates the GitHub Release for `tag` with the zips and a `SHA256SUMS` file (a
prerelease when the version part of the tag has a pre-release, such as `v0.2.0-rc.1`). Inputs: `tag`, `platforms` (space-separated),
`manifest` (a path with `{platform}`), `artifact` (an artifact name with `{platform}`),
`core-ref` (a lapis-core tag or commit; required, so the tool you pack with is pinned), and
optionally `version`, `tag-prefix` and `core-repository`. Give
`tag-prefix` (for example `example-ext-`) when the repository uses per-extension tags: the
version is read after the prefix and an optional `v`, ignoring `+build` metadata, so
`example-ext-v0.1.0` is a full release that installs find without naming the tag. Artifacts lose Unix
execute bits in transit, so only entry points come out executable. The tag must already exist;
for a release that exists, assets are replaced and its prerelease flag is left as it is.

The job runs in the `environment: release` of the calling repository. It takes no secrets.

```yaml
name: release
on:
  push:
    tags: ['v*']

jobs:
  build:
    strategy:
      matrix:
        platform: [windows, linux]
    runs-on: ${{ matrix.platform == 'windows' && 'windows-latest' || 'ubuntu-latest' }}
    steps:
      - uses: actions/checkout@v7
      - run: ./scripts/stage.sh staging   # your build: the files the zip should hold
      - uses: actions/upload-artifact@v7
        with:
          name: staging-${{ matrix.platform }}
          path: staging

  publish:
    needs: build
    permissions:
      contents: write
    uses: omgitsyasir/lapis-core/.github/workflows/extension-release.yml@<tag>
    with:
      tag: ${{ github.ref_name }}
      platforms: windows linux
      manifest: packaging/lapis-extension.{platform}.json
      artifact: staging-{platform}
      core-ref: <tag of lapis-core>
```

## Integrity

Every check is on the package's own content; nothing depends on who made it.

- The version folder holds exactly the files in `files`, each with its listed size and BLAKE3,
  and no links (`extension.integrity`).
- `platforms` is empty or names this platform (`extension.wrongPlatform`).
- At most 5000 files and 2 GiB, a manifest of at most 4 MiB, an archive of at most 2 GiB
  (`extension.tooLarge`).
- An archive holds no entry outside the package, no absolute path, no link and nothing unlisted
  (`extension.badArchive`).

They run at install, at every reload, when the extension is enabled, and again right before it
is used: a sidecar is started or an overlay pack applied. `extensions().errors` and each
record's `problem` say why a package is not usable. The exact rules are in
[package and integrity](../protocol/v1/lapis-extension-package.md).

An executable package starts disabled: every version 2 kind counts as one (so does any package
with entry points or program-like files). Enabling it is all it takes:

```rust
engine.reload().await?;                                      // scan the folders
engine.set_enabled("example-provider", true).await?;
```

An update keeps the player's choice.

## Where an extension came from

The core has no notion of publishers or of approval, and gives no source special standing
beyond the rules below. Each record carries `source`
([`ExtensionSource`](reference/dtos.md#extensionsource), since `0.1.0-beta.6`):

| `source` | Installed by |
| :--- | :--- |
| `bundled` | the host's [bundled extensions](#bundled-extensions), on open |
| `github` | `install_extension` / `update_extension` |
| `file` | `install_extension_file` |
| `folder` | `install_extension_folder`, or a package put into an extension folder by hand |

A host may label `bundled` as it likes. Consent is the host's job: it asks the player once, when
the extension is installed, and then calls `set_enabled(id, true)`. Bundled installs are the
exception: the host chose to ship them, so a new one starts enabled.

Which source may replace an installed id:

- `bundled` only by `bundled`, and a `bundled` package never replaces another source;
- `github` only by a release of the same repository;
- `file` and `folder` by each other (both are local);
- anything else is `extension.sourceConflict`, and nothing changes.

## Installing from GitHub Releases

Publish the package as a zip asset of a release ([layout and naming](../protocol/v1/lapis-extension-releases.md)):

```rust
let installed = engine.install_extension("owner/repo", InstallOptions::default()).await?;
let updates = engine.check_extension_updates(UpdateOptions::default()).await?;
let updated = engine.update_extension(&installed.id, UpdateOptions::default()).await?;
```

`InstallOptions` is `{tag, tagPrefix, assetPattern, githubToken}`, all optional, and
`UpdateOptions` is `{githubToken}`. The token is only for that call. The three calls need no
reload, and install and update publish `ExtensionsChanged`.

- A new install is **disabled**. An update keeps the player's choice.
- The record has `source` `github`.
- Packages go into the first extension folder, as `{id}/{version}`. The versions they replace are
  moved to `.replaced/{id}/` there, which keeps the previous copy only.
- An id that is on disk from a folder or from another repository is not replaced.
- A download that stays silent for 60 s fails with `extension.downloadFailed`. A slow one that
  keeps coming is not cut off.
- `check_extension_updates` returns one `ExtensionUpdate` for each extension that came from a
  release: `{extensionId, installedVersion, installedTag, latestTag, available, error}`.
  `update_extension` returns nothing when there is no newer release.

| Code (`extension.`) | Meaning |
| :--- | :--- |
| `invalidRepo` | not `owner/repo` |
| `releaseNotFound` | no such repository or tag; a private one needs a token |
| `assetNotFound`, `assetAmbiguous` | no release has a matching asset, or the chosen one has several |
| `unauthorized`, `rateLimited`, `downloadFailed` | GitHub refused the token, its limit is used up, or the transfer failed |
| `badArchive`, `invalidManifest` | the archive's layout or the manifest is wrong |
| `integrity`, `wrongPlatform`, `tooLarge` | a file's size or hash differs, the package is for another platform, or it is over a limit |
| `notUsable` | the package can't be used for another reason, such as not being found by the last reload |
| `sourceConflict`, `idMismatch` | the id belongs to another source, or a release holds another id |
| `inUse` | files of the installed version are open; nothing changed |
| `notFromRelease` | `update_extension` on an extension that was put there by hand |

### Installing a local file

`engine.install_extension_file(path)` installs a `lapis-extension-<platform>.zip` that is
on disk, such as one a friend sent. The file goes through the same checks as a release asset
(layout, manifest, hashes, platform, the 2 GiB limit; a link or folder is refused) and
the same commit, and publishes `ExtensionsChanged` once.

- The record has `source` `file` (its `sourceKey` stays `folder`), and a new extension is
  **disabled**.
- Installing the same id again from a file replaces it as an update does: the old version goes to
  `.replaced/{id}/`, and the player's choice is kept.
- It is not updatable: `update_extension` answers `extension.notFromRelease`.
- An id installed from a GitHub release or bundled is refused with `extension.sourceConflict`,
  and so is a release install over an id installed from a file. A file only replaces an id in
  the first extension folder.
- A manifest of a [removed kind](#manifest-versions) is `extension.unsupportedKind`.

### Installing a package folder

`engine.install_extension_folder(path)` installs an unpacked package: a folder holding a
`lapis-extension.json` and the files it lists, such as one being developed. The manifest and
exactly the listed files are copied into the first extension folder; the source folder is left
as it is. It publishes `ExtensionsChanged` once.

- A path that is not a folder is `extension.badArchive`; a folder without
  `lapis-extension.json` is `extension.invalidManifest`.
- The same integrity checks as a zip apply: a missing, changed or unlisted file, or a link
  anywhere in the folder, is `extension.integrity`; then platform and size.
- The record has `source` `folder` and starts **disabled**. It replaces a `file` or `folder`
  install of the same id as an update does, keeping the player's choice.

### Uninstalling

`engine.uninstall_extension(id)` removes the package folder and the record (with its release
origin) and publishes `ExtensionsChanged`. The extension's data folder
(`<data_dir>/extension-data/<id>`) is kept, so a reinstall finds its data. Its secrets are
deleted from the OS keychain (service `lapis-extension/<lowercased id>`): every account it ever
stored, which the engine records (the pointers only, never the values) because a keychain can't
list them, not only those of its current schema. When the keychain can't be used it uninstalls
anyway, keeps those records and logs a warning `extension.secretStoreUnavailable`.

- A bundled extension can't be uninstalled (`extension.bundled`); disable it instead.
- `extension.inUse` while it runs: a sidecar of it is alive, or it is an `Overlay` or
  `Companion` and a game is running. Also when its folder can't be moved; nothing changes then.
- A package outside the first extension folder is not removed (`extension.notUsable`); an
  unknown id is `extension.notFound`.

## Bundled extensions

A host can ship extensions: set `EngineConfig.bundled_extensions_dir` to a folder of package
zips. On every open, after the first scan, each `*.zip` directly in it (by name) is installed:

- with `source` `bundled`, when the id is not installed, or the installed bundled version is
  older (semver; a non-semver version sorts below any semver one) or its package is not sound;
- a new bundled install is **enabled**; an update keeps the player's choice, so one the player
  disabled stays disabled;
- the same or an older version changes nothing;
- a zip for another platform is skipped without a word, so a host may ship every platform's
  zips in one folder;
- a bundled zip never replaces the same id installed from GitHub, a file or a folder: the
  player's package is kept and the zip is reported failed with the `sourceConflict` message.

`StartupReport.bundled` says what happened: `installed` and `updated` (ids) and `failed`
(`{file, reason}`, each also logged as an `extension.loadError` warning). A bundled extension
can be disabled with `set_enabled`, not uninstalled. Opening never fails because of a bundled
zip; a missing folder installs nothing.

## Where an extension stands

Each record in `extensions()` says so as data: `enabled`, `isExecutable`, and `problem`, the
reason in words why it can't be used (bad files, wrong platform, the package is gone), when
there is one. `source` says how it was installed; `sourceKey` is `folder` or
`github:<owner>/<repo>`.

## Provider lookup

A transfer names a `driverKey`. The engine looks, in this order:

1. A built-in provider for the key, or for its family (the part before the first dot).
2. An extension providing `acquisition:<key>` exactly.
3. An extension providing `acquisition:<family>`.

So `acquisition:depot` also serves `depot.anything`. If two extensions claim one capability,
the lower `id` wins and `registry().conflicts` lists the other. Lookup happens at each enqueue
and download attempt, so enabling or disabling needs no restart. Nothing found is
`transfer.unknownProvider`.

## Lifecycle

- One process per operation, started from `entryPoints[0]` with no arguments, after the package's
  integrity is checked again. On Windows ship an `.exe`; on Unix set the execute bit.
- It runs in `<data_dir>/extension-data/<id in lower case>/`, which persists and belongs to the
  extension; only `.lapis/` inside it is the engine's and must not be written. The environment
  is cleared apart from `PATH`, temp and home variables and these:

  | Variable | Value |
  | :--- | :--- |
  | `LAPIS_EXTENSION_ID` | the extension's id |
  | `LAPIS_EXTENSION_DATA_DIR` | its data folder (also the working folder) |
  | `LAPIS_EXTENSION_CONFIG` | the path of `<data folder>/.lapis/extension-config.json` (see [Config](#config)) |
  | `LAPIS_EXTENSION_SECRETS` | since 0.1.0-beta.7: a JSON object of its stored secrets, `{"/webApiKey": "..."}`; only when one is stored |
  | `LAPIS_PROTOCOL_VERSION` | `1` |
- It dies with the operation, along with its children. There are no long-running daemons.
- It is killed after 5 minutes without any output, so keep sending `progress`.

## Protocol

JSON-RPC 2.0, one object per line. stdin is from the host, stdout carries **only** messages,
stderr is free-form log.

```text
> {"jsonrpc":"2.0","id":1,"method":"acquire","params":{...}}
< {"jsonrpc":"2.0","method":"log","params":{"line":"starting"}}
< {"jsonrpc":"2.0","method":"progress","params":{"bytesDone":7,"bytesTotal":7}}
< {"jsonrpc":"2.0","id":1,"result":{"content":{}}}
```

- `params`: `protocolVersion`, `capability`, `jobId`, `canonicalId`, `title`, `stagingDir`,
  `dataDir`, `driverState`, `attempt`.
- Put files in `stagingDir` only. It may hold files from an earlier attempt: continue.
- Notifications: `progress`, `log`, and `driverState` (`{"state": string}`), which is handed
  back on a resume. Save it as you go.
- `cancel` arrives as a notification on stdin. Respond and exit within 10 s.
- Answer once, with id `1`: `result.content` with `actions`, `roms` and `savePaths` (all
  optional) and an optional `expectedTreeHash`; or `error` with `data.code`, `data.retryable`
  and `data.action`.
- Deliver `actions` or `roms`, or a new game ends up `Staged` rather than `Installed`.
- The engine checks the delivered `actions` before it writes them: a relative `executable` and
  `workingDir` that stay inside the install, no `env`, and the executable a regular file (not a
  link) among the delivered files. Otherwise the transfer fails with `delivery.invalidAction`.

## Minimal sidecar

Uses `serde_json`. It writes one file and reports no launch actions.

```rust
fn sidecar() -> Result<(), Box<dyn std::error::Error>> {
    let mut first = String::new();
    std::io::stdin().lock().read_line(&mut first)?;
    let request: Value = serde_json::from_str(&first)?;
    let params = &request["params"];
    let staging = Path::new(params["stagingDir"].as_str().ok_or("no stagingDir")?);

    send(json!({"jsonrpc": "2.0", "method": "log", "params": {"line": "starting"}}))?;
    std::fs::write(staging.join("data.bin"), b"example")?;
    send(json!({"jsonrpc": "2.0", "method": "progress", "params": {"bytesDone": 7, "bytesTotal": 7}}))?;
    send(json!({"jsonrpc": "2.0", "id": 1, "result": {"content": {}}}))
}

/// One message per line on stdout; anything else there fails the operation.
fn send(message: Value) -> Result<(), Box<dyn std::error::Error>> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{message}")?;
    out.flush()?;
    Ok(())
}
```

It ignores `cancel`, so the engine kills it after the grace period. A real provider should
keep reading stdin while it works.

## Metadata providers

A `MetadataProvider` package provides `metadata:<namespace>`, the part of a canonical id before
the colon: `metadata:steam` describes `steam:` games. It is a program like a provider of files,
enabled and started the same way, and it answers
[`describe`](../protocol/v1/lapis-extension-sidecar.md#describe-host-to-sidecar) instead of
`acquire`:

```text
> {"jsonrpc":"2.0","id":1,"method":"describe","params":{"canonicalId":"steam:70",...}}
< {"jsonrpc":"2.0","id":1,"result":{"metadata":{"description":"..."},"artwork":[{"kind":"Poster","file":"poster.png"}]}}
```

Image files go in `stagingDir`, named relative to it. The host calls
[`refresh_metadata`](engine-api.md#refreshing-metadata), which checks the whole answer before
using any of it.

Since 0.1.0-beta.8 a description may also carry **path hints**: `savePathHints` and
`configPathHints`, each `[{rule, reason}]` with the rule exactly as `set_save_paths` /
`set_config_paths` takes it, at most 32. Unlike `savePaths` they are never applied: the engine
stores them on the game and offers them to the player through `suggestions` and
`probe_game_folder`. Each hint is checked on its own (portable path, not too wide, no `{Store…}`
token in a config rule, reason of at most 256 bytes); a bad one is dropped and reported in
`skipped` and one `metadata.hintsDropped` diagnostic, never refusing the description. See
[Hints](../protocol/v1/lapis-extension-sidecar.md#hints).

The same program may also answer, each in its own process:

| Method | Engine call |
| :--- | :--- |
| [`search`](../protocol/v1/lapis-extension-sidecar.md) | [`search_games`](engine-api.md#searching-a-providers-catalog) |
| `discover` with `mode` `tags` or `byTag` | `discover_tags`, `list_by_tag` |
| `version` | [`check_latest_version`](engine-api.md#versions) |

A method it doesn't support answers JSON-RPC `-32601`, which the engine reports as
`metadata.unsupported` (`version.unsupported` for `version`).

## Companions

A `Companion` package is a program that runs beside each game, such as a HUD: the engine
starts the one providing `companion:hud` with the game and stops it when the run ends. It
talks over the [local IPC](../protocol/v1/lapis-ipc.md), not the sidecar protocol. What it is
given and how long it lives is in [the companion page](../protocol/v1/lapis-companion.md).
Disabling the package turns it off.

## Overlay packs

An `Overlay` package is data: it says which of a game's files to replace and which to add. It
needs the `gameFiles` permission and to be enabled, and is applied only
while a game it is [bound to](engine-api.md#overlays) runs.

```json
"overlay": {
  "replace": [{ "target": "steam_api64.dll", "source": "files/steam_api64.dll" }],
  "add": [
    { "path": "steam_settings/account.txt", "source": "files/account.txt",
      "beside": "steam_api64.dll" },
    { "path": "emulator.ini", "source": "files/emulator.ini" }
  ]
}
```

- `replace`: every game file named `target`, anywhere and ignoring case, gets `source`.
- `add`: `source` is written at `path`, over a file that is there or as a new one.
- `beside`: `path` is then below the folder of every game file of that name, not the game
  folder. Rules that come to the same path and `source` count once; two sources on one path are
  refused.
- A pack that puts nothing into a game (no target found and no add rule that matches) is
  `extension.nothingToReplace`.

Overlays go on after the launch action has been resolved, so its executable must be there
already: **a pack can't add the program that is launched.** What the game or an emulator writes
by itself is not part of the overlay and stays.

Since 0.1.0-beta.7 `overlay` may also say what the pack is: `"role": "emulator"`, `"patch"`
(the default) or `"mod"`, and `"emulates": "<namespace>"` (a canonical-id namespace,
`^[a-z0-9-]{1,64}$`). Both are labels for hosts, shown on `registry().overlay[]`; core applies
every role the same way and never interprets `emulates`.

Since 0.1.0-beta.8 (schema version 2), a rule may carry `"arch": "x86" | "x86_64" | "arm64"`,
so one target name can have a rule per machine (two `libsteam_api.so` builds, say); each game
file then gets the rule for its PE, ELF or Mach-O machine, and a file whose machine is unreadable
or has no rule fails the launch with `overlay.archMismatch`. And `"prepare": true` makes the pack
run its program (`entryPoints[0]` of each platform package) with the sidecar
[`prepare`](../protocol/v1/lapis-extension-sidecar.md#prepare-host-to-sidecar) call before each
launch: it gets the game's details, achievements, DLC, the host's language and the player's
store identity, writes files into an empty staging folder under the target folders, and returns
their paths; the engine checks them (1 GiB in all) and lays them over the game with the pack. A
failure stops the launch with `overlay.prepareFailed` / `overlay.prepareTooLarge`, or only warns
when `"prepareOptional": true`. See [overlay prepare](reference/overlay-packs.md#overlay-prepare).

## Config

Since 0.1.0-beta.7 a version 2 manifest may declare `configSchema`, a JSON Schema object in
core's closed subset ([manifest.md](reference/manifest.md#configschema) lists it). Anything
outside it makes the package fail to load with `extension.invalidManifest`, naming the schema
path.

```json
"configSchema": {
  "type": "object",
  "required": ["host"],
  "properties": {
    "host": { "type": "string", "minLength": 1, "title": "Server" },
    "port": { "type": "integer", "minimum": 1, "maximum": 65535, "default": 8080 },
    "token": { "type": "string", "format": "secret" }
  }
}
```

- Hosts call `extension_config(id)` for `{ schema, value }` and render `schema` as a form.
  `value` is what is stored with the defaults filled in, `{}` when nothing is.
- `set_extension_config(id, value)` checks the value (`extension.invalidConfig` lists each
  failing JSON pointer, like `/port`), stores it and emits `extensionConfigChanged { id }`.
  Without a schema it is `extension.noConfig`.
- **Per-game settings** (since 0.1.0-beta.10): a manifest (schema version 2) may declare a
  `gameSettingsSchema`, same dialect as `configSchema` but without `format: "secret"`, listing what
  a single game may override. `set_game_extension_settings(gameId, id, values)` replaces the
  game's whole set (`{}` inherits everything), checks only the keys that changed (`extension.invalidGameSettings`
  with `data.paths`) and emits `gameExtensionSettingsChanged`; `game_extension_settings` reads what
  the game set, `effective_game_extension_settings` the extension's non-secret config with defaults,
  overlaid per top-level key by the game's set. They sync between devices like the config;
  a value from a newer version this schema rejects is kept and passed through.
- Before every start the engine writes `.lapis/extension-config.json` into the extension's data
  folder, read-only, and passes its path as `LAPIS_EXTENSION_CONFIG` to sidecars and companions
  alike. The rest of the data folder, a `config.json` of the extension's own included, is never
  touched; `.lapis/` is the engine's and the extension must not write there.
- **Secrets live only in the OS keychain** (Windows Credential Manager, macOS Keychain, Linux
  Secret Service; `EngineConfig.secret_store`), under service `lapis-extension/<lowercased id>` with the
  field's JSON pointer as the account. They are never written to `records.db` or any file. In
  `set_extension_config` a string sets a secret, `null` clears it and an absent field leaves it.
  `extension_config` never returns them: `secretsSet` lists the pointers of the set ones. Each
  sidecar and companion start gets them in `LAPIS_EXTENSION_SECRETS`, a JSON object of pointer to
  value, set only when at least one is stored. Uninstalling deletes them.
- **No keychain** (missing, locked or refused): a `set_extension_config` that sets or clears a
  secret fails with `extension.secretStoreUnavailable` and stores nothing; everything else goes
  on. `extension_config` answers with `secretsSet: []` and `secretStoreAvailable: false`, starts
  go without `LAPIS_EXTENSION_SECRETS` and log a warning `extension.secretStoreUnavailable` (once
  per engine run per extension), and uninstalling logs the same warning. Secrets never fall back
  to plaintext. An extension without secret fields never touches the keychain.
- The stored config survives uninstalling, so a reinstall finds it.
- A `Remote` counts as **configured** for `canSyncSaves` when it is enabled, listed in
  `registry()` and has an instance whose datasets include `saves` (see [Remote](#remote)).

## Remote

A `Remote` (`provides: remote:<key>`) package is a program that moves the sync ops and blobs of
[`protocol/v1/lapis-sync.md`](../protocol/v1/lapis-sync.md) to and from a store: a bucket, a
server, a folder. Since `0.1.0-beta.9` the engine runs it.

- **Manifest.** `schemaVersion` 2, at least one entry point and a `remote` section:
  `protocol` (1), `instanceSchema` (a [config schema](#config); secret fields are stored in the
  keychain), optional `datasets` (default all six), `maxInstances` and `maxBlobBytes` (at most
  256 MiB; a bigger blob is never sent). A `remote` section on any other kind, or a Remote
  without it, fails to load. See [manifest.md](reference/manifest.md#remote).
- **Instances.** One extension, any number of *instances*, each its own configuration (a bucket,
  an account): `add_remote`, `update_remote`, `rename_remote`, `set_remote_datasets`,
  `remove_remote` ([remotes.md](reference/engine/remotes.md)). The config is stored without
  secrets; secrets are in the keychain under service `lapis-extension/<id>`, account
  `/remotes/<remoteId><pointer>`, and go away with the instance or the package.
- **Process.** One long-lived process per enabled Remote that has at least one instance, none
  without. It gets `LAPIS_EXTENSION_KIND=Remote`; the engine sends `initialize`, then
  `configure` for every instance, before any other call (up to 8 requests in flight, both ways
  of the [sidecar protocol](../protocol/v1/lapis-extension-sidecar.md)). Changing the extension's
  config or secrets restarts it; disabling it or uninstalling the package ends it
  (`shutdown`, a kill after 10 s) and the instances report `extension.disabled`. Host-owned
  parameters (OAuth client ids and the like) come from `set_extension_host_params` and never
  restart it.
- **Supervision.** A process that exits is started again after 1 s, 2 s, 4 s and so on up to
  5 min (the delay starts over after 10 min up); five exits within 10 min stop it with a
  diagnostic `extension.crashLoop` until it is enabled again or the engine is reopened. A
  sidecar that answers `initialize` with another protocol version is stopped for good
  (`extension.protocolMismatch`). `extensionProcessChanged` reports every change.
- **Staging.** A sidecar never gets a path in the blob store. Blobs it uploads are linked or
  copied into `<extension data>/.lapis/staging/<remoteId>/up/`, those it downloads are written
  into `down/` and checked by the engine (a regular file, at most `maxBlobBytes`, then hashed)
  before they are kept. The folders are emptied after every pass and at every start.
- **Scheduler.** Passes start by themselves: after local changes, every
  `sync.intervalMinutes`, on `remoteChanged`, at open, on reconnect and as retries; see
  [Automatic passes](reference/engine/sync.md#automatic-passes).
- **Blobs that do not fit.** A blob over `maxBlobBytes` is marked unpushable for that instance
  (diagnostic `sync.blobTooLarge`) and its ops still go; `remote.quota-exceeded` stops the blobs
  of the pass, still pushes the ops and ends the pass in error.

## Service

A `Service` (`provides: service:<key>`) is a program the engine keeps running and a host talks
to through `extension_call` (`protocol/v1/lapis-sync.md` §7). It owns nothing in the engine:
no instances, no staging, nothing persisted. Since `0.1.0-beta.9` the engine runs it.

- **Manifest.** `schemaVersion` 2 and at least one entry point, with an optional `service`
  section: `start` (`open`, the default, or `demand`) and `events` (reserved names of engine
  events it wants to hear of; each is checked against `^[a-z][A-Za-z0-9.]{0,63}$`; since
  0.1.0-beta.10 the nine names of [Events](#service-events) are sent, and the log warns once
  about names it does not know or about events listed without the `library` permission). A version 1 Service, one
  without an entry point or with a bad `service` section is listed with its reason and never
  started. A `service` section on any other kind fails to load. See
  [manifest.md](reference/manifest.md#service).
- **Process.** One process per enabled, usable Service: started when the engine opens or the
  extension is enabled (`open`), or at the first `extension_call` (`demand`). It gets
  `LAPIS_EXTENSION_KIND=Service`, the extension's config file and `LAPIS_EXTENSION_SECRETS`
  like any sidecar, and the engine sends `initialize` with `protocolVersion`, `kind`
  (`Service`), `deviceId`, `engineVersion` and `hostParams` (no `remoteIds`); nothing else is
  sent on its own. Host-owned parameters come from `set_extension_host_params` (also sent as
  `hostParamsChanged`, never restarting it).
- **Lifecycle.** Disabling, uninstalling, updating the package or closing the engine ends the
  process (`shutdown`, a kill after 10 s); enabling starts an `open` Service again and forgets a
  crash loop. Changing the extension's config or secrets restarts it (`shutdown`, `initialize`).
  `reload` stops what is no longer usable and starts what became usable. Calls in flight when
  it ends fail `extension.notRunning`.
- **Supervision.** The same as for a [Remote](#remote): backoff of 1 s, 2 s, 4 s up to 5 min,
  five exits in 10 min is `extension.crashLoop` until it is enabled again, another protocol is
  `extension.protocolMismatch`; `extensionProcessChanged` reports each change and
  `extension_processes()` lists the current states for a host that started later.
- **Notifications.** Every notification of the process except `log` is forwarded as
  `extensionNotification {id, method, params}`, in the order it came, at most 20 a second and
  64 KiB of params for each extension (the rest is dropped with `extension.notificationDropped`);
  that includes `progress` and names a Remote would handle itself. Strings are scrubbed of the
  extension's secrets and host params. `log` and stderr reach only the engine's log (cut to
  8 KiB, prefixed with the id).
- **`extension_call(id, method, params)`.** Returns the answer unchanged within 60 s. A Service
  takes any method except `initialize`, `shutdown` and names starting `$/`; a Remote takes
  `authorize`, `test`, `unlock`, `lock` and `status` for one of its instances and `x.*`. `params`
  is an object. Errors: `extension.callNotAllowed`, `extension.callFailed` (`data` `{code,
  message, data}`), `extension.callTimeout`, `extension.notRunning`, `extension.protocolMismatch`.
  Params, results and error data are never logged or stored. See
  [extension_call](reference/engine/extensions.md#extension_call).
- **Events** (since 0.1.0-beta.10; the `library` permission and the name in `service.events`
  are needed). The engine sends the notification `event {type, ...}` for runs on this device:
  `runStarted`, `runEnded`, `runPidsChanged` (the run's process tree, looked at every 2 s),
  `runAttributesChanged`, `richPresence`, `achievementUnlocked`, `statsUpdated`, `gameChanged` and
  `gameExtensionSettingsChanged` (only to the extension it names). At most 20 a second for each
  service: `richPresence`, `statsUpdated` and `runPidsChanged` of a game are merged to the
  latest, `runStarted` and `runEnded` never. A service that starts mid-run gets a `runStarted` for
  each live run and its latest `richPresence` right after `initialize`. Past 1024 queued events
  the others are dropped, and `eventsDropped {count}` follows once delivery catches up (sent
  to every service with `library`, whatever it lists): read `getGame` again.
- **Requests to the engine** (since 0.1.0-beta.10). With the `library` permission a Service may
  ask `getGame {gameId}` and `getPresenceText {gameId, language}`, 20 a second at most (else
  `extension.rateLimited`); without it, and for any other method, the answer is `-32601`. The
  host's UI language reaches it as `hostParams.language`. See
  [sidecar.md](reference/sidecar.md) and `protocol/v1/lapis-extension-sidecar.md`.

## Manifest versions

Version 2 (`"schemaVersion": 2`) is current; `lapis-extpack pack` writes it. A version 1
manifest still loads: `publisherKey` and `signature` are ignored, and the kinds only version 1
had (`Discover`, `ManifestSource`, `Preset`, `SaveSync`) are refused: such a package in an
extension folder is a load error starting `unsupported kind '<Kind>'`, and installing one is
`extension.unsupportedKind`. Records of those kinds were dropped when `records.db` moved to
schema 13. The version 1 schema is kept as
[`lapis-extension.v1.schema.json`](../protocol/v1/lapis-extension.v1.schema.json). The
`discover` sidecar method belongs to `MetadataProvider` packages and is unchanged.

The [executable processor](engine-api.md#executable-processor) runs tools the player names in
settings; it is not an extension kind.
