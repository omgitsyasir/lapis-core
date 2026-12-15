use std::collections::BTreeMap;

use serde_json::Number;

use super::*;
use crate::test_support::{at, game};

fn stats(entries: &[(&str, &str)]) -> BTreeMap<String, Number> {
    let number = |text: &str| serde_json::from_str::<Number>(text).unwrap();
    entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), number(value)))
        .collect()
}

#[test]
fn the_newest_value_is_kept_and_integers_stay_integers() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .upsert_stats(
            id,
            "steam",
            &stats(&[("kills", "3"), ("ratio", "0.5")]),
            at(1),
        )
        .unwrap();
    store
        .upsert_stats(id, "steam", &stats(&[("kills", "7")]), at(2))
        .unwrap();
    store
        .upsert_stats(id, "gog", &stats(&[("kills", "-1")]), at(3))
        .unwrap();

    let held = store.game_stats(id).unwrap();
    let shown: Vec<_> = held
        .iter()
        .map(|s| (s.platform.as_str(), s.name.as_str(), s.value.to_string()))
        .collect();
    assert_eq!(
        shown,
        [
            ("gog", "kills", "-1".to_owned()),
            ("steam", "kills", "7".to_owned()),
            ("steam", "ratio", "0.5".to_owned()),
        ]
    );
    assert!(held[1].value.is_u64());
    assert_eq!(held[1].updated_at, at(2));
    assert_eq!(held[2].updated_at, at(1));
}

#[test]
fn a_platform_holds_so_many_names_and_no_more() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let names: Vec<String> = (0..MAX_STAT_NAMES).map(|n| n.to_string()).collect();
    let all: BTreeMap<String, Number> = names.iter().map(|n| (n.clone(), 1.into())).collect();
    store.upsert_stats(id, "steam", &all, at(1)).unwrap();

    let one_more = stats(&[("new", "1"), ("0", "2")]);
    let refused = store.upsert_stats(id, "steam", &one_more, at(2));
    assert!(matches!(refused, Err(StoreError::TooManyStats { .. })));
    // All or none: the known name kept its value.
    let held = store.game_stats(id).unwrap();
    assert_eq!(held.len(), MAX_STAT_NAMES);
    assert!(held.iter().all(|s| s.value.to_string() == "1"));

    store
        .upsert_stats(id, "steam", &stats(&[("0", "2")]), at(2))
        .unwrap();
    store.upsert_stats(id, "gog", &one_more, at(2)).unwrap();
}

#[test]
fn an_unknown_game_has_no_stats() {
    let store = Store::open_in_memory().unwrap();
    let refused = store.upsert_stats(Uuid::new_v4(), "steam", &stats(&[("a", "1")]), at(1));
    assert!(matches!(
        refused,
        Err(StoreError::NotFound { entity: "game", .. })
    ));
    assert!(store.game_stats(Uuid::new_v4()).unwrap().is_empty());
}
