//! Schema version 15: IPC 1.1. Kept apart from `migrations.rs` only for size.

/// The `appId` a game told over IPC, on its play session, and the latest value of each stat a
/// game reports (`statsUpdated`). `value` is the JSON number's text, so integers stay integers.
pub(crate) const V15: &str = "
ALTER TABLE play_sessions ADD COLUMN app_id TEXT;

CREATE TABLE game_stats (
    game_id    TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    platform   TEXT NOT NULL,
    name       TEXT NOT NULL,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (game_id, platform, name)
);
";
