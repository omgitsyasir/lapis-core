//! What the include, store and account members of a rule do to capture and restore.

use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, TimeZone, Utc};
use lapis_domain::{CanonicalId, GameEntity, Os, Runtime, SavePathRule, StoreIdentity};
use lapis_store::Store;
use uuid::Uuid;

use crate::{
    HostEnv, Resolution, ResolveContext, SaveSession, SkipReason, StoreUsers, capture,
    resolve_rules,
};

struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
    game: Uuid,
}

fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

fn identity(platform: &str, user: &str, account: Option<&str>) -> StoreIdentity {
    StoreIdentity {
        platform: platform.to_owned(),
        user_id: user.to_owned(),
        account_id: account.map(str::to_owned),
        display_name: None,
    }
}

fn users(user: &str) -> StoreUsers {
    StoreUsers {
        default_store: "steam".to_owned(),
        identities: vec![identity("steam", user, Some("42"))],
    }
}

fn include(path: &str, patterns: &[&str], recursive: bool) -> SavePathRule {
    SavePathRule {
        include: patterns.iter().map(|p| (*p).to_owned()).collect(),
        recursive,
        ..SavePathRule::file(path, vec![])
    }
}

fn plain(path: &str) -> SavePathRule {
    SavePathRule::file(path, vec![])
}

impl Fixture {
    fn new() -> Self {
        let store = Store::open_in_memory().unwrap();
        let game = store
            .upsert_game(&GameEntity::new(CanonicalId::steam(70), "Game".to_owned()))
            .unwrap();
        Self {
            dir: tempfile::tempdir().unwrap(),
            store,
            game,
        }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn put(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, relative: &str) -> Option<String> {
        fs::read_to_string(self.path(relative)).ok()
    }

    /// The game is installed in `game/`, on Windows.
    fn context(&self, users: StoreUsers) -> ResolveContext {
        ResolveContext {
            env: HostEnv::new(Os::Windows, self.path("home")),
            runtime: Runtime::Native,
            install_dir: self.path("game"),
            prefix: None,
            users,
        }
    }

    fn resolve(&self, users: StoreUsers, rules: &[SavePathRule]) -> Resolution {
        resolve_rules(&self.context(users), rules).unwrap()
    }

    fn session(&self, users: StoreUsers, rules: &[SavePathRule]) -> SaveSession<'_> {
        let locations = self.resolve(users, rules).locations;
        let store_dir = self.path("snapshots");
        SaveSession::new(&self.store, &store_dir, self.game, "pc", locations)
    }

    /// The relative paths a capture of `rules` holds.
    fn captured(&self, rules: &[SavePathRule]) -> Vec<String> {
        let locations = self.resolve(StoreUsers::default(), rules).locations;
        let files = capture(&locations).unwrap().snapshot.files;
        files.into_iter().map(|f| f.relative).collect()
    }
}

fn reasons(resolution: &Resolution) -> Vec<SkipReason> {
    resolution.skipped.iter().map(|s| s.reason).collect()
}

#[test]
fn rules_sharing_a_path_capture_the_union_of_what_they_include() {
    let f = Fixture::new();
    for name in ["a.sav", "b.cfg", "c.dat", "d.ini", "e.log", "sub/f.sav"] {
        f.put(&format!("game/save/{name}"), name);
    }
    let path = "{InstallDir}/save";
    let mut rules: Vec<_> = ["*.sav", "*.cfg", "*.dat", "*.ini"]
        .iter()
        .map(|p| include(path, &[p], false))
        .collect();

    let found = f.resolve(StoreUsers::default(), &rules);
    assert_eq!((found.locations.len(), found.skipped.len()), (1, 0));
    assert_eq!(f.captured(&rules), ["a.sav", "b.cfg", "c.dat", "d.ini"]);

    rules[0].recursive = true;
    assert_eq!(
        f.captured(&rules),
        ["a.sav", "b.cfg", "c.dat", "d.ini", "sub/f.sav"]
    );

    rules.push(plain(path));
    assert_eq!(f.captured(&rules).len(), 6);
}

#[test]
fn a_location_that_is_a_file_is_matched_by_its_name() {
    let f = Fixture::new();
    f.put("game/slot.sav", "a");
    let path = "{InstallDir}/slot.sav";

    assert_eq!(f.captured(&[include(path, &["*.sav"], false)]), [""]);
    assert!(f.captured(&[include(path, &["*.cfg"], false)]).is_empty());
}

#[test]
fn a_bad_pattern_skips_the_whole_rule() {
    let f = Fixture::new();
    let long = "a".repeat(256);
    let many = vec!["*"; 65];
    for bad in [
        &["*.sav", ""][..],
        &["sub/*.sav"],
        &["sub\\*.sav"],
        &["{StoreUserId}.sav"],
        &[long.as_str()],
        &many,
    ] {
        let found = f.resolve(users("7"), &[include("{InstallDir}/save", bad, false)]);
        assert!(found.locations.is_empty(), "{bad:?}");
        assert_eq!(reasons(&found), [SkipReason::BadPattern], "{bad:?}");
    }
}

