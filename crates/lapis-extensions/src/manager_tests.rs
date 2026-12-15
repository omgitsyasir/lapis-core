use std::fs;
use std::path::Path;

use lapis_domain::ExtensionManifest;

use super::*;
use crate::MANIFEST_NAME;
use crate::test_support::{
    Fixture, INI_FILES, LISTED_FILES, PACK_FILES, at, ini_pack, install, listed, pack, write,
};

/// Whether the pack is offered anywhere.
fn offered(fixture: &Fixture) -> bool {
    !fixture
        .manager
        .registry(&Default::default())
        .unwrap()
        .overlay
        .is_empty()
}

#[test]
fn bad_packages_do_not_stop_the_good_ones() {
    let fixture = Fixture::new();
    install(&fixture.root, &listed("one"), LISTED_FILES);
    install(&fixture.root, &listed("two"), LISTED_FILES);
    write(
        &fixture.root.join("corrupt/1.0.0").join(MANIFEST_NAME),
        b"x",
    );
    let moved = install(&fixture.root, &listed("three"), LISTED_FILES);
    fs::rename(moved.parent().unwrap(), fixture.root.join("other")).unwrap();

    fixture.reload();

    let records = fixture.manager.list().unwrap();
    let ids: Vec<_> = records.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["one", "two"]);
    // Put there by hand: a folder source, and (as everything that runs) not enabled yet.
    assert!(records.iter().all(|r| !r.enabled
        && r.source_key == "folder"
        && r.source == lapis_domain::ExtensionSource::Folder));
    assert_eq!(fixture.manager.errors().unwrap().len(), 2);
    assert!(fixture.reasons("three").contains("folders don't match"));
}

#[test]
fn an_executable_package_runs_once_it_is_enabled() {
    let fixture = Fixture::new();
    install(&fixture.root, &pack("pack", "1.0.0"), PACK_FILES);
    fixture.reload();
    assert!(!fixture.record("pack").enabled);
    assert!(!offered(&fixture));
    assert_eq!(fixture.reasons("pack"), "");

    fixture.manager.set_enabled("PACK", true).unwrap();
    assert!(offered(&fixture));

    fixture.reload();
    assert!(fixture.record("pack").enabled);
    assert!(offered(&fixture));
}

#[test]
fn a_new_version_of_an_enabled_executable_package_stays_enabled() {
    let fixture = Fixture::new();
    install(&fixture.root, &pack("pack", "1.0.0"), PACK_FILES);
    fixture.reload();
    fixture.enable("pack");
    let first = fixture.record("pack");

    install(&fixture.root, &pack("pack", "1.1.0"), PACK_FILES);
    fixture.manager.reload(at(30)).unwrap();

    let updated = fixture.record("pack");
    assert_eq!(updated.version, "1.1.0");
    assert!(updated.enabled);
    assert_eq!(updated.installed_at, first.installed_at);
    assert!(offered(&fixture));
}

#[test]
fn a_package_for_another_platform_is_refused_as_such() {
    let fixture = Fixture::new();
    install(&fixture.root, &listed("one"), LISTED_FILES);
    fixture.reload();
    let mut elsewhere = listed("one");
    elsewhere.platforms = vec!["linux".into()];
    install(&fixture.root, &elsewhere, LISTED_FILES);
    fixture.reload();

    assert!(fixture.reasons("one").contains("not made for windows"));
    assert!(matches!(
        fixture.manager.set_enabled("one", true),
        Err(ExtensionError::WrongPlatform { platform, .. }) if platform == "windows"
    ));
}

#[test]
fn a_disabled_package_stays_disabled() {
    let fixture = Fixture::new();
    install(&fixture.root, &listed("one"), LISTED_FILES);
    fixture.reload();
    fixture.enable("one");
    fixture.manager.set_enabled("one", false).unwrap();
    fixture.reload();
    assert!(!fixture.record("one").enabled);
}

