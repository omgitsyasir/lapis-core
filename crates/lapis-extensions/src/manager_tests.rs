use std::fs;
use std::path::Path;

use lapis_domain::{ApprovalState, ExtensionManifest};

use super::*;
use crate::MANIFEST_NAME;
use crate::test_support::{
    Fixture, PACK_FILES, PRESET_FILES, at, install, pack, preset, publisher, sign, write,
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
    install(&fixture.root, &preset("one"), PRESET_FILES);
    install(&fixture.root, &preset("two"), PRESET_FILES);
    write(
        &fixture.root.join("corrupt/1.0.0").join(MANIFEST_NAME),
        b"x",
    );
    let moved = install(&fixture.root, &preset("three"), PRESET_FILES);
    fs::rename(moved.parent().unwrap(), fixture.root.join("other")).unwrap();

    fixture.reload();

    let records = fixture.manager.list().unwrap();
    let ids: Vec<_> = records.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["one", "two"]);
    assert!(
        records
            .iter()
            .all(|r| r.enabled && r.source_key == "folder")
    );
    assert_eq!(fixture.manager.errors().unwrap().len(), 2);
    assert!(fixture.reasons("three").contains("folders don't match"));
}

#[test]
fn an_executable_package_needs_trust_and_approval_before_it_is_enabled() {
    let fixture = Fixture::new();
    install(&fixture.root, &pack("pack", "1.0.0"), PACK_FILES);
    fixture.reload();
    assert!(!fixture.record("pack").enabled);

    let manager = &fixture.manager;
    assert!(manager.set_enabled("pack", true).is_err());
    assert!(manager.approve("pack", "1.0.0", at(2)).is_err());
    assert!(fixture.reasons("pack").contains("not trusted"));

    manager.trust_publisher(&publisher()).unwrap();
    assert!(manager.set_enabled("pack", true).is_err());
    assert!(fixture.reasons("pack").contains("not been approved"));

    manager.approve("pack", "1.0.0", at(2)).unwrap();
    assert!(!fixture.record("pack").enabled);
    assert!(!offered(&fixture));
    assert_eq!(fixture.reasons("pack"), "");

    manager.set_enabled("PACK", true).unwrap();
    assert!(offered(&fixture));

    fixture.reload();
    assert!(fixture.record("pack").enabled);
    assert!(offered(&fixture));
}

#[test]
fn a_new_version_of_an_executable_package_comes_up_disabled() {
    let fixture = Fixture::new();
    install(&fixture.root, &pack("pack", "1.0.0"), PACK_FILES);
    fixture.reload();
    fixture.enable("pack", "1.0.0");
    let first = fixture.record("pack");

    install(&fixture.root, &pack("pack", "1.1.0"), PACK_FILES);
    fixture.manager.reload(at(30)).unwrap();

    let updated = fixture.record("pack");
    assert_eq!(updated.version, "1.1.0");
    assert!(!updated.enabled);
    assert_eq!(updated.installed_at, first.installed_at);
}

#[test]
fn a_disabled_data_package_stays_disabled() {
    let fixture = Fixture::new();
    install(&fixture.root, &preset("one"), PRESET_FILES);
    fixture.reload();
    fixture.manager.set_enabled("one", false).unwrap();
    fixture.reload();
    assert!(!fixture.record("one").enabled);
}

#[test]
fn a_record_whose_folder_is_gone_is_kept_with_an_error() {
    let fixture = Fixture::new();
    install(&fixture.root, &preset("one"), PRESET_FILES);
    fixture.reload();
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
    let cases: [(Sabotage, &str); 8] = [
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
        (
            |fixture, _, mut changed| {
                changed.display_name = "Renamed after signing".into();
                install(&fixture.root, &changed, PACK_FILES);
            },
            "signature does not match",
        ),
        (
            |fixture, _, _| {
                fixture.manager.untrust_publisher(&publisher().key).unwrap();
            },
            "not trusted",
        ),
        (
            |fixture, _, _| {
                fixture.manager.revoke_approval("pack", "1.0.0").unwrap();
            },
            "not been approved",
        ),
        (
            |fixture, _, mut changed| {
                changed.display_name = "Another build".into();
                sign(&mut changed);
                install(&fixture.root, &changed, PACK_FILES);
            },
            "changed since it was approved",
        ),
    ];

    for (sabotage, reason) in cases {
        let fixture = Fixture::new();
        let manifest = pack("pack", "1.0.0");
        let folder = install(&fixture.root, &manifest, PACK_FILES);
        fixture.reload();
        fixture.enable("pack", "1.0.0");
        assert!(offered(&fixture));

        sabotage(&fixture, &folder, manifest);
        fixture.reload();

        assert!(!offered(&fixture), "{reason}");
        let recorded = fixture.reasons("pack");
        assert!(recorded.contains(reason), "{reason}: {recorded}");
    }
}