#[test]
fn a_restore_deletes_only_what_the_rule_selects() {
    let f = Fixture::new();
    f.put("game/save/slot.sav", "old");
    let rules = [include("{InstallDir}/save", &["*.sav"], false)];
    let saves = f.session(StoreUsers::default(), &rules);
    let old = saves.pre_launch(at(1)).unwrap().fingerprint.unwrap();
    f.put("game/save/slot.sav", "new");
    f.put("game/save/later.sav", "x");
    f.put("game/save/settings.ini", "keep");
    f.put("game/save/sub/deep.sav", "keep");

    saves.restore(&old, at(2)).unwrap();

    assert_eq!(f.read("game/save/slot.sav").as_deref(), Some("old"));
    assert_eq!(f.read("game/save/later.sav"), None);
    assert_eq!(f.read("game/save/settings.ini").as_deref(), Some("keep"));
    assert_eq!(f.read("game/save/sub/deep.sav").as_deref(), Some("keep"));
}

#[test]
fn a_location_the_snapshot_has_nothing_for_is_not_emptied() {
    let f = Fixture::new();
    f.put("game/save/slot", "old");
    let before = f.session(StoreUsers::default(), &[plain("{InstallDir}/save")]);
    let old = before.pre_launch(at(1)).unwrap().fingerprint.unwrap();

    let progress = "home/AppData/LocalLow/g/progress";
    f.put(progress, "keep");
    let rules = [plain("{InstallDir}/save"), plain("%LOCALLOW%/g")];
    let after = f.session(StoreUsers::default(), &rules);
    after.restore(&old, at(2)).unwrap();

    assert_eq!(f.read(progress).as_deref(), Some("keep"));
}

/// The manifest, blob and id as 0.1.0-beta.1 wrote them.
#[test]
fn a_beta_1_snapshot_restores_under_include_rules() {
    let f = Fixture::new();
    let blob = lapis_fs::hash_bytes(b"from beta.1").to_string();
    let rule = "{InstallDir}/save";
    let stream = format!("lapis-saves-v1\nfile\t11\t{blob}\t{rule}\tslot.sav\n");
    let hex = lapis_fs::hash_bytes(stream.as_bytes()).to_string();
    let manifest = format!(
        r#"{{"files":[{{"rule":"{rule}","relative":"slot.sav","size":11,"blake3":"{blob}"}}]}}"#
    );
    let dir = format!("snapshots/{}", f.game);
    f.put(&format!("{dir}/blobs/{blob}"), "from beta.1");
    f.put(&format!("{dir}/snapshots/{hex}.json"), &manifest);
    f.put("game/save/slot.sav", "since");
    f.put("game/save/other.bin", "keep");
    let blobs = lapis_fs::BlobStore::in_data_dir(f.dir.path());
    crate::migrate_snapshot_blobs(&f.path("snapshots"), &blobs).unwrap();

    let rules = [
        include(rule, &["*.sav"], false),
        include(rule, &["*.bak"], true),
    ];
    let saves = f.session(StoreUsers::default(), &rules);
    let id = format!("saves:blake3:{hex}");
    saves.restore(&id, at(1)).unwrap();

    assert_eq!(f.read("game/save/slot.sav").as_deref(), Some("from beta.1"));
    assert_eq!(f.read("game/save/other.bin").as_deref(), Some("keep"));
}

#[test]
fn an_interrupted_restore_is_finished_in_the_account_it_started_in() {
    let f = Fixture::new();
    let rules = [plain("{InstallDir}/{StoreUserId}")];
    f.put("game/7/slot", "seven");
    let first = f.session(users("7"), &rules);
    let id = first.pre_launch(at(1)).unwrap().fingerprint.unwrap();
    f.put("game/7/slot", "half written");
    f.put("game/8/slot", "eight");
    let marker = serde_json::json!({
        "saveId": id,
        "parent": null,
        "folders": { "{InstallDir}/{StoreUserId}": f.path("game/7") },
    });
    let marker_path = format!("snapshots/{}/restore.json", f.game);
    f.put(&marker_path, &marker.to_string());

    f.session(users("8"), &rules).pre_launch(at(2)).unwrap();

    assert_eq!(f.read("game/7/slot").as_deref(), Some("seven"));
    assert_eq!(f.read("game/8/slot").as_deref(), Some("eight"));
}

