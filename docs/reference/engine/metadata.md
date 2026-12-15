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

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `target: ProbeTarget`
- **Result:** `Result<GameProbe>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Looks into a game folder without running anything in it: likely executables, Steamworks use, anti-cheat and launcher markers. For a game of the library the result is also stored on the game as `probe`; a bare path touches no game.

## Suggest

Guide: [engine-api.md](../../engine-api.md#save-path-suggestions). Source: `crates/lapis-engine/src/probe/suggest.rs`.

### suggest_save_paths

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`
- **Result:** `Result<SaveSuggestions>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** What PCGamingWiki says about where the game keeps its saves and configuration, with each path expanded for this device. A game the wiki doesn't know gets no source and no rules. Never changes the game's `save_paths`.
