//! Two devices that share one game, for the tests of node import and restore.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, TimeZone, Utc};
use lapis_domain::{CanonicalId, GameEntity, Os, Runtime, SavePathRule};
use lapis_store::Store;
use uuid::Uuid;

use crate::{HostEnv, ResolveContext, SaveSession, resolve_rules};

pub(crate) fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

/// One device: its store, its folder and the game's id.
pub(crate) struct Device {
    pub store: Store,
    pub root: PathBuf,
    pub game: Uuid,
    pub name: &'static str,
}

impl Device {
    pub fn new(root: &Path, name: &'static str, game: &GameEntity) -> Self {
        let store = Store::open_in_memory_as(Some(name)).unwrap();
        store.upsert_game(game).unwrap();
        Self {
            store,
            root: root.join(name),
            game: game.id,
            name,
        }
    }

    pub fn put(&self, text: &str) {
        let path = self.root.join("game/save/slot");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn read(&self) -> String {
        fs::read_to_string(self.root.join("game/save/slot")).unwrap()
    }

    pub fn session(&self) -> SaveSession<'_> {
        let ctx = ResolveContext {
            env: HostEnv::new(Os::Windows, self.root.join("home")),
            runtime: Runtime::Native,
            install_dir: self.root.join("game"),
            prefix: None,
            users: Default::default(),
        };
        let rules = [SavePathRule::file("{InstallDir}/save", vec![])];
        let locations = resolve_rules(&ctx, &rules).unwrap().locations;
        SaveSession::new(
            &self.store,
            &self.root.join("snapshots"),
            self.game,
            self.name,
            locations,
        )
    }

    pub fn blobs(&self) -> PathBuf {
        self.root.join("blobs")
    }

    /// Takes in the save history ops and the blobs of `from`.
    pub fn take_history(&self, from: &Device) {
        let ops: Vec<serde_json::Value> = from
            .store
            .ops_since(0, 2000)
            .unwrap()
            .into_iter()
            .filter(|l| ["saveNode", "saveHead", "saveLabel"].contains(&l.op.kind.as_str()))
            .map(|l| serde_json::to_value(l.op).unwrap())
            .collect();
        self.store.receive_batch(&ops).unwrap();
        self.take_blobs(from);
    }

    pub fn take_blobs(&self, from: &Device) {
        copy_all(&from.blobs(), &self.blobs());
    }
}

pub(crate) fn game() -> GameEntity {
    GameEntity::new(CanonicalId::steam(70), "Game".to_owned())
}

fn copy_all(from: &Path, to: &Path) {
    let Ok(entries) = fs::read_dir(from) else {
        return;
    };
    for entry in entries.flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            if entry.file_name() != ".incoming" {
                copy_all(&entry.path(), &target);
            }
        } else {
            fs::create_dir_all(to).unwrap();
            fs::copy(entry.path(), target).unwrap();
        }
    }
}
