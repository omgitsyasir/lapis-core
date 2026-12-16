# Engine methods: Metadata, search and probing

Metadata providers, presence texts, catalogue search, folder probes and save-path suggestions. Entry format: [README](../README.md#doc-standard).

## Refresh and metadata

Guide: [engine-api.md](../../engine-api.md#refreshing-metadata). Source: `crates/lapis-engine/src/refresh.rs`.

### refresh_metadata

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `options: RefreshOptions`
- **Result:** `Result<RefreshResult>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Asks the metadata provider for the game's namespace to describe it, and writes the answer: by default only into gaps, with `replace` over what is there. Launch actions and save paths are written only for a game installed here. All of the answer is checked first, so one bad part writes nothing.

### cancel_metadata_refresh

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<bool>`
- **Errors:** `metadata.cancelled`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Stops a running refresh of the game, which then ends with `metadata.cancelled` and writes nothing. `false` if there was none to stop.

### presence_text

- **Since:** 0.1.0-beta.10
- **Params:** `game_id: Uuid`, `language: &str`
- **Result:** `Result<Option<PresenceTextDto>>`
- **Errors:** `game.notFound`, `engine.invalidLanguageTag`. A provider that fails or does not know the method never fails the call; it counts as no result.
- **Events:** -
- **Example:** `engine.presence_text(id, "de-DE").await?` -> `Some({ provider: "example", format: "template", language: "de-DE", tokens: { "title": "Titel" }, fetchedAtMs: 1700000000000, maxAgeSeconds: 3600 })`
- **Notes:** The texts a metadata provider has for showing the game in a status line, in `language` (a BCP 47 tag). The providers are those of the game's provider ids (the namespace of its canonical id, unless that is `local` or `lapis-tree-v1`) that are in the registry now, taken in registry order; the first answer with tokens, in its own table or its `fallback`, wins, and `None` means no provider had any. Each provider is asked with its `presenceText` method ([sidecar protocol](../../protocol/v1/lapis-extension-sidecar.md)) and the answer is cached in the device-local table [`presence_text_cache`](store.md#presence_text_cache), keyed by (namespace, externalId, language) with the language compared in lower case. A row younger than its max age is served as it is. An expired row is served at once while one background fetch refreshes it, and a failed refresh keeps it. With no row the first fetch is waited for at most 10 s; a slower one counts as no result for this call and finishes into the cache. Only one fetch runs at a time for a key; later callers join it. A provider that answers -32601 or fails stores nothing, so a later update of the provider is tried again; an empty or over-limit answer is stored as a negative result for its max age (default 24 h, at most 7 days). Every string is scrubbed of the provider extension's secrets and host params before it is stored or returned. A `Service` with the `library` permission reaches the same answer as the request `getPresenceText`. Source: `crates/lapis-engine/src/presence_text.rs`.

## Search

Guide: [engine-api.md](../../engine-api.md#searching-a-providers-catalog). Source: `crates/lapis-engine/src/search.rs`.

### search_games

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `namespace: &str`, `query: &str`, `limit: u32`
- **Result:** `Result<SearchResult>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Searches the catalogue of the metadata provider for `namespace` (`steam`, ...). Each candidate says which library game, if any, already has its canonical id.

### discover_tags

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `namespace: &str`
- **Result:** `Result<TagCatalog>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The tag groups of the metadata provider for `namespace`.

### list_by_tag

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `namespace: &str`, `tag_id: &str`, `limit: u32`
- **Result:** `Result<SearchResult>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The games of one tag, as `search_games` answers.

## Probe

Guide: [engine-api.md](../../engine-api.md#probing-a-folder). Source: `crates/lapis-engine/src/probe/mod.rs`.

### probe_game_folder

- **Since:** 0.1.0-beta.5 or earlier; suggestions since 0.1.0-beta.8
- **Params:** `target: ProbeTarget`
- **Result:** `Result<GameProbe>`
- **Errors:** `game.notFound`, `game.notInstalled` (also for a folder that is not there). Suggestion sources never fail the call.
- **Events:** `gameChanged` for a game of the library
- **Example:** `probe_game_folder(ProbeTarget::Path("D:/Games/Foo".into()))` -> `{ exeCandidates: [...], suggestedAchievementSources: [{ rule: { path: "%PUBLIC%/Documents/Steam/CODEX/*/achievements.ini", format: "codex" }, reason: "found codex.ini in the install folder" }], suggestedConfigPaths: [{ rule: { path: "{InstallDir}/bin/game.cfg", snapshot: false }, reason: "config file near bin/Game.exe" }], suggestionWarnings: ["saveManifest.unavailable"], ... }`
- **Notes:** Looks into a game folder without running anything in it: likely executables, Steamworks use, anti-cheat and launcher markers. For a game of the library the result is also stored on the game as `probe`; a bare path touches no game. Since 0.1.0-beta.8 it also fills `suggestedSavePaths`, `suggestedAchievementSources` and `suggestedConfigPaths` from the same pipeline as [`suggestions`](#suggestions) (for a bare path: the folder name as title, no canonical id, no stored hints). Every `rule` is exactly what its setter takes and already passes its checks. Sources that need the network (PCGamingWiki, the Ludusavi manifest) are best-effort: a failure adds its code (`wiki.unavailable`, `wiki.badResponse`, `saveManifest.unavailable`, `saveManifest.badResponse`) to `suggestionWarnings` instead of failing the call.

### suggestions

- **Since:** 0.1.0-beta.8
- **Params:** `id: Uuid`
- **Result:** `Result<RuleSuggestions>`
- **Errors:** `game.notFound`. Suggestion sources never fail the call; see `warnings`.
- **Events:** -
- **Example:** `suggestions(id)` -> `{ savePaths: [{ rule: { path: "%LOCALLOW%/Team Cherry/Hollow Knight", os: ["windows"] }, reason: "Ludusavi manifest: Hollow Knight" }], achievementSources: [], configPaths: [], warnings: [] }`
- **Notes:** Rules worth adding to a game of the library, each `{rule, reason}`, in this order of sources: hints the game's metadata provider sent in `describe` (`GameEntity.suggestedSavePaths`/`suggestedConfigPaths`, reason as stored); format markers in the install folder (`steam_settings/` -> `gse`, `codex.ini` -> `codex`, `rune.ini` -> `rune`, `steam_emu.ini` -> `codex` and `rune`, `OnlineFix.ini` -> `onlineFix`, `ALI213.ini` -> `ali213`; one source per default path of `achievement_formats()`, a `{InstallDir}` default moved to the marker's folder); config files (`*.ini`, `*.cfg`, `*.config`, `settings.json`, `config.json`) in the top executable's folder or two levels below it, or in the install root, at most 16, as `{InstallDir}/<rel>` with `snapshot: false`; the Ludusavi manifest; then PCGamingWiki. The folder is walked only when the game is installed here. Every candidate passes the same checks as its setter (`set_save_paths`, `set_achievement_sources`, `set_config_paths`) or is dropped; a rule the game already holds is not suggested; duplicates keep the first reason; each list holds at most 32. Never changes the game.

## Suggest

Guide: [engine-api.md](../../engine-api.md#save-path-suggestions). Source: `crates/lapis-engine/src/probe/suggest.rs`.

### suggest_save_paths

- **Since:** 0.1.0-beta.5 or earlier; Ludusavi rules since 0.1.0-beta.8
- **Params:** `game_id: Uuid`
- **Result:** `Result<SaveSuggestions>`
- **Errors:** `game.notFound`, `wiki.unavailable`, `wiki.badResponse`
- **Events:** -
- **Example:** `suggest_save_paths(id)` -> `{ source: { page: "Celeste", matchedBy: "steamAppId" }, manifest: { title: "Celeste", matchedBy: "title" }, rules: [{ provider: "pcgamingwiki", ... }, { provider: "ludusavi", template: "<winLocalAppData>/Celeste", ... }] }`
- **Notes:** What PCGamingWiki and the Ludusavi manifest say about where the game keeps its saves and configuration, with each path expanded for this device: the wiki's rules first, then the manifest's (`provider: "ludusavi"`, `manifest` naming the entry). A manifest path that names no OS is listed with this device's OS. The manifest is best-effort here: when it can't be refreshed and no copy is held, there are no Ludusavi rules. A game neither knows gets no source and no rules. Never changes the game's `save_paths`.
