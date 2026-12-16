use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::SnapshotCategory;

/// One state of a game's saves and the state it came from. Append-only: conflicts are kept
/// side by side, never resolved by deleting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveLineageEntry {
    pub game_id: Uuid,
    /// Who holds the state (`local`, `local-folder`, `lapis-server`).
    pub provider: String,
    /// The provider's id for the state.
    pub save_id: String,
    pub parent_save_id: Option<String>,
    pub device_id: Option<String>,
    /// When the save was taken.
    pub saved_at: DateTime<Utc>,
    /// When this entry was recorded.
    pub recorded_at: DateTime<Utc>,
    pub note: Option<String>,
    /// What the player calls it.
    #[serde(default)]
    pub label: Option<String>,
    /// The size of the saved files together; unknown on entries from before it was kept.
    #[serde(default)]
    pub size_bytes: Option<u64>,
    /// The state was set aside because a restore was about to replace it.
    #[serde(default)]
    pub conflict: bool,
    /// Why the state was pinned, like `preUpdate`.
    #[serde(default)]
    pub reason: Option<String>,
    /// The categories holding files in the snapshot, ordered save, config, emulator; empty
    /// when its manifest is not readable here (remote or older entries).
    #[serde(default)]
    pub categories: Vec<SnapshotCategory>,
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn round_trips_through_json() {
        let at = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let entry = SaveLineageEntry {
            game_id: Uuid::new_v4(),
            provider: "local".into(),
            save_id: "saves:b".into(),
            parent_save_id: Some("saves:a".into()),
            device_id: Some("pc".into()),
            saved_at: at,
            recorded_at: at,
            note: None,
            label: Some("Before the boss".into()),
            size_bytes: Some(3),
            conflict: true,
            reason: Some("preUpdate".into()),
            categories: vec![SnapshotCategory::Save, SnapshotCategory::Config],
        };
        let json = serde_json::to_string(&entry).unwrap();

        assert!(json.contains("\"parentSaveId\":\"saves:a\""));
        assert_eq!(
            serde_json::from_str::<SaveLineageEntry>(&json).unwrap(),
            entry
        );
        assert!(json.contains("\"categories\":[\"save\",\"config\"]"));
    }

    #[test]
    fn old_entries_read_without_categories() {
        let json = r#"{"gameId":"00000000-0000-0000-0000-000000000000","provider":"local",
            "saveId":"s","parentSaveId":null,"deviceId":null,"savedAt":"2026-01-01T00:00:00Z",
            "recordedAt":"2026-01-01T00:00:00Z","note":null}"#;
        let entry: SaveLineageEntry = serde_json::from_str(json).unwrap();

        assert!(entry.categories.is_empty());
    }
}
