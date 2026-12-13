#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::fs;
use std::process::Output;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use support::*;

fn decode(text: &str) -> Vec<u8> {
    STANDARD.decode(text).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Neither stream holds the seed in any spelling.
fn assert_no_seed(output: &Output, seed_b64: &str, raw: &[u8]) {
    for text in [stdout(output), stderr(output)] {
        assert!(!text.contains(seed_b64), "{text}");
        assert!(!text.contains(&hex(raw)), "{text}");
        assert!(!text.contains(seed_b64.trim_end_matches('=')), "{text}");
    }
}

#[test]
fn every_command_works_and_keeps_the_seed_to_itself() {
    let dir = tempfile::tempdir().unwrap();
    let seed = seed_b64(&SEED);
    let public = public_key(&SEED);

    let keyfile = dir.path().join("publisher.key");
    let made = run(&["keygen", "--out", &path(&keyfile)], None);
    assert!(made.status.success(), "{}", stderr(&made));
    let generated = fs::read_to_string(&keyfile).unwrap();
    let raw = decode(generated.trim());
    assert_no_seed(&made, generated.trim(), &raw);

    let root = staging(dir.path());
    let packed = pack(dir.path(), &root, &[], "linux", "out");
    assert!(packed.status.success(), "{}", stderr(&packed));
    assert_no_seed(&packed, &seed, &SEED);

    let zip = zip_path(&dir.path().join("out"), "linux");
    let checked = verify(&zip, &["--publisher-key", &public]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert_no_seed(&checked, &seed, &SEED);

    let by_key = run(&["fingerprint", "--publisher-key", &public], None);
    assert!(by_key.status.success(), "{}", stderr(&by_key));
    let json = path(&dir.path().join("template.json"));
    fs::write(
        &json,
        serde_json::json!({ "publisherKey": public }).to_string(),
    )
    .unwrap();
    let by_manifest = run(&["fingerprint", "--manifest", &json], None);
    assert_eq!(
        field(&by_key, "fingerprint"),
        field(&by_manifest, "fingerprint")
    );
    assert_eq!(field(&by_key, "fingerprint"), field(&packed, "fingerprint"));
    assert_no_seed(&by_key, &seed, &SEED);
}

#[test]
fn a_bad_seed_is_named_but_never_echoed() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let manifest = template(dir.path(), &[], ENTRY);
    let out = dir.path().join("out");
    for bad in ["not-base64-secret-value!", "c2hvcnQ=", ""] {
        let output = pack_with(&manifest, &root, "linux", &out, bad, &[]);
        assert_eq!(output.status.code(), Some(1));
        let error = stderr(&output);
        assert!(error.contains("LAPIS_SIGNING_KEY"), "{error}");
        assert!(bad.is_empty() || !error.contains(bad), "{error}");
    }
    let missing = run(
        &[
            "pack",
            "--manifest",
            &path(&manifest),
            "--platform",
            "linux",
            "--root",
            &path(&root),
            "--out",
            &path(&out),
        ],
        None,
    );
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("LAPIS_SIGNING_KEY is not set"));
}

#[test]
fn failures_leave_the_seed_out_too() {
    let dir = tempfile::tempdir().unwrap();
    let seed = seed_b64(&SEED);
    let root = staging(dir.path());
    let manifest = template(dir.path(), &[], "bin/missing");
    let output = pack_with(
        &manifest,
        &root,
        "linux",
        &dir.path().join("out"),
        &seed,
        &[],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_no_seed(&output, &seed, &SEED);

    let bad = run(&["fingerprint", "--publisher-key", "nope"], Some(&seed));
    assert_eq!(bad.status.code(), Some(1));
    assert_no_seed(&bad, &seed, &SEED);
}

#[test]
fn usage_errors_exit_2() {
    let seed = seed_b64(&SEED);
    for args in [
        &[][..],
        &["frobnicate"],
        &["keygen"],
        &["keygen", "--out"],
        &["keygen", "--out", "a", "--out", "b"],
        &["keygen", "--out", "a", "--bogus", "x"],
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
        &["verify", "--zip", "z", "--platform", "amiga"],
        &["fingerprint"],
        &["fingerprint", "--publisher-key", "a", "--manifest", "b"],
    ] {
        let output = run(args, Some(&seed));
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).starts_with("error: "), "{args:?}");
        assert_no_seed(&output, &seed, &SEED);
    }
}

#[test]
fn help_succeeds_and_a_failed_verify_exits_1() {
    let help = run(&["--help"], None);
    assert!(help.status.success());
    assert!(stdout(&help).contains("usage:"));

    let dir = tempfile::tempdir().unwrap();
    let missing = verify(&dir.path().join("none.zip"), &["--platform", "linux"]);
    assert_eq!(missing.status.code(), Some(1));
}
