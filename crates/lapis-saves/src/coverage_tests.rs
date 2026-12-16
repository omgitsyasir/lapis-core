use crate::LaunchChange;
use crate::category::tests::{at, fixture};

#[test]
fn newly_covered_emulator_saves_become_the_baseline_silently() {
    let f = fixture(None);
    f.put("game/save/slot", "s");
    assert_eq!(
        f.session().pre_launch(at(0)).unwrap().change,
        LaunchChange::FirstSeen
    );

    f.put("emu/slot", "e");
    let next = f.session().pre_launch(at(1)).unwrap();
    assert_eq!(next.change, LaunchChange::Unchanged);
    let head = f.store.save_head(f.game.id).unwrap().unwrap();
    assert_eq!(head.save_id, next.fingerprint.unwrap());
    assert_eq!(head.note.as_deref(), Some("newly covered"));

    f.put("emu/slot", "edited outside");
    let after = f.session().pre_launch(at(2)).unwrap();
    assert_eq!(after.change, LaunchChange::ChangedOutside);
}

#[test]
fn a_game_without_kept_coverage_counts_its_save_locations_as_covered() {
    let f = fixture(Some(true));
    f.put("game/save/slot", "s");
    f.session().pre_launch(at(0)).unwrap();
    let coverage = f
        .store_dir()
        .join(f.game.id.to_string())
        .join("coverage.json");
    std::fs::remove_file(coverage).unwrap();

    f.put("game/cfg/settings.ini", "c");
    assert_eq!(
        f.session().pre_launch(at(1)).unwrap().change,
        LaunchChange::Unchanged
    );

    f.put("game/save/slot", "edited outside");
    assert_eq!(
        f.session().pre_launch(at(2)).unwrap().change,
        LaunchChange::ChangedOutside
    );
}

#[test]
fn a_change_in_a_covered_location_is_still_flagged_alongside_a_new_one() {
    let f = fixture(None);
    f.put("game/save/slot", "s");
    f.session().pre_launch(at(0)).unwrap();

    f.put("game/save/slot", "edited outside");
    f.put("emu/slot", "e");

    assert_eq!(
        f.session().pre_launch(at(1)).unwrap().change,
        LaunchChange::ChangedOutside
    );
}

#[test]
fn a_corrupt_coverage_file_counts_as_missing() {
    let f = fixture(None);
    f.put("game/save/slot", "s");
    f.session().pre_launch(at(0)).unwrap();
    let coverage = format!("snapshots/{}/coverage.json", f.game.id);
    f.put(&coverage, "not json {");

    f.put("emu/slot", "e");
    let next = f.session().pre_launch(at(1)).unwrap();
    assert_eq!(next.change, LaunchChange::Unchanged);
    assert_ne!(f.read(&coverage).as_deref(), Some("not json {"));

    f.put(&coverage, "\u{0}\u{1}garbage");
    f.put("game/save/slot", "edited outside");
    let after = f.session().pre_launch(at(2)).unwrap();
    assert_eq!(after.change, LaunchChange::ChangedOutside);
}

#[test]
fn a_coverage_file_that_cannot_be_written_does_not_fail_the_launch() {
    let f = fixture(None);
    f.put("game/save/slot", "s");
    // A folder where the file goes: neither read nor written.
    let coverage = f
        .store_dir()
        .join(f.game.id.to_string())
        .join("coverage.json");
    std::fs::create_dir_all(&coverage).unwrap();

    let first = f.session().pre_launch(at(0)).unwrap();
    assert_eq!(first.change, LaunchChange::FirstSeen);
    f.put("emu/slot", "e");
    let next = f.session().pre_launch(at(1)).unwrap();
    assert_eq!(next.change, LaunchChange::Unchanged);
}
