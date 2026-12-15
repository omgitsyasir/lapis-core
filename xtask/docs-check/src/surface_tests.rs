use std::collections::BTreeSet;

use super::{dtos, engine_methods, events, wire_names};
use crate::syntax::parse_source;

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn only_public_methods_of_lapis_engine_count() {
    let file = parse_source(
        "t",
        r#"
        impl LapisEngine {
            pub fn games(&self) {}
            pub async fn install(&self) {}
            pub(crate) fn inner(&self) {}
            fn private(&self) {}
            #[cfg(test)] pub fn only_in_tests(&self) {}
        }
        impl crate::LapisEngine {
            #[cfg(unix)] pub fn twin(&self) {}
            #[cfg(windows)] pub fn twin(&self) {}
        }
        impl Other { pub fn not_engine(&self) {} }
        impl Clone for LapisEngine { fn clone(&self) -> Self { todo!() } }
        #[cfg(test)] mod t { impl LapisEngine { pub fn hidden(&self) {} } }
        mod inner { impl LapisEngine { pub fn nested(&self) {} } }
        "#,
    )
    .unwrap();
    let mut out = BTreeSet::new();
    engine_methods(&file, &mut out);
    assert_eq!(out, set(&["games", "install", "nested", "twin"]));
}

#[test]
fn events_follow_camel_case_and_renames() {
    let file = parse_source(
        "t",
        r#"
        #[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
        pub enum EngineEvent {
            TransferChanged { job: u32 },
            ShutDown,
            #[serde(rename = "custom.name")]
            Renamed,
        }
        "#,
    )
    .unwrap();
    assert_eq!(
        events(&file).unwrap(),
        set(&["custom.name", "shutDown", "transferChanged"])
    );
}

#[test]
fn events_without_camel_case_fail_loudly() {
    let none = parse_source("t", "pub enum EngineEvent { A }").unwrap();
    assert!(events(&none).is_err());
    let snake = parse_source(
        "t",
        r#"#[serde(rename_all = "snake_case")] pub enum EngineEvent { A }"#,
    )
    .unwrap();
    assert!(events(&snake).is_err());
    let missing = parse_source("t", "pub enum Other { A }").unwrap();
    assert!(events(&missing).is_err());
}

#[test]
fn dtos_are_public_structs_and_enums() {
    let file = parse_source(
        "t",
        r#"
        pub struct GameDto;
        pub enum Kind { A }
        pub(crate) struct Hidden;
        struct Private;
        pub type Alias = u32;
        #[cfg(test)] pub struct TestOnly;
        "#,
    )
    .unwrap();
    let mut out = BTreeSet::new();
    dtos(&file, &mut out);
    assert_eq!(out, set(&["GameDto", "Kind"]));
}

#[test]
fn ipc_variants_become_wire_names() {
    let file = parse_source(
        "t",
        r#"
        pub enum ClientMessage { Hello { token: u8 }, UserIdentity(u8), SuspendRequest { p: u8 } }
        pub enum Notification { AchievementUnlocked { a: u8 }, Suspended, Resumed }
        "#,
    )
    .unwrap();
    assert_eq!(
        wire_names(&file, "ClientMessage").unwrap(),
        set(&["hello", "suspendRequest", "userIdentity"])
    );
    assert_eq!(
        wire_names(&file, "Notification").unwrap(),
        set(&["achievementUnlocked", "resumed", "suspended"])
    );
}
