use super::*;

fn put_zip(bed: &Bed, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    bed.put(name, "");
    let path = bed.path(name);
    fs::write(&path, bytes).unwrap();
    path
}

#[tokio::test]
async fn a_file_installs_disabled_and_is_not_updatable() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    let engine = open(&bed, &source).await;
    let mut events = engine.subscribe();
    let file = put_zip(&bed, "in/friend.zip", &package("1.0.0"));

    let installed = engine.install_extension_file(&file).await.unwrap();
    assert_eq!(installed.source_key, "folder");
    assert!(!installed.enabled);
    assert_eq!(installed.problem, None);
    let seen = until(&mut events, |e| *e == EngineEvent::ExtensionsChanged).await;
    assert_eq!(seen.len(), 1);
    assert!(events.try_recv().is_err());

    let update = engine.update_extension("data", Default::default()).await;
    assert_eq!(update.unwrap_err().code, "extension.notFromRelease");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_github_install_is_never_replaced_by_a_file() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    source.publish("1.0.0");
    let engine = open(&bed, &source).await;
    engine
        .install_extension("o/r", Default::default())
        .await
        .unwrap();
    let file = put_zip(&bed, "in/friend.zip", &package("2.0.0"));

    let refused = engine.install_extension_file(&file).await.unwrap_err();
    assert_eq!(refused.code, "extension.sourceConflict");
    assert!(bed.path("data/extensions/data/1.0.0").is_dir());
    assert!(!bed.path("data/extensions/data/2.0.0").exists());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_bad_file_installs_nothing_and_announces_nothing() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    let engine = open(&bed, &source).await;
    let mut events = engine.subscribe();
    let file = put_zip(&bed, "in/bad.zip", &zip(&[("data.json", b"{}")]));

    let refused = engine.install_extension_file(&file).await.unwrap_err();
    assert_eq!(refused.code, "extension.badArchive");
    let missing = bed.path("in/missing.zip");
    assert!(engine.install_extension_file(&missing).await.is_err());
    assert!(!bed.path("data/extensions/data").exists());
    while let Ok(event) = events.try_recv() {
        assert_ne!(event, EngineEvent::ExtensionsChanged);
    }
    engine.shutdown().await;
}

/// `data@1.0.0` listing `data.json` as `{}` for `platforms`, holding `entries` beside it.
fn shaped(platforms: &[&str], entries: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest = serde_json::json!({
        "schemaVersion": 2,
        "id": "data",
        "version": "1.0.0",
        "kind": "Remote",
        "displayName": "Data",
        "files": [{ "path": "data.json", "size": 2, "blake3": blake3::hash(b"{}").to_hex().to_string() }],
        "platforms": platforms,
        "entryPoints": ["data.json"],
        "remote": {"protocol": 1, "instanceSchema": {"type": "object"}},
    });
    let manifest = serde_json::to_vec(&manifest).unwrap();
    let mut all = vec![("lapis-extension.json", manifest.as_slice())];
    all.extend_from_slice(entries);
    zip(&all)
}

#[tokio::test]
async fn a_refused_file_says_why_with_its_code() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    let engine = open(&bed, &source).await;
    // The test engine says it runs on Windows (`Bed::host`), whatever this build runs on.
    let elsewhere = "linux";
    let good: (&str, &[u8]) = ("data.json", b"{}");
    let cases: [(Vec<u8>, &str); 4] = [
        (shaped(&[], &[("data.json", b"{]")]), "extension.integrity"),
        (shaped(&[elsewhere], &[good]), "extension.wrongPlatform"),
        (
            shaped(&[], &[good, ("../evil", b"x")]),
            "extension.badArchive",
        ),
        (
            shaped(&[], &[good, ("/evil", b"x")]),
            "extension.badArchive",
        ),
    ];
    for (index, (bytes, code)) in cases.iter().enumerate() {
        let file = put_zip(&bed, &format!("in/bad{index}.zip"), bytes);
        let refused = engine.install_extension_file(&file).await.unwrap_err();
        assert_eq!(refused.code, *code, "{}", refused.message);
    }
    assert!(!bed.path("data/extensions/data").exists());
    engine.shutdown().await;
}
