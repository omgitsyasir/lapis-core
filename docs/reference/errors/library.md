# Error codes: Library, media, metadata, versions and wiki

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

## `library.`

### library.invalidAchievement

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The achievement can't be used.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidAchievement`. Source: `lapis-engine/src/library_error.rs`.

### library.invalidAction

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Launch action '…' can't be used.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidAction`. Source: `lapis-engine/src/library_error.rs`.

### library.invalidCachePath

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** '…' can't be a cache path: it needs a folder of the game's own, and no pattern.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidCachePath`. Source: `lapis-engine/src/library_error.rs`.

### library.invalidDlc

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The DLC list can't be used.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidDlc`. Source: `lapis-engine/src/library_error.rs`.

### library.invalidSavePath

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Save path '…' is empty, contains '..' or has a bad include or store.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidSavePath`. Source: `lapis-engine/src/library_error.rs`.

## `media.`

### media.invalidSource

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** An artwork source is missing or not usable, or the logo position is out of range.
- **Returned by:** TODO
- **Notes:** Source: `lapis-engine/src/library_error.rs`.

### media.tooLarge

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Too much artwork.
- **Returned by:** TODO
- **Notes:** From `LibraryError::TooLarge`. Source: `lapis-engine/src/library_error.rs`.

### media.unsupportedType

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** '…' is not a supported image or video type.
- **Returned by:** TODO
- **Notes:** From `LibraryError::UnsupportedType`. Source: `lapis-engine/src/library_error.rs`.

## `metadata.`

### metadata.busy

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The metadata of game … is already being refreshed.
- **Returned by:** `relink_game`, `set_install_dir`
- **Notes:** From `LibraryError::MetadataBusy`. Source: `lapis-engine/src/library_error.rs`.

### metadata.cancelled

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The metadata refresh was cancelled.
- **Returned by:** `cancel_metadata_refresh`
- **Notes:** From `LibraryError::MetadataCancelled`. Source: `lapis-engine/src/library_error.rs`.

### metadata.failed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** ….
- **Returned by:** TODO
- **Notes:** From `LibraryError::MetadataFailed`. Source: `lapis-engine/src/library_error.rs`.

### metadata.invalid

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** What the metadata provider sent can't be used.
- **Returned by:** TODO
- **Notes:** From `LibraryError::MetadataInvalid`. Source: `lapis-engine/src/library_error.rs`.

### metadata.invalidQuery

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The search can't be used.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidQuery`. Source: `lapis-engine/src/library_error.rs`.

### metadata.noProvider

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** No enabled metadata provider serves '…' games.
- **Returned by:** TODO
- **Notes:** From `LibraryError::NoMetadataProvider`. Source: `lapis-engine/src/library_error.rs`.

### metadata.unsupported

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The metadata provider for '…' games can't search or discover.
- **Returned by:** TODO
- **Notes:** From `LibraryError::MetadataUnsupported`. Source: `lapis-engine/src/library_error.rs`.

## `version.`

### version.invalid

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The installed version input is not valid.
- **Returned by:** `set_installed_version`
- **Notes:** Source: `lapis-engine/src/library_error.rs`.

### version.unsupported

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The metadata provider for '…' games can't report versions.
- **Returned by:** TODO
- **Notes:** From `LibraryError::VersionUnsupported`. Source: `lapis-engine/src/library_error.rs`.

## `wiki.`

### wiki.badResponse

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** PCGamingWiki answered something unusable.
- **Returned by:** `suggest_save_paths`
- **Notes:** From `WikiError::BadResponse`. Source: `lapis-engine/src/probe/wiki.rs`.

### wiki.notFound

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** PCGamingWiki has no page for the game.
- **Returned by:** `suggest_save_paths`
- **Notes:** From `WikiError::NotFound`. Source: `lapis-engine/src/probe/wiki.rs`.

### wiki.unavailable

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** PCGamingWiki could not be reached.
- **Returned by:** `suggest_save_paths`
- **Notes:** From `WikiError::Unavailable`. Source: `lapis-engine/src/probe/wiki.rs`.
