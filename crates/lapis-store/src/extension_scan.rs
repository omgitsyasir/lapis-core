//! Extension folder scans and the load errors they found.

use lapis_domain::{ExtensionLoadError, InstalledExtension};
use rusqlite::{Row, params};

use crate::codec::{time_from_text, time_to_text};
use crate::extensions::upsert_extension;
use crate::{Result, Store};

impl Store {
    /// Records one scan of the extension folders, all or nothing: upserts `records` and
    /// replaces every earlier load error with `errors`.
    pub fn apply_extension_scan(
        &self,
        records: &[InstalledExtension],
        errors: &[ExtensionLoadError],
    ) -> Result<()> {
        self.write(|tx| {
            for record in records {
                upsert_extension(tx, record)?;
            }
            tx.execute("DELETE FROM extension_errors", [])?;
            for error in errors {
                tx.execute(
                    "INSERT INTO extension_errors (folder, extension_id, message, recorded_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        error.folder,
                        error.extension_id,
                        error.message,
                        time_to_text(error.recorded_at),
                    ],
                )?;
            }
            Ok(())
        })
    }

    /// By folder.
    pub fn extension_errors(&self) -> Result<Vec<ExtensionLoadError>> {
        self.read(|tx| {
            tx.prepare("SELECT * FROM extension_errors ORDER BY folder")?
                .query_and_then([], read_error)?
                .collect()
        })
    }
}

fn read_error(row: &Row<'_>) -> Result<ExtensionLoadError> {
    Ok(ExtensionLoadError {
        folder: row.get("folder")?,
        extension_id: row.get("extension_id")?,
        message: row.get("message")?,
        recorded_at: time_from_text(
            "extension_errors.recorded_at",
            &row.get::<_, String>("recorded_at")?,
        )?,
    })
}
