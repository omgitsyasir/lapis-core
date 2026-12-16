use std::fs;

use chrono::{DateTime, TimeZone, Utc};
use lapis_domain::{CanonicalId, ConfigPathRule, GameEntity, Os, Runtime, SavePathRule};
use lapis_store::Store;

use super::*;
use crate::{HostEnv, SaveSession, Snapshot, SnapshotCategory, SnapshotStore, capture};

/// Computed by the code before snapshot categories existed.
const GOLDEN: &str =
    "saves:blake3:403060ba712f3e85235980cd8aa0293742612038f71b2e6b53dc45defeb2163b";

pub(crate) struct Fixture {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) store: Store,
    pub(crate) game: GameEntity,
}

pub(crate) fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

/// A save rule `{InstallDir}/save` and, when given, a config rule for `cfg/settings.ini`.
pub(crate) fn fixture(config_snapshot: Option<bool>) -> Fixture {
    let store = Store::open_in_memory().unwrap();
    let mut game = GameEntity::new(CanonicalId::steam(70), "Game");
    game.save_paths = vec![SavePathRule::file("{InstallDir}/save", vec![])];
    if let Some(snapshot) = config_snapshot {
        game.config_paths = vec![ConfigPathRule {
            path: "{InstallDir}/cfg/settings.ini".into(),
            snapshot,
        }];
    }
    game.id = store.upsert_game(&game).unwrap();
    Fixture {
        dir: tempfile::tempdir().unwrap(),
        store,
        game,
    }
}

impl Fixture {
    pub(crate) fn put(&self, relative: &str, text: &str) {
        let path = self.dir.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub(crate) fn read(&self, relative: &str) -> Option<String> {
        fs::read_to_string(self.dir.path().join(relative)).ok()
    }

    /// Installed in `game/`, emulator saves in `emu/`.
    pub(crate) fn locations(&self) -> Vec<SaveLocation> {
        let ctx = ResolveContext {
            env: HostEnv::new(Os::Windows, self.dir.path().join("home")),
            runtime: Runtime::Native,
            install_dir: self.dir.path().join("game"),
            prefix: None,
            users: Default::default(),
        };
        let emulator = self.dir.path().join("emu");
        resolve_snapshot_locations(&ctx, &self.game, &emulator)
            .unwrap()
            .locations
    }

    pub(crate) fn store_dir(&self) -> std::path::PathBuf {
        self.dir.path().join("snapshots")
    }

    pub(crate) fn session(&self) -> SaveSession<'_> {
        let store_dir = self.store_dir();
        SaveSession::new(
            &self.store,
            &store_dir,
            self.game.id,
            "pc",
            self.locations(),
        )
    }

    pub(crate) fn snapshot(&self, save_id: &str) -> Snapshot {
        SnapshotStore::new(&self.store_dir(), self.game.id)
            .load(save_id)
            .unwrap()
    }
}

fn save_only(f: &Fixture) -> String {
    let saves: Vec<_> = f
        .locations()
        .into_iter()
        .filter(|l| l.category.is_save())
        .collect();
    capture(&saves).unwrap().snapshot.fingerprint()
}

#[test]
fn config_is_captured_only_when_snapshot_is_set() {
    for snapshot in [true, false] {
        let f = fixture(Some(snapshot));
        f.put("game/save/slot", "s");
        f.put("game/cfg/settings.ini", "c");
        f.put("game/cfg/other.ini", "o");

        let id = f.session().pre_launch(at(0)).unwrap().fingerprint.unwrap();
        let files = f.snapshot(&id).files;

        let config: Vec<_> = files
            .iter()
            .filter(|f| f.category == SnapshotCategory::Config)
            .map(|f| f.relative.as_str())
            .collect();
        if snapshot {
            assert_eq!(config, ["settings.ini"]);
            assert_ne!(id, save_only(&f));
        } else {
            assert!(config.is_empty());
            assert_eq!(id, save_only(&f));
        }
    }
}

