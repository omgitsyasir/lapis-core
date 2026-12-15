use lapis_domain::StoreIdentity;
use lapis_launch::game_identity_key;
use uuid::Uuid;

use crate::test_support::Bed;

fn account(platform: &str, user: &str) -> StoreIdentity {
    StoreIdentity {
        platform: platform.to_owned(),
        user_id: user.to_owned(),
        account_id: None,
        display_name: Some("Player".to_owned()),
    }
}

#[tokio::test]
async fn a_set_identity_reads_back_by_platform_in_any_case() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    assert_eq!(engine.store_identity("steam").await.unwrap(), None);
    assert!(engine.store_identities().await.unwrap().is_empty());

    engine
        .set_store_identity(account("Steam", "7"))
        .await
        .unwrap();
    let read = engine.store_identity("STEAM").await.unwrap();
    assert_eq!(read, Some(account("steam", "7")));
    let refused = engine.store_identity("st eam").await;
    assert_eq!(refused.unwrap_err().code, "saves.invalidIdentity");

    engine.clear_store_identity("steam").await.unwrap();
    assert_eq!(engine.store_identity("steam").await.unwrap(), None);
    assert!(engine.store_identities().await.unwrap().is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn the_list_is_sorted_and_leaves_out_what_games_reported() {
    let bed = Bed::new();
    let reported = game_identity_key("gog", Uuid::from_u128(9));
    bed.store()
        .set_setting(&reported, &account("gog", "99"))
        .unwrap();
    let (engine, _) = bed.open().await;
    engine
        .set_store_identity(account("steam", "7"))
        .await
        .unwrap();
    engine
        .set_store_identity(account("epic", "8"))
        .await
        .unwrap();

    let listed = engine.store_identities().await.unwrap();
    assert_eq!(listed, [account("epic", "8"), account("steam", "7")]);
    assert_eq!(engine.store_identity("gog").await.unwrap(), None);

    engine.clear_store_identity("steam").await.unwrap();
    engine.clear_store_identity("epic").await.unwrap();
    assert!(engine.store_identities().await.unwrap().is_empty());
    engine.shutdown().await;
}
