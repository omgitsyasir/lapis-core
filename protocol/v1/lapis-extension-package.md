# Lapis extensions, v1: package layout and integrity

The manifest's shape is in `lapis-extension.schema.json` (manifest schema version 2;
version 1 is kept as `lapis-extension.v1.schema.json`). This file holds what a schema can't say.

## Manifest versions and kinds

`schemaVersion` is `2`; a manifest without it reads as `1`, and any other value is refused
(`extension.invalidManifest`). `kind` is one of:

| Kind | `provides` prefix | Runs |
| :--- | :--- | :--- |
| `Overlay` | `overlay:` | applied to a game's files at launch; with `overlay.prepare`, its entry point is started for [`prepare`](lapis-extension-sidecar.md#prepare-host-to-sidecar) first |
| `Acquisition` | `acquisition:` | sidecar (`acquire`) |
| `MetadataProvider` | `metadata:` | sidecar (`describe`, `search`, `discover`, `version`) |
| `Companion` | `companion:` | beside a game ([companions](lapis-companion.md)) |
| `Remote` | `remote:` | a long-lived sidecar that syncs with a remote, one per extension with an instance ([lapis-sync.md section 6](lapis-sync.md#6-remote-sidecar-protocol-p4-core-06), [sidecar protocol](lapis-extension-sidecar.md#long-lived-sidecars-remote)) |
| `Service` | `service:` | a long-lived sidecar the engine supervises, reached through `extension_call` ([lapis-sync.md section 7](lapis-sync.md#7-service-kind-p4-core-07), [sidecar protocol](lapis-extension-sidecar.md#long-lived-sidecars-service)) |

A version 1 manifest still loads, with these differences: `publisherKey` and `signature` are
ignored, and the kinds only version 1 had (`Discover`, `ManifestSource`, `Preset`, `SaveSync`)
are refused: in a root such a package is a load error starting `unsupported kind '<Kind>'`;
installing one fails with `extension.unsupportedKind`.

An extension runs when it is **enabled** and its package passes the **integrity** checks below.
There are no publishers, signatures or approvals: consent is the host's job when it installs an
extension, after which it calls `set_enabled(id, true)`.

## Layout

```
{root}/{id}/{version}/lapis-extension.json
```

- File paths in the manifest are relative to the version folder.
- The folder names equal the manifest's `id` and `version`. Dot-prefixed folders are skipped.
- Roots are searched in priority order. Ids are compared ignoring case: the first root with a
  loadable package for an id wins, and later ones are reported as duplicates.
- Within an id folder the highest loadable version wins, in semver order. Versions that aren't
  semver sort below those that are, then by their text.
- Links are never followed.

## Integrity

A package is sound when all of these hold. They are checked when it is installed, at every
reload, when it is enabled, and again right before it is used (a sidecar is started, an overlay
pack is applied).

| Check | Fails with |
| :--- | :--- |
| Every file in the version folder except `lapis-extension.json` is listed in `files`, and every listed file exists with that `size` and BLAKE3. No links or special files. | `extension.integrity` |
| `platforms` is empty or names this platform (`windows`, `linux`, `macos`). | `extension.wrongPlatform` |
| A manifest of at most 4 MiB; at most 5000 files and 2 GiB in total; an archive of at most 2 GiB. | `extension.tooLarge` |
| An archive (zip) holds the manifest at its root and only the listed files: no entry outside the package (`../`, absolute paths), no links, no unlisted entries, and the manifest doesn't list itself. | `extension.badArchive` |

A file that is larger than listed while it is extracted fails with `extension.integrity`.

`publisherKey` and `signature` in a v1 manifest are ignored since `0.1.0-beta.6`: a manifest
carrying them, with any values, loads like one without them. A v2 manifest has neither.

An unpacked package folder (`install_extension_folder`) is checked the same way before it is
copied: exactly the listed files, no links anywhere (`extension.integrity`); only the manifest
and the listed files are copied, and the copy is checked again.

## What can run

A package is executable when it has entry points, is of any version 2 kind (`Overlay`,
`Acquisition`, `MetadataProvider`, `Companion`, `Remote`, `Service`), or lists a file ending in
`.dll`, `.exe`, `.so`, `.dylib`, `.ps1`, `.sh`, `.bat`, `.cmd`, `.py` or `.com`. So every package
that loads is executable.

- A newly found package starts disabled.
- A package installed from [a release](lapis-extension-releases.md), a file or a folder starts
  disabled. Installing never enables. The exception is a **bundled** package (installed on open
  from the host's bundled folder): it starts enabled, because the host chose to ship it.
- An update keeps the player's choice: an enabled extension stays enabled across versions, and
  a disabled bundled one stays disabled.
- Enabling checks integrity again; disabling always works.

## Config

Since 0.1.0-beta.7 a version 2 manifest may declare `configSchema`: a JSON Schema object for
the extension's config (a version 1 manifest with it is refused). Core accepts a closed subset
of draft 2020-12 and refuses anything else with `extension.invalidManifest`, naming the schema
path (`configSchema/properties/port: unsupported keyword 'oneOf'`):

- The root is `"type": "object"`; `$schema` (a string) only at the root.
- `type` (`object`, `array`, `string`, `number`, `integer`, `boolean`; since 0.1.0-beta.11 also
  a scalar type paired with `"null"`, like `["integer", "null"]`: `null` is then valid and the
  other keywords apply to the non-null value), `properties`,
  `required` (unique names of listed properties), `enum` (non-empty), `minimum` / `maximum`
  (numbers, on `number` or `integer`), `minLength` / `maxLength` (non-negative integers, on
  `string`), `pattern` (on `string`, at most 1024 bytes; Rust `regex` syntax, so no lookaround
  or backreferences; unanchored as in JSON Schema), `items` (on `array`), `default` (must fit
  its own schema), `description`, `title`.
- `format: "secret"` on a `string` marks a secret. It may not be `required`, have a `default`
  or sit under `items`.
- At most 16 levels deep and 64 KiB as JSON. Values may hold properties the schema doesn't list.

Since 0.1.0-beta.10 a version 2 manifest of any kind may also declare `gameSettingsSchema`: what
one game's settings for the extension may hold (a version 1 manifest with it is refused). It is a
schema in the same subset and with the same limits as `configSchema`, except that `format:
"secret"` is refused (`gameSettingsSchema/properties/token: a secret can't be a game setting`).
A key may appear in both schemas. The settings of a game are set with
`set_game_extension_settings`, which checks the keys it changes; they are synced per key, not
secret, and sit over the extension's config key by key (`effective_game_extension_settings`).

Hosts render the schema as a form and set values with `set_extension_config`, which checks
them. The engine stores the value without its secrets and writes it, with defaults filled in,
to `.lapis/extension-config.json` in the extension's data folder before every start
([sidecar](lapis-extension-sidecar.md#process-model), [companion](lapis-companion.md)).
**Secrets live only in the OS keychain**: never in `records.db` or a file; each start gets them
in `LAPIS_EXTENSION_SECRETS`.

`overlay` may also carry `role` (`emulator`, `patch` or `mod`; default `patch`) and `emulates`
(a canonical-id namespace, `^[a-z0-9-]{1,64}$`). Both only label the pack for hosts; core never
interprets them.

## Overlay rules

Since 0.1.0-beta.8, an overlay may run a program before each launch and pick a replacement by
the game file's machine. Each rule below is refused with `extension.invalidManifest`:

| Rule | Refused when |
| :--- | :--- |
| `overlay.prepare` (boolean) runs `entryPoints[0]` with the sidecar [`prepare`](lapis-extension-sidecar.md#prepare-host-to-sidecar) call | `prepare` is `true` and `entryPoints` is empty. Packages are per platform (`lapis-extension-<platform>.zip`), so each platform package of such a pack declares its own program, e.g. `lapis-emu-prepare.exe` (`windows-x86_64`) and `lapis-emu-prepare` (`linux-x86_64`) |
| `overlay.prepareOptional` (boolean): a failed `prepare` only warns | it is `true` and `prepare` is not |
| `replace[].arch` (`x86`, `x86_64`, `arm64`): the rule applies only to game files of that PE, ELF or Mach-O machine | the same target (ignoring case) and arch appear twice, or one target has rules with and without `arch` |
| all three are schema version 2 | any of them is used with `schemaVersion` 1 |

An overlay with `prepare` still needs at least one `replace` or `add` rule. A game file matched
by rules carrying `arch` whose machine can't be read (a text file, a fat Mach-O, a truncated
header) or has no rule fails the launch with `overlay.archMismatch`; it is never skipped.

## Remote

Since 0.1.0-beta.9 a manifest of kind `Remote` carries a `remote` section, and no other kind may
(a package has exactly one kind: an extension that also acquires games ships its `Remote` as a
second package). Each rule below is refused with `extension.invalidManifest`:

| Member | Refused when |
| :--- | :--- |
| `remote` | the kind is `Remote` and it is missing, the kind is another and it is present, or `schemaVersion` is 1 |
| `entryPoints` | the kind is `Remote` and there is none: the first one is the long-lived program |
| `remote.protocol` | not `1` |
| `remote.instanceSchema` | not in the config subset above (the same rules as `configSchema`, errors name `remote/instanceSchema/...`). `format: "secret"` fields may be nested under `properties`; they are kept in the OS keychain per instance and reach the sidecar only in `configure` |
| `remote.datasets` | present and empty, repeating a name, or naming something other than `library`, `playtime`, `achievements`, `history`, `configProfiles`, `saves`. Absent means all six. `identity` and `joinMailbox` are implicit and refused (`remote.datasets can't list 'identity'`) |
| `remote.encryption` | (since 0.1.0-beta.11) not `none` or `endToEnd`. Absent means `none` |
| `remote.maxInstances` | less than 1. Absent means no limit |
| `remote.maxBlobBytes` | not within 1 to 268435456 (256 MiB, also the default) |

A `Remote` that provides no `remote:<key>` capability is not listed in the registry and so is not
started.

## Service

Since 0.1.0-beta.9 a manifest of kind `Service` may carry a `service` section, and no other kind
may. Each rule below is refused with `extension.invalidManifest`; a refused package is a load
error and never starts:

| Member | Refused when |
| :--- | :--- |
| kind `Service` | `schemaVersion` is 1 (`kind Service needs schema version 2`) or there is no entry point (`kind Service needs an entry point`): the first entry point is the long-lived program |
| `service` | the kind is another (`service is only for kind Service`). The section itself is optional |
| `service.start` | not `open` or `demand`. `open` (the default) starts the process when the engine opens and when the extension is enabled, `demand` at the first `extension_call` |
| `service.events` | not an array of strings that each match `^[a-z][A-Za-z0-9.]{0,63}$`. Default empty. Reserved: names the engine does not know are ignored and warned once in the log |

A `Service` that provides no `service:<key>` capability is not listed in the registry and so is
not started.

A `Service` with the permissions `network` and `friends` that provides `service:friends` is the
friend transport (since 0.1.0-beta.12; [sidecar protocol](lapis-extension-sidecar.md#friends-service-with-friends)).

## Permissions are not a sandbox

`permissions` tells the player what an extension means to do and lets the engine decide what to
offer it: overlay rules need `gameFiles`, a `Service` gets run events and library requests only with
`library` (since 0.1.0-beta.10), and the capabilities of an extension asking for `server`
are hidden while the server can't be reached. Nothing stops an enabled program from doing
anything the player's account can do. Enabling an extension is the decision that counts.
