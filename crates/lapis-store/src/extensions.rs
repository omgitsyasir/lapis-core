//! The `extensions` table: installed extensions, one version per id.

use lapis_domain::InstalledExtension;
use rusqlite::{Row, params};

use crate::codec::{enum_from_text, enum_to_text, time_from_text, time_to_text};
use crate::{Result, Store};

impl Store {
    /// Inserts or replaces the installed extension with this id.
    pub fn save_extension(&self, extension: &InstalledExtension) -> Result<()> {
        let kind = enum_to_text("extensions.kind", &extension.kind)?;

        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO extensions (id, version, kind, display_name, enabled,
                     is_executable, folder, source_key, publisher_key, installed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    extension.id,
                    extension.version,
                    kind,
                    extension.display_name,
                    extension.enabled,
                    extension.is_executable,
                    extension.folder,
                    extension.source_key,
                    extension.publisher_key,
                    time_to_text(extension.installed_at),
                ],
            )?;
            Ok(())
        })
    }

    /// By display name.
    pub fn extensions(&self) -> Result<Vec<InstalledExtension>> {
        self.read(|tx| {
            tx.prepare("SELECT * FROM extensions ORDER BY display_name COLLATE NOCASE, id")?
                .query_and_then([], read_extension)?
                .collect()
        })
    }

    pub fn remove_extension(&self, id: &str) -> Result<bool> {
        self.write(|tx| Ok(tx.execute("DELETE FROM extensions WHERE id = ?1", [id])? > 0))
    }
}

fn read_extension(row: &Row<'_>) -> Result<InstalledExtension> {
    Ok(InstalledExtension {
        id: row.get("id")?,
        version: row.get("version")?,
        kind: enum_from_text("extensions.kind", &row.get::<_, String>("kind")?)?,
        display_name: row.get("display_name")?,
        enabled: row.get("enabled")?,
        is_executable: row.get("is_executable")?,
        folder: row.get("folder")?,
        source_key: row.get("source_key")?,
        publisher_key: row.get("publisher_key")?,
        installed_at: time_from_text(
            "extensions.installed_at",
            &row.get::<_, String>("installed_at")?,
        )?,
    })
}

#[cfg(test)]
mod tests {
    use lapis_domain::ExtensionKind;

    use super::*;
    use crate::test_support::at;

    #[test]
    fn replaces_by_id_and_removes() {
        let store = Store::open_in_memory().unwrap();
        let mut extension = InstalledExtension {
            id: "lapis.presets".into(),
            version: "1.0.0".into(),
            kind: ExtensionKind::Preset,
            display_name: "Presets".into(),
            enabled: true,
            is_executable: false,
            folder: "extensions/presets".into(),
            source_key: "github".into(),
            publisher_key: None,
            installed_at: at(1),
        };
        store.save_extension(&extension).unwrap();

        extension.version = "1.1.0".into();
        extension.enabled = false;
        store.save_extension(&extension).unwrap();

        assert_eq!(store.extensions().unwrap(), [extension]);
        assert!(store.remove_extension("lapis.presets").unwrap());
        assert!(!store.remove_extension("lapis.presets").unwrap());
    }
}
