use crate::test_support::Bed;

#[tokio::test]
async fn the_language_is_kept_across_opens() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    assert_eq!(engine.host_language().await.unwrap(), None);

    engine.set_host_language("en-US").await.unwrap();
    assert_eq!(
        engine.host_language().await.unwrap().as_deref(),
        Some("en-US")
    );
    engine.shutdown().await;

    let (engine, _) = bed.open().await;
    assert_eq!(
        engine.host_language().await.unwrap().as_deref(),
        Some("en-US")
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn malformed_tags_are_refused_and_change_nothing() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    engine.set_host_language("de").await.unwrap();

    for tag in ["", "e", "en_US", "toolongtag1", "en-"] {
        let refused = engine.set_host_language(tag).await.unwrap_err();
        assert_eq!(refused.code, "engine.invalidLanguageTag", "{tag}");
        assert_eq!(engine.host_language().await.unwrap().as_deref(), Some("de"));
    }
    engine.shutdown().await;
}
