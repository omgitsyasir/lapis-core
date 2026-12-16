use std::collections::BTreeSet;

use super::keys;
use crate::compare::check_headings;
use crate::headings::{Scope, parse};
use crate::syntax::parse_source;

const REGISTRY: &str = r#"
pub const A_KEY: FixedSetting = fixed("engine.deviceId", "o", "String", "d");
pub const B_PREFIX: PrefixSetting = prefix("launch.run.", "o", "RunRecord", "d");
pub const NEW_KEY: FixedSetting = fixed("host.language", "o", "String", "d");
pub const ALL_SETTINGS: &[&SettingSpec] = &[&A_KEY.0, &B_PREFIX.0, &NEW_KEY.0];
const fn fixed(name: &'static str) -> FixedSetting { todo!() }
"#;

fn expected(source: &str) -> BTreeSet<String> {
    keys(&parse_source("t", source).unwrap()).unwrap()
}

#[test]
fn fixed_keys_and_prefixes_are_named_as_documented() {
    let names: Vec<_> = expected(REGISTRY).into_iter().collect();
    assert_eq!(names, ["engine.deviceId", "host.language", "launch.run.*"]);
}

#[test]
fn a_key_the_doc_lacks_is_missing_and_fails() {
    let doc =
        "## Settings keys\n### engine.deviceId\n### launch.run.*\n## Other\n### host.language\n";
    let diff = check_headings(
        &expected(REGISTRY),
        &parse(doc),
        Scope::Section("Settings keys"),
    );
    assert_eq!(diff.missing, ["host.language"]);
    assert!(diff.failed());
}

#[test]
fn a_documented_key_that_is_gone_is_stale() {
    let doc =
        "## Settings keys\n### engine.deviceId\n### host.language\n### launch.run.*\n### old.key\n";
    let diff = check_headings(
        &expected(REGISTRY),
        &parse(doc),
        Scope::Section("Settings keys"),
    );
    assert_eq!(diff.stale, ["old.key"]);
    assert!(diff.missing.is_empty());
    assert!(diff.failed());
}

#[test]
fn a_registry_without_specs_is_an_error() {
    let file = parse_source("t", "pub const X: u32 = 1;").unwrap();
    assert!(keys(&file).is_err());
}
