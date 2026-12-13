use super::*;
use crate::{CanonicalId, CapabilityContext, GameCapabilities, LaunchAction, RomEntry};

fn game(state: GameState, dir: bool, run: Option<&str>) -> GameEntity {
    let mut game = GameEntity::new(CanonicalId::steam(70), "Half-Life");
    game.state = state;
    game.install_dir = dir.then(|| "games/hl".into());
    match run {
        Some("action") => game.actions = vec![LaunchAction::primary("Play", "hl.exe")],
        Some("rom") => game.roms = vec![RomEntry::new("hl.bin", "psx")],
        _ => {}
    }
    game
}

fn expected(state: GameState, run: Option<&str>) -> SetupStatus {
    use GameState::*;
    match state {
        Catalog | Available | Queued | Transferring => SetupStatus::NotInstalled,
        Running | Suspended => SetupStatus::Ready,
        Installed if run.is_some() => SetupStatus::Ready,
        Installed | Staged | Broken => SetupStatus::NeedsSetup,
    }
}

#[test]
fn the_status_follows_state_folder_and_what_can_run() {
    for state in GameState::ALL {
        for run in [None, Some("action"), Some("rom")] {
            assert_eq!(
                SetupStatus::of(&game(state, false, run)),
                SetupStatus::NotInstalled,
                "{state:?} without a folder"
            );
            assert_eq!(
                SetupStatus::of(&game(state, true, run)),
                expected(state, run),
                "{state:?} {run:?}"
            );
        }
    }
}

#[test]
fn an_empty_folder_path_is_not_installed() {
    let mut empty = game(GameState::Installed, false, Some("action"));
    empty.install_dir = Some("".into());
    assert_eq!(SetupStatus::of(&empty), SetupStatus::NotInstalled);
}

fn setup_json(game: &GameEntity) -> String {
    let caps = GameCapabilities::compute(game, &CapabilityContext::default());
    serde_json::to_value(caps).unwrap()["setup"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn capabilities_serialise_the_status_by_name() {
    let mut staged = game(GameState::Staged, true, None);
    staged.state_detail = Some("needs a launch action".into());
    assert_eq!(setup_json(&staged), "needsSetup");
    assert_eq!(
        setup_json(&game(GameState::Installed, true, Some("action"))),
        "ready"
    );
    assert_eq!(
        setup_json(&game(GameState::Catalog, false, None)),
        "notInstalled"
    );
}

#[test]
fn the_default_and_a_missing_key_are_not_installed() {
    assert_eq!(GameCapabilities::default().setup, SetupStatus::NotInstalled);
    let caps: GameCapabilities = serde_json::from_str(r#"{"canPlay":true}"#).unwrap();
    assert_eq!(caps.setup, SetupStatus::NotInstalled);
    assert!(caps.can_play);
}
