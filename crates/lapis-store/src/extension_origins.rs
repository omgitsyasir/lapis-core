//! The `extension_origins` table: which release an extension was installed from.

use lapis_domain::{InstalledExtension, ReleaseOrigin};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::extensions::upsert_extension;
use crate::{Result, Store};

impl Store {
    /// Ids are compared ignoring ASCII case.
    pub fn extension_origin(&self, id: &str) -> Result<Option<ReleaseOrigin>> {
        self.read(|tx| {
            let document: Option<String> = tx
                .query_row(
                    "SELECT document FROM extension_origins WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(document.map(|d| serde_json::from_str(&d)).transpose()?)
        })
    }

    /// Every origin with the id it belongs to.
    pub fn extension_origins(&self) -> Result<Vec<(String, ReleaseOrigin)>> {
        self.read(|tx| {
            tx.prepare("SELECT id, document FROM extension_origins ORDER BY id")?
                .query_and_then([], |row| {
                    let document: String = row.get(1)?;
                    Ok((row.get(0)?, serde_json::from_str(&document)?))
                })?
                .collect()
        })
    }

    /// Puts the record and the origin of `id` at what is given, `None` removing one, both or
    /// neither. A record under another spelling of the id goes too.
    pub fn set_installed(
        &self,
        id: &str,
        record: Option<&InstalledExtension>,
        origin: Option<&ReleaseOrigin>,
    ) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM extensions WHERE id = ?1 COLLATE NOCASE", [id])?;
            tx.execute("DELETE FROM extension_origins WHERE id = ?1", [id])?;
            if let Some(record) = record {
                upsert_extension(tx, record)?;
            }
            match origin {
                Some(origin) => insert_origin(tx, id, origin),
                None => Ok(()),
            }
        })
    }
}

fn insert_origin(tx: &Transaction<'_>, id: &str, origin: &ReleaseOrigin) -> Result<()> {
    tx.execute(
        "INSERT INTO extension_origins (id, document) VALUES (?1, ?2)",
        params![id, serde_json::to_string(origin)?],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use lapis_domain::{ApprovalState, ExtensionKind};

    use super::*;
    use crate::test_support::at;

    fn record(id: &str) -> InstalledExtension {
        InstalledExtension {
            id: id.into(),
            version: "1.0.0".into(),
            kind: ExtensionKind::Preset,
            display_name: id.into(),
            enabled: false,
            is_executable: false,
            folder: "f".into(),
            source_key: "github:o/r".into(),
            publisher_key: None,
            installed_at: at(1),
            provides: Vec::new(),
            permissions: Vec::new(),
            approval: ApprovalState::NotRequired,
            problem: None,
        }
    }

    fn origin(tag: &str) -> ReleaseOrigin {
        ReleaseOrigin {
            repo: "o/r".into(),
            tag_prefix: Some("a-".into()),
            asset_pattern: None,
            tag: tag.into(),
            version: "1.0.0".into(),
            published_at: at(2),
        }
    }

    #[test]
    fn a_record_and_its_origin_are_set_restored_and_removed_together() {
        let store = Store::open_in_memory().unwrap();
        store
            .set_installed("Ext", Some(&record("Ext")), Some(&origin("a-1")))
            .unwrap();
        assert_eq!(store.extension_origin("ext").unwrap(), Some(origin("a-1")));

        store
            .set_installed("ext", Some(&record("ext")), Some(&origin("a-2")))
            .unwrap();
        assert_eq!(store.extensions().unwrap(), [record("ext")]);
        assert_eq!(
            store.extension_origins().unwrap(),
            [("ext".to_owned(), origin("a-2"))]
        );

        assert!(store.remove_extension("ext").unwrap());
        assert_eq!(store.extension_origin("ext").unwrap(), None);

        store
            .set_installed("ext", Some(&record("ext")), Some(&origin("a-1")))
            .unwrap();
        store.set_installed("ext", None, None).unwrap();
        assert!(store.extensions().unwrap().is_empty());
        assert!(store.extension_origins().unwrap().is_empty());
    }
}
