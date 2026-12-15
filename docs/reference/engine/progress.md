# Engine methods: Versions, achievements, playtime and stats

Installed builds, achievements, play history and the stats games report. Entry format: [README](../README.md#doc-standard).

## Versions

Guide: [engine-api.md](../../engine-api.md#versions). Source: `crates/lapis-engine/src/version.rs`.

### set_installed_version

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `version: Option<InstalledVersionInput>`
- **Result:** `Result<GameEntity>`
- **Errors:** `version.invalid`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Records which build is installed, as the player says. Every field is checked first and nothing changes if one is refused (`version.invalid`); `None` clears it. The legacy `set_version` stays as the unchecked call.

### check_latest_version

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<VersionCheck>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Asks the metadata provider of the game's namespace for the latest build id and caches the answer on the game (`versionCheck`, `availableVersion`). One process per call. A failed check leaves the cached one as it was.

## Achievements

Guide: [engine-api.md](../../engine-api.md#achievements). Source: `crates/lapis-engine/src/achievements.rs`.

### set_achievements

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `achievements: Vec<AchievementInput>`
- **Result:** `Result<Vec<Achievement>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the game's achievement definitions, copying the given icon files into the media folder and removing those no longer named. Unlocks are never touched.

### achievements

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`
- **Result:** `Result<Vec<Achievement>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The defined achievements in their order, with the progress of all devices.

### unlock_achievement

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`, `report: AchievementReport`
- **Result:** `Result<UnlockResult>`
- **Errors:** TODO
- **Events:** `achievementUnlocked`
- **Example:** TODO
- **Notes:** Records an unlock or progress on this device. `EngineEvent::AchievementUnlocked` is sent only the first time the achievement is unlocked anywhere.

## Playtime

Guide: [engine-api.md](../../engine-api.md#play-history). Source: `crates/lapis-engine/src/playtime.rs`.

### play_sessions

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `from: DateTime<Utc>`, `to: DateTime<Utc>`, `game: Option<Uuid>`
- **Result:** `Result<Vec<PlayInterval>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The stretches in which a game, or any, ran that overlap `[from, to)`, whole and in the order they started. Time suspended is in none of them.

### playtime_days

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `from: DateTime<Utc>`, `to: DateTime<Utc>`, `utc_offset_minutes: i32`
- **Result:** `Result<Vec<PlaytimeDay>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Time played within `[from, to)` per day and game, days turning at midnight `utc_offset_minutes` from UTC. No time zone is stored: pass the one to show.

## Stats

Guide: [engine-api.md](../../engine-api.md#stats). Source: `crates/lapis-engine/src/stats.rs`.

### game_stats

- **Since:** 0.1.0-beta.7
- **Params:** `id: Uuid`
- **Result:** `Result<Vec<GameStat>>`
- **Errors:** `game.notFound`
- **Events:** -
- **Example:** `[{"gameId": "6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11", "platform": "steam", "name": "kills", "value": 42, "updatedAt": "2026-01-02T03:04:05Z"}]`
- **Notes:** The latest value of each stat the game reported over IPC (`statsUpdated`), by platform, then name. A value is the JSON number the game sent: an integer stays an integer. Kept until the game's record is removed.
