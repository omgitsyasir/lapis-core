use chrono::{TimeZone, Utc};
use lapis_domain::{
    AchievementDefinition, AchievementProgress, CanonicalId, GameEntity, GameState, Hlc, OpChange,
};
use serde_json::json;
use uuid::Uuid;

use crate::Store;
use crate::test_support::remote_op;

/// Two records of one game created on device `a`; the second follows the first.
fn aliased() -> (Store, GameEntity, GameEntity) {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let mut one = GameEntity::new(CanonicalId::steam(1), "One");
    let mut two = GameEntity::new(CanonicalId::steam(1), "One");
    if two.id < one.id {
        std::mem::swap(&mut one.id, &mut two.id);
    }
    // Same canonical id: only a received second record can sit beside the first.
    store.upsert_game(&one).unwrap();
    let ops = |game: &GameEntity| {
        let entity = game.id.to_string();
        let set = |wall, field: &str, value| {
            remote_op(
                "far",
                Hlc::new(wall, 0),
                "game",
                &entity,
                field,
                OpChange::Set(value),
            )
        };
        vec![
            set(1, "", json!({})),
            set(2, "/canonicalId", json!("steam:1")),
            set(3, "/title", json!("One")),
        ]
    };
    store.receive_batch(&ops(&two)).unwrap();
    (store, one, two)
}

fn played(store: &Store, id: Uuid, device: &str, seconds: u64) {
    let start = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    store
        .edit_game(id, |g| {
            g.playtime.record_session(device, start, seconds);
            Ok(())
        })
        .unwrap();
}

#[test]
fn an_aliased_group_lists_once_with_aliases_and_summed_playtime() {
    let (store, one, two) = aliased();
    assert_eq!(store.aliases().unwrap().len(), 1);
    played(&store, one.id, "pc", 100);
    played(&store, two.id, "pc", 50);
    played(&store, two.id, "far", 7);

    let games = store.games().unwrap();

    assert_eq!(games.len(), 1);
    assert_eq!(games[0].id, one.id);
    assert_eq!(games[0].aliases, [two.id]);
    assert_eq!(games[0].playtime.devices["pc"].seconds, 150);
    assert_eq!(games[0].playtime.devices["pc"].sessions, 2);
    assert_eq!(games[0].playtime.devices["far"].seconds, 7);
}

#[test]
fn game_of_a_hidden_alias_returns_the_survivor() {
    let (store, one, two) = aliased();
    let found = store.game(two.id).unwrap().unwrap();
    assert_eq!(found.id, one.id);
    assert_eq!(found.aliases, [two.id]);
    assert_eq!(store.game(one.id).unwrap().unwrap().id, one.id);
    assert_eq!(
        store
            .game_by_canonical_id(&CanonicalId::steam(1))
            .unwrap()
            .unwrap()
            .id,
        one.id
    );
}

fn install(store: &Store, id: Uuid) {
    store
        .edit_game(id, |g| {
            g.install_dir = Some(format!("games/{id}").into());
            g.state = GameState::Installed;
            Ok(())
        })
        .unwrap();
}

#[test]
fn an_installed_alias_shows_when_the_survivor_is_not_installed() {
    let (store, one, two) = aliased();
    install(&store, two.id);

    let games = store.games().unwrap();

    assert_eq!(games.len(), 1);
    assert_eq!(games[0].id, two.id);
    assert_eq!(games[0].aliases, [one.id]);
    assert_eq!(store.game(one.id).unwrap().unwrap().id, two.id);
}

#[test]
fn members_installed_here_are_never_hidden_and_a_split_lists_both() {
    let (store, one, two) = aliased();
    install(&store, one.id);
    install(&store, two.id);
    played(&store, two.id, "pc", 9);

    let games = store.games().unwrap();
    assert_eq!(games.len(), 2);
    assert!(games.iter().all(|g| g.aliases.len() == 1));
    assert_eq!(store.game(two.id).unwrap().unwrap().id, two.id);

    let (store, one, two) = aliased();
    assert_eq!(store.games().unwrap().len(), 1);
    assert_eq!(store.split_alias(two.id).unwrap(), one.id);
    let apart = store.games().unwrap();
    assert_eq!(apart.len(), 2);
    assert!(apart.iter().all(|g| g.aliases.is_empty()));
}

#[test]
fn achievements_and_intervals_union_across_the_group() {
    let (store, one, two) = aliased();
    let definition = |name: &str| AchievementDefinition {
        api_name: name.into(),
        name: name.into(),
        ..Default::default()
    };
    store
        .set_achievements(two.id, &[definition("A"), definition("B")])
        .unwrap();
    let unlocked = AchievementProgress {
        unlocked_at: Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()),
        ..Default::default()
    };
    store
        .record_achievement(one.id, "A", "pc", &unlocked)
        .unwrap();
    store
        .record_achievement(two.id, "B", "pc", &unlocked)
        .unwrap();

    for id in [one.id, two.id] {
        let list = store.achievements(id).unwrap();
        let names: Vec<(&str, bool)> = list
            .iter()
            .map(|a| {
                (
                    a.definition.api_name.as_str(),
                    a.progress.unlocked_at.is_some(),
                )
            })
            .collect();
        assert_eq!(names, [("A", true), ("B", true)]);
    }

    let start = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    for id in [one.id, two.id] {
        let session = store.start_session(id, "pc", start).unwrap();
        store
            .end_session(session.id, start + chrono::Duration::seconds(60))
            .unwrap();
    }
    let all = start - chrono::Duration::days(1);
    let end = start + chrono::Duration::days(1);
    let of_two = store.play_intervals(all, end, Some(two.id)).unwrap();
    assert_eq!(of_two.len(), 2);
    assert!(of_two.iter().all(|i| i.game_id == one.id));
    assert!(
        store
            .play_intervals(all, end, None)
            .unwrap()
            .iter()
            .all(|i| i.game_id == one.id)
    );
}
