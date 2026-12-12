use std::fs::{self, File};
use std::time::SystemTime;

use chrono::TimeZone;
use lapis_domain::{CanonicalId, GameEntity, Os, PrefixTarget, Runtime, SavePathRule};

use super::*;
use crate::{HostEnv, ResolveContext, resolve_rules};

struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
    game: Uuid,
}

fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

fn fixture() -> Fixture {
    let store = Store::open_in_memory().unwrap();
    let game = store
        .upsert_game(&GameEntity::new(CanonicalId::steam(70), "Game".to_owned()))
        .unwrap();
    Fixture {
        dir: tempfile::tempdir().unwrap(),
        store,
        game,
    }
}

impl Fixture {
    fn put(&self, relative: &str, text: &str) {
        let path = self.dir.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.dir.path().join(relative)).unwrap()
    }

    /// The game is installed in `game/`.
    fn session(&self, rules: &[&str]) -> SaveSession<'_> {
        let ctx = ResolveContext {
            env: HostEnv::new(Os::Windows, self.dir.path().join("home")),
            runtime: Runtime::Native,
            install_dir: self.dir.path().join("game"),
            prefix: None,
            users: Default::default(),
        };
        let rules: Vec<_> = rules
            .iter()
            .map(|p| SavePathRule::file(*p, vec![]))
            .collect();
        let locations = resolve_rules(&ctx, &rules).unwrap().locations;
        let store_dir = self.dir.path().join("snapshots");
        SaveSession::new(&self.store, &store_dir, self.game, "pc", locations)
    }

    fn history(&self) -> Vec<SaveLineageEntry> {
        let mut history = self.store.save_history(self.game, 20).unwrap();
        history.reverse();
        history
    }
}

#[test]
fn records_only_what_changed() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    assert_eq!(
        saves.pre_launch(at(0)).unwrap().change,
        LaunchChange::NoSaves
    );

    f.put("game/save/slot", "a");
    let first = saves.pre_launch(at(1)).unwrap();
    assert_eq!(first.change, LaunchChange::FirstSeen);
    let a = first.fingerprint.unwrap();

    File::options()
        .write(true)
        .open(f.dir.path().join("game/save/slot"))
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH)
        .unwrap();
    let again = saves.pre_launch(at(2)).unwrap();
    assert_eq!(again.change, LaunchChange::Unchanged);
    assert_eq!(again.fingerprint.as_deref(), Some(a.as_str()));
    assert_eq!(saves.post_exit(Some(&a), at(3)).unwrap(), None);
    assert_eq!(f.history().len(), 1);

    f.put("game/save/slot", "b");
    assert_eq!(
        saves.pre_launch(at(4)).unwrap().change,
        LaunchChange::ChangedOutside
    );
    let b = f.history()[1].save_id.clone();
    f.put("game/save/slot", "a");
    assert_eq!(saves.post_exit(Some(&b), at(5)).unwrap(), Some(a.clone()));

    let parents: Vec<_> = f.history().into_iter().map(|e| e.parent_save_id).collect();
    assert_eq!(parents, [None, Some(a), Some(b)]);
}

#[test]
fn another_device_does_not_change_the_parent() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    f.put("game/save/slot", "a");
    let a = saves.pre_launch(at(1)).unwrap().fingerprint.unwrap();
    f.store
        .append_save(&SaveLineageEntry {
            save_id: "saves:other".into(),
            device_id: Some("deck".into()),
            recorded_at: at(2),
            ..f.history()[0].clone()
        })
        .unwrap();

    assert_eq!(
        saves.pre_launch(at(3)).unwrap().change,
        LaunchChange::Unchanged
    );
    f.put("game/save/slot", "b");
    saves.pre_launch(at(4)).unwrap();
    assert_eq!(f.history()[2].parent_save_id, Some(a));
}

