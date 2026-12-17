# Engine DTOs and data types

What `LapisEngine` calls take and return. JSON is camelCase throughout. Entry format:
[README](README.md#doc-standard) (data types use Since · Fields · Used by · Example · Notes).

## Engine DTOs

Every `pub struct`/`pub enum` of `crates/lapis-engine/src/dto.rs` and `*_dto.rs`; `just docs-check`
compares this section with the code.

### TransferRequestDto

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `canonicalId` `CanonicalId`; `title` `String`; `source` `GameSource`; `driverKey` `String`; `kind` `TransferKind`; `destination` `PathBuf`; `expectedTreeHash` `Option<TreeHash>`: Defaults to the source's manifest hash; `driverState` `Option<String>`; `metadata` `GameMetadata`: For a record that doesn't exist yet
- **Used by:** `enqueue`
- **Example:** TODO
- **Notes:** Source: `dto.rs`.

### EnqueueResult

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `job` `TransferJob`; `alreadyActive` `bool`: The game already had this job, and nothing was added
- **Used by:** `enqueue`
- **Example:** TODO
- **Notes:** Source: `dto.rs`.

### LaunchRequestDto

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `gameId` `Uuid`; `action` `Option<String>`: A launch action by id, else by name. If `None`, a game action is chosen for the host; `rom` `Option<String>`: A ROM by its path in the game; wins over `action`; `clientId` `Option<String>`: The streaming client, which picks the config profile; `compat` `Option<CompatDto>`: How to run a Wine or Proton action; `extraArgs` `Vec<String>`; `attributes` `BTreeMap<String, String>`: The run's first [run attributes](engine/launch.md#run_attributes), default empty (since 0.1.0-beta.10)
- **Used by:** `launch`, `restore_saves`, `snapshot_saves`
- **Example:** TODO
- **Notes:** Source: `dto.rs`.

### CompatDto

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `program` `String`; `args` `Vec<String>`: Before the game's executable, e.g. Proton's `run`; `env` `BTreeMap<String, String>`; `prefix` `PrefixTarget`
- **Used by:** inside [`LaunchRequestDto`](#launchrequestdto)
- **Example:** TODO
- **Notes:** The Wine or Proton to run a Windows game with. Source: `dto.rs`.

### LaunchResult

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `sessionId` `Option<Uuid>`: `None` if the session couldn't be recorded; `pid` `Option<u32>`; `notices` `Vec<LaunchNotice>`
- **Used by:** `launch`
- **Example:** TODO
- **Notes:** Source: `dto.rs`.

### SaveChange

- **Since:** 0.1.0-beta.5 or earlier
- **Variants:** `noSaves`; `firstSeen`; `unchanged`; `changedOutside`
- **Used by:** inside [`PreUpdateSnapshot`](#preupdatesnapshot), [`SnapshotResult`](#snapshotresult)
- **Example:** TODO
- **Notes:** Source: `dto.rs`.

### SnapshotResult

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `fingerprint` `Option<String>`: The save id of the saves as they are; `None` when there are none; `change` `SaveChange`; `skippedLinks` `Vec<PathBuf>`: Links among the saves, which are not backed up; `conflictCopy` `Option<String>`: The save id kept while finishing an interrupted restore
- **Used by:** `snapshot_saves`
- **Example:** TODO
- **Notes:** Source: `dto.rs`.

### RestoreResult

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `diverged` `bool`: The saves had moved on from this device's last recorded state; `preserved` `Option<String>`: The recorded copy of what the restore replaced
- **Used by:** `restore_saves`
- **Example:** TODO
- **Notes:** Source: `dto.rs`.

### UnlockResult

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `firstUnlock` `bool`: No device had unlocked it until this report; (flattened) `AchievementProgress`: Of all devices together
- **Used by:** `unlock_achievement`
- **Example:** TODO
- **Notes:** What an achievement report came to. Source: `dto.rs`.

### RefreshOptions

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `replace` `bool`: The provider's values win over the game's; by default it only fills gaps; `language` `Option<String>`: BCP 47; `en` when not given
- **Used by:** `refresh_metadata`
- **Example:** TODO
- **Notes:** How to ask a metadata provider about a game. Missing fields take their defaults. Source: `dto.rs`.

### PresenceTextDto

- **Since:** 0.1.0-beta.10
- **Fields:** `provider` `String`: the metadata namespace that answered, like `example`; `format` `String`: how the tokens are to be read, as the provider named it; `language` `String`: the language of `tokens`; `tokens` `Map<String, String>`; `fallback?` [`PresenceTableDto`](#presencetabledto): texts in another language for what `tokens` lacks, absent when the provider sent none; `fetchedAtMs` `i64`: when the provider fetched the texts, Unix milliseconds, as it said; `maxAgeSeconds` `u64`: how long the engine keeps them, at most 7 days
- **Used by:** `presence_text`; the result of the service request `getPresenceText` has the same members
- **Example:** `{"provider": "example", "format": "template", "language": "de", "tokens": {"title": "Titel"}, "fetchedAtMs": 1700000000000, "maxAgeSeconds": 3600}`
- **Notes:** Every string is untrusted display text that the engine has scrubbed of the provider extension's secrets. `provider` is the metadata namespace, which stays the same across updates of the extension that provides it. Source: `crates/lapis-engine/src/presence_text_dto.rs`.

### PresenceTableDto

- **Since:** 0.1.0-beta.10
- **Fields:** `language` `String`; `tokens` `Map<String, String>`
- **Used by:** inside [`PresenceTextDto`](#presencetextdto) (`fallback`)
- **Example:** `{"language": "en", "tokens": {"title": "Title"}}`
- **Notes:** One language's texts. Source: `crates/lapis-engine/src/presence_text_dto.rs`.

### RefreshResult

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `game` `GameEntity`; `provider` `String`: The id of the extension that was asked; `skipped` `Vec<String>`: What it sent and was not written: `actions`, `savePaths` or `savePaths:<path>`
- **Used by:** `refresh_metadata`
- **Example:** TODO
- **Notes:** What a metadata refresh came to. Source: `dto.rs`.

### LocalGameDto

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `title` `String`; `installDir` `PathBuf`: Absolute. Nothing in it is created or changed; `canonicalId` `Option<CanonicalId>`: `None` makes a `local:` id; `actions` `Vec<LaunchAction>`; `roms` `Vec<RomEntry>`; `savePaths` `Vec<SavePathRule>`; `metadata` `GameMetadata`
- **Used by:** `add_local_game`
- **Example:** TODO
- **Notes:** A game whose files are already on this computer. Source: `library_dto.rs`.

### ArtworkInput

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `kind` `ArtworkKind`; `source` `Option<PathBuf>`: A file to copy into the media folder; `thumbSource` `Option<PathBuf>`: A thumbnail image to copy; `remoteUrl` `Option<String>`: Kept as given; the engine downloads nothing; `thumbUrl` `Option<String>`; `streamUrl` `Option<String>`; `streamKind` `Option<StreamKind>`; `title` `Option<String>`; `sortOrder` `i32`
- **Used by:** inside [`AchievementInput`](#achievementinput), [`ArtworkRequest`](#artworkrequest), [`DlcInput`](#dlcinput)
- **Example:** TODO
- **Notes:** One image or video of a game. Needs a `source`, `remote_url` or `stream_url`. Source: `library_dto.rs`.

### ArtworkRequest

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `images` `Vec<ArtworkInput>`; `logoPosition` `Option<LogoPosition>`
- **Used by:** `set_artwork`
- **Example:** TODO
- **Notes:** The whole artwork of a game. Missing fields take their defaults. Source: `library_dto.rs`.

### DlcInput

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `canonicalId` `Option<CanonicalId>`; `name` `String`; `description` `Option<String>`; `owned` `bool`; `installed` `bool`; `sizeBytes` `Option<u64>`; `releasedOn` `Option<DateTime<Utc>>`; `header` `Option<ArtworkInput>`: Stored as a `Header` image, whatever `kind` it says
- **Used by:** `set_dlc`
- **Example:** TODO
- **Notes:** One DLC of a game: a `lapis_domain::DlcEntry` whose header is still to be copied. Missing fields take their defaults. Source: `library_dto.rs`.

### AchievementInput

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `apiName` `String`; `name` `String`; `description` `Option<String>`; `hidden` `bool`; `globalPercent` `Option<f32>`; `icon` `Option<ArtworkInput>`: Stored as an `Icon` image, whatever `kind` it says; `iconLocked` `Option<ArtworkInput>`
- **Used by:** `set_achievements`
- **Example:** TODO
- **Notes:** One achievement: a `lapis_domain::AchievementDefinition` whose icons are still to be copied. Missing fields take their defaults. Source: `library_dto.rs`.

### AchievementReport

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `apiName` `String`; `unlockedAt` `Option<DateTime<Utc>>`; `current` `Option<u32>`; `max` `Option<u32>`; `source` `Option<String>` (since 0.1.0-beta.8)
- **Used by:** `unlock_achievement`
- **Example:** TODO
- **Notes:** What the player has done towards one achievement. `source` is passed on to the `achievementUnlocked` event and not stored; the engine sets `file:<format>` for achievement-file ingest. Source: `library_dto.rs`.

### AchievementFormatDto

- **Since:** 0.1.0-beta.8
- **Fields:** `id` `String`: what a rule names in `format`; `displayName` `String`; `defaultPaths` `Vec<String>`: source patterns where the layout usually lives
- **Used by:** `achievement_formats`
- **Example:** `{"id": "codex", "displayName": "CODEX", "defaultPaths": ["%PUBLIC%/Documents/Steam/CODEX/*/achievements.ini", "%APPDATA%/Steam/CODEX/*/achievements.ini"]}`
- **Notes:** One built-in achievement file parser; see [achievement-formats.md](achievement-formats.md). Source: `achievement_source_dto.rs`.

### AchievementSourceTest

- **Since:** 0.1.0-beta.8
- **Fields:** `matchedFiles` `Vec<PathBuf>`: sorted, at most 64; `parsed` `u32`: achievements the readable files name, locked ones included; `unlocked` `u32`: of those, the unlocked ones; `error` `Option<SourceTestError>`: omitted when every file was read
- **Used by:** `test_achievement_source`
- **Example:** `{"matchedFiles": ["C:/Games/X/steam_settings/saves/1/achievements.json"], "parsed": 12, "unlocked": 3}`
- **Notes:** What a source rule would read now. Nothing is recorded. Source: `achievement_source_dto.rs`.

### ConfigPathTest

- **Since:** 0.1.0-beta.8
- **Fields:** `matchedFiles` `Vec<PathBuf>`: sorted; `totalBytes` `u64`: their summed size
- **Used by:** `test_config_path`
- **Example:** `{"matchedFiles": ["C:/Games/X/cfg/a.ini", "C:/Games/X/cfg/b.ini"], "totalBytes": 8}`
- **Notes:** What a config path rule names now. Nothing is recorded. Source: `config_path_dto.rs`.

### SourceTestError

- **Since:** 0.1.0-beta.8
- **Fields:** `code` `String`: `achievements.sourceUnreadable`; `message` `String`: the path, `: `, and the reason
- **Used by:** `AchievementSourceTest.error`
- **Example:** `{"code": "achievements.sourceUnreadable", "message": "C:/Games/X/a.ini: line 3: neither a [section] nor key=value"}`
- **Notes:** The first matched file that couldn't be read or parsed. Source: `achievement_source_dto.rs`.

### ProbeTarget

- **Since:** 0.1.0-beta.5 or earlier
- **Variants:** `gameId` `(Uuid)`; `path` `(PathBuf)`
- **Used by:** `probe_game_folder`
- **Example:** TODO
- **Notes:** What to probe: a game of the library, or any folder (which touches no game). Externally tagged: `{"gameId": "..."}` or `{"path": "..."}`. Source: `probe_dto.rs`.

### MatchedBy

- **Since:** 0.1.0-beta.5 or earlier (`storeId` since 0.1.0-beta.8)
- **Variants:** `steamAppId`; `title`; `storeId`
- **Used by:** inside [`WikiSource`](#wikisource) and [`ManifestSource`](#manifestsource)
- **Example:** `"title"`
- **Notes:** How the wiki page or the Ludusavi manifest entry was found. `storeId`: the canonical id's key matched the manifest's store id, its namespace being one the host listed in `SaveManifestConfig.id_namespaces`. Source: `probe_dto.rs`.

### ManifestSource

- **Since:** 0.1.0-beta.8
- **Fields:** `title` `String`: the manifest's own title; `matchedBy` `MatchedBy` (`title` or `storeId`)
- **Used by:** inside [`SaveSuggestions`](#savesuggestions)
- **Example:** `{"title": "The Witcher® 3: Wild Hunt", "matchedBy": "title"}`
- **Notes:** Which Ludusavi manifest entry the `ludusavi` rules come from; an alias is followed once. Titles match normalised (lowercase, without `™ ® ©` and apostrophes, other punctuation runs as one space). Source: `probe_dto.rs`.

### SuggestionProvider

- **Since:** 0.1.0-beta.8
- **Variants:** `pcgamingwiki`; `ludusavi`
- **Used by:** inside [`SuggestedRule`](#suggestedrule)
- **Example:** `"ludusavi"`
- **Notes:** Where a suggested rule comes from; absent in older data reads as `pcgamingwiki`. Source: `probe_dto.rs`.

### WikiSource

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `page` `String`; `matchedBy` `MatchedBy`
- **Used by:** inside [`SaveSuggestions`](#savesuggestions)
- **Example:** TODO
- **Notes:** Which wiki page the suggestions come from. Source: `probe_dto.rs`.

### SuggestedKind

- **Since:** 0.1.0-beta.5 or earlier
- **Variants:** `save`; `config`
- **Used by:** inside [`SuggestedRule`](#suggestedrule)
- **Example:** TODO
- **Notes:** Whether a suggested path holds saves or configuration. Source: `probe_dto.rs`.

### SuggestedRule

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `kind` `SuggestedKind`; `os` `Os`: for a manifest path that names no OS, this device's; `template` `String`: The wiki's or the manifest's own text; `rule` `Option<SavePathRule>`: The portable rule, when the template translated; `resolvedPath` `Option<PathBuf>`; `exists` `bool`: Whether `resolved_path` exists here; `skipped` `Option<String>`: Why there is no usable path; `provider` `SuggestionProvider` (since 0.1.0-beta.8, default `pcgamingwiki`)
- **Used by:** inside [`SaveSuggestions`](#savesuggestions)
- **Example:** `{"kind": "save", "os": "windows", "template": "<winAppData>/Game", "rule": {"path": "%APPDATA%/Game", "os": ["windows"]}, "resolvedPath": "C:/Users/me/AppData/Roaming/Game", "exists": true, "skipped": null, "provider": "ludusavi"}`
- **Notes:** One path the wiki or the Ludusavi manifest lists, translated and checked on this device. Ludusavi placeholders map as `<base>` and `<root>/<game>` -> `{InstallDir}`, `<home>` -> `%USERPROFILE%` (Windows) or `~`, `<winAppData>` -> `%APPDATA%`, `<winLocalAppData>` -> `%LOCALAPPDATA%`, `<winLocalAppDataLow>` -> `%LOCALLOW%`, `<winDocuments>` -> `%DOCUMENTS%`, `<winPublic>` -> `%PUBLIC%`, `<winProgramData>` -> `%PROGRAMDATA%`, `<xdgData>` -> `$XDG_DATA_HOME`, `<xdgConfig>` -> `$XDG_CONFIG_HOME`, `<storeUserId>` -> `{StoreUserId}`, `<game>` -> the first `installDir`; anything else (and `**`) is skipped. Source: `probe_dto.rs`.

### SaveSuggestions

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `source` `Option<WikiSource>`; `manifest` `Option<ManifestSource>` (since 0.1.0-beta.8); `rules` `Vec<SuggestedRule>`
- **Used by:** `suggest_save_paths`
- **Example:** `{"source": {"page": "Celeste", "matchedBy": "steamAppId"}, "manifest": null, "rules": []}`
- **Notes:** What the wiki and the Ludusavi manifest say about where a game keeps its files: the wiki's rules first. Never applied by itself. Schema: `protocol/v1/lapis-probe.schema.json`. Source: `probe_dto.rs`.

### LibraryCandidate

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** (flattened) `SearchCandidate`; `inLibrary` `Option<Uuid>`
- **Used by:** inside [`SearchResult`](#searchresult)
- **Example:** TODO
- **Notes:** A game a provider offers, and the library's game of that id if there is one. Source: `search_dto.rs`.

### SearchResult

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `provider` `String`: The extension that answered; `candidates` `Vec<LibraryCandidate>`
- **Used by:** `list_by_tag`, `search_games`
- **Example:** TODO
- **Notes:** Source: `search_dto.rs`.

### TagCatalog

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `provider` `String`: The extension that answered; `groups` `Vec<TagGroup>`
- **Used by:** `discover_tags`
- **Example:** TODO
- **Notes:** Source: `search_dto.rs`.

### MediaOverrideInput

- **Since:** 0.1.0-beta.5 or earlier
- **Variants:** `file` `{ source: PathBuf }`: Copy this image into the media folder; `url` `{ url: String }`: Use this http(s) image where it is; nothing is downloaded; `keep`: Keep the override the record has now, or none. Only for icon, cover, background and logo, not inside a list; `stored` `{ path: String }`: Keep a copy the record names now, by its stored `path`; refused if it names none
- **Used by:** inside [`ScreenshotInput`](#screenshotinput), [`TrailerInput`](#trailerinput), [`UserDetailsInput`](#userdetailsinput)
- **Example:** TODO
- **Notes:** An image for the icon, cover or background. Tagged by `kind`. Source: `user_dto.rs`.

### ScreenshotInput

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `full` `MediaOverrideInput`; `thumb` `Option<MediaOverrideInput>`
- **Used by:** inside [`UserDetailsInput`](#userdetailsinput)
- **Example:** TODO
- **Notes:** A screenshot of the player's list; `thumb` is optional. Source: `user_dto.rs`.

### TrailerInput

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `name` `Option<String>`; `poster` `Option<MediaOverrideInput>`; `webm` `Option<String>`; `mp4` `Option<String>`; `hls` `Option<String>`
- **Used by:** inside [`UserDetailsInput`](#userdetailsinput)
- **Example:** TODO
- **Notes:** A trailer of the player's list; the streams are http(s) addresses, never downloaded. Missing fields take their defaults. Source: `user_dto.rs`.

### UserDetailsInput

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `sortTitle` `Option<String>`; `releasedOn` `Option<NaiveDate>`; `developers` `Option<Vec<String>>`; `publishers` `Option<Vec<String>>`; `genres` `Option<Vec<String>>`; `tags` `Option<Vec<String>>`; `completionStatus` `CompletionStatus`; `description` `Option<String>`; `links` `Vec<GameLink>`; `hidden` `bool`; `favorite` `bool`; `playtimeSecondsOverride` `Option<u64>`; `playCountOverride` `Option<u64>`; `lastPlayedOverride` `Option<DateTime<Utc>>`; `icon` `Option<MediaOverrideInput>`; `cover` `Option<MediaOverrideInput>`; `background` `Option<MediaOverrideInput>`; `logo` `Option<MediaOverrideInput>`; `screenshots` `Option<Vec<ScreenshotInput>>`: `None` keeps the provider's list; `Some` replaces all of it; `trailers` `Option<Vec<TrailerInput>>`
- **Used by:** `set_user_details`
- **Example:** TODO
- **Notes:** The whole of a game's `UserDetails`, with images given as files or URLs. Sending it replaces what was there. Missing fields take their defaults. Source: `user_dto.rs`.

### InstalledVersionInput

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `buildId` `String`; `branch` `Option<String>`: Blank or `None` is the default branch; `label` `Option<String>`; `depots` `Vec<DepotRef>`
- **Used by:** `set_installed_version`
- **Example:** TODO
- **Notes:** The installed build as the player or a client states it. Validated on the way in. Missing fields take their defaults. Source: `version_dto.rs`.

### PreUpdateSnapshot

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `saveId` `Option<String>`: The save id of the saves as they are; `None` when there are none; `change` `SaveChange`; `reason` `String`
- **Used by:** `snapshot_before_update`
- **Example:** TODO
- **Notes:** The saves, pinned before an update changes the install. Source: `version_dto.rs`.

### SyncStatusState

- **Since:** 0.1.0-beta.9
- **Fields:** `disabled`, `idle`, `syncing`, `offline`, `error`
- **Used by:** `SyncStatusDto.state`
- **Example:** TODO
- **Notes:** Source: `sync_dto.rs`.

### SyncEventState

- **Since:** 0.1.0-beta.9
- **Fields:** `syncing`, `synced`, `idle`, `offline`, `error`, `authRequired`, `locked`, `degraded`
- **Used by:** `syncStateChanged`, `RemotePassReport.state`
- **Example:** TODO
- **Notes:** Source: `sync_dto.rs`.

### SyncEventError

- **Since:** 0.1.0-beta.9
- **Fields:** `code` `String`: stable, the remote's own `remote.*` code unchanged; `message` `String`: for people
- **Used by:** `syncStateChanged`, `RemotePassReport.error`
- **Example:** TODO
- **Notes:** Source: `sync_dto.rs`.

### SyncStatusDto

- **Since:** 0.1.0-beta.9
- **Fields:** `state` `SyncStatusState`; `deviceId` `String`; `clock` `String`: the hybrid logical clock; `pendingOps` `u32`; `lastSyncAt` `Option<DateTime>`; `conflicts` `u32`; `missingBlobs` `u32`; `initialPullDone` `Map<Dataset, bool>`: every dataset of `Dataset::ALL`, true once its first full pull finished on this device (since 0.1.0-beta.11)
- **Used by:** `sync_status`
- **Example:** TODO
- **Notes:** The `remotes` member of the specification arrives with P4-core-06. Source: `sync_dto.rs`.

### ApplyReport

- **Since:** 0.1.0-beta.9
- **Fields:** `applied` `u32`; `duplicates` `u32`; `deferred` `u32`: kept but not applied, or never applicable here; `conflicts` `Vec<String>`: ids of the conflicts the batch created; `missingBlobs` `u32`
- **Used by:** `apply_changes`
- **Example:** TODO
- **Notes:** Source: `sync_dto.rs`.

### RemotePassReport

- **Since:** 0.1.0-beta.9
- **Fields:** `remoteId` `String`; `state` `SyncEventState`; `pulled` `u32`; `pushed` `u32`; `applied` `u32`; `conflicts` `Vec<String>`; `missingBlobs` `u32`; `error` `Option<SyncEventError>`: set when the pass stopped early
- **Used by:** `SyncPassReport`
- **Example:** TODO
- **Notes:** Source: `sync_dto.rs`.

### SyncPassReport

- **Since:** 0.1.0-beta.9
- **Fields:** `remotes` `Vec<RemotePassReport>`
- **Used by:** `sync_now`
- **Example:** TODO
- **Notes:** Source: `sync_dto.rs`.

### ConflictSideKind

- **Since:** 0.1.0-beta.9
- **Fields:** `local`, `remote`
- **Used by:** `ConflictSide.side`
- **Example:** TODO
- **Notes:** Source: `sync_save_dto.rs`.

### ConflictSide

- **Since:** 0.1.0-beta.9
- **Fields:** `side` `ConflictSideKind`; `saveId` `String`; `deviceId` `String`; `deviceName` `Option<String>`; `savedAt` `DateTime`; `sizeBytes` `u64`; `playtimeSeconds` `Option<u64>`: that device's playtime for the game when it saved
- **Used by:** `SyncConflictDto.sides`
- **Example:** TODO
- **Notes:** Source: `sync_save_dto.rs`.

### SyncConflictDto

- **Since:** 0.1.0-beta.9
- **Fields:** `id` `String`: `sc_` and 32 hex digits, the same on every device; `dataset` `Dataset`: `saves`; `gameId` `Uuid`; `detectedAt` `DateTime`; `sides` `Vec<ConflictSide>`
- **Used by:** `list_conflicts`
- **Example:** TODO
- **Notes:** The specification calls it `ConflictDto`; the registry's `ConflictDto` already has that name, so the Rust type differs and the JSON does not. Source: `sync_save_dto.rs`.

### ConflictChoice

- **Since:** 0.1.0-beta.9
- **Fields:** `keepLocal`, `keepRemote`, `keepBoth`
- **Used by:** `resolve_conflict`
- **Example:** TODO
- **Notes:** Source: `sync_save_dto.rs`.

### ResolveResult

- **Since:** 0.1.0-beta.9
- **Fields:** `saveId` `String`: the merge node
- **Used by:** `resolve_conflict`
- **Example:** TODO
- **Notes:** Source: `sync_save_dto.rs`.

### DeviceDto

- **Since:** 0.1.0-beta.9
- **Fields:** `deviceId` `String`; `name` `String`; `os` `String`; `isThisDevice` `bool`; `lastSeenAt` `Option<DateTime>`; `lastSyncAt` `Option<DateTime>`; `via` `Vec<String>`: instances its ops came through
- **Used by:** `devices`
- **Example:** TODO
- **Notes:** Source: `sync_save_dto.rs`.

### SaveNodeDto

- **Since:** 0.1.0-beta.9
- **Fields:** `saveId` `String`; `parents` `Vec<String>`; `deviceId` `String`; `deviceName` `Option<String>`; `savedAt` `DateTime`; `label` `Option<String>`; `reason` `Option<String>`; `sizeBytes` `u64`; `playtimeSeconds` `Option<u64>`; `conflict` `bool`; `isHead` `bool`; `headOf` `Vec<String>`: devices whose head it is; `blobsLocal` `bool`
- **Used by:** `save_nodes`
- **Example:** TODO
- **Notes:** Source: `sync_save_dto.rs`.

### PendingActionReason

- **Since:** 0.1.0-beta.9
- **Fields:** `new`, `changed`
- **Used by:** `PendingActionDto.reason`
- **Example:** TODO
- **Notes:** `changed`: this device decided on an action with the same id before and it has changed since. Source: `sync_save_dto.rs`.

### PendingActionDto

- **Since:** 0.1.0-beta.9
- **Fields:** `actionId` `String`; `action` `LaunchAction`; `fromDeviceId` `Option<String>`; `fromDeviceName` `Option<String>`; `reason` `PendingActionReason`
- **Used by:** `pending_actions`
- **Example:** TODO
- **Notes:** The call itself is documented with the library entries. Source: `sync_save_dto.rs`.

### RemoteDto

- **Since:** 0.1.0-beta.9
- **Fields:** `remoteId` `String`; `extensionId` `String`; `name` `String`; `datasets` `Vec<Dataset>`: what a person chose, never `identity` or `joinMailbox`; `encryption` [`RemoteEncryption`](#remoteencryption) (since 0.1.0-beta.11); `syncPrivateDatasets` `bool`: the instance carries `identity` although its extension is not `endToEnd` (since 0.1.0-beta.11); `config` `Value`: without secrets; `secretsSet` `Vec<String>`: JSON pointers, never values; `secretStoreAvailable` `bool`; `status` `RemoteStatus`; `lastSyncAt` `Option<DateTime>`
- **Used by:** `add_remote`, `update_remote`, `rename_remote`, `set_remote_datasets`, `set_remote_private_datasets`, `remotes`, `SyncStatusDto.remotes`
- **Example:** TODO
- **Notes:** `status` is `{state, code?, action?, message?, usedBytes?, quotaBytes?, detail?}` as the sidecar reports it. Source: `remote_dto.rs`.

### ExtensionProcessDto

- **Since:** 0.1.0-beta.9
- **Fields:** `id` `String`: the extension's id as recorded; `kind` [`ExtensionKind`](#extensionkind): `Remote` or `Service`; `state` (`starting`, `running`, `backoff`, `failed`, `stopped`); `restarts` `u32`; `message` `Option<String>`: why, for `backoff` and `failed`
- **Used by:** `extension_processes`
- **Example:** `{"id": "Relay", "kind": "Service", "state": "running", "restarts": 0}`
- **Notes:** The same facts as `extensionProcessChanged`. Source: `extension_process_dto.rs`.

### StorageUsage

- **Since:** 0.1.0-beta.10
- **Fields:** `measuredAt` `DateTime<Utc>` (RFC 3339): when the walk finished; `categories` [`StorageCategories`](#storagecategories)
- **Used by:** `storage_usage`, and `storageUsageChanged`
- **Example:** `{"measuredAt": "2026-01-02T03:04:05Z", "categories": {"games": {"bytes": 1048576, "items": 2}, ...}}`
- **Notes:** The result of one walk; a cached one keeps its `measuredAt`. Source: `storage_dto.rs`.

### StorageCategories

- **Since:** 0.1.0-beta.10
- **Fields:** `games`, `snapshots`, `transfers`, `extensions`, `media`, `library`: each a [`StorageCategory`](#storagecategory)
- **Used by:** inside [`StorageUsage`](#storageusage) (`categories`)
- **Example:** `{"games": {"bytes": 0, "items": 0}, "snapshots": {"bytes": 0, "items": 0}, "transfers": {...}, "extensions": {...}, "media": {...}, "library": {...}}`
- **Notes:** What each row measures is listed under [`storage_usage`](engine/storage.md#storage_usage). A folder is in one row only. Source: `storage_dto.rs`.

### StorageCategory

- **Since:** 0.1.0-beta.10
- **Fields:** `bytes` `u64`: the files, links not followed; `items` `u32`: games, snapshots, jobs, extensions or files, by row, saturating at `u32::MAX`
- **Used by:** inside [`StorageCategories`](#storagecategories)
- **Example:** `{"bytes": 1048576, "items": 2}`
- **Notes:** `bytes` adds saturating. Source: `storage_dto.rs`.

## Other types

Types the engine re-exports from `lapis-domain`, `lapis-launch`, `lapis-saves` and others
(`GameEntity`, `TransferJob`, `StartupReport`, `ExitSummary`, ...). They are not compared by
`just docs-check`; see `cargo doc -p lapis-engine --open` and [engine-api.md](../engine-api.md).

### GameEntity

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** TODO
- **Used by:** `games`, `game` and most editing calls
- **Example:** TODO
- **Notes:** The library record of a game with what can be done with it right now. Since 0.1.0-beta.8 it carries `achievementSources: [AchievementSource]` (`{path, format}`, set with `set_achievement_sources`; `[]` in records written before) and `configPaths: [ConfigPathRule]` (set with `set_config_paths`; `[]` in records written before). Also since 0.1.0-beta.8: `suggestedSavePaths: [RuleSuggestion<SavePathRule>]` and `suggestedConfigPaths: [RuleSuggestion<ConfigPathRule>]`, the `savePathHints` / `configPathHints` its metadata provider sent in `describe` (reason prefixed with the capability key, e.g. `metadata:steam: cloud saves`); suggested by `suggestions` and `probe_game_folder`, never applied; `[]` in records written before. Shape unchanged. Stored since 0.1.0-beta.9 as a [`GameRecord`](#gamerecord) plus a [`DeviceInstall`](#deviceinstall); `GameEntity` is joined from both on read, with playtime from its own tables. Defined in `lapis-domain`.

### GameSyncState

- **Since:** 0.1.0-beta.9
- **Fields:** `state` [`GameSyncKind`](#gamesynckind); `lastSyncedAt` `Option<DateTime>`: the oldest successful pass among the instances, once each has one (left out otherwise); `pendingOps` `u32`: ops of the game not yet pushed
- **Used by:** `GameEntity.sync`
- **Example:** `{"state": "pending", "pendingOps": 3}`
- **Notes:** Derived on every read from the op log, the save conflicts and the running passes; never stored and never in a record. Defined in `lapis-domain` (`game_sync.rs`).

### GameSyncKind

- **Since:** 0.1.0-beta.9
- **Fields:** `notSynced` (default: no instance carries the game), `synced`, `pending`, `syncing`, `conflict`
- **Used by:** `GameSyncState.state`
- **Example:** `"synced"`
- **Notes:** `conflict` wins over the rest; then `notSynced`, `syncing` (a running pass covers the game), `pending`, `synced`.

### GameEntity.sync and aliases

- **Since:** 0.1.0-beta.9
- **Fields:** `sync` [`GameSyncState`](#gamesyncstate); `aliases` `[Uuid]`: the ids of the records merged into this game
- **Used by:** `games`, `game` and the editing calls
- **Example:** `{"sync": {"state": "synced", "lastSyncedAt": "2026-12-16T10:00:00Z", "pendingOps": 0}, "aliases": []}`
- **Notes:** Both are derived (`#[serde(default)]`) and dropped when a record is written. Records of one game made on two devices show as one game: the survivor (smaller id), unless an alias alone is installed here; a record installed here is never hidden. Playtime, sessions and achievements of the group are united.

### LaunchAction.pending

- **Since:** 0.1.0-beta.9
- **Fields:** `pending` `bool`: omitted when `false`
- **Used by:** `GameEntity.actions`
- **Example:** `{"name": "Tool", "executable": "tool.exe", "pending": true}`
- **Notes:** True for an action another device wrote that this device has not accepted (see [`PendingActionDto`](#pendingactiondto)). Derived for this device; never in a record, and never part of the action's fingerprint. A pending action can't be launched (`launch.actionPending`).

### Dataset

- **Since:** 0.1.0-beta.9
- **Fields:** `library`, `playtime`, `achievements`, `history`, `configProfiles`, `saves`; since 0.1.0-beta.11 also `identity` and `joinMailbox`
- **Used by:** `SyncConflictDto.dataset`, the `syncStateChanged` and `conflictDetected` events, IPC notifications
- **Example:** `"saves"`
- **Notes:** What a sync instance may carry; each op kind belongs to one. `Dataset::ALL` lists all eight in this order; `Dataset::SELECTABLE` is the first six, the ones a user or a manifest may choose. `identity` and `joinMailbox` are implicit (`lapis-sync.md` §6.8); `Dataset::is_private()` is true for `identity`. Defined in `lapis-domain` (`sync_dataset.rs`).

### RemoteEncryption

- **Since:** 0.1.0-beta.11
- **Fields:** `none` (default), `endToEnd`
- **Used by:** the `remote.encryption` member of a `Remote` manifest (`RemoteManifest.encryption`); `RemoteDto.encryption` from the engine runtime
- **Example:** `"endToEnd"`
- **Notes:** Whether every instance of a remote encrypts before anything leaves the device. Only `endToEnd` lets the private datasets be pushed without an opt-in (`lapis-sync.md` §6.8). Defined in `lapis-domain` (`extension_remote.rs`).

### TransportId

- **Since:** 0.1.0-beta.11
- **Fields:** `kind` (`^[a-z][a-z0-9.-]{0,31}$`), `id` (1 to 128 UTF-8 bytes)
- **Used by:** `DeviceCertificate.transportIds`; the `identity.transportIds` setting
- **Example:** `{"kind": "providera", "id": "abc"}`
- **Notes:** How a device can be reached through one kind of transport. A certificate names at most 8; `check_transport_ids` removes duplicates and sorts by `(kind, id)`. Defined in `lapis-domain` (`identity_certificate.rs`); the formats are in `protocol/v1/lapis-identity.md`.

### IdentityState

- **Since:** 0.1.0-beta.11
- **Fields:** tagged by `state`: `{"state":"none"}`, or `{"state":"ready", userId, fingerprint, createdAt, deviceId, devices}` where `userId` is the 52-character UserID, `fingerprint` its first 4 characters in upper case, `createdAt` an RFC 3339 time, `deviceId` this device and `devices` the [`DeviceDto`](#devicedto)s of the devices that hold a live certificate, this one first
- **Used by:** `identity`, `create_identity`, `restore_identity`
- **Example:** `{"state":"ready","userId":"hh3rhufgiqst6bcssqq3t5i3tmejphiiffmvtrhttehomf7vcopq","fingerprint":"HH3R","createdAt":"2026-12-16T09:00:00Z","deviceId":"6f1c...","devices":[ ... ]}`
- **Notes:** `none` also when another device revoked this one. A device whose certificate arrived before its `device` record is left out of `devices` until the record arrives. Defined in `lapis-engine` (`user_identity/dto.rs`).

### IdentityStateKind

- **Since:** 0.1.0-beta.11
- **Fields:** `none`, `ready`
- **Used by:** the `identityChanged` event
- **Example:** `"ready"`
- **Notes:** The `state` tag of [`IdentityState`](#identitystate) without its detail.

### RecoveryKitDto

- **Since:** 0.1.0-beta.11
- **Fields:** `bytes` a base64url string of the 115 bytes of the kit; `text` `String`: the same kit as Base32 in groups of four, with a checksum
- **Used by:** `export_recovery_kit`
- **Example:** `{"bytes":"bGFwaXMta2l0LXYx...","text":"NRQX-A2LT-FVVW-..."}`
- **Notes:** The kit holds the user key sealed with the passphrase (Argon2id, then XChaCha20-Poly1305); it is useless without it. The engine keeps and logs nothing of it. Layout: `protocol/v1/lapis-identity.md` §8. Defined in `lapis-engine` (`user_identity/dto.rs`).

### JoinRequestDto

- **Since:** 0.1.0-beta.11
- **Fields:** `requestId` `String` (lower-case UUID); `deviceId` `String`; `joinKey` `String` (base64url of the one-time X25519 public key); `code` `String` (`XXXXX-XXXXX`); `name` `String`; `os` `String`; `createdAtMs` `i64`; `expiresAtMs` `i64` (Unix epoch milliseconds, 15 minutes later)
- **Used by:** `begin_join`
- **Example:** `{"requestId":"00000000-0000-4000-8000-000000000001","deviceId":"6f1c...","joinKey":"AQIDBAUG...","code":"FNAUJ-5HXTO","name":"Deck","os":"linux","createdAtMs":1797411600000,"expiresAtMs":1797412500000}`
- **Notes:** The only place a join code is returned; the user reads it off this device and types it on the approving one. Its `Debug` text leaves the code out. Defined in `lapis-engine` (`user_identity/dto.rs`).

### JoinRequestInfo

- **Since:** 0.1.0-beta.11
- **Fields:** `requestId` `String`; `deviceId` `String`; `name` `String`; `os` `String`; `createdAtMs` `i64`; `expiresAtMs` `i64` (Unix epoch milliseconds)
- **Used by:** `join_requests`
- **Example:** `{"requestId":"00000000-0000-4000-8000-000000000001","deviceId":"6f1c...","name":"Deck","os":"linux","createdAtMs":1797411600000,"expiresAtMs":1797412500000}`
- **Notes:** An open join request as the approving device lists it. `name` and `os` are what the joining device says of itself, not verified. It has no code. Defined in `lapis-engine` (`user_identity/dto.rs`).

### VersionVector

- **Since:** 0.1.0-beta.9
- **Fields:** `BTreeMap<String, String>`: device id to the newest hybrid logical clock value taken from it
- **Used by:** `export_changes` (`since`), `ChangeBatch.next`
- **Example:** `{"<deviceId>": "<hlc as written in ops>"}`
- **Notes:** A device absent from it counts as nothing taken: its every op is exported.

### ChangeBatch

- **Since:** 0.1.0-beta.9
- **Fields:** `batchId` `Uuid`; `schema` `u32`: 1 (the op schema); `ops` `[Value]`: op JSON as stored, at most 2000 and 4 MiB; `next` [`VersionVector`](#versionvector); `more` `bool`
- **Used by:** `export_changes`, `apply_changes`
- **Example:** `{"batchId": "...", "schema": 1, "ops": [], "next": {}, "more": false}`
- **Notes:** `apply_changes` refuses a batch over the limits, of another schema, or with a malformed op (`sync.invalidBatch`). Defined in `lapis-domain` (`sync_batch.rs`).

### DeviceValue

- **Since:** 0.1.0-beta.9
- **Fields:** `name` `String` (1 to 128 bytes); `os` `String`; `lastSyncAt` `Option<DateTime>`; other fields are kept as received
- **Used by:** the `device` op; read through `DeviceDto`
- **Example:** `{"name": "Desk PC", "os": "windows"}`
- **Notes:** What a device writes about itself. Defined in `lapis-domain` (`device_value.rs`).

### EngineError.data

- **Since:** 0.1.0-beta.9
- **Fields:** `data` `Option<Value>`: left out when empty
- **Used by:** every call that returns `EngineError`
- **Example:** `{"code": "sync.blobMissing", "data": {"retryable": true}}`
- **Notes:** Detail for the codes that carry it: `sync.blobMissing` has `{"retryable": bool}`, `sync.remoteFailed` has `{"code": "<the remote's code>"}`. Match on `code`, never on `message`.

### GameRecord

- **Since:** 0.1.0-beta.9
- **Fields:** `id` `Uuid`, `canonicalId`, `title`; `dlc` `[DlcCatalogEntry]` (`canonicalId`, `name`, `description`, `owned`, `sizeBytes`, `releasedOn`, `header`: the DLC without install flags); `sources`, `metadata`, `artwork`, `actions`, `roms`, `savePaths`, `achievementSources`, `configPaths`, `configProfiles`, `user`: as on `GameEntity`
- **Used by:** the `game_records` table; not an engine API value
- **Example:** `{"id": "0b1c...", "canonicalId": "steam:70", "title": "Half-Life", "dlc": [], "actions": []}`
- **Notes:** The synced part of a game (last writer wins), `protocol/v1/lapis-sync.md` §1. `configProfiles` stays here until config profiles are an entity of their own. Capabilities and effective details are derived and in neither part. Defined in `lapis-domain` (`game_split.rs`).

### DeviceInstall

- **Since:** 0.1.0-beta.9
- **Fields:** `state`, `stateDetail`, `installDir`, `installOrigin`, `installSizeBytes`, `treeHash`, `version`, `availableVersion`, `versionCheck`, `scripts`, `overlay`, `probe`, `processor`, `suggestedSavePaths`, `suggestedConfigPaths`: as on `GameEntity`; `dlc` `[DlcInstall]` (`canonicalId`, `name`, `installed`, `activeOverride`: matched to the record's DLC by canonical id, else name)
- **Used by:** the `device_installs` table; not an engine API value
- **Example:** `{"state": "Installed", "installDir": "D:/Games/Half-Life", "dlc": [{"canonicalId": "steam:71", "name": "Extra", "installed": true, "activeOverride": null}]}`
- **Notes:** What is true on this device only; never synced (`protocol/v1/lapis-sync.md` §1). Defined in `lapis-domain` (`game_split.rs`).

### RuleSuggestion

- **Since:** 0.1.0-beta.8
- **Fields:** `rule` `R` (`SavePathRule`, `AchievementSource` or `ConfigPathRule`): exactly as its setter takes it; `reason` `String`
- **Used by:** inside [`RuleSuggestions`](#rulesuggestions), `GameProbe.suggested*`, `GameEntity.suggestedSavePaths` / `suggestedConfigPaths`
- **Example:** `{"rule": {"path": "%PUBLIC%/Documents/Steam/CODEX/*/achievements.ini", "format": "codex"}, "reason": "found codex.ini in the install folder"}`
- **Notes:** The rule already passes its setter's checks, so a host can apply it as is. Reasons: `<capability key>: <text>` (stored describe hints), `found <marker> in the install folder`, `config file near <exe>`, `config file in the install folder`, `Ludusavi manifest: <title>`, `PCGamingWiki: <page>`. Defined in `lapis-domain`.

### RuleSuggestions

- **Since:** 0.1.0-beta.8
- **Fields:** `savePaths` `[RuleSuggestion<SavePathRule>]`; `achievementSources` `[RuleSuggestion<AchievementSource>]`; `configPaths` `[RuleSuggestion<ConfigPathRule>]` (each at most 32, best source first); `warnings` `[String]`: codes of sources that could not answer (`wiki.unavailable`, `wiki.badResponse`, `saveManifest.unavailable`, `saveManifest.badResponse`)
- **Used by:** `suggestions`
- **Example:** `{"savePaths": [], "achievementSources": [], "configPaths": [], "warnings": ["saveManifest.unavailable"]}`
- **Notes:** Schema: `protocol/v1/lapis-probe.schema.json`. Defined in `lapis-domain`.

### GameProbe

- **Since:** 0.1.0-beta.5 or earlier (suggestion fields since 0.1.0-beta.8)
- **Fields:** `exeCandidates`, `steamworks`, `antiCheat`, `launchers`, `willUseEmu`, `probedAt`; since 0.1.0-beta.8 `suggestedSavePaths`, `suggestedAchievementSources`, `suggestedConfigPaths` (each `[RuleSuggestion]`) and `suggestionWarnings` `[String]`
- **Used by:** `probe_game_folder`, `GameEntity.probe`
- **Example:** `{"exeCandidates": [], "suggestedConfigPaths": [{"rule": {"path": "{InstallDir}/game.ini", "snapshot": false}, "reason": "config file near Game.exe"}], "suggestionWarnings": [], ...}`
- **Notes:** Older stored probes read the new members as `[]`. Schema: `protocol/v1/lapis-probe.schema.json`. Defined in `lapis-domain`.

### SaveLineageEntry

- **Since:** 0.1.0-beta.5 or earlier (`categories` since 0.1.0-beta.8)
- **Fields:** `gameId`, `provider`, `saveId`, `parentSaveId`, `deviceId`, `savedAt`, `recordedAt`, `note`, `label`, `sizeBytes`, `conflict`, `reason`, `categories` `[SnapshotCategory]` (`save` \| `config` \| `emulator`)
- **Used by:** `save_history`
- **Example:** `{"saveId": "saves:blake3:…", "categories": ["save", "config"], ...}`
- **Notes:** `categories` lists the categories holding files in the snapshot, ordered save, config, emulator, filled by `save_history` from the snapshot manifest on this device; `[]` when it isn't readable here (another provider, or older entries). Not stored in `records.db`. Old JSON without it reads as `[]`. Defined in `lapis-domain`.

### SaveManifestConfig

- **Since:** 0.1.0-beta.8
- **Fields:** `url` `String` (default `https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml`); `id_namespaces` `Vec<String>` (default empty); `max_age` `Duration` (default 7 days)
- **Used by:** `EngineConfig.save_manifest`
- **Example:** `SaveManifestConfig { id_namespaces: vec!["steam".into()], ..Default::default() }`
- **Notes:** The Ludusavi manifest is downloaded to `<data_dir>/cache/save-manifest` (streamed to disk, indexed once into `index.jsonl`, the YAML then deleted) and checked again with its ETag once `max_age` has passed. Matching by id is opt-in: only canonical ids whose namespace is listed in `id_namespaces` are compared (key as a number) with the manifest's store id; core interprets no namespace itself. Defined in `crates/lapis-engine/src/config.rs`.

### ConfigPathRule

- **Since:** 0.1.0-beta.8
- **Fields:** `path` `String`: a pattern with the save-path variables and `*` / `?` within a segment; `snapshot` `bool`: captured in save snapshots under category `config` (default `false`)
- **Used by:** `GameEntity.configPaths`, `set_config_paths`, `test_config_path`
- **Example:** `{"path": "{InstallDir}/cfg/settings.ini", "snapshot": true}`
- **Notes:** A wildcard-free rule is also what a config profile without `files` swaps. Defined in `lapis-domain`.

### SnapshotFile

- **Since:** 0.1.0-beta.5 or earlier
- **Fields:** `rule` `String`; `relative` `String`; `size` `u64`; `blake3` `String`; `category` `SnapshotCategory`: `save` (omitted), `config` or `emulator`, since 0.1.0-beta.8
- **Used by:** save snapshot manifests
- **Example:** `{"rule": "{EmulatorSaves}", "relative": "slot1.sav", "size": 512, "blake3": "…", "category": "emulator"}`
- **Notes:** One file of a save snapshot. Files are ordered by rule, path, then category (saves first); a file that is not a save adds its category to the fingerprint, so snapshots of saves only keep theirs. Defined in `lapis-saves`.

### LaunchNotice

- **Since:** 0.1.0-beta.5 or earlier (`overlayPrepareSkipped` since 0.1.0-beta.8)
- **Fields:** a tagged enum (`type` + camelCase fields), one of `conflictCopy {saveId}`, `changedOutside`, `skippedLinks`, `skippedSaveRules`, `skippedConfigSession {gameId, reason}`, `overlayRemoved`, `prefixNotInitialised`, `sessionNotRecorded`, `scriptFailed {...}`, `scriptsSkipped`, `processorSkipped {code, reason}`, `overlayPrepareSkipped {extensionId, code, reason}`
- **Used by:** `LaunchResult.notices`, `ExitSummary.notices`, `EngineError.notices`
- **Example:** `{"type": "overlayPrepareSkipped", "extensionId": "lapis-emu-example", "code": "overlay.prepareFailed", "reason": "the overlay's prepare failed: sidecar.exited: the sidecar exited (exit code: 1) without a response"}`
- **Notes:** Each is also logged as a diagnostic `launch.notice.<name>` (warning unless noted; `scriptsSkipped` is `script.skipped`, info; `scriptFailed` and `processorSkipped` use their own code). `overlayPrepareSkipped`: an overlay pack with `overlay.prepareOptional` whose `prepare` failed (`code` is `overlay.prepareFailed` or `overlay.prepareTooLarge`); the launch went on with the pack but without the prepared files. Defined in `lapis-launch` (`request.rs`).

### GameStat

- **Since:** 0.1.0-beta.7
- **Fields:** `gameId` Uuid, `platform` (lower case), `name` (1 to 256 bytes), `value` (a JSON number, as the game sent it), `updatedAt`
- **Used by:** `game_stats`
- **Example:** `{"gameId": "6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11", "platform": "steam", "name": "kills", "value": 42, "updatedAt": "2026-01-02T03:04:05Z"}`
- **Notes:** The latest value of one stat a game reported over IPC (`statsUpdated`). An integer stays an integer. Defined in `lapis-domain` (`stat.rs`).

### PlaySession

- **Since:** 0.1.0-beta.5 or earlier (`appId` since 0.1.0-beta.7)
- **Fields:** `id`, `gameId`, `deviceId`, `startedAt`, `endedAt?`, `pid?`, `processStarted?`, `lastSeen?`, `estimated`, `appId?`
- **Used by:** the store's session calls; the launcher's run records
- **Example:** `{"id": "...", "gameId": "...", "deviceId": "pc", "startedAt": "2026-01-02T03:04:05Z", "endedAt": null, "estimated": false, "appId": "70"}`
- **Notes:** `appId` is the game's id on its platform as the running game said it (IPC `userIdentity.appId`); `null` when it said none, and for sessions recorded before 0.1.0-beta.7. Defined in `lapis-domain` (`playtime.rs`).

### StartupReport

- **Since:** 0.1.0-beta.5 or earlier (`bundled` since 0.1.0-beta.6)
- **Fields:** `deviceId`, `runId`, `extensionErrors`, `transfers`, `launches`, `bundled` [`BundledReport`](#bundledreport)
- **Used by:** `open`
- **Example:** TODO
- **Notes:** See [engine-api.md](../engine-api.md#open-and-shut-down). Defined in `crates/lapis-engine/src/report.rs`.

### EngineConfig.secret_store

- **Since:** 0.1.0-beta.7
- **Fields:** `Arc<dyn SecretStore>`, default `KeyringSecretStore` (the OS keychain: Windows Credential Manager, macOS Keychain, Linux Secret Service)
- **Used by:** `set_extension_config`, `extension_config`, `uninstall_extension`, every sidecar and companion start
- **Example:** `config.secret_store = Arc::new(MemorySecretStore::default());`
- **Notes:** Where extension secrets (`format: "secret"` config values) are kept: service `lapis-extension/<lowercased id>`, account = the field's JSON pointer. Making the default touches no keychain; it is opened on first use, on a blocking thread. Hosts and tests may replace it; tests use `MemorySecretStore` (whose `set_unavailable(true)` makes every call fail like a locked keychain). A `SecretStore` implements `get`, `set`, `delete` (a missing entry is `Ok`) and optionally `list` (`None` when it can't enumerate); every error is `SecretStoreError::Unavailable`, whose text never holds a secret. Nothing ever falls back to plaintext. Defined in `crates/lapis-engine/src/config.rs` and `crates/lapis-extensions/src/secret_store.rs`.

### EngineConfig.bundled_extensions_dir

- **Since:** 0.1.0-beta.6
- **Fields:** `Option<PathBuf>`, default `None`
- **Used by:** `open` (failures go to `StartupReport.bundled.failed`)
- **Example:** `config.bundled_extensions_dir = Some(resources.join("extensions"));`
- **Notes:** A folder of extension zips the host ships. On every `open` each `*.zip` directly in it is installed with `source: bundled` when its id is not installed or the bundled version is newer (semver); new ones start enabled, and a disabled one stays disabled across updates. Zips for another platform are skipped silently; an id installed from GitHub, a file or a folder is never replaced (reported failed with the `sourceConflict` message).

### BundledReport

- **Since:** 0.1.0-beta.6
- **Fields:** `installed` `Vec<String>`: ids installed for the first time; `updated` `Vec<String>`: ids updated to a newer bundled version; `failed` `Vec<BundledFailure>`
- **Used by:** inside [`StartupReport`](#startupreport) (`bundled`)
- **Example:** `{"installed": ["example-hud"], "updated": [], "failed": [{"file": "broken.zip", "reason": "the archive can't be installed: …"}]}`
- **Notes:** What installing `EngineConfig.bundled_extensions_dir` did on this open; all empty when it is not set. Zips for another platform appear nowhere. Defined in `crates/lapis-engine/src/report.rs`.

### BundledFailure

- **Since:** 0.1.0-beta.6
- **Fields:** `file` `String`: the zip's file name; `reason` `String`: why, for people (a source conflict says the id is installed from somewhere else)
- **Used by:** inside [`BundledReport`](#bundledreport)
- **Example:** TODO
- **Notes:** Each one is also logged as an `extension.loadError` warning. Defined in `crates/lapis-engine/src/report.rs`.

### InstalledExtension

- **Since:** 0.1.0-beta.5 or earlier (`source` since 0.1.0-beta.6)
- **Fields:** `id`, `version`, `kind` `ExtensionKind`, `displayName`, `enabled`, `isExecutable`, `folder`, `sourceKey` (`folder` or `github:<owner>/<repo>`), `source` [`ExtensionSource`](#extensionsource), `installedAt`, `provides`, `permissions`, `problem`
- **Used by:** `extensions`, `install_extension`, `install_extension_file`, `install_extension_folder`, `update_extension`
- **Example:** `{"id": "example-provider", "source": "github", "sourceKey": "github:owner/repo", "enabled": false, ...}`
- **Notes:** Defined in `lapis-domain`.

### ExtensionSource

- **Since:** 0.1.0-beta.6
- **Variants:** `bundled` (from `bundled_extensions_dir` on open); `github` (`install_extension`, `update_extension`); `file` (`install_extension_file`); `folder` (`install_extension_folder`, or put into an extension folder by hand)
- **Used by:** inside [`InstalledExtension`](#installedextension)
- **Example:** `"bundled"`
- **Notes:** Only `bundled` has rules of its own: installed on open, enabled when new, never replaced by another source and never uninstalled. Records from before `records.db` schema 13 read `github` when they came from a release, `file` otherwise. Defined in `lapis-domain`.

### ExtensionKind

- **Since:** 0.1.0-beta.5 or earlier (`Remote`, `Service` since 0.1.0-beta.6)
- **Variants:** `Overlay`, `Acquisition`, `MetadataProvider`, `Companion`, `Remote`, `Service`
- **Used by:** inside [`InstalledExtension`](#installedextension)
- **Example:** `"Companion"`
- **Notes:** `Discover`, `ManifestSource`, `Preset` and `SaveSync` were removed in 0.1.0-beta.6 (`extension.unsupportedKind`). Defined in `lapis-domain`.

### ServiceManifest

- **Since:** 0.1.0-beta.9
- **Fields:** `start` [`ServiceStart`](#servicestart): default `open`; `events` `Vec<String>`: names of engine events it wants to hear of, each `^[a-z][A-Za-z0-9.]{0,63}$`, default `[]`
- **Used by:** the `service` section of a manifest of kind `Service` ([manifest.md](manifest.md#service))
- **Example:** `{"start": "demand"}`
- **Notes:** `events` names the service events the extension wants (Since 0.1.0-beta.10 the nine of `SERVICE_EVENTS`, delivered only to a `Service` that holds the `library` permission); unknown names stay allowed and are ignored with one warning in the log (`extension.serviceEventIgnored`). Defined in `lapis-domain`.

### ServiceStart

- **Since:** 0.1.0-beta.9
- **Variants:** `open` (the process starts when the engine opens or the extension is enabled), `demand` (at the first `extension_call`)
- **Used by:** inside [`ServiceManifest`](#servicemanifest)
- **Example:** `"open"`
- **Notes:** Defined in `lapis-domain`.

### RegistryDto

- **Since:** 0.1.0-beta.5 or earlier (changed in 0.1.0-beta.6)
- **Fields:** `acquisition`, `overlay`, `metadata`, `companion`, `remote`, `service` (each `Vec<CapabilityDto>`), `conflicts` `Vec<ConflictDto>`
- **Used by:** `registry`
- **Example:** `{"acquisition": [], "overlay": [], "metadata": [], "companion": [], "remote": [], "service": [], "conflicts": []}`
- **Notes:** `remote` and `service` (since 0.1.0-beta.6) list enabled `Remote`/`Service` extensions, which are not run yet. `manifestSource`, `discover`, `saveSync` and `preset` were removed in 0.1.0-beta.6. Defined in `crates/lapis-engine/src/report.rs`.

### CapabilityDto

- **Since:** 0.1.0-beta.5 or earlier (`role`, `emulates` since 0.1.0-beta.7; `prepare`, `prepareOptional` since 0.1.0-beta.8)
- **Fields:** `extensionId`, `version`, `folder`, `key` (`<kind prefix>:<key>`), `permissions`, `entryPoints`; on `overlay[]` entries only: `role` (`emulator` \| `patch` \| `mod`, `patch` when the manifest names none), `emulates?` (a canonical-id namespace the pack declares, when it does), `prepare` `bool` and `prepareOptional` `bool` (the manifest's `overlay.prepare` / `overlay.prepareOptional`, `false` when not declared)
- **Used by:** inside [`RegistryDto`](#registrydto)
- **Example:** `{"extensionId": "example-emu", "key": "overlay:emu", "role": "emulator", "emulates": "steam", ...}`
- **Notes:** Other kinds carry none of `role`, `emulates`, `prepare`, `prepareOptional`. Core never interprets either: they come from the manifest's `overlay` object ([manifest.md](manifest.md#overlay)). Defined in `crates/lapis-engine/src/report.rs`.

### ExtensionConfigDto

- **Since:** 0.1.0-beta.7
- **Fields:** `schema` `Value | null`: the manifest's `configSchema`, `null` when it declares none; `value` `Value`: the stored config with the schema's defaults filled in and secret fields left out, `{}` when nothing is stored and nothing has a default; `secretsSet` `string[]`: the JSON pointers of the secrets stored in the keychain, sorted, `[]` without secret fields or when the keychain can't be read; `secretStoreAvailable` `bool`: `false` when the schema declares a secret and the keychain couldn't be read
- **Used by:** `extension_config`
- **Example:** `{"schema": {"type": "object", "properties": {"port": {"type": "integer", "default": 8080}, "webApiKey": {"type": "string", "format": "secret"}}}, "value": {"port": 8080}, "secretsSet": ["/webApiKey"], "secretStoreAvailable": true}`
- **Notes:** Hosts render `schema` as a form. A field with `format: "secret"` never appears in `value`: its value lives only in the OS keychain, and `secretsSet` (since 0.1.0-beta.7) says which are set. Defined in `crates/lapis-engine/src/report.rs`.

### SteamworksInfo

- **Since:** 0.1.0-beta.5 or earlier (`libraries` since 0.1.0-beta.7)
- **Fields:** `dll`, `dllVersion`, `sdkVersion`, `interfaces`, `features`, `featureSource`, `libraries` `Vec<String>`
- **Used by:** inside `GameProbe` (`steamworks`), from `probe_game`
- **Example:** `{"dll": "steam_api64.dll", "libraries": ["steam_api64.dll", "bin/steam_api.dll"], ...}`
- **Notes:** `libraries` lists every `steam_api.dll`, `steam_api64.dll`, `libsteam_api.so` and `libsteam_api.dylib` the probe walk found: relative, `/`-separated, shallowest first (`steam_api64.dll` first on equal depth, then by path), at most 16. `dll` is the first of them. A stored probe from before 0.1.0-beta.7 has no `libraries` and reads as `[]`. Schema: `protocol/v1/lapis-probe.schema.json`. Defined in `lapis-domain`.

### GameCapabilities

- **Since:** 0.1.0-beta.5 or earlier (rules for `canSyncSaves` and the server flags changed in 0.1.0-beta.7)
- **Fields:** `canPlay`, `canInstall`, `canUninstall`, `canConfigureOverlay`, `canVerifyTreeHash`, `canSyncSaves`, `canShareP2P`, `canReportIssue`, `showsServerCloudStatus`, `canManageServerLibrary`, `hasServerTools`, `setup`
- **Used by:** inside [`GameEntity`](#gameentity) (`capabilities`), from `games`, `game` and the editing calls
- **Example:** `{"canPlay": true, "canSyncSaves": false, ...}`
- **Notes:** Truthful: an action is offered only when something here can do it. `canSyncSaves` needs the game installed here **and** an enabled, configured `Remote` extension. Until Remotes run, "configured" means the Remote is in the registry (enabled, intact, present; one asking for the `server` permission only while the server is online), so with no Remote installed it is always `false`. The server flags (`showsServerCloudStatus`, `canReportIssue`, `canManageServerLibrary`, `hasServerTools`) need a server source of the game matching the connectivity's server **and** an enabled Remote asking for the `server` permission; all but `showsServerCloudStatus` also need that server online. `canInstall` through the server (acquisition) needs only the matching, online server source. Defined in `lapis-domain`.

### ProfileInput

- **Since:** 0.1.0-beta.11
- **Fields:** `displayName` `String` (1 to 64 bytes after trimming); `statusText` `Option<String>` (at most 140 characters, absent clears it); `accent` `Option<String>` (`#rrggbb`, absent clears it)
- **Used by:** `set_profile`
- **Example:** `{"displayName":"Ada","statusText":"hi","accent":"#7aa2f7"}`
- **Notes:** Control and bidirectional characters are refused, not stripped (`document.invalid` with `data.paths`). Defined in `lapis-engine` (`user_documents/dto.rs`).

### ProfileDto

- **Since:** 0.1.0-beta.11
- **Fields:** `version` `String` (a clock, 23 characters); `issuedAtMs` `i64`; `displayName` `String`; `statusText` `String`; `avatar` `Option<`[`AvatarRef`](#avatarref)`>`; `accent` `Option<String>` (lower case); `storeIds` `Vec<StoreIdRef>` (`{namespace, id}`, at most 16); `relay` ([`RelaySettings`](#relaysettings))
- **Used by:** `set_profile`, [`MyDocuments`](#mydocuments) (`profile`)
- **Example:** `{"version":"0001797411600000-000001","issuedAtMs":1797411600000,"displayName":"Ada","statusText":"","relay":{"profile":true,"stats":true},"storeIds":[]}`
- **Notes:** The payload of the signed `profile` document, as the domain type `ProfilePayload`. The avatar is named, never carried: its bytes are read with `avatar(hash)`. Formats: `protocol/v1/lapis-identity.md` §9.1.

### AvatarRef

- **Since:** 0.1.0-beta.11
- **Fields:** `hash` `String` (BLAKE3 of the bytes, 64 lower-case hex digits); `format` (`png` or `webp`); `size` `u32` (bytes)
- **Used by:** [`ProfileDto`](#profiledto) (`avatar`)
- **Example:** `{"hash":"a40fcf80...","format":"png","size":183}`
- **Notes:** The avatar a profile names.

### AvatarDto

- **Since:** 0.1.0-beta.11
- **Fields:** `hash` `String`; `format` (`png` or `webp`); `size` `u32`; `width` `u32`; `height` `u32` (read from the image's header)
- **Used by:** `set_avatar`
- **Example:** `{"hash":"a40fcf80...","format":"png","size":183,"width":48,"height":32}`
- **Notes:** Defined in `lapis-engine` (`user_documents/dto.rs`).

### IdentitySettings

- **Since:** 0.1.0-beta.11
- **Fields:** `deviceVisibility` ([`DeviceVisibility`](#devicevisibility)); `relay` ([`RelaySettings`](#relaysettings))
- **Used by:** `identity_settings`, `set_identity_settings`
- **Example:** `{"deviceVisibility":"type","relay":{"profile":true,"stats":true}}`
- **Notes:** `identity.deviceVisibility` and `identity.relay` are the host-facing names of the two members; they are not settings keys but one signed, synced document. Defined in `lapis-domain`.

### IdentitySettingsInput

- **Since:** 0.1.0-beta.11
- **Fields:** `deviceVisibility` `Option<`[`DeviceVisibility`](#devicevisibility)`>`; `relay` `Option<`[`RelaySettings`](#relaysettings)`>`
- **Used by:** `set_identity_settings`
- **Example:** `{"deviceVisibility":"name"}`
- **Notes:** A member left out keeps its value.

### DeviceVisibility

- **Since:** 0.1.0-beta.11
- **Fields:** `type`, `name`, `hidden`
- **Used by:** [`IdentitySettings`](#identitysettings)
- **Example:** `"type"`
- **Notes:** What friends learn of the user's devices that are online: the operating system only, that and the device's name, or no `devices` list at all.

### RelaySettings

- **Since:** 0.1.0-beta.11
- **Fields:** `profile` `bool`; `stats` `bool` (both true by default)
- **Used by:** [`IdentitySettings`](#identitysettings), [`ProfileDto`](#profiledto) (`relay`)
- **Example:** `{"profile":true,"stats":true}`
- **Notes:** Whether a friend that holds this user's token may hand the profile or the stats on to the friend's own friends. Presence is never relayed, only the time of the last contact.

### FriendDocuments

- **Since:** 0.1.0-beta.11
- **Fields:** `profile` `Option<`[`FriendProfile`](#friendprofile)`>`; `presence` `Option<`[`FriendPresence`](#friendpresence)`>`; `stats` `Option<`[`FriendStats`](#friendstats)`>`; `updatedAtMs` `Option<i64>`; `viaRelay` `bool`
- **Used by:** `friend_documents`
- **Example:** `{"profile":null,"presence":null,"stats":null,"updatedAtMs":null,"viaRelay":false}`
- **Notes:** What a friend last published. Defined in `lapis-engine` (`user_documents/friend_dto.rs`).

### FriendProfile

- **Since:** 0.1.0-beta.11
- **Fields:** `version` `String`; `issuedAtMs` `i64`; `displayName` `String`; `statusText` `String`; `avatarHash` `Option<String>`; `accent` `Option<String>`; `storeIds` `Vec<StoreIdRef>`; `receivedAtMs` `i64`
- **Used by:** [`FriendDocuments`](#frienddocuments) (`profile`)
- **Example:** `{"version":"0001797411600000-000001","issuedAtMs":1797411600000,"displayName":"Ada","statusText":"","avatarHash":null,"accent":null,"storeIds":[],"receivedAtMs":1797411601000}`
- **Notes:** `avatarHash` is present only when `avatar(hash)` can serve the image.

### FriendPresence

- **Since:** 0.1.0-beta.11
- **Fields:** `state` `Option<String>` (`online`, `inGame`); `game` `Option<{canonicalId, name}>`; `lastSeenMs` `i64`; `devices` `Option<Vec<{type, name, state, game}>>`; `receivedAtMs` `i64`
- **Used by:** [`FriendDocuments`](#frienddocuments) (`presence`)
- **Example:** `{"state":"online","game":null,"lastSeenMs":1797411600000,"devices":null,"receivedAtMs":1797411601000}`
- **Notes:** `state` is absent when only a relay's last-seen time is known. Whether the friend is online now is not decided here.

### FriendStats

- **Since:** 0.1.0-beta.11
- **Fields:** `version` `String`; `issuedAtMs` `i64`; `totalSeconds` `u64`; `games` `Vec<StatsGame>`; `recent` `Vec<String>`; `receivedAtMs` `i64`
- **Used by:** [`FriendDocuments`](#frienddocuments) (`stats`)
- **Example:** `{"version":"0001797411600000-000002","issuedAtMs":1797411600000,"totalSeconds":0,"games":[],"recent":[],"receivedAtMs":1797411601000}`
- **Notes:** The friend's own claims, never verified against anything.

### MyDocuments

- **Since:** 0.1.0-beta.11
- **Fields:** `profile` `Option<`[`ProfileDto`](#profiledto)`>`; `presence` `Option<PresencePayload>`; `stats` `StatsPayload`; `publishedAtMs` `Option<i64>`
- **Used by:** `my_documents`
- **Example:** `{"profile":{...},"presence":{"version":"...","issuedAtMs":1797411600000,"state":"online","lastSeenMs":1797411600000},"stats":{"version":"...","issuedAtMs":1797411600000,"totalSeconds":0,"games":[],"recent":[]},"publishedAtMs":1797411600000}`
- **Notes:** `presence` and `stats` are the signed documents' payloads (`protocol/v1/lapis-identity.md` §10.1, §11); `presence` is absent until the first one is published. Defined in `lapis-engine` (`user_documents/dto.rs`).
