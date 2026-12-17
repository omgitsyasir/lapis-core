use lapis_domain::{ConnectivityState, Permission, ServiceStart};

use crate::test_support::{Fixture, LISTED_FILES, PACK_FILES, install, listed, pack};
use crate::{DaemonKind, ExtensionError};

use crate::service_support::service_listed;

fn fixture() -> Fixture {
    let f = Fixture::new();
    install(&f.root, &listed("Far"), LISTED_FILES);
    install(
        &f.root,
        &service_listed("Bg", ServiceStart::Demand),
        LISTED_FILES,
    );
    install(
        &f.root,
        &service_listed("Aa", ServiceStart::Open),
        LISTED_FILES,
    );
    install(&f.root, &pack("Pack", "1.0.0"), PACK_FILES);
    f.reload();
    f
}

#[test]
fn a_remote_and_a_service_give_their_kind_in_any_case() {
    let f = fixture();

    let remote = f.manager.daemon_info("FAR").unwrap();
    assert_eq!(remote.extension_id, "Far");
    assert_eq!(remote.kind, DaemonKind::Remote);
    assert_eq!(remote.service_start, None);

    let service = f.manager.daemon_info("bg").unwrap();
    assert_eq!(service.extension_id, "Bg");
    assert_eq!(service.display_name, "Bg");
    assert_eq!(service.kind, DaemonKind::Service);
    assert_eq!(service.service_start, Some(ServiceStart::Demand));
}

#[test]
fn other_kinds_and_unknown_ids_are_refused() {
    let f = fixture();
    assert!(matches!(
        f.manager.daemon_info("Pack"),
        Err(ExtensionError::NotADaemon(id)) if id == "Pack"
    ));
    assert!(matches!(
        f.manager.daemon_info("nope"),
        Err(ExtensionError::NotFound(_))
    ));
    let shown = f.manager.daemon_info("Pack").unwrap_err().to_string();
    assert_eq!(shown, "Pack is not a Remote or Service extension");
}

#[test]
fn whether_it_is_enabled_is_reported() {
    let f = fixture();
    assert!(!f.manager.daemon_info("Bg").unwrap().enabled);
    f.enable("Bg");
    assert!(f.manager.daemon_info("Bg").unwrap().enabled);
    f.manager.set_enabled("Bg", false).unwrap();
    assert!(!f.manager.daemon_info("bg").unwrap().enabled);
}

#[test]
fn services_lists_only_service_packages_sorted_enabled_or_not() {
    let f = fixture();
    f.enable("Bg");

    let all = f.manager.services();

    let ids: Vec<_> = all.iter().map(|s| s.extension_id.as_str()).collect();
    assert_eq!(ids, ["Aa", "Bg"]);
    assert!(all.iter().all(|s| s.kind == DaemonKind::Service));
    assert_eq!(
        all.iter().map(|s| s.enabled).collect::<Vec<_>>(),
        [false, true]
    );
    assert_eq!(all[0].service_start, Some(ServiceStart::Open));
}

#[test]
fn services_is_empty_before_the_first_reload() {
    let f = Fixture::new();
    assert!(f.manager.services().is_empty());
}

#[test]
fn a_daemon_target_of_a_service_is_its_first_entry_point() {
    let f = fixture();
    f.enable("Bg");

    let target = f
        .manager
        .daemon_target("BG", &ConnectivityState::default())
        .unwrap();

    assert_eq!(target.extension_id, "Bg");
    assert_eq!(target.capability_key, "service:bg");
    assert!(target.program.is_absolute());
}

#[test]
fn a_disabled_service_has_no_daemon_target() {
    let f = fixture();
    assert!(matches!(
        f.manager.daemon_target("Bg", &ConnectivityState::default()),
        Err(ExtensionError::Disabled(_))
    ));
    assert!(matches!(
        f.manager
            .daemon_target("Pack", &ConnectivityState::default()),
        Err(ExtensionError::NotADaemon(_))
    ));
}

#[test]
fn a_server_service_is_not_usable_while_offline_as_for_a_remote() {
    let f = Fixture::new();
    let mut service = service_listed("Bg", ServiceStart::Open);
    service.permissions = vec![Permission::Server];
    install(&f.root, &service, LISTED_FILES);
    f.reload();
    f.enable("Bg");

    let error = f
        .manager
        .daemon_target("Bg", &ConnectivityState::default())
        .unwrap_err();

    assert!(
        matches!(error, ExtensionError::NotUsable { .. }),
        "{error:?}"
    );
}

#[test]
fn a_one_shot_target_is_still_refused_for_a_service() {
    let f = fixture();
    f.enable("Bg");
    let error = f
        .manager
        .sidecar_target("service:bg", &ConnectivityState::default())
        .unwrap_err();
    assert!(matches!(error, ExtensionError::NotRunnable(_)), "{error:?}");
}

#[test]
fn a_service_that_cannot_load_is_not_a_daemon_to_start() {
    let f = Fixture::new();
    let mut old = service_listed("Old", ServiceStart::Open);
    old.schema_version = 1;
    install(&f.root, &old, LISTED_FILES);
    let mut bare = service_listed("Bare", ServiceStart::Open);
    bare.entry_points.clear();
    install(&f.root, &bare, LISTED_FILES);
    f.reload();

    assert!(f.manager.services().is_empty());
    for id in ["Old", "Bare"] {
        let reasons = f.reasons(id);
        assert!(reasons.contains("kind Service needs"), "{id}: {reasons}");
        assert!(f.manager.daemon_target(id, &Default::default()).is_err());
    }
}

#[test]
fn library_is_true_only_when_the_manifest_lists_the_permission() {
    let f = Fixture::new();
    let mut with = service_listed("With", ServiceStart::Open);
    with.permissions = vec![Permission::Library];
    install(&f.root, &with, LISTED_FILES);
    install(
        &f.root,
        &service_listed("Without", ServiceStart::Open),
        LISTED_FILES,
    );
    install(&f.root, &listed("Far"), LISTED_FILES);
    f.reload();

    assert!(f.manager.daemon_info("with").unwrap().library);
    assert!(!f.manager.daemon_info("Without").unwrap().library);
    assert!(!f.manager.daemon_info("Far").unwrap().library);
    let listed: Vec<_> = f
        .manager
        .services()
        .into_iter()
        .map(|s| (s.extension_id, s.library))
        .collect();
    assert_eq!(
        listed,
        [("With".to_owned(), true), ("Without".to_owned(), false)]
    );
}

#[test]
fn friends_is_true_only_when_the_manifest_lists_the_permission() {
    let f = Fixture::new();
    let mut with = service_listed("With", ServiceStart::Open);
    with.permissions = vec![Permission::Network, Permission::Friends];
    with.provides = vec!["service:friends".into()];
    install(&f.root, &with, LISTED_FILES);
    install(
        &f.root,
        &service_listed("Without", ServiceStart::Open),
        LISTED_FILES,
    );
    f.reload();

    assert!(f.manager.daemon_info("With").unwrap().friends);
    assert!(!f.manager.daemon_info("Without").unwrap().friends);
    let listed: Vec<_> = f
        .manager
        .services()
        .into_iter()
        .map(|s| (s.extension_id, s.friends))
        .collect();
    assert_eq!(
        listed,
        [("With".to_owned(), true), ("Without".to_owned(), false)]
    );
}
