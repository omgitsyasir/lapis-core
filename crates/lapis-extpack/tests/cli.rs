#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use support::*;

#[test]
fn pack_and_verify_work_without_a_signing_key() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let packed = pack(dir.path(), &root, &[], "linux", "out");
    assert!(packed.status.success(), "{}", stderr(&packed));

    let zip = zip_path(&dir.path().join("out"), "linux");
    let checked = verify(&zip, &[]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert_eq!(field(&checked, "ok"), "test.ext 0.0.1 linux");
}

#[test]
fn the_removed_commands_are_unknown() {
    for args in [
        &["keygen"][..],
        &["keygen", "--out", "a"],
        &["fingerprint"],
        &["fingerprint", "--manifest", "m"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).contains("unknown command"), "{args:?}");
    }
    let output = run(&["verify", "--zip", "z", "--publisher-key", "k"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("unexpected argument"));
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &[][..],
        &["frobnicate"],
        &["pack", "--platform", "linux"],
        &[
            "pack",
            "--manifest",
            "m",
            "--platform",
            "beos",
            "--root",
            "r",
            "--out",
            "o",
        ],
        &["verify"],
        &["verify", "--zip", "z", "--zip", "y"],
        &["verify", "--zip", "z", "--platform", "amiga"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).starts_with("error: "), "{args:?}");
    }
}

#[test]
fn help_succeeds_and_a_failed_verify_exits_1() {
    let help = run(&["--help"]);
    assert!(help.status.success());
    let text = stdout(&help);
    assert!(text.contains("usage:"));
    assert!(!text.contains("LAPIS_SIGNING_KEY") && !text.contains("--publisher-key"));

    let dir = tempfile::tempdir().unwrap();
    let missing = verify(&dir.path().join("none.zip"), &["--platform", "linux"]);
    assert_eq!(missing.status.code(), Some(1));
}
