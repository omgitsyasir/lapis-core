use lapis_domain::{ArtworkImage, ArtworkKind};

use super::*;
use crate::UninstallFinish;
use crate::test_support::{at, game};

fn stored(store: &Store) -> Uuid {
    store.upsert_game(&game(70)).unwrap()
}

fn defined(api_name: &str) -> AchievementDefinition {
    AchievementDefinition {
        api_name: api_name.to_owned(),
        name: format!("Name of {api_name}"),
        ..Default::default()
    }
}

fn unlocked(second: u32) -> AchievementProgress {
    AchievementProgress {
        unlocked_at: Some(at(second)),
        ..Default::default()
    }
}

fn counted(current: u32, max: u32) -> AchievementProgress {
    AchievementProgress {
        current: Some(current),
        max: Some(max),
        ..Default::default()
    }
}

fn record(store: &Store, id: Uuid, device: &str, report: AchievementProgress) -> Recorded {
    store.record_achievement(id, "A", device, &report).unwrap()
}

fn rows(store: &Store, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    store.lock().query_row(&sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn any_order_of_reports_from_two_devices_stores_the_same() {
    let reports = [
        ("pc", unlocked(9)),
        ("pc", counted(3, 10)),
        ("deck", unlocked(2)),
        ("deck", counted(7, 12)),
    ];
    let expected = AchievementProgress {
        unlocked_at: Some(at(2)),
        current: Some(7),
        max: Some(12),
    };
    let orders = [[0, 1, 2, 3], [3, 2, 1, 0], [1, 3, 0, 2], [2, 0, 3, 1]];
    for order in orders {
        let store = Store::open_in_memory().unwrap();
        let id = stored(&store);
        store.set_achievements(id, &[defined("A")]).unwrap();
        let mut first_unlocks = 0;
        // Twice over: a repeat changes nothing.
        for at in order.into_iter().chain(order) {
            let (device, report) = reports[at];
            first_unlocks += u32::from(record(&store, id, device, report).first_unlock);
        }
        assert_eq!(first_unlocks, 1);
        assert_eq!(store.achievements(id).unwrap()[0].progress, expected);
        assert_eq!(rows(&store, "achievement_unlocks"), 2);
    }
}

#[test]
fn only_the_first_unlock_of_any_device_counts() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store);

    assert!(!record(&store, id, "pc", counted(1, 5)).first_unlock);
    assert!(record(&store, id, "pc", unlocked(9)).first_unlock);
    assert!(!record(&store, id, "pc", unlocked(9)).first_unlock);
    assert!(!record(&store, id, "pc", unlocked(1)).first_unlock);
    let other = record(&store, id, "deck", unlocked(5));
    assert!(!other.first_unlock);
    assert_eq!(other.progress.unlocked_at, Some(at(1)));
    assert_eq!(other.progress.current, Some(1));

    // Names are matched exactly.
    let lower = store.record_achievement(id, "a", "pc", &unlocked(3));
    assert!(lower.unwrap().first_unlock);
}

#[test]
fn unlocks_wait_for_definitions_and_survive_them() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store);
    record(&store, id, "pc", unlocked(4));
    assert!(store.achievements(id).unwrap().is_empty());

    store
        .set_achievements(id, &[defined("B"), defined("A")])
        .unwrap();
    let listed = store.achievements(id).unwrap();
    let names: Vec<&str> = listed
        .iter()
        .map(|a| a.definition.api_name.as_str())
        .collect();
    assert_eq!(names, ["B", "A"]);
    assert_eq!(listed[0].progress, AchievementProgress::default());
    assert_eq!(listed[1].progress, unlocked(4));

    store.set_achievements(id, &[]).unwrap();
    assert!(store.achievements(id).unwrap().is_empty());
    assert_eq!(rows(&store, "achievement_unlocks"), 1);
}

#[test]
fn unknown_and_claimed_games_are_refused() {
    let store = Store::open_in_memory().unwrap();
    let unknown = Uuid::new_v4();
    let missing = |error| matches!(error, StoreError::NotFound { entity: "game", .. });
    assert!(missing(store.set_achievements(unknown, &[]).unwrap_err()));
    assert!(missing(store.achievements(unknown).unwrap_err()));
    let report = store.record_achievement(unknown, "A", "pc", &unlocked(1));
    assert!(missing(report.unwrap_err()));

    let id = stored(&store);
    store.claim_uninstall(id, &"journal").unwrap();
    let refused = store.set_achievements(id, &[defined("A")]);
    assert!(matches!(refused, Err(StoreError::Busy(_))));
    assert_eq!(rows(&store, "achievements"), 0);
}

#[test]
fn uninstalling_forgets_icons_and_removing_the_record_forgets_all() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store);
    let cached = ArtworkImage {
        local_path: Some("a".into()),
        thumb_path: Some("b".into()),
        ..ArtworkImage::new(ArtworkKind::Icon)
    };
    let definition = AchievementDefinition {
        icon: Some(ArtworkImage {
            remote_url: Some("https://example.invalid/a.png".into()),
            ..cached.clone()
        }),
        icon_locked: Some(cached),
        ..defined("A")
    };
    let list = std::slice::from_ref(&definition);
    store.set_achievements(id, list).unwrap();
    record(&store, id, "pc", unlocked(1));
    let finish = |finish: UninstallFinish| {
        store.claim_uninstall(id, &"journal").unwrap();
        store.finish_uninstall(id, &finish, |_| {}).unwrap();
    };

    finish(UninstallFinish::default());
    assert_eq!(store.achievements(id).unwrap()[0].definition, definition);

    finish(UninstallFinish {
        forget_media: true,
        ..Default::default()
    });
    let kept = &store.achievements(id).unwrap()[0];
    let icon = kept.definition.icon.as_ref().unwrap();
    assert_eq!((&icon.local_path, &icon.thumb_path), (&None, &None));
    assert!(icon.remote_url.is_some());
    assert_eq!(kept.definition.icon_locked, None);
    assert_eq!(kept.progress, unlocked(1));

    finish(UninstallFinish {
        remove_record: true,
        ..Default::default()
    });
    assert_eq!(rows(&store, "achievements"), 0);
    assert_eq!(rows(&store, "achievement_unlocks"), 0);
}

#[test]
fn one_definition_is_found_by_its_game_and_name() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store);
    store
        .set_achievements(id, &[defined("A"), defined("B")])
        .unwrap();

    let found = |game, name| store.achievement_definition(game, name).unwrap();
    assert_eq!(found(id, "B"), Some(defined("B")));
    assert_eq!(found(id, "b"), None);
    assert_eq!(found(id, "C"), None);
    assert_eq!(found(Uuid::new_v4(), "B"), None);
}
