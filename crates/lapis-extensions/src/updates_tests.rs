use std::sync::Arc;
use std::sync::atomic::Ordering;

use lapis_domain::Os;

use super::*;
use crate::release::tests::{FakeSource, package};
use crate::test_support::{Fixture, LISTED_FILES, at, install, listed};

/// The asset of `id@version` as a release holds it.
fn asset(id: &str, version: &str) -> (String, Vec<u8>) {
    let mut manifest = listed(id);
    manifest.version = version.into();
    (format!("{id}.zip"), package(&manifest, LISTED_FILES))
}

fn publish(source: &FakeSource, repo: &str, tag: &str, second: u32, id: &str, version: &str) {
    let (name, bytes) = asset(id, version);
    source.publish(repo, tag, second, &[(&name, bytes)]);
}

/// Installs `id` from the releases whose tags start with `{id}-`.
fn add(fixture: &Fixture, source: &FakeSource, repo: &str, id: &str) {
    let request = InstallRequest {
        repo: RepoRef::parse(repo).unwrap(),
        tag: None,
        tag_prefix: Some(format!("{id}-")),
        asset_pattern: Some(format!("{id}.zip")),
        token: None,
    };
    let fetched = fixture
        .manager
        .fetch(source, &request, &AtomicBool::new(false))
        .unwrap();
    fixture.manager.commit(fetched, at(9)).unwrap();
}

fn update(manager: &ExtensionManager, source: &FakeSource, id: &str) -> Result<Option<String>> {
    let target = manager.update_target(id)?;
    let fetched = manager.fetch_update(source, &target, None, &AtomicBool::new(false))?;
    fetched
        .map(|fetched| Ok(manager.commit(fetched, at(20))?.version))
        .transpose()
}

/// `id tag available` for each check.
fn check(manager: &ExtensionManager, source: &FakeSource) -> Vec<String> {
    let targets = manager.update_targets().unwrap();
    manager
        .check_updates(source, targets, None)
        .into_iter()
        .map(|check| match check.latest {
            Ok(latest) => format!(
                "{} {} {}",
                check.target.extension_id, latest.tag, latest.available
            ),
            Err(error) => format!("{} {error}", check.target.extension_id),
        })
        .collect()
}

#[test]
fn extensions_of_one_repository_update_apart() {
    let fixture = Fixture::new();
    let source = FakeSource::default();
    publish(&source, "o/r", "steam-1.0.0", 1, "steam", "1.0.0");
    publish(&source, "o/r", "epic-9.0.0", 2, "epic", "9.0.0");
    add(&fixture, &source, "o/r", "steam");
    add(&fixture, &source, "o/r", "epic");
    let manager = &fixture.manager;
    assert_eq!(update(manager, &source, "steam").unwrap(), None);

    publish(&source, "o/r", "steam-1.1.0", 3, "steam", "1.1.0");
    source.lists.store(0, Ordering::SeqCst);
    assert_eq!(
        check(manager, &source),
        ["epic epic-9.0.0 false", "steam steam-1.1.0 true"]
    );
    assert_eq!(source.lists.load(Ordering::SeqCst), 1);

    // The selectors are kept with the installation, not by the running engine.
    let reopened = ExtensionManager::new(
        Arc::clone(&manager.store),
        vec![fixture.root.clone()],
        Os::Windows,
    );
    reopened.reload(at(10)).unwrap();
    assert_eq!(
        update(&reopened, &source, "steam").unwrap().as_deref(),
        Some("1.1.0")
    );
    assert_eq!(update(&reopened, &source, "epic").unwrap(), None);
    let origin = reopened.store.extension_origin("steam").unwrap().unwrap();
    assert_eq!(origin.tag_prefix.as_deref(), Some("steam-"));
    assert_eq!(origin.tag, "steam-1.1.0");
}

#[test]
fn a_version_put_there_by_hand_can_be_updated_over() {
    let fixture = Fixture::new();
    let source = FakeSource::default();
    publish(&source, "o/r", "data-1.0.0", 1, "data", "1.0.0");
    add(&fixture, &source, "o/r", "data");

    let mut by_hand = listed("data");
    by_hand.version = "5.0.0".into();
    install(&fixture.root, &by_hand, LISTED_FILES);
    fixture.reload();

    assert_eq!(check(&fixture.manager, &source), ["data data-1.0.0 true"]);
    let updated = update(&fixture.manager, &source, "data").unwrap();
    assert_eq!(updated.as_deref(), Some("1.0.0"));
}

#[test]
fn a_failure_is_one_extensions_and_an_update_keeps_its_id() {
    let fixture = Fixture::new();
    let source = FakeSource::default();
    publish(&source, "o/r", "data-1.0.0", 1, "data", "1.0.0");
    publish(&source, "x/y", "more-1.0.0", 1, "more", "1.0.0");
    add(&fixture, &source, "o/r", "data");
    add(&fixture, &source, "x/y", "more");
    install(&fixture.root, &listed("folder"), LISTED_FILES);
    fixture.reload();

    let (_, other) = asset("other", "2.0.0");
    source.publish("o/r", "data-2.0.0", 2, &[("data.zip", other)]);
    assert!(matches!(
        update(&fixture.manager, &source, "data"),
        Err(ExtensionError::IdMismatch { .. })
    ));
    assert!(matches!(
        update(&fixture.manager, &source, "folder"),
        Err(ExtensionError::NotFromRelease(_))
    ));

    let empty = FakeSource::default();
    publish(&empty, "x/y", "more-1.0.0", 1, "more", "1.0.0");
    let checked = check(&fixture.manager, &empty);
    assert!(
        checked[0].starts_with("data release not found"),
        "{checked:?}"
    );
    assert_eq!(checked[1], "more more-1.0.0 false");
}