#[test]
fn a_record_whose_folder_is_gone_is_kept_with_an_error() {
    let fixture = Fixture::new();
    install(&fixture.root, &listed("one"), LISTED_FILES);
    fixture.reload();
    fixture.enable("one");
    fs::remove_dir_all(fixture.root.join("one")).unwrap();
    fixture.reload();

    assert!(fixture.record("one").enabled);
    assert!(fixture.reasons("one").contains("missing"));
    assert!(fixture.manager.set_enabled("one", true).is_err());
    fixture.manager.set_enabled("one", false).unwrap();
}

/// Spoils an enabled pack, given its folder and manifest.
type Sabotage = fn(&Fixture, &Path, ExtensionManifest);

#[test]
fn anything_off_keeps_a_package_out_with_a_reason() {
    let cases: [(Sabotage, &str); 4] = [
        (
            |_, folder, _| write(&folder.join(PACK_FILES[0].0), b"tampered"),
            "has been changed",
        ),
        (
            |_, folder, _| write(&folder.join(PACK_FILES[0].0), b"longer than before"),
            "wrong size",
        ),
        (
            |_, folder, _| write(&folder.join("files/extra.dll"), b"x"),
            "not listed",
        ),
        (
            |_, folder, _| fs::remove_file(folder.join(PACK_FILES[0].0)).unwrap(),
            "is missing",
        ),
    ];

    for (sabotage, reason) in cases {
        let fixture = Fixture::new();
        let manifest = pack("pack", "1.0.0");
        let folder = install(&fixture.root, &manifest, PACK_FILES);
        fixture.reload();
        fixture.enable("pack");
        assert!(offered(&fixture));

        sabotage(&fixture, &folder, manifest);
        fixture.reload();

        assert!(!offered(&fixture), "{reason}");
        let recorded = fixture.reasons("pack");
        assert!(recorded.contains(reason), "{reason}: {recorded}");
        assert!(matches!(
            fixture.manager.set_enabled("pack", true),
            Err(ExtensionError::Integrity { .. })
        ));
    }
}

#[test]
fn a_data_package_that_starts_to_run_code_is_disabled() {
    let fixture = Fixture::new();
    install(&fixture.root, &ini_pack("one", "1.0.0"), INI_FILES);
    fixture.reload();
    fixture.record_data_only("one");

    // The next version adds a `.dll`.
    install(&fixture.root, &pack("one", "2.0.0"), PACK_FILES);
    fixture.reload();

    let record = fixture.record("one");
    assert_eq!(record.version, "2.0.0");
    assert!(record.is_executable && !record.enabled);
}

#[test]
fn a_record_says_why_it_cannot_be_used() {
    let fixture = Fixture::new();
    install(&fixture.root, &listed("data"), LISTED_FILES);
    let folder = install(&fixture.root, &pack("pack", "1.0.0"), PACK_FILES);
    fixture.reload();
    assert_eq!(fixture.record("data").problem, None);
    assert_eq!(fixture.record("pack").problem, None);

    write(&folder.join(PACK_FILES[0].0), b"tampered");
    fixture.reload();
    let problem = fixture.record("pack").problem.unwrap();
    assert!(problem.contains("has been changed"), "{problem}");
}

#[test]
fn a_package_the_scan_did_not_load_is_refused_with_the_reason() {
    let fixture = Fixture::new();
    install(&fixture.root, &listed("gone"), LISTED_FILES);
    let broken = install(&fixture.root, &listed("broken"), LISTED_FILES);
    fixture.reload();
    let before = fixture.record("broken");

    fs::remove_dir_all(fixture.root.join("gone")).unwrap();
    write(&broken.join(MANIFEST_NAME), b"{");
    fixture.reload();

    let gone = fixture.record("gone");
    assert!(gone.problem.unwrap().contains("missing"));
    let after = fixture.record("broken");
    assert!(
        after
            .problem
            .as_deref()
            .unwrap()
            .contains("unreadable manifest")
    );
    assert_eq!(
        (after.enabled, after.version, after.folder),
        (before.enabled, before.version, before.folder)
    );
}