#[test]
fn restore_keeps_what_it_replaces() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save", "{InstallDir}"]);
    f.put("game/save/slot", "old");
    let old = saves.pre_launch(at(1)).unwrap().fingerprint.unwrap();

    f.put("game/save/slot", "new");
    f.put("game/save/later", "x");
    f.put("game/downloaded.bin", "keep me");
    let report = saves.restore(&old, at(2)).unwrap();

    assert!(report.diverged);
    assert_eq!(f.read("game/save/slot"), "old");
    // Deleted from the save folder, but the install itself is shared.
    assert!(!f.dir.path().join("game/save/later").exists());
    assert_eq!(f.read("game/downloaded.bin"), "keep me");

    let preserved = report.preserved.unwrap();
    let history = f.history();
    assert_eq!(history[1].save_id, preserved);
    assert_eq!(history[2].save_id, old);
    assert_eq!(history[2].parent_save_id, Some(preserved.clone()));

    saves.restore(&preserved, at(3)).unwrap();
    assert_eq!(f.read("game/save/later"), "x");
}

#[test]
fn restoring_does_not_change_the_fingerprint() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    f.put("game/save/deep/slot", "a");
    let a = saves.pre_launch(at(1)).unwrap().fingerprint.unwrap();
    fs::remove_dir_all(f.dir.path().join("game/save")).unwrap();

    saves.restore(&a, at(2)).unwrap();
    let after = saves.pre_launch(at(3)).unwrap();
    assert_eq!(after.fingerprint, Some(a));
    assert_eq!(after.change, LaunchChange::Unchanged);
}

#[test]
fn an_interrupted_restore_is_finished_before_launch() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    f.put("game/save/slot", "a");
    let a = saves.pre_launch(at(1)).unwrap().fingerprint.unwrap();
    f.put("game/save/slot", "half written");
    let marker = format!("snapshots/{}/restore.json", f.game);
    f.put(&marker, &format!(r#"{{"saveId":"{a}","parent":null}}"#));

    let launch = saves.pre_launch(at(2)).unwrap();
    assert_eq!(f.read("game/save/slot"), "a");
    assert_eq!(launch.fingerprint, Some(a));
    assert!(!f.dir.path().join(marker).exists());
}

#[test]
fn a_damaged_blob_stops_the_restore_before_any_write() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    f.put("game/save/slot", "a");
    let a = saves.pre_launch(at(1)).unwrap().fingerprint.unwrap();
    let blob = lapis_fs::hash_bytes(b"a");
    f.put(&format!("snapshots/{}/blobs/{blob}", f.game), "rot");
    f.put("game/save/slot", "b");

    assert!(saves.restore(&a, at(2)).is_err());
    assert_eq!(f.read("game/save/slot"), "b");
}

#[test]
fn the_same_saves_match_inside_a_proton_prefix() {
    let f = fixture();
    let windows = f.session(&["%APPDATA%/g"]);
    f.put("home/AppData/Roaming/g/slot", "a");
    let native = windows.pre_launch(at(1)).unwrap().fingerprint;

    f.put(
        "compat/pfx/drive_c/users/steamuser/AppData/Roaming/g/slot",
        "a",
    );
    let ctx = ResolveContext {
        env: HostEnv::new(Os::Linux, "/home/me"),
        runtime: Runtime::Proton,
        install_dir: f.dir.path().join("game"),
        prefix: Some(PrefixTarget::proton(f.dir.path().join("compat"))),
        users: Default::default(),
    };
    let rules = [SavePathRule::file("%appdata%\\g\\", vec![Os::Windows])];
    let locations = resolve_rules(&ctx, &rules).unwrap().locations;
    let proton = capture(&locations).unwrap().snapshot.fingerprint();

    assert_eq!(Some(proton), native);
}

