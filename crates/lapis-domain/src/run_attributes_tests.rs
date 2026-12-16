use std::collections::BTreeMap;

use super::*;

fn map(pairs: &[(&str, &str)]) -> RunAttributes {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn changes(pairs: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned)))
        .collect()
}

#[test]
fn keys_follow_the_pattern() {
    let long_ok = format!("a{}", "b".repeat(63));
    let long_bad = format!("a{}", "b".repeat(64));
    for ok in ["a", "aB.c9", long_ok.as_str()] {
        assert!(is_run_attribute_key(ok), "{ok}");
    }
    for bad in [
        "",
        "Private",
        "9a",
        "a_b",
        "a-b",
        "a/b",
        "aé",
        ".a",
        long_bad.as_str(),
    ] {
        assert!(!is_run_attribute_key(bad), "{bad}");
    }
}

#[test]
fn a_value_of_256_bytes_is_the_longest() {
    let ok = map(&[("a", &"x".repeat(256))]);
    assert_eq!(check_run_attributes(&ok), Ok(()));
    let bad = map(&[("a", &"x".repeat(257))]);
    let error = check_run_attributes(&bad).unwrap_err();
    assert_eq!(
        error.problems,
        vec![("a".to_owned(), RunAttributeFault::ValueTooLong)]
    );
}

#[test]
fn a_launch_map_of_33_is_too_many_and_32_is_fine() {
    let many =
        |n: usize| -> RunAttributes { (0..n).map(|i| (format!("k{i}"), "v".to_owned())).collect() };
    assert_eq!(check_run_attributes(&many(32)), Ok(()));
    let error = check_run_attributes(&many(33)).unwrap_err();
    assert!(
        error
            .problems
            .iter()
            .all(|(_, f)| *f == RunAttributeFault::TooMany)
    );
}

#[test]
fn the_33rd_attribute_names_only_the_added_keys() {
    let current: RunAttributes = (0..32).map(|i| (format!("k{i}"), "v".to_owned())).collect();
    let error =
        apply_run_attribute_changes(&current, &changes(&[("extra", Some("1"))])).unwrap_err();
    assert_eq!(
        error.problems,
        vec![("extra".to_owned(), RunAttributeFault::TooMany)]
    );
    // Replacing a key at 32, or swapping one for another, stays within the limit.
    let same = apply_run_attribute_changes(&current, &changes(&[("k1", Some("2"))]));
    assert!(matches!(same, Ok(Some(_))));
    let swap =
        apply_run_attribute_changes(&current, &changes(&[("k1", None), ("extra", Some("1"))]));
    assert!(matches!(swap, Ok(Some(_))));
}

#[test]
fn a_change_that_alters_nothing_is_none() {
    let current = map(&[("a", "1")]);
    assert_eq!(
        apply_run_attribute_changes(&current, &changes(&[("b", None)])),
        Ok(None)
    );
    assert_eq!(
        apply_run_attribute_changes(&current, &changes(&[("a", Some("1"))])),
        Ok(None)
    );
    assert_eq!(
        apply_run_attribute_changes(&current, &changes(&[])),
        Ok(None)
    );
}

#[test]
fn null_removes_a_value_and_a_set_changes_it() {
    let current = map(&[("a", "1"), ("b", "2")]);
    let next = apply_run_attribute_changes(&current, &changes(&[("a", None), ("b", Some("3"))]))
        .unwrap()
        .unwrap();
    assert_eq!(next, map(&[("b", "3")]));
}

#[test]
fn a_null_for_a_bad_key_is_still_a_key_fault() {
    let error = apply_run_attribute_changes(&map(&[]), &changes(&[("Bad", None)])).unwrap_err();
    assert_eq!(
        error.problems,
        vec![("Bad".to_owned(), RunAttributeFault::Key)]
    );
}

#[test]
fn only_the_exact_text_true_is_private() {
    assert!(is_private(&map(&[("private", "true")])));
    for value in ["True", "1", "false", "true ", ""] {
        assert!(!is_private(&map(&[("private", value)])), "{value}");
    }
    assert!(!is_private(&map(&[])));
}

#[test]
fn paths_escape_tilde_and_slash() {
    let error = InvalidRunAttributes {
        problems: vec![
            ("a/b".to_owned(), RunAttributeFault::Key),
            ("c~d".to_owned(), RunAttributeFault::Key),
        ],
    };
    assert_eq!(
        error.paths("/attributes"),
        ["/attributes/a~1b", "/attributes/c~0d"]
    );
    assert_eq!(error.paths(""), ["/a~1b", "/c~0d"]);
}

#[test]
fn the_message_never_holds_a_key_or_a_value() {
    let sentinel = "SENTINEL-key";
    let mut attributes = map(&[("ok", "SENTINEL-value")]);
    attributes.insert(sentinel.to_owned(), "SENTINEL-value".to_owned());
    let error = check_run_attributes(&attributes).unwrap_err();
    let text = error.to_string();
    assert_eq!(text, "1 run attribute(s) are invalid");
    assert!(!text.contains("SENTINEL"));
}
