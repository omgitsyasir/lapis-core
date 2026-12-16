# Error codes: Achievement sources and rules

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

## `achievements.`

### achievements.unknownFormat

- **Since:** 0.1.0-beta.8
- **Meaning:** '…' is not a known achievement file format.
- **Returned by:** `set_achievement_sources`, `test_achievement_source`
- **Notes:** The rule's `format` is not one of `achievement_formats()` (ids match exactly). `smartSteamEmu` is refused with it until a parser exists. From `LibraryError::UnknownAchievementFormat`. Source: `lapis-engine/src/achievement_rules.rs`.

### achievements.sourceUnreadable

- **Since:** 0.1.0-beta.8
- **Meaning:** A matched achievement file exists but can't be read or parsed.
- **Returned by:** a game diagnostic (warning, source `launch`) during achievement-file ingest; `AchievementSourceTest.error.code` of `test_achievement_source`
- **Notes:** Never a call error. The message is the path, `: ` and the reason. Logged at most once per run per file, whatever the number of polls and the read at exit. A pattern with a variable this device can't resolve is not reported. Source: `lapis-engine/src/achievement_ingest_read.rs`.

## `rules.`

### rules.invalidPattern

- **Since:** 0.1.0-beta.8
- **Meaning:** '…' can't be used as a source pattern, with the reason.
- **Returned by:** `set_achievement_sources`, `test_achievement_source`, `set_config_paths`, `test_config_path`; `set_save_paths` since 0.1.0-beta.8
- **Notes:** Since 0.1.0-beta.8 an anchor variable is judged by the folder it stands for (`%DOCUMENTS%` is `Documents`, `%SAVEDGAMES%` is `Saved Games`, `%LOCALLOW%` is `AppData/LocalLow`, `%PUBLIC%`, `%PROGRAMDATA%`, `$XDG_DATA_HOME` is `.local/share`, `$XDG_CONFIG_HOME` is `.config`, `$XDG_STATE_HOME` is `.local/state`, `$XDG_CACHE_HOME` is `.cache`; any other `$XDG_*_HOME` alone is too wide), and `Public`, `Public/Documents`, `ProgramData`, `.local/state` and `.cache` are shared too. So these are refused by every setter and dropped from describe `savePaths`, `savePathHints` and `configPathHints`: bare `%DOCUMENTS%`, `%DOCUMENTS%/My Games`, `%SAVEDGAMES%`, `%LOCALLOW%`, `%PROGRAMDATA%`, `%PUBLIC%`, `%USERPROFILE%/Documents/My Games`, `$XDG_*_HOME` alone; deeper folders such as `%DOCUMENTS%/My Games/Foo` or `%PUBLIC%/Documents/Steam/CODEX/*` are not. Rules already stored are never rewritten. For config paths also: a path listed twice, more than 32 config paths, or a `snapshot: true` rule with a wildcard before its file name. Blank, over 1024 characters, a NUL, a `{Store…}` variable, no anchor (`{InstallDir}`, `%VAR%`, `~`, `$VAR`, `${VAR}`, a drive `C:` or a root `/`), a wildcard in the anchor, a `.`, `..` or empty segment, a `**` segment, a trailing separator, or more than 32 rules. See [achievement-formats.md](../achievement-formats.md#patterns). From `LibraryError::InvalidRulePattern`. Source: `lapis-engine/src/achievement_rules.rs`.

### rules.tooWide

- **Since:** 0.1.0-beta.8
- **Meaning:** '…' takes in far more than one game's files.
- **Returned by:** `set_achievement_sources`, `test_achievement_source`, `set_config_paths`, `test_config_path`
- **Notes:** For config paths a file name that is all `*` counts as the whole folder, so `{InstallDir}/*` is refused too. The folder before the first wildcard (or the file's folder) is one the save rules also refuse as shared: the anchor itself, `AppData`, `Documents`, `Documents/My Games`, `Saved Games`, `.config`, `.local/share` and the like; `{InstallDir}` alone only with a file-name wildcard. Examples refused: `%APPDATA%/*/achievements.json`, `{InstallDir}/*/x.ini`, `%USERPROFILE%/Documents/*.ini`. From `LibraryError::RuleTooWide`. Source: `lapis-engine/src/achievement_rules.rs`, `lapis-engine/src/refresh_wide.rs`.
