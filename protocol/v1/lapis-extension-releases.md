# Lapis extensions, v1: releases

How an extension is published as a GitHub Release so that an engine can install and update it.
The package itself is described in [signing and trust](lapis-extension-signing.md).

## The asset

A zip with the package at its **root**, not in a folder of its own:

```text
lapis-extension.json
bin/sidecar.exe
```

- Entries are stored or deflated. Encrypted archives are refused.
- Besides the manifest, the zip holds exactly the files in `files`, under those paths. Folder
  entries are ignored. Any other entry, a link, or a file larger than listed refuses the archive.
- An executable package must carry a valid signature, and any signature present must be valid.
  Whether the publisher is trusted is the player's decision, after installing.
- A package whose `platforms` leaves out the player's is refused.
- On Unix, entry points and entries with an execute bit are made executable.

`lapis-extpack` produces this layout deterministically, and the reusable `extension-release.yml`
workflow publishes the zips with a `SHA256SUMS` file beside them.

## Which release and asset

The asset is named `lapis-extension-{platform}.zip`, where `{platform}` is `windows`, `linux` or
`macos`. A caller may give another `assetPattern`, with `*`, `?` and `{platform}`, matched
ignoring case. Exactly one asset of the chosen release may match.

- Drafts are never used, and prereleases only when their tag is named.
- The newest release is the one with the highest semver tag, after an optional `v`. Tags that
  aren't semver rank below, by publication date.
- Releases without a matching asset are passed over.

### Several extensions in one repository

Start each extension's tags with its own prefix and give it as `tagPrefix`:
`steam-1.2.0`, `epic-v0.3.0`. The rest of a tag must then be semver (three numbers), which also
keeps `steam-` from taking `steam-deck-1.0.0`. Only a tag named outright may be anything else,
and it still has to start with the prefix. Assets may differ by name (`assetPattern`) as well.

The prefix and the pattern are kept with the installation and used for its updates.

## Updates

An update is offered when the newest release is newer than the one installed from (by the semver
of both tags, otherwise by publication date), or when the installed version is no longer the one
that release held. The new package must have the same `id`.

## Private repositories and tokens

A token is passed with each call that needs it and is never stored. It needs read access to the
repository's contents. Without one GitHub answers `404` for a private repository.

- Requests go over `https` to `api.github.com`, `github.com` and `*.githubusercontent.com` only,
  through at most 5 redirects.
- The token is sent to `api.github.com` and nowhere else, so it is gone when a download is
  redirected to GitHub's file hosts.
- With a token, assets come through the API; without one, through the public download address,
  which spends none of the API's rate limit.

## Local files

`install_extension_file` takes the same zip from disk, whatever its name. The asset rules above
apply unchanged; the result has source `folder`, is disabled and unapproved, and is never
updated from a release.

## Limits

| What | Most |
| :--- | :--- |
| Asset | 2 GiB, and exactly the size GitHub states |
| Manifest | 4 MiB |
| Files | 5000, 2 GiB in total |
| Releases looked at | 1000 (10 pages of 100) |
| One page of releases | 8 MiB |
