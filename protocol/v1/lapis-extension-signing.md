# Lapis extensions, v1: layout, signing and trust

The manifest's shape is in `lapis-extension.schema.json`. This file holds what a schema can't say.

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
- Limits: a manifest of at most 4 MiB, 5000 files and 2 GiB in total.
- Links are never followed.

Every file in the version folder except `lapis-extension.json` must be listed in `files`, and
every listed file must exist with that size and BLAKE3.

## Canonical bytes

The signature covers UTF-8 text in which every line ends in `\n` and fields are separated by one
tab. No value may contain a control character, so a line can't be forged. In this order:

| Line | Notes |
| :--- | :--- |
| `lapis-ext-v1` | |
| `id` TAB id | |
| `version` TAB version | |
| `kind` TAB kind | `overlay`, `discover`, `manifestsource`, `acquisition`, `savesync`, `preset`, `metadataprovider`, `companion` |
| `name` TAB displayName | |
| `publisher` TAB publisherKey | empty when there is none |
| `platform` TAB platform | one per platform, lowercased, sorted |
| `entry` TAB path | one per entry point, sorted |
| `file` TAB size TAB blake3 TAB path | hash in lowercase hex; sorted by the path's bytes |
| `provides` TAB capability | only when present; sorted |
| `permission` TAB permission | only when present; `network`, `server`, `gameFiles`; sorted |
| `replace` TAB target TAB source | only when present; sorted by target |
| `add` TAB path TAB source TAB beside | only when present; beside empty when none; sorted by (path, source, beside) |

A manifest without `provides`, `permissions` or `overlay` has the same bytes as before those
fields existed. Sort order is by bytes. `signature` is the base64 ed25519 signature of these
bytes, checked strictly (RFC 8032 without the permissive cases).

A `beta.1` engine doesn't know `overlay.add`: it leaves the lines out of the bytes it checks, so
it refuses the signature of a pack that uses it.

## Publisher fingerprint

A short name for a publisher key, for people to compare. It is the first 16 bytes of the
BLAKE3 hash of the key's 32 raw bytes (the decoded `publisherKey`), written as 32 lowercase
hex digits in 8 groups of 4 joined by `:`, e.g. `1a2b:3c4d:5e6f:7081:92a3:b4c5:d6e7:f809`. It
is not a secret and not part of the signed bytes. `lapis_extensions::publisher_fingerprint`
computes it, and gives nothing for a key that is not a valid base64 ed25519 public key.

## What can run

A package is executable when it has entry points, is of kind `Overlay`, `Acquisition`,
`MetadataProvider` or `Companion`, or lists a file ending in `.dll`, `.exe`, `.so`, `.dylib`, `.ps1`, `.sh`, `.bat`, `.cmd`, `.py` or `.com`.

## Trust and approval

- A data-only package is trusted when its files match the manifest. It starts enabled.
- An executable package also needs a `publisherKey` and a matching `signature`, a publisher the
  player trusts, and the player's approval of that `id` and `version`. It starts disabled.
- An approval holds the BLAKE3 of the canonical bytes and the publisher key. Different content
  under the same version needs a new approval, even when it is correctly signed.
- Approving never enables. Enabling verifies the package again.
- A new version of an executable package comes up disabled, and so does a package that stops
  being data-only.
- Overlay packs are verified again right before they are applied.
- A package installed from [a release](lapis-extension-releases.md) starts disabled, data-only
  ones too. Installing never trusts, approves or enables. An update keeps a data-only package's
  flag when both versions are data-only, and disables everything else.

## Permissions are not a sandbox

`permissions` tells the player what an extension means to do and lets the engine decide what to
offer it: overlay rules need `gameFiles`, and the capabilities of an extension asking for `server`
are hidden while the server can't be reached. Nothing stops an approved program from doing
anything the player's account can do. Trust and approval are the protection.
