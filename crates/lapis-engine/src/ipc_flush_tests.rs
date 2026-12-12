use std::path::PathBuf;

use super::*;

#[test]
fn a_save_that_changed_while_copied_is_tried_again() {
    let saves = |error| passing(&LaunchError::Saves(error));
    let slot = PathBuf::from("slot");
    assert!(saves(SavesError::SaveChanged(slot.clone())));
    assert!(!saves(SavesError::SymlinkInPath(slot)));
}

#[test]
fn a_run_may_use_so_many_names_and_no_more() {
    let runs = Runs::new(Duration::ZERO);
    let game = Uuid::new_v4();
    let token = Token::new("first");
    for n in 0..MAX_NAMES {
        assert!(runs.admit_name(game, &token, &n.to_string()), "{n}");
    }
    assert!(!runs.admit_name(game, &token, "one more"));
    // A name it has still counts, and other games and later runs start afresh.
    assert!(runs.admit_name(game, &token, "0"));
    assert!(runs.admit_name(Uuid::new_v4(), &token, "one more"));
    assert!(runs.admit_name(game, &Token::new("second"), "one more"));
}
