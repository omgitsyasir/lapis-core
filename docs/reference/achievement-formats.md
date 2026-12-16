# Achievement file formats

What `GameEntity.achievementSources` rules name: a source pattern and the layout (`format`) of the
files it matches. Hosts list the formats with `achievement_formats()`, set rules with
`set_achievement_sources` and try one with `test_achievement_source`
([progress.md](engine/progress.md#achievements)). Since 0.1.0-beta.8. Parsers live in
`crates/lapis-saves/src/achievements/`; this file is not checked by `just docs-check`.

The ids are names of file layouts only. Every parser returns one entry per achievement the file
names (locked ones included); an entry is merged as an unlock only when the file says it is
unlocked. A time that is missing, 0, negative or unparsable falls back to the file's modification
time; a time in the future is taken as now.

## Patterns

- `path` uses the save-path variables: `{InstallDir}`, `%APPDATA%`, `%LOCALAPPDATA%`,
  `%USERPROFILE%`, `%DOCUMENTS%`, `%PUBLIC%`, `%PROGRAMDATA%`, `~`, `$XDG_DATA_HOME`, ... A Windows
  game under Wine or Proton resolves them inside its prefix, as its save rules do.
- The first segment is the anchor: `{InstallDir}`, a `%VAR%`, `~`, `$VAR` / `${VAR}`, a drive
  (`C:`) or a root (`/`). It may not hold a wildcard. `{Store…}` variables are refused.
- `*` (any run of characters) and `?` (one character) match within one segment, one folder level
  each; the last segment matches regular files only. `**`, `.` and `..` segments, empty segments
  and a trailing separator are refused (`rules.invalidPattern`). Names compare without case where
  the game's OS does (Windows, Wine, Proton).
- Patterns that take in a shared folder are refused (`rules.tooWide`): the folder before the first
  wildcard may not be an anchor alone, `AppData`, `Documents`, `Documents/My Games`, `Saved Games`,
  `.config`, `.local/share` and the like.
- Symlinked folders and files are not followed.

## Limits

| Limit | Value | Past it |
| :--- | :--- | :--- |
| Rules per game | 32 | `rules.invalidPattern` |
| Pattern length | 1024 characters | `rules.invalidPattern` |
| Files one pattern matches | 64 (sorted, the first kept) | the rest are ignored |
| Folder entries read per match | 4096 | what was found so far is used |
| File size | 8 MiB | the file is unreadable (`achievements.sourceUnreadable`) |
| Entries per file | 10000 | the file is unreadable |
| Api name | 1 to 256 bytes | the entry is skipped |

## Ingest

Only runs this engine started are watched while they play. From `gameStarted` the engine polls every
`EngineConfig.achievement_poll` (default 2 s, kept within 10 ms to 2 s): it re-reads the game's
rules, matches the files and parses each whose modification time or size changed. When the game
exits (`gameExited`) every matched file is read once more. A run this engine did not start (such
as one an earlier engine left running) is not polled; its files are read once, resolved natively,
when its `gameExited` is seen. Unlocks go through the same merge as
`unlock_achievement` (earliest time wins), so `achievementUnlocked` (with `source: "file:<format>"`)
and the IPC `achievementUnlocked` notification to the run's connections are sent only for a first
unlock. A file that exists but can't be read or parsed is logged once per run as
`achievements.sourceUnreadable`.

## gse

- **Display name:** Goldberg / GSE. **Confidence:** high.
- **File:** `achievements.json`, UTF-8 JSON (BOM allowed). Either an object keyed by api name,
  `{"<api>": {"earned": true, "earned_time": 1700000000}}`, or an array of objects with `name` and
  optional `earned` / `earned_time` (the definition file shape; unlocked only where `earned` is
  true).
- **Keys read:** `earned` (bool; absent or null is locked), `earned_time` (unix seconds).
- **Default paths:** `%APPDATA%/GSE Saves/*/achievements.json`,
  `%APPDATA%/Goldberg SteamEmu Saves/*/achievements.json`,
  `{InstallDir}/steam_settings/saves/*/achievements.json`.
- Anything else (not an object or array, an entry that is not an object, `earned` not a bool) is
  unreadable.

## INI layouts

The INI reader is shared: UTF-8 (BOM optional) or UTF-16 LE with BOM; `[section]` headers,
`key=value` lines, `;` and `#` comments, blank lines. Keys compare without case and values are
trimmed. Any other non-empty line makes the file unreadable (with its line number). Each section
not skipped is one achievement named by the section; it is unlocked when an achieved key is `1` or
`true` (any case), with the time from the first time key that is a unix-seconds integer.

### codex

- **Display name:** CODEX. **Confidence:** high.
- **File:** `achievements.ini`. **Achieved:** `Achieved`. **Time:** `UnlockTime`.
  **Skipped section:** `SteamAchievements`.
- **Default paths:** `%PUBLIC%/Documents/Steam/CODEX/*/achievements.ini`,
  `%APPDATA%/Steam/CODEX/*/achievements.ini`.

### rune

- **Display name:** RUNE. **Confidence:** medium (same family as CODEX).
- **File:** `achievements.ini`, the CODEX keys and skipped section.
- **Default paths:** `%PUBLIC%/Documents/Steam/RUNE/*/achievements.ini`.

### onlineFix

- **Display name:** OnlineFix. **Confidence:** medium.
- **File:** `Stats/Achievements.ini`. **Achieved:** `achieved`. **Time:** `timestamp`.
- **Default paths:** `%PUBLIC%/Documents/OnlineFix/*/Stats/Achievements.ini`.

### ali213

- **Display name:** ALI213 (ini). **Confidence:** low.
- **File:** `Achievements.ini` only; the binary `Achievements.Bin` is **not** parsed.
  **Achieved:** `HaveAchieved` or `Achieved`. **Time:** `HaveAchievedTime` or `UnlockTime`.
- **Default paths:** `{InstallDir}/Profile/*/Stats/Achievements.ini`.

## smartSteamEmu: not supported yet

Its `stats.bin` is a binary file of CRC32-keyed entries whose layout is not documented well enough
to parse reliably. `smartSteamEmu` is not in `achievement_formats()` and a rule naming it is refused
with `achievements.unknownFormat`.
