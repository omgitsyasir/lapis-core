//! Saves recorded under rules that have since come to select less.

use std::fs::File;
use std::time::SystemTime;

use super::*;
use crate::{FileFilter, Pattern};

/// The `.sav` files of `game/save` only, as a session.
fn narrowed(f: &Fixture) -> SaveSession<'_> {
    let mut saves = f.session(&["{InstallDir}/save"]);
    saves.locations[0].filter = FileFilter::Include(vec![Pattern {
        glob: "*.sav".to_owned(),
        recursive: false,
    }]);
    saves
}

#[test]
fn files_the_rules_stopped_selecting_are_not_an_outside_change() {
    let f = fixture();
    f.put("game/save/slot.sav", "old");
    f.put("game/save/cache.tmp", "junk");
    let whole = f.session(&["{InstallDir}/save"]);
    let old = whole.pre_launch(at(1)).unwrap().fingerprint.unwrap();

    let saves = narrowed(&f);
    f.put("game/save/slot.sav", "newer");
    saves.restore(&old, at(2)).unwrap();
    let launch = saves.pre_launch(at(3)).unwrap();
    assert_eq!(launch.change, LaunchChange::Unchanged);
    assert!(!saves.restore(&old, at(4)).unwrap().diverged);

    let before = saves.pre_launch(at(5)).unwrap().fingerprint.unwrap();
    assert_ne!(before, old);
    f.put("game/save/slot.sav", "played");
    let new = saves.post_exit(Some(&before), at(6)).unwrap().unwrap();
    let history = f.history();
    let last = history.last().unwrap();
    assert_eq!(last.save_id, new);
    assert_eq!(last.parent_save_id.as_deref(), Some(old.as_str()));

    f.put("game/save/slot.sav", "changed outside");
    assert_eq!(
        saves.pre_launch(at(7)).unwrap().change,
        LaunchChange::ChangedOutside
    );
}

#[test]
fn the_newest_write_leaves_out_later_and_unselected_files() {
    let f = fixture();
    f.put("game/save/slot.sav", "a");
    f.put("game/save/other.tmp", "b");
    let set = |name: &str, seconds: u64| {
        let path = f.dir.path().join("game/save").join(name);
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(time).unwrap();
    };
    set("slot.sav", 100);
    set("other.tmp", 200);
    let saves = narrowed(&f);
    let time = |seconds| DateTime::from_timestamp(seconds, 0).unwrap();
    let newest = |not_after| crate::newest_write(&saves.locations, time(not_after)).unwrap();

    assert_eq!(newest(300), Some(time(100)));
    assert_eq!(newest(99), None);
}