/// A snapshot of `slot.sav` and `config.ini`, taken before the rule was narrowed to `*.sav`,
/// and the player's own `config.ini` since.
fn narrowed(f: &Fixture) -> (SaveSession<'_>, String) {
    f.put("game/save/slot.sav", "slot");
    f.put("game/save/config.ini", "old config");
    let wide = f.session(StoreUsers::default(), &[plain("{InstallDir}/save")]);
    let old = wide.pre_launch(at(1)).unwrap().fingerprint.unwrap();
    let rules = [include("{InstallDir}/save", &["*.sav"], false)];
    let narrow = f.session(StoreUsers::default(), &rules);
    narrow.pre_launch(at(2)).unwrap();
    f.put("game/save/config.ini", "mine");
    (narrow, old)
}

fn config(f: &Fixture) -> Option<String> {
    f.read("game/save/config.ini")
}

#[test]
fn a_restore_keeps_an_unselected_file_it_overwrites() {
    let f = Fixture::new();
    let (saves, old) = narrowed(&f);

    let report = saves.restore(&old, at(3)).unwrap();
    assert!(!report.diverged);
    assert_eq!(config(&f).as_deref(), Some("old config"));

    // What is already there is not kept again.
    let again = saves.restore(&old, at(4)).unwrap().preserved.unwrap();
    assert_eq!(saves.snapshots.load(&again).unwrap().files.len(), 1);

    saves.restore(&report.preserved.unwrap(), at(5)).unwrap();
    assert_eq!(config(&f).as_deref(), Some("mine"));
}

#[test]
fn an_unselected_file_is_kept_when_the_rules_select_nothing() {
    let f = Fixture::new();
    let (_, old) = narrowed(&f);
    let rules = [include("{InstallDir}/save", &["*.none"], false)];
    let saves = f.session(StoreUsers::default(), &rules);

    let kept = saves.restore(&old, at(3)).unwrap().preserved.unwrap();
    saves.restore(&kept, at(4)).unwrap();

    assert_eq!(config(&f).as_deref(), Some("mine"));
}

#[test]
fn finishing_a_restore_keeps_an_unselected_file_it_overwrites() {
    let f = Fixture::new();
    let (saves, old) = narrowed(&f);
    let marker = format!("snapshots/{}/restore.json", f.game);
    f.put(&marker, &format!(r#"{{"saveId":"{old}","parent":null}}"#));

    let copy = saves.pre_launch(at(3)).unwrap().conflict_copy.unwrap();
    assert_eq!(config(&f).as_deref(), Some("old config"));
    saves.restore(&copy, at(4)).unwrap();

    assert_eq!(config(&f).as_deref(), Some("mine"));
}

#[test]
fn shared_folders_are_told_apart_from_a_games_own() {
    let f = Fixture::new();
    f.put("home/Documents/note", "x");
    f.put("prefix/drive_c/windows/system32/a", "x");
    let env = HostEnv::new(Os::Windows, f.path("home"))
        .with_var("WINDIR", f.path("win").to_string_lossy())
        .with_var("TEMP", f.path("tmp").to_string_lossy())
        .with_var("USERPROFILE", f.path("profile").to_string_lossy())
        .with_var("DESKTOP", f.path("moved/desk").to_string_lossy())
        .with_var("DOWNLOADS", f.path("moved/down").to_string_lossy())
        .with_var("XDG_DESKTOP_DIR", f.path("xdg/desk").to_string_lossy())
        .with_var("XDG_DOWNLOAD_DIR", f.path("xdg/down").to_string_lossy());
    let target = lapis_domain::PrefixTarget::new(f.path("prefix"), "me");
    let shared = |prefix, path: &str| crate::is_shared_folder(&env, prefix, &f.path(path)).unwrap();

    for path in [
        "home",
        "home/Documents",
        "home/.cache",
        "home/Desktop",
        "home/Downloads",
        "profile/Desktop",
        "profile/Downloads",
        "moved/desk",
        "moved/down",
        "moved",
        "xdg/desk",
        "xdg/down",
        "tmp",
        "win",
        "win/system32",
    ] {
        assert!(shared(None, path), "{path}");
    }
    for path in [
        "home/Documents/Game",
        "home/.cache/game",
        "home/Desktop/game",
        "home/Downloads/game",
        "tmp/game",
        "games/a",
    ] {
        assert!(!shared(None, path), "{path}");
    }
    for path in [
        "prefix",
        "prefix/drive_c",
        "prefix/drive_c/users/me/Documents",
        "prefix/drive_c/windows/system32",
        "prefix/drive_c/users/me/Desktop",
        "prefix/drive_c/users/me/Downloads",
    ] {
        assert!(shared(Some(&target), path), "{path}");
    }
    assert!(!shared(
        Some(&target),
        "prefix/drive_c/users/me/Documents/Game"
    ));
    let root = f.dir.path().ancestors().last().unwrap();
    assert!(crate::is_shared_folder(&env, None, root).unwrap());
}
