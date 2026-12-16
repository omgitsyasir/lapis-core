# Engine methods: Metadata, search and probing

Metadata providers, catalogue search, folder probes and save-path suggestions. Entry format: [README](../README.md#doc-standard).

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
