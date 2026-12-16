use lapis_domain::LaunchAction;

use crate::test_support::request;
use crate::test_sync::Pair;
use crate::{LaunchRequestDto, PendingActionReason};

/// A has an action B has not seen.
async fn with_an_action_from_a() -> Pair {
    let pair = Pair::new(true).await;
    pair.settle().await;
    let mut actions = pair.a.game(Pair::GAME).await.unwrap().unwrap().actions;
    actions.push(LaunchAction::primary("Tool", "tool.exe"));
    pair.a.set_actions(Pair::GAME, actions).await.unwrap();
    pair.settle().await;
    pair
}

#[tokio::test]
async fn an_action_from_another_device_waits_for_the_player() {
    let pair = with_an_action_from_a().await;
    let pending = pair.b.pending_actions(Pair::GAME).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].action.name, "Tool");
    assert_eq!(pending[0].reason, PendingActionReason::New);
    assert_eq!(
        pending[0].from_device_id.as_deref(),
        Some(pair.a_id.as_str())
    );
    assert!(pending[0].from_device_name.is_some());
    let game = pair.b.game(Pair::GAME).await.unwrap().unwrap();
    let flagged: Vec<_> = game.actions.iter().filter(|a| a.pending).collect();
    assert_eq!(flagged.len(), 1);
    // The device that wrote it, and the action it had before, are not waiting.
    assert!(pair.a.pending_actions(Pair::GAME).await.unwrap().is_empty());
    assert!(game.actions.iter().any(|a| !a.pending && a.name == "Play"));

    let launch = LaunchRequestDto {
        action: Some(pending[0].action_id.clone()),
        ..request(Pair::GAME)
    };
    let refused = pair.b.launch(launch).await.unwrap_err();
    assert_eq!(refused.code, "launch.actionPending");
    pair.shutdown().await;
}

#[tokio::test]
async fn accepting_acts_on_this_device_only_and_unknown_ids_change_nothing() {
    let pair = with_an_action_from_a().await;
    let id = pair.b.pending_actions(Pair::GAME).await.unwrap()[0]
        .action_id
        .clone();
    let refused = pair
        .b
        .accept_actions(Pair::GAME, vec![id.clone(), "nope".to_owned()])
        .await
        .unwrap_err();
    assert_eq!(refused.code, "sync.actionNotPending");
    assert_eq!(pair.b.pending_actions(Pair::GAME).await.unwrap().len(), 1);

    pair.b
        .accept_actions(Pair::GAME, vec![id.clone()])
        .await
        .unwrap();
    assert!(pair.b.pending_actions(Pair::GAME).await.unwrap().is_empty());
    let game = pair.b.game(Pair::GAME).await.unwrap().unwrap();
    assert!(game.actions.iter().all(|a| !a.pending));
    // Accepted already: accepting again is refused.
    let again = pair
        .b
        .accept_actions(Pair::GAME, vec![id])
        .await
        .unwrap_err();
    assert_eq!(again.code, "sync.actionNotPending");
    pair.shutdown().await;
}

#[tokio::test]
async fn a_rejected_action_stays_in_the_record_even_after_a_local_edit() {
    let pair = with_an_action_from_a().await;
    let id = pair.b.pending_actions(Pair::GAME).await.unwrap()[0]
        .action_id
        .clone();
    pair.b.reject_actions(Pair::GAME, vec![id]).await.unwrap();
    assert!(pair.b.pending_actions(Pair::GAME).await.unwrap().is_empty());
    let shown = pair.b.game(Pair::GAME).await.unwrap().unwrap();
    assert!(shown.actions.iter().all(|a| a.name != "Tool"));

    // A local edit of the game rewrites the record; the rejected action is kept in it.
    let metadata = crate::GameMetadata {
        description: Some("edited".to_owned()),
        ..Default::default()
    };
    pair.b.set_metadata(Pair::GAME, metadata).await.unwrap();
    pair.settle().await;
    let on_a = pair.a.game(Pair::GAME).await.unwrap().unwrap();
    assert!(on_a.actions.iter().any(|a| a.name == "Tool"));
    pair.shutdown().await;
}

#[tokio::test]
async fn locally_made_actions_are_accepted() {
    let pair = Pair::new(true).await;
    pair.settle().await;
    let mut actions = pair.b.game(Pair::GAME).await.unwrap().unwrap().actions;
    actions.push(LaunchAction::primary("Mine", "mine.exe"));
    pair.b.set_actions(Pair::GAME, actions).await.unwrap();
    assert!(pair.b.pending_actions(Pair::GAME).await.unwrap().is_empty());
    pair.settle().await;
    // It reaches A as pending, and B's own copy stays accepted.
    assert_eq!(pair.a.pending_actions(Pair::GAME).await.unwrap().len(), 1);
    assert!(pair.b.pending_actions(Pair::GAME).await.unwrap().is_empty());
    pair.shutdown().await;
}

mod aliases {
    use std::sync::Arc;

    use uuid::Uuid;

    use crate::test_support::Bed;
    use crate::test_sync::{FakeHub, FakeTransport};

    const SMALL: Uuid = Uuid::from_u128(0x10);
    const BIG: Uuid = Uuid::from_u128(0x20);

    /// Two devices each made game 70 on their own, under different ids, and synced.
    async fn merged() -> (Bed, Bed, crate::LapisEngine, crate::LapisEngine) {
        let (a_bed, b_bed) = (Bed::new(), Bed::new());
        a_bed.seed(70, |game| game.id = SMALL);
        b_bed.seed(70, |game| game.id = BIG);
        let (a, _) = a_bed.open().await;
        let (b, _) = b_bed.open().await;
        let hub = Arc::new(FakeHub::default());
        a.inner().sync.register(FakeTransport::new("hub", &hub));
        b.inner().sync.register(FakeTransport::new("hub", &hub));
        for engine in [&a, &b, &a, &b] {
            engine.sync_now(None).await.unwrap();
        }
        (a_bed, b_bed, a, b)
    }

    #[tokio::test]
    async fn merged_records_show_as_one_game_until_split() {
        let (_a_bed, _b_bed, a, b) = merged().await;
        // Each device shows the group as the record installed there (§3.7 display rule).
        for (engine, here, other) in [(&a, SMALL, BIG), (&b, BIG, SMALL)] {
            let shown = engine.games().await.unwrap();
            assert_eq!(shown.len(), 1, "{shown:?}");
            assert_eq!(shown[0].id, here);
            assert_eq!(shown[0].aliases, vec![other]);
            // Either id leads to the same game.
            for id in [SMALL, BIG] {
                let followed = engine.game(id).await.unwrap().unwrap();
                assert_eq!(followed.id, here);
            }
        }
        let apart = b.split_alias(BIG).await.unwrap();
        assert_eq!(apart.id, BIG);
        assert!(apart.aliases.is_empty());
        for engine in [&a, &b, &a] {
            engine.sync_now(None).await.unwrap();
        }
        for engine in [&a, &b] {
            let shown = engine.games().await.unwrap();
            assert_eq!(shown.len(), 2, "{shown:?}");
            assert!(shown.iter().all(|g| g.aliases.is_empty()));
        }
        // Nothing is merged now, so there is nothing to split.
        let refused = a.split_alias(BIG).await.unwrap_err();
        assert_eq!(refused.code, "sync.notAnAlias");
        let unknown = a.split_alias(Uuid::from_u128(0x99)).await.unwrap_err();
        assert_eq!(unknown.code, "sync.notAnAlias");
        a.shutdown().await;
        b.shutdown().await;
    }
}
