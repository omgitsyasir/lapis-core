//! The `extensions` table: installed extensions, one version per id.

use lapis_domain::InstalledExtension;
use rusqlite::{Row, Transaction, params};

use crate::codec::{enum_from_text, enum_to_text, time_from_text, time_to_text};
use crate::{Result, Store};

impl Store {
    /// Inserts or replaces the installed extension with this id.
    pub fn save_extension(&self, extension: &InstalledExtension) -> Result<()> {
        self.write(|tx| upsert_extension(tx, extension))
    }

    /// By display name.
    pub fn extensions(&self) -> Result<Vec<InstalledExtension>> {
        self.read(|tx| {
            tx.prepare("SELECT * FROM extensions ORDER BY display_name COLLATE NOCASE, id")?
                .query_and_then([], read_extension)?
                .collect()
        })
    }

    /// Also forgets the release it came from.
    pub fn remove_extension(&self, id: &str) -> Result<bool> {
        self.write(|tx| {
            tx.execute("DELETE FROM extension_origins WHERE id = ?1", [id])?;
            Ok(tx.execute("DELETE FROM extensions WHERE id = ?1", [id])? > 0)
        })
    }
}

pub(crate) fn upsert_extension(tx: &Transaction<'_>, extension: &InstalledExtension) -> Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO extensions (id, version, kind, display_name, enabled,
             is_executable, folder, source_key, publisher_key, installed_at, provides,
             permissions, approval, problem)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            extension.id,
            extension.version,
            enum_to_text("extensions.kind", &extension.kind)?,
            extension.display_name,
            extension.enabled,
            extension.is_executable,
            extension.folder,
            extension.source_key,
            extension.publisher_key,
            time_to_text(extension.installed_at),
            serde_json::to_string(&extension.provides)?,
            serde_json::to_string(&extension.permissions)?,
            enum_to_text("extensions.approval", &extension.approval)?,
            extension.problem,
        ],
    )?;
    Ok(())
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
        provides: serde_json::from_str(&row.get::<_, String>("provides")?)?,
        permissions: serde_json::from_str(&row.get::<_, String>("permissions")?)?,
        approval: enum_from_text("extensions.approval", &row.get::<_, String>("approval")?)?,
        problem: row.get("problem")?,
    })
}

#[cfg(test)]
#[path = "extensions_tests.rs"]
mod tests;
