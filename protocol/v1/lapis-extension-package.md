# Lapis extensions, v1: package layout and integrity

The manifest's shape is in `lapis-extension.schema.json`. This file holds what a schema can't say.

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
carrying them, with any values, loads like one without them.

## What can run

A package is executable when it has entry points, is of kind `Overlay`, `Acquisition`,
`MetadataProvider` or `Companion`, or lists a file ending in `.dll`, `.exe`, `.so`, `.dylib`, `.ps1`, `.sh`, `.bat`, `.cmd`, `.py` or `.com`.

- A newly found data-only package starts enabled; an executable one starts disabled.
- A package installed from [a release](lapis-extension-releases.md) or a file starts disabled.
  Installing never enables.
- An update keeps the player's choice: an enabled extension stays enabled across versions. The
  one exception is a data-only package that becomes executable, which is disabled.
- Enabling checks integrity again; disabling always works.

## Permissions are not a sandbox

`permissions` tells the player what an extension means to do and lets the engine decide what to
offer it: overlay rules need `gameFiles`, and the capabilities of an extension asking for `server`
are hidden while the server can't be reached. Nothing stops an enabled program from doing
anything the player's account can do. Enabling an extension is the decision that counts.
