use serde_json::json;

use super::*;

fn schema() -> Value {
    json!({"type": "object", "required": ["bucket"], "properties": {
        "bucket": {"type": "string"},
        "key": {"type": "string", "format": "secret"}
    }})
}

#[test]
fn secrets_are_split_off_and_the_rest_is_stored() {
    let config = json!({"bucket": "b", "key": "s3cret"});
    let (stored, changes) = check_instance(&schema(), &config).unwrap();
    assert_eq!(stored, json!({"bucket": "b"}));
    assert_eq!(changes, [("/key".to_owned(), Some("s3cret".to_owned()))]);
}

#[test]
fn problems_are_reduced_to_their_pointers() {
    assert_eq!(
        check_instance(&schema(), &json!({})).unwrap_err(),
        ["/bucket"]
    );
    assert_eq!(
        check_instance(&schema(), &json!({"bucket": 3})).unwrap_err(),
        ["/bucket"]
    );
    assert_eq!(check_instance(&schema(), &json!([])).unwrap_err(), ["/"]);
}

#[test]
fn a_name_is_trimmed_and_checked_and_defaults_to_the_display_name() {
    assert_eq!(check_name(Some("  Home  "), "X").unwrap(), "Home");
    assert!(check_name(Some("  "), "X").is_err());
    assert!(check_name(Some(&"a".repeat(129)), "X").is_err());
    assert!(check_name(Some("a\nb"), "X").is_err());
    assert_eq!(check_name(None, "Depot Sync").unwrap(), "Depot Sync");
    let long = "é".repeat(100);
    assert!(check_name(None, &long).unwrap().len() <= 128);
}

#[test]
fn datasets_are_a_non_empty_subset_in_canonical_order() {
    let allowed = [Dataset::Library, Dataset::Saves, Dataset::Playtime];
    let got = check_datasets(
        &[Dataset::Saves, Dataset::Library, Dataset::Saves],
        &allowed,
    );
    assert_eq!(got.unwrap(), [Dataset::Library, Dataset::Saves]);
    assert!(check_datasets(&[], &allowed).is_err());
    assert!(check_datasets(&[Dataset::History], &allowed).is_err());
}
