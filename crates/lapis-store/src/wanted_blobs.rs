//! The blobs this device should hold (`protocol/v1/lapis-sync.md` §4, "What is fetched"), as
//! far as the database knows them.

use std::collections::BTreeSet;

use lapis_domain::{GameState, OpKind, is_blob_hex};
use uuid::Uuid;

use crate::codec::{enum_from_text, uuid_from_text};
use crate::document_avatars::own_avatar_hashes_in;
use crate::media_rows::local_media_in;
use crate::merge_saves::graph_in;
use crate::save_graph::rows_in;
use crate::save_ops::latest_by_entity_in;
use crate::{Result, Store};

/// What to fetch. The files a manifest lists are not here: they are known once it is local.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WantedBlobs {
    /// The manifest of every device's current head, for games installed here.
    pub manifests: BTreeSet<String>,
    /// Config profile files of those games, and media of every record.
    pub blobs: BTreeSet<String>,
}

impl Store {
    pub fn wanted_blobs(&self) -> Result<WantedBlobs> {
        self.read(|tx| {
            let mut wanted = WantedBlobs::default();
            let rows: Vec<(String, String)> = tx
                .prepare("SELECT game_id, state FROM device_installs")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let mut installed: BTreeSet<Uuid> = BTreeSet::new();
            for (game, state) in rows {
                let state: GameState = enum_from_text("device_installs.state", &state)?;
                if !matches!(state, GameState::Catalog | GameState::Available) {
                    installed.insert(uuid_from_text("device_installs.game_id", &game)?);
                }
            }
            for game in &installed {
                let (heads, _) = graph_in(tx, *game)?;
                for node in rows_in(tx, *game)?
                    .into_iter()
                    .filter(|row| heads.values().any(|head| *head == row.node))
                {
                    wanted.manifests.insert(node.manifest);
                }
            }
            for profile in latest_by_entity_in(tx, OpKind::ConfigProfile)?
                .into_values()
                .flatten()
            {
                let game = profile["gameId"]
                    .as_str()
                    .and_then(|g| Uuid::parse_str(g).ok());
                if !game.is_some_and(|game| installed.contains(&game)) {
                    continue;
                }
                let files = profile["files"].as_array().into_iter().flatten();
                for blob in files.filter_map(|f| f["blob"].as_str()) {
                    if is_blob_hex(blob) {
                        wanted.blobs.insert(blob.to_owned());
                    }
                }
            }
            // The own avatars: friends' avatars arrive as chunks and are never fetched.
            wanted.blobs.extend(own_avatar_hashes_in(tx)?);
            for (_, path, _) in local_media_in(tx)? {
                let name = path.rsplit('/').next().unwrap_or_default();
                if let Some((blob, _)) = name.split_once('.')
                    && is_blob_hex(blob)
                {
                    wanted.blobs.insert(blob.to_owned());
                }
            }
            Ok(wanted)
        })
    }
}

#[cfg(test)]
#[path = "wanted_blobs_tests.rs"]
mod tests;