#[test]
fn an_unsigned_package_that_can_run_is_refused() {
    let fixture = Fixture::new();
    let mut unsigned = pack("pack", "1.0.0");
    unsigned.publisher_key = None;
    unsigned.signature = None;
    install(&fixture.root, &unsigned, PACK_FILES);
    fixture.reload();
    assert!(fixture.reasons("pack").contains("not signed"));
}

#[test]
fn a_data_package_that_starts_to_run_code_is_disabled() {
    let fixture = Fixture::new();
    install(&fixture.root, &preset("one"), PRESET_FILES);
    fixture.reload();

    let mut scripted = preset("one");
    scripted.entry_points = vec![PRESET_FILES[0].0.into()];
    sign(&mut scripted);
    install(&fixture.root, &scripted, PRESET_FILES);
    fixture.reload();

    assert!(!fixture.record("one").enabled);
}

#[test]
fn refuses_a_malformed_publisher_key() {
    let fixture = Fixture::new();
    let mut bad = publisher();
    bad.key = "nonsense".into();
    assert!(matches!(
        fixture.manager.trust_publisher(&bad),
        Err(ExtensionError::InvalidPublisherKey)
    ));
}

#[test]
fn a_record_says_where_it_stands_with_the_player() {
    let fixture = Fixture::new();
    install(&fixture.root, &preset("data"), PRESET_FILES);
    install(&fixture.root, &pack("pack", "1.0.0"), PACK_FILES);
    fixture.reload();
    let approval = |id| fixture.record(id).approval;
    assert_eq!(approval("data"), ApprovalState::NotRequired);
    assert_eq!(fixture.record("data").problem, None);
    assert_eq!(approval("pack"), ApprovalState::Refused);

    let manager = &fixture.manager;
    manager.trust_publisher(&publisher()).unwrap();
    assert_eq!(approval("pack"), ApprovalState::Needed);
    manager.approve("pack", "1.0.0", at(2)).unwrap();
    assert_eq!(approval("pack"), ApprovalState::Approved);
    assert_eq!(fixture.record("pack").problem, None);

    let mut rebuilt = pack("pack", "1.0.0");
    rebuilt.display_name = "Another build".into();
    sign(&mut rebuilt);
    install(&fixture.root, &rebuilt, PACK_FILES);
    fixture.reload();
    assert_eq!(approval("pack"), ApprovalState::Changed);
    assert!(fixture.record("pack").problem.is_some());
}

#[test]
fn a_package_the_scan_did_not_load_is_refused_with_the_reason() {
    let fixture = Fixture::new();
    install(&fixture.root, &preset("gone"), PRESET_FILES);
    let broken = install(&fixture.root, &preset("broken"), PRESET_FILES);
    fixture.reload();
    let before = fixture.record("broken");

    fs::remove_dir_all(fixture.root.join("gone")).unwrap();
    write(&broken.join(MANIFEST_NAME), b"{");
    fixture.reload();

    let gone = fixture.record("gone");
    assert_eq!(gone.approval, ApprovalState::Refused);
    assert!(gone.problem.unwrap().contains("missing"));
    let after = fixture.record("broken");
    assert!(
        after
            .problem
            .as_deref()
            .unwrap()
            .contains("unreadable manifest")
    );
    assert_eq!(after.approval, ApprovalState::Refused);
    assert_eq!(
        (after.enabled, after.version, after.folder),
        (before.enabled, before.version, before.folder)
    );
}
