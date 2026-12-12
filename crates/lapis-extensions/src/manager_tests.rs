use std::fs;
use std::path::Path;

use lapis_domain::ExtensionManifest;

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
