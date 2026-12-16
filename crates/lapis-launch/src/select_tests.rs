use lapis_domain::{CanonicalId, DlcEntry, GameVersion, assign_action_ids};

use super::*;

fn action(name: &str) -> LaunchAction {
    LaunchAction {
        name: name.to_owned(),
        ..Default::default()
    }
}

fn game(mut actions: Vec<LaunchAction>) -> GameEntity {
    assign_action_ids(&mut actions);
    let mut game = GameEntity::new(CanonicalId::steam(70), "Game");
    game.actions = actions;
    game
}

/// The chosen action's id or ROM's path, else the error.
fn chosen(game: &GameEntity, wanted: Option<&str>, host: Os, arch: Arch) -> String {
    let request = LaunchRequest {
        action: wanted.map(str::to_owned),
        ..Default::default()
    };
    match choose(game, &request, host, arch) {
        Ok(Choice::Action(a)) => a.id.clone(),
        Ok(Choice::Rom(r)) => r.path.clone(),
        Err(e) => e.to_string(),
    }
}

fn auto(game: &GameEntity, arch: Arch) -> String {
    chosen(game, None, Os::Windows, arch)
}

fn named(game: &GameEntity, wanted: &str) -> String {
    chosen(game, Some(wanted), Os::Windows, Arch::X64)
}

#[test]
fn old_actions_choose_the_primary_for_this_host_then_the_first_disc() {
    let mut linux = LaunchAction::primary("Play", "game");
    linux.os = vec![Os::Linux];
    let mut game = game(vec![linux, action("Setup")]);

    assert_eq!(chosen(&game, None, Os::Linux, Arch::X64), "play");
    assert_eq!(auto(&game, Arch::X64), "setup");
    game.actions.push(LaunchAction::primary("Main", "game.exe"));
    assign_action_ids(&mut game.actions);
    assert_eq!(auto(&game, Arch::X64), "main");

    game.actions.clear();
    let mut second = RomEntry::new("a.cue", "psx");
    second.disc_number = Some(2);
    let mut first = RomEntry::new("b.cue", "psx");
    first.disc_number = Some(1);
    game.roms = vec![second, first];
    assert_eq!(auto(&game, Arch::X64), "b.cue");
}

#[test]
fn only_game_actions_are_chosen_automatically() {
    let mut editor = action("Editor");
    editor.kind = ActionKind::Editor;
    editor.is_primary = true;
    let mut game = game(vec![editor, action("Play")]);

    assert_eq!(auto(&game, Arch::X64), "play");
    assert_eq!(named(&game, "editor"), "editor");

    game.actions.pop();
    assert_eq!(auto(&game, Arch::X64), "the game has nothing to run");
}

#[test]
fn another_branch_is_passed_over_and_the_installed_one_preferred() {
    let mut beta = action("Beta");
    beta.branch = Some("beta".into());
    let mut game = game(vec![action("Play"), beta]);

    assert_eq!(auto(&game, Arch::X64), "play");
    assert_eq!(named(&game, "beta"), "beta");

    game.version = Some(GameVersion {
        branch: Some("beta".into()),
        ..Default::default()
    });
    assert_eq!(auto(&game, Arch::X64), "beta");
}

#[test]
fn the_architecture_must_fit_and_the_closest_wins() {
    let built_for = |name: &str, arch| {
        let mut a = action(name);
        a.arch = Some(arch);
        a
    };
    let mut game = game(vec![
        built_for("Old", Arch::X86),
        built_for("New", Arch::X64),
        built_for("Arm", Arch::Arm64),
    ]);

    assert_eq!(auto(&game, Arch::X64), "new");
    assert_eq!(auto(&game, Arch::X86), "old");
    assert_eq!(auto(&game, Arch::Arm64), "arm");
    game.actions.pop();
    assert_eq!(auto(&game, Arch::Arm64), "new");

    game.actions.truncate(1);
    game.actions[0].arch = Some(Arch::Arm64);
    assert_eq!(auto(&game, Arch::X64), "the game has nothing to run");
    assert_eq!(named(&game, "old"), "old");
}

#[test]
fn a_name_shared_by_actions_takes_the_best_and_ids_reach_each() {
    let mut old = action("Play");
    old.arch = Some(Arch::X86);
    old.is_primary = true;
    let mut new = action("Play");
    new.arch = Some(Arch::X64);
    let game = game(vec![old, new]);

    assert_eq!(named(&game, "Play"), "play-2");
    assert_eq!(named(&game, "play"), "play");
    assert_eq!(named(&game, "play-2"), "play-2");
    assert_eq!(auto(&game, Arch::X64), "play");
}

#[test]
fn unowned_dlc_is_skipped_automatically_and_refused_by_name() {
    let dlc = CanonicalId::steam(71);
    let mut extra = action("Extra");
    extra.is_primary = true;
    extra.requires_dlc = Some(dlc.clone());
    let mut game = game(vec![extra, action("Play")]);
    game.dlc = vec![DlcEntry {
        canonical_id: Some(dlc),
        name: "Extra".into(),
        ..Default::default()
    }];

    assert_eq!(auto(&game, Arch::X64), "play");
    assert_eq!(named(&game, "extra"), "'Extra' needs the DLC steam:71");
    assert_eq!(
        named(&game, "other"),
        "the game has no action 'other' for this device"
    );

    game.dlc[0].owned = true;
    assert_eq!(auto(&game, Arch::X64), "extra");
    assert_eq!(named(&game, "extra"), "extra");
}

#[test]
fn a_pending_action_is_refused_by_name_and_skipped_automatically() {
    let mut received = action("Play");
    received.is_primary = true;
    received.pending = true;
    let mut game = game(vec![received, action("Setup")]);

    let wanted = "action 'play' is waiting to be accepted on this device";
    assert_eq!(named(&game, "play"), wanted);
    assert_eq!(named(&game, "Play"), wanted);
    // The primary would have won, but it is not this device's to run yet.
    assert_eq!(auto(&game, Arch::X64), "setup");

    game.actions[0].pending = false;
    assert_eq!(auto(&game, Arch::X64), "play");
    assert_eq!(named(&game, "play"), "play");
}

#[test]
fn only_pending_actions_means_pending_not_nothing_to_run() {
    let mut received = action("Play");
    received.pending = true;
    let mut game = game(vec![received]);

    let wanted = "action 'play' is waiting to be accepted on this device";
    assert_eq!(auto(&game, Arch::X64), wanted);

    // A disc is still something to run.
    game.roms = vec![RomEntry::new("a.cue", "psx")];
    assert_eq!(auto(&game, Arch::X64), "a.cue");

    // A name shared with an accepted action reaches the accepted one.
    let mut accepted = action("Play");
    accepted.arch = Some(Arch::X86);
    game.actions.push(accepted);
    assign_action_ids(&mut game.actions);
    assert_eq!(named(&game, "Play"), "play-2");
}

#[test]
fn saves_are_located_through_a_pending_action_too() {
    let mut received = action("Play");
    received.pending = true;
    let game = game(vec![received]);
    let request = LaunchRequest::default();

    let found = choose_for_saves(&game, &request, Os::Windows, Arch::X64).unwrap();
    assert!(matches!(found, Choice::Action(a) if a.id == "play"));
}
