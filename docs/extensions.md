# Writing extensions

An extension is a folder with a manifest and files. An extension program can **acquire** a
game's files, **describe**, search and version-check games
([metadata providers](#metadata-providers)) or run beside one ([companions](#companions)).
An overlay pack changes a game's files while it runs. This page is the guide; the exact rules are in
[signing and trust](../protocol/v1/lapis-extension-signing.md),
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
  "schemaVersion": 1,
  "id": "example-provider",
  "version": "1.0.0",
  "kind": "Acquisition",
  "displayName": "Example provider",
  "provides": ["acquisition:example"],
  "permissions": ["network"],
  "platforms": ["windows"],
  "entryPoints": ["bin/sidecar.exe"],
  "files": [{ "path": "bin/sidecar.exe", "size": 123456, "blake3": "<64 hex>" }],
  "publisherKey": "<base64 ed25519 public key>",
  "signature": "<base64 ed25519 signature>"
}
```

- The two folder names must equal `id` and `version`.
- **Every** file except the manifest is listed, with its size and BLAKE3. An extra, missing or
  changed file refuses the package, so never write into your own package folder.
- `kind` is `Acquisition`, `MetadataProvider`, `Overlay`, `Discover`, `ManifestSource`,
  `SaveSync`, `Preset` or `Companion`.
- A `provides` entry uses the kind's prefix, e.g. `acquisition:<key>`.
- `permissions` are `network`, `server` and `gameFiles`. **They are not a sandbox:** an
  approved program runs with the player's rights.
- `platforms` is `windows`, `linux`, `macos`, or empty for all.

## Signing

The signature is ed25519 over a canonical text form of the manifest, not over the JSON bytes.
In Rust, `lapis_extensions::canonical_bytes` produces it (dependencies: `lapis-extensions`,
`lapis-domain`, `ed25519-dalek` 2, `base64`):

```rust
fn sign(manifest: &mut ExtensionManifest, key: &SigningKey) {
    manifest.publisher_key = Some(STANDARD.encode(key.verifying_key().to_bytes()));
    let signature = key.sign(&canonical_bytes(manifest));
    manifest.signature = Some(STANDARD.encode(signature.to_bytes()));
}
```

`ExtensionManifest` is `lapis_domain::ExtensionManifest`; call `validate()` on it before
shipping. In other languages, follow
[canonical bytes](../protocol/v1/lapis-extension-signing.md#canonical-bytes). Keep the private
key out of the package. [`lapis-extpack`](#packaging-and-publishing) does all of this for you.

## Packaging and publishing

`lapis-extpack` (crate `crates/lapis-extpack`) makes the signed zip an install expects and
checks it with the same unpack code `install_extension` runs. Build it with
`cargo build --release -p lapis-extpack`.

```text
lapis-extpack keygen --out publisher.key
lapis-extpack pack --manifest packaging/lapis-extension.linux.json --platform linux \
                   --root staging/linux --out dist [--version 1.2.3]
lapis-extpack verify --zip dist/lapis-extension-linux.zip [--platform linux] [--publisher-key <b64>]
lapis-extpack fingerprint (--publisher-key <b64> | --manifest <file>)
```

- `keygen` writes a random 32-byte seed (base64, one line) to `--out`, refusing to overwrite
  an existing file, and prints the `publisherKey` and its `fingerprint`. On Unix the file is
  readable by its owner only; on Windows it keeps the folder's permissions, so put it in a
  private folder. **Keep the seed file out of the repository.** The seed is never printed.
- `pack` reads the seed from the `LAPIS_SIGNING_KEY` environment variable. The `--manifest`
  template holds `id`, `version`, `kind`, `displayName`, `entryPoints`, `provides` and so on;
  `files`, `platforms`, `publisherKey` and `signature` are filled in. `--root` is the staging
  tree: every file below it is listed, and links, a root-level `lapis-extension.json` and
  unsafe names are refused. Each entry point must be one of those files. A template whose
  `platforms` is not empty must list `--platform`. The zip is
  `<out>/lapis-extension-<platform>.zip`, byte-identical for the same inputs (manifest first,
  files sorted, fixed timestamps), and is verified before it is put in place. It prints `zip`,
  `sha256`, `blake3`, `publisherKey` and `fingerprint`.
- `verify` unpacks the zip into a scratch folder exactly like an install, requires a valid
  signature, and with `--publisher-key` requires that key. `--platform` may be left out only
  when the package lists exactly one platform.
  On success it prints `ok <id> <version> <platform>` and the fingerprint.
- `fingerprint` prints the
  [publisher fingerprint](../protocol/v1/lapis-extension-signing.md#publisher-fingerprint).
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
`core-ref` (a lapis-core tag or commit; required, so the tool you sign with is pinned), and
optionally `version`, `publisher-key` (recommended), `tag-prefix` and `core-repository`. Give
`tag-prefix` (for example `lapis-p2p-`) when the repository uses per-extension tags: the
version is read after the prefix and an optional `v`, ignoring `+build` metadata, so
`lapis-p2p-v0.1.0` is a full release that installs find without naming the tag. Artifacts lose Unix
execute bits in transit, so only entry points come out executable. The tag must already exist;
for a release that exists, assets are replaced and its prerelease flag is left as it is.

The job runs in the `environment: release` of the calling repository, so put the base64 seed
in that environment's `LAPIS_SIGNING_KEY` secret. An environment secret takes precedence over
the `secrets:` value passed by the caller, which is therefore optional.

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
      publisher-key: <your base64 publisher key>
```

## Trust and approval

An executable package (entry points, `Acquisition`, `MetadataProvider`, `Overlay` or
`Companion` kind, or program-like files)
starts disabled and needs all three from the player:

```rust
engine.trust_publisher(&publisher_key, "Example Publisher").await?;
engine.reload().await?;                                      // scan the folders
engine.approve("example-provider", "1.0.0").await?;          // this exact build
engine.set_enabled("example-provider", true).await?;
```

Approval covers the exact signed content: a new version, or changed content under the same
version, must be approved again. A new version also comes up disabled. `extensions().errors`
says why a package is not usable. Data-only packages need none of this and start enabled.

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

- A new install is **disabled**, data-only packages too. An update comes up disabled and
  unapproved unless both versions are data-only.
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
| `badArchive`, `invalidManifest`, `notUsable` | the package is wrong: layout, manifest, or files, signature or platform |
| `sourceConflict`, `idMismatch` | the id belongs to another source, or a release holds another id |
| `inUse` | files of the installed version are open; nothing changed |
| `notFromRelease` | `update_extension` on an extension that was put there by hand |

### Installing a local file

`engine.install_extension_file(path)` installs a signed `lapis-extension-<platform>.zip` that is
on disk, such as one a friend sent. The file goes through the same checks as a release asset
(layout, manifest, hashes, signature, platform, the 2 GiB limit; a link or folder is refused) and
the same commit, and publishes `ExtensionsChanged` once.

- The record has source `folder`, and the extension is **disabled** and unapproved. Being
  installed this way trusts neither the file nor its publisher.
- Installing the same id again from a file replaces it as an update does: the old version goes to
  `.replaced/{id}/`, and an executable one must be approved and enabled again.
- It is not updatable: `update_extension` answers `extension.notFromRelease`.
- An id installed from a GitHub release is refused with `extension.sourceConflict`, and so is a
  release install over an id installed from a file. A file only replaces an id in the first
  extension folder.

## Where an extension stands

Each record in `extensions()` says so as data:

| `approval` | |
| :--- | :--- |
| `notRequired` | data only, and its files are sound |
| `approved` | this build may run once enabled |
| `needed` | sound and signed by a trusted publisher, never approved |
| `changed` | not the build that was approved |
| `refused` | unusable: untrusted publisher, bad files or signature, or the package is gone |

`problem` is the reason in words, when there is one. `sourceKey` is `folder` or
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

- One process per operation, started from `entryPoints[0]` with no arguments, after the package
  is verified again. On Windows ship an `.exe`; on Unix set the execute bit.
- It runs in `<data_dir>/extension-data/<id in lower case>/`, which persists. The environment
  is cleared apart from `PATH`, temp and home variables and `LAPIS_EXTENSION_ID`,
  `LAPIS_EXTENSION_DATA_DIR`, `LAPIS_PROTOCOL_VERSION`.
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
signed, approved and started the same way, and it answers
[`describe`](../protocol/v1/lapis-extension-sidecar.md#describe-host-to-sidecar) instead of
`acquire`:

```text
> {"jsonrpc":"2.0","id":1,"method":"describe","params":{"canonicalId":"steam:70",...}}
< {"jsonrpc":"2.0","id":1,"result":{"metadata":{"description":"..."},"artwork":[{"kind":"Poster","file":"poster.png"}]}}
```

Image files go in `stagingDir`, named relative to it. The host calls
[`refresh_metadata`](engine-api.md#refreshing-metadata), which checks the whole answer before
using any of it.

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
needs the `gameFiles` permission, a signature and the player's approval, and is applied only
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

## Other kinds

Packages of the kinds `Discover`, `ManifestSource`, `SaveSync` and `Preset` are loaded,
verified and listed in `registry()`. The engine does not run them yet. In particular the
`discover` sidecar method belongs to `MetadataProvider` packages, not to the `Discover` kind.

The [executable processor](engine-api.md#executable-processor) runs tools the player names in
settings; it is not an extension kind.
