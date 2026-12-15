use super::{camel, is_cfg_test, parse_source, serde_value};

fn item_attrs(source: &str) -> Vec<syn::Attribute> {
    let file = parse_source("test", source).unwrap();
    match &file.items[0] {
        syn::Item::Mod(item) => item.attrs.clone(),
        syn::Item::Enum(item) => item.attrs.clone(),
        _ => panic!("unexpected item"),
    }
}

#[test]
fn cfg_test_forms_are_recognised() {
    assert!(is_cfg_test(&item_attrs("#[cfg(test)] mod t {}")));
    assert!(is_cfg_test(&item_attrs("#[cfg(all(test, unix))] mod t {}")));
    assert!(is_cfg_test(&item_attrs(
        "#[cfg(any(windows, test))] mod t {}"
    )));
    assert!(!is_cfg_test(&item_attrs("#[cfg(not(test))] mod t {}")));
    assert!(!is_cfg_test(&item_attrs("#[cfg(unix)] mod t {}")));
    assert!(!is_cfg_test(&item_attrs("mod t {}")));
}

#[test]
fn serde_values_are_read_among_other_keys() {
    let attrs = item_attrs(
        r#"#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "snake_case")] enum E {}"#,
    );
    assert_eq!(
        serde_value(&attrs, "rename_all").as_deref(),
        Some("camelCase")
    );
    assert_eq!(serde_value(&attrs, "tag").as_deref(), Some("type"));
    assert_eq!(serde_value(&attrs, "rename"), None);
}

#[test]
fn camel_lowers_only_the_first_char() {
    assert_eq!(camel("TransferChanged"), "transferChanged");
    assert_eq!(camel("ShutDown"), "shutDown");
    assert_eq!(camel(""), "");
}
