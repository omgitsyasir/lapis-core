//! Load errors, approvals and trusted publishers.

use lapis_domain::{ExtensionApproval, ExtensionLoadError, InstalledExtension, TrustedPublisher};
use rusqlite::{OptionalExtension, Row, params};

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

    /// Adds the publisher, or renames it.
    pub fn trust_publisher(&self, publisher: &TrustedPublisher) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO trusted_publishers (key, name, added_at)
                 VALUES (?1, ?2, ?3)",
                params![
                    publisher.key,
                    publisher.name,
                    time_to_text(publisher.added_at)
                ],
            )?;
            Ok(())
        })
    }

    pub fn untrust_publisher(&self, key: &str) -> Result<bool> {
        self.write(|tx| Ok(tx.execute("DELETE FROM trusted_publishers WHERE key = ?1", [key])? > 0))
    }

    /// By name.
    pub fn trusted_publishers(&self) -> Result<Vec<TrustedPublisher>> {
        self.read(|tx| {
            tx.prepare("SELECT * FROM trusted_publishers ORDER BY name COLLATE NOCASE, key")?
                .query_and_then([], read_publisher)?
                .collect()
        })
    }

    /// Replaces any earlier approval of the same id and version.
    pub fn approve_extension(&self, approval: &ExtensionApproval) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO extension_approvals
                     (id, version, digest, publisher_key, approved_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    approval.id,
                    approval.version,
                    approval.digest,
                    approval.publisher_key,
                    time_to_text(approval.approved_at),
                ],
            )?;
            Ok(())
        })
    }

    pub fn revoke_extension_approval(&self, id: &str, version: &str) -> Result<bool> {
        self.write(|tx| {
            Ok(tx.execute(
                "DELETE FROM extension_approvals WHERE id = ?1 AND version = ?2",
                [id, version],
            )? > 0)
        })
    }

    pub fn extension_approval(&self, id: &str, version: &str) -> Result<Option<ExtensionApproval>> {
        self.read(|tx| {
            tx.query_row(
                "SELECT * FROM extension_approvals WHERE id = ?1 AND version = ?2",
                [id, version],
                |row| Ok(read_approval(row)),
            )
            .optional()?
            .transpose()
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

fn read_publisher(row: &Row<'_>) -> Result<TrustedPublisher> {
    Ok(TrustedPublisher {
        key: row.get("key")?,
        name: row.get("name")?,
        added_at: time_from_text(
            "trusted_publishers.added_at",
            &row.get::<_, String>("added_at")?,
        )?,
    })
}

fn read_approval(row: &Row<'_>) -> Result<ExtensionApproval> {
    Ok(ExtensionApproval {
        id: row.get("id")?,
        version: row.get("version")?,
        digest: row.get("digest")?,
        publisher_key: row.get("publisher_key")?,
        approved_at: time_from_text(
            "extension_approvals.approved_at",
            &row.get::<_, String>("approved_at")?,
        )?,
    })
}
