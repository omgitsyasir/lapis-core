use super::*;
use crate::{CanonicalId, GameSource};

fn game(state: GameState, installed: bool) -> GameEntity {
    let mut game = GameEntity::new(CanonicalId::steam(70), "Half-Life");
    game.state = state;
    game.install_dir = installed.then(|| "games/hl".into());
    game
}

fn server_source(key: &str) -> GameSource {
    let mut source = GameSource::new(GameSourceKind::Server, "lapis-server", "abc");
    source.scope = key.to_owned();
    source
}

fn online(key: &str) -> CapabilityContext {
    CapabilityContext {
        connectivity: ConnectivityState::from_probe(Some(key), true, true, 0),
        server_remote: true,
        ..Default::default()
    }
}

fn syncing() -> CapabilityContext {
    CapabilityContext {
        sync_remote: true,
        ..Default::default()
    }
}

#[test]
fn an_installed_game_can_play_and_verify_offline() {
    let caps = GameCapabilities::compute(&game(GameState::Installed, true), &syncing());

    assert!(caps.can_play && caps.can_uninstall && caps.can_verify_tree_hash);
    assert!(caps.can_sync_saves && caps.can_configure_overlay);
    assert!(!caps.can_install && !caps.can_share_p2p && !caps.can_report_issue);
}

#[test]
fn a_broken_install_never_offers_play() {
    let mut broken = game(GameState::Broken, true);
    broken.sources = vec![GameSource::new(GameSourceKind::Peer, "p2p", "x")];
    let caps = GameCapabilities::compute(&broken, &CapabilityContext::default());

    assert!(!caps.can_play && !caps.can_verify_tree_hash);
    assert!(caps.can_install && caps.can_uninstall);
}

#[test]
fn an_installed_state_without_a_folder_cannot_play() {
    let caps = GameCapabilities::compute(
        &game(GameState::Installed, false),
        &CapabilityContext::default(),
    );
    assert_eq!(caps, GameCapabilities::default());
}

#[test]
fn server_actions_need_that_server_to_be_online() {
    let mut available = game(GameState::Available, false);
    available.sources = vec![server_source("HTTP://nas:1337")];

    let up = GameCapabilities::compute(&available, &online("http://nas:1337"));
    assert!(up.can_install && up.can_report_issue && up.has_server_tools);
    assert!(up.shows_server_cloud_status && up.can_manage_server_library);

    let other = GameCapabilities::compute(&available, &online("http://other:1337"));
    assert_eq!(other, GameCapabilities::default());

    let offline = CapabilityContext {
        connectivity: ConnectivityState::from_probe(Some("http://nas:1337"), false, false, 0),
        server_remote: true,
        ..Default::default()
    };
    let down = GameCapabilities::compute(&available, &offline);
    assert!(down.shows_server_cloud_status && !down.can_install && !down.can_report_issue);
}

#[test]
fn a_discover_source_alone_cannot_deliver() {
    let mut listed = game(GameState::Catalog, false);
    listed.sources = vec![GameSource::new(GameSourceKind::Discover, "steam", "70")];
    assert!(!GameCapabilities::compute(&listed, &CapabilityContext::default()).can_install);
}

#[test]
fn p2p_sharing_needs_the_sidecar_and_a_tree_hash() {
    let context = CapabilityContext {
        p2p_available: true,
        ..Default::default()
    };
    let mut shared = game(GameState::Installed, true);
    assert!(!GameCapabilities::compute(&shared, &context).can_share_p2p);

    shared.tree_hash = Some("tree:blake3:ab".into());
    assert!(GameCapabilities::compute(&shared, &context).can_share_p2p);
}

#[test]
fn server_flags_need_a_server_remote_even_online() {
    let mut available = game(GameState::Available, false);
    available.sources = vec![server_source("http://nas:1337")];
    let context = CapabilityContext {
        server_remote: false,
        ..online("http://nas:1337")
    };
    let caps = GameCapabilities::compute(&available, &context);

    assert!(!caps.shows_server_cloud_status && !caps.can_report_issue);
    assert!(!caps.can_manage_server_library && !caps.has_server_tools);
    // Fetching the files from the server is acquisition, not a server flag.
    assert!(caps.can_install);
}

#[test]
fn save_sync_needs_a_remote() {
    let installed = game(GameState::Installed, true);
    let none = GameCapabilities::compute(&installed, &CapabilityContext::default());
    assert!(!none.can_sync_saves);
    assert!(GameCapabilities::compute(&installed, &syncing()).can_sync_saves);

    let elsewhere = game(GameState::Installed, false);
    assert!(!GameCapabilities::compute(&elsewhere, &syncing()).can_sync_saves);
}

#[test]
fn a_suspended_game_can_only_be_verified_and_synced() {
    let caps = GameCapabilities::compute(&game(GameState::Suspended, true), &syncing());
    assert!(!caps.can_play && !caps.can_uninstall && !caps.can_configure_overlay);
    assert!(caps.can_verify_tree_hash && caps.can_sync_saves);
}
