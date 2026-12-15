use std::path::PathBuf;

use super::*;

#[test]
fn a_save_that_changed_while_copied_is_tried_again() {
    let saves = |error| passing(&LaunchError::Saves(error));
    let slot = PathBuf::from("slot");
    assert!(saves(SavesError::SaveChanged(slot.clone())));
    assert!(!saves(SavesError::SymlinkInPath(slot)));
}
