use super::*;
use crate::test_support::{at, game};

fn entry(game_id: Uuid, save_id: &str, parent: Option<&str>, second: u32) -> SaveLineageEntry {
    SaveLineageEntry {
        game_id,
        provider: "local".into(),
        save_id: save_id.into(),
        parent_save_id: parent.map(str::to_owned),
        device_id: Some("pc".into()),
        saved_at: at(second),
        recorded_at: at(second),
        note: None,
        ..Default::default()
    }
}

#[test]
fn appends_unless_the_head_already_has_the_save() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let first = entry(id, "a", None, 1);
    let second = entry(id, "b", Some("a"), 2);

    assert!(store.append_save(&first).unwrap());
    assert!(!store.append_save(&first).unwrap());
    assert!(store.append_save(&second).unwrap());

    assert_eq!(store.save_head(id).unwrap(), Some(second.clone()));
    assert_eq!(store.save_history(id, 10).unwrap(), [second, first]);
}

#[test]
fn each_device_has_its_own_head() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let mine = entry(id, "a", None, 1);
    let other = SaveLineageEntry {
        device_id: Some("deck".into()),
        ..entry(id, "b", None, 2)
    };
    assert!(store.append_save(&mine).unwrap());
    assert!(store.append_save(&other).unwrap());

    assert!(!store.append_save(&mine).unwrap());
    assert_eq!(
        store.save_head_for_device(id, Some("pc")).unwrap(),
        Some(mine)
    );
    assert_eq!(store.save_entry(id, "b").unwrap(), Some(other));
    assert_eq!(store.save_head_for_device(id, None).unwrap(), None);
}

#[test]
fn a_label_names_every_entry_of_a_save_and_outlasts_a_restore() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let sized = SaveLineageEntry {
        size_bytes: Some(9),
        conflict: true,
        ..entry(id, "a", None, 1)
    };
    store.append_save(&sized).unwrap();
    assert_eq!(store.save_head(id).unwrap(), Some(sized));

    store.set_save_label(id, "a", Some("boss")).unwrap();
    store.append_save(&entry(id, "b", Some("a"), 2)).unwrap();
    store.append_save(&entry(id, "a", Some("b"), 3)).unwrap();
    let labels = || -> Vec<Option<String>> {
        let history = store.save_history(id, 10).unwrap();
        history.into_iter().map(|e| e.label).collect()
    };
    let boss = Some("boss".to_owned());
    assert_eq!(labels(), [boss.clone(), None, boss]);

    store.set_save_label(id, "a", None).unwrap();
    assert_eq!(labels(), [None, None, None]);
    assert!(matches!(
        store.set_save_label(id, "missing", Some("x")),
        Err(StoreError::NotFound { entity: "save", .. })
    ));
}

#[test]
fn a_reason_is_set_carried_and_cleared() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    store.append_save(&entry(id, "a", None, 1)).unwrap();
    store.set_save_reason(id, "a", Some("preUpdate")).unwrap();
    store.append_save(&entry(id, "b", Some("a"), 2)).unwrap();
    store.append_save(&entry(id, "a", Some("b"), 3)).unwrap();

    let reasons: Vec<Option<String>> = store
        .save_history(id, 10)
        .unwrap()
        .into_iter()
        .map(|e| e.reason)
        .collect();
    let pre = Some("preUpdate".to_owned());
    assert_eq!(reasons, [pre.clone(), None, pre]);

    store.set_save_reason(id, "a", None).unwrap();
    assert_eq!(store.save_entry(id, "a").unwrap().unwrap().reason, None);
    assert!(matches!(
        store.set_save_reason(id, "missing", Some("x")),
        Err(StoreError::NotFound { entity: "save", .. })
    ));
}

#[test]
fn lineage_needs_a_game() {
    let store = Store::open_in_memory().unwrap();
    assert!(
        store
            .append_save(&entry(Uuid::new_v4(), "a", None, 1))
            .is_err()
    );
}