#[test]
fn finishing_a_failed_restore_keeps_what_it_overwrites() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    f.put("game/save/slot", "old");
    f.put("game/save/sub/other", "old");
    let old = saves.pre_launch(at(1)).unwrap().fingerprint.unwrap();

    // A file where a folder belongs stops the restore part way.
    f.put("game/save/slot", "new");
    fs::remove_dir_all(f.dir.path().join("game/save/sub")).unwrap();
    f.put("game/save/sub", "in the way");
    assert!(saves.restore(&old, at(2)).is_err());

    fs::remove_file(f.dir.path().join("game/save/sub")).unwrap();
    f.put("game/save/slot", "newer progress");
    saves.pre_launch(at(3)).unwrap();
    assert_eq!(f.read("game/save/slot"), "old");

    let history = f.history();
    let [.., kept, restored] = history.as_slice() else {
        panic!("{history:?}");
    };
    assert_eq!(kept.note.as_deref(), Some("conflict copy"));
    assert_eq!(restored.save_id, old);
    assert_eq!(restored.parent_save_id.as_ref(), Some(&kept.save_id));
    let files = saves.snapshots.load(&kept.save_id).unwrap().files;
    assert_eq!(files[0].blake3, lapis_fs::hash_bytes(b"newer progress"));
    saves.restore(&kept.save_id, at(4)).unwrap();
    assert_eq!(f.read("game/save/slot"), "newer progress");
}

#[test]
fn pre_launch_reports_the_conflict_copy_of_an_interrupted_restore() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    f.put("game/save/slot", "a");
    let first = saves.pre_launch(at(1)).unwrap();
    assert_eq!(first.conflict_copy, None);
    let a = first.fingerprint.unwrap();

    f.put("game/save/slot", "played since");
    let marker = format!("snapshots/{}/restore.json", f.game);
    f.put(&marker, &format!(r#"{{"saveId":"{a}","parent":null}}"#));

    let kept = saves.pre_launch(at(2)).unwrap().conflict_copy.unwrap();
    assert_ne!(kept, a);
    assert!(f.history().iter().any(|e| e.save_id == kept));
    assert_eq!(saves.pre_launch(at(3)).unwrap().conflict_copy, None);
}

#[test]
fn history_records_sizes_and_conflict_copies() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    f.put("game/save/slot", "old");
    let old = saves.pre_launch(at(1)).unwrap().fingerprint.unwrap();
    f.put("game/save/slot", "newer");
    saves.restore(&old, at(2)).unwrap();

    let history = f.history();
    let seen: Vec<_> = history.iter().map(|e| (e.size_bytes, e.conflict)).collect();
    assert_eq!(seen, [(Some(3), false), (Some(5), true), (Some(3), false)]);
}

#[path = "lifecycle_narrowed_tests.rs"]
mod narrowed;

#[test]
fn a_flush_records_mid_run_and_only_what_changed() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save"]);
    assert_eq!(saves.flush(at(0)).unwrap(), None);

    f.put("game/save/slot", "a");
    let a = saves.flush(at(1)).unwrap().unwrap();
    assert_eq!(saves.flush(at(2)).unwrap(), None);
    f.put("game/save/slot", "b");
    let b = saves.flush(at(3)).unwrap().unwrap();

    let history = f.history();
    assert_eq!(history.len(), 2);
    assert_eq!(history[1].save_id, b);
    assert_eq!(history[1].parent_save_id.as_deref(), Some(a.as_str()));
    assert_eq!(history[1].note.as_deref(), Some("mid-run"));
}

#[test]
fn selects_says_which_paths_are_saves() {
    let f = fixture();
    let saves = f.session(&["{InstallDir}/save", "{InstallDir}/one.ini"]);
    let game = f.dir.path().join("game");

    for yes in ["save/slot", "SAVE/deep/er", "one.ini", "One.INI"] {
        assert!(saves.selects(&game.join(yes)), "{yes}");
    }
    for no in [
        "saved",
        "other",
        "save/.lapis-vanilla/x",
        "save/a.lapis-tmp",
    ] {
        assert!(!saves.selects(&game.join(no)), "{no}");
    }
    assert!(!saves.selects(f.dir.path()));
}
