use std::collections::BTreeSet;

use super::{collect, is_code};
use crate::syntax::parse_source;

fn codes(source: &str) -> BTreeSet<String> {
    let file = parse_source("t", source).unwrap();
    let mut out = BTreeSet::new();
    collect(&file, &mut out);
    out
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn the_matcher_follows_the_rule() {
    assert!(is_code("game.notFound"));
    assert!(is_code("ipc.runOver"));
    assert!(!is_code("game.exe"));
    assert!(!is_code("engine.lock"));
    assert!(!is_code("tree.json"));
    assert!(!is_code("games.state"));
    assert!(!is_code("diagnostics.source"));
    assert!(!is_code("game.NotFound"));
    assert!(is_code("overlay.strip_incomplete"));
    assert!(is_code("commit.half_applied"));
    assert!(is_code("wiki.notFound"));
    assert!(is_code("staging.io"));
    assert!(is_code("destination.occupied"));
    assert!(!is_code("game._x"));
    assert!(!is_code("game.a.b"));
    assert!(!is_code("game."));
    assert!(!is_code("internal"));
    assert!(is_code("rules.tooWide"));
    assert!(is_code("achievements.unknownFormat"));
    assert!(!is_code("achievements.json"));
    assert!(!is_code("achievements.ini"));
}

#[test]
fn literals_in_code_are_found() {
    let found = codes(
        r#"
        const NOT_FOUND: &str = "game.notFound";
        fn f(x: u8) -> &'static str {
            match x { 0 => "ipc.runOver", 1 => "game.exe", _ => "games.state" }
        }
        struct S { code: &'static str }
        fn g() -> S { S { code: "transfer.failed" } }
        "#,
    );
    assert_eq!(
        found,
        set(&["game.notFound", "ipc.runOver", "transfer.failed"])
    );
}

#[test]
fn settings_key_consts_are_skipped() {
    let found = codes(
        r#"
        const DEVICE_ID_KEY: &str = "engine.deviceId";
        static RUN_PREFIX: &str = "launch.runState";
        impl X { const SETTINGS_KEY: &'static str = "processor.settings"; }
        "#,
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn cfg_test_literals_are_skipped() {
    let found = codes(
        r#"
        #[cfg(test)] mod t { fn f() -> &'static str { "game.fromTest" } }
        #[cfg(test)] fn helper() -> &'static str { "game.helper" }
        impl X { #[cfg(test)] fn h() -> &'static str { "game.inImpl" } }
        "#,
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn macro_token_literals_are_found() {
    let found = codes(
        r#"
        fn f(code: &str) -> bool {
            let _ = format!("{}", "launch.blocked");
            matches!(code, "saves.conflict" | "media.missing")
        }
        "#,
    );
    assert_eq!(
        found,
        set(&["launch.blocked", "media.missing", "saves.conflict"])
    );
}

#[test]
fn attributes_and_doc_comments_are_skipped() {
    let found = codes(
        r#"
        /// Returns "game.documented".
        #[serde(rename = "game.renamed")]
        struct S;
        "#,
    );
    assert!(found.is_empty(), "{found:?}");
}