#[test]
fn a_restore_puts_config_back_and_keeps_what_it_replaced() {
    let f = fixture(Some(true));
    f.put("game/save/slot", "s");
    f.put("game/cfg/settings.ini", "before");
    let saves = f.session();
    let id = saves.pre_launch(at(0)).unwrap().fingerprint.unwrap();

    f.put("game/cfg/settings.ini", "after");
    let report = saves.restore(&id, at(1)).unwrap();

    assert_eq!(f.read("game/cfg/settings.ini").as_deref(), Some("before"));
    let kept = f.snapshot(&report.preserved.unwrap());
    let config = kept
        .files
        .iter()
        .find(|f| f.category == SnapshotCategory::Config)
        .unwrap();
    assert_eq!(config.blake3, lapis_fs::hash_bytes(b"after"));
}

#[test]
fn emulator_saves_are_captured_and_restored() {
    let f = fixture(None);
    f.put("emu/slot1", "x");
    let saves = f.session();
    let id = saves.pre_launch(at(0)).unwrap().fingerprint.unwrap();
    let files = f.snapshot(&id).files;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].category, SnapshotCategory::Emulator);
    assert_eq!(files[0].rule, EMULATOR_RULE);

    f.put("emu/slot1", "y");
    f.put("emu/sub/added", "z");
    saves.restore(&id, at(1)).unwrap();

    assert_eq!(f.read("emu/slot1").as_deref(), Some("x"));
    assert_eq!(f.read("emu/sub/added"), None);
}

#[test]
fn no_emulator_folder_adds_nothing() {
    let f = fixture(None);
    f.put("game/save/slot", "s");

    let id = f.session().pre_launch(at(0)).unwrap().fingerprint.unwrap();

    assert_eq!(id, save_only(&f));
    assert_eq!(f.snapshot(&id).files.len(), 1);
}

#[test]
fn an_old_manifest_keeps_its_fingerprint_and_restores() {
    let f = fixture(Some(true));
    let game_dir = f.store_dir().join(f.game.id.to_string());
    let a = lapis_fs::hash_bytes(b"slot one");
    let b = lapis_fs::hash_bytes(b"slot two!");
    for (hash, text) in [(&a, "slot one"), (&b, "slot two!")] {
        f.put(&format!("snapshots/{}/blobs/{hash}", f.game.id), text);
    }
    let manifest = format!(
        r#"{{"files":[
            {{"rule":"{{InstallDir}}/save","relative":"a.sav","size":8,"blake3":"{a}"}},
            {{"rule":"{{InstallDir}}/save","relative":"b/c.sav","size":9,"blake3":"{b}"}}]}}"#
    );
    let hex = GOLDEN.trim_start_matches("saves:blake3:");
    fs::create_dir_all(game_dir.join("snapshots")).unwrap();
    fs::write(
        game_dir.join("snapshots").join(format!("{hex}.json")),
        manifest,
    )
    .unwrap();

    let blobs = lapis_fs::BlobStore::in_data_dir(f.dir.path());
    let report = crate::migrate_snapshot_blobs(&f.store_dir(), &blobs).unwrap();
    assert_eq!(report.moved, 2);

    let old = f.snapshot(GOLDEN);
    assert_eq!(old.fingerprint(), GOLDEN);
    let json = serde_json::to_string(&old).unwrap();
    assert!(!json.contains("category"), "{json}");

    f.put("game/save/a.sav", "changed");
    f.put("game/cfg/settings.ini", "config");
    f.put("emu/slot", "emulator");
    f.session().restore(GOLDEN, at(0)).unwrap();

    assert_eq!(f.read("game/save/a.sav").as_deref(), Some("slot one"));
    assert_eq!(f.read("game/save/b/c.sav").as_deref(), Some("slot two!"));
    assert_eq!(f.read("game/cfg/settings.ini").as_deref(), Some("config"));
    assert_eq!(f.read("emu/slot").as_deref(), Some("emulator"));
}

#[test]
fn categories_serialize_in_camel_case_and_are_omitted_for_saves() {
    let file = |category| crate::SnapshotFile {
        rule: EMULATOR_RULE.into(),
        relative: "a".into(),
        size: 1,
        blake3: "0".repeat(64),
        category,
    };
    let emulator = serde_json::to_string(&file(SnapshotCategory::Emulator)).unwrap();
    assert!(
        emulator.ends_with(r#","category":"emulator"}"#),
        "{emulator}"
    );
    let save = serde_json::to_string(&file(SnapshotCategory::Save)).unwrap();
    assert!(!save.contains("category"));
    let config = serde_json::to_string(&SnapshotCategory::Config).unwrap();
    assert_eq!(config, r#""config""#);
}
