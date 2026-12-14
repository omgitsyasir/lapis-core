use std::sync::Arc;
use std::sync::atomic::Ordering;

use lapis_domain::{DepotRef, GameVersion, VersionSource};
use serde_json::json;

use crate::test_refresh::{Describers, Script, game, open};
use crate::test_support::Bed;
use crate::{InstalledVersionInput, LapisEngine};

fn input(build: &str) -> InstalledVersionInput {
    InstalledVersionInput {
        build_id: build.into(),
        ..Default::default()
    }
}

fn depot(id: &str) -> DepotRef {
    DepotRef {
        depot_id: id.into(),
        manifest_id: None,
    }
}

async fn engine_with(bed: &Bed, answer: serde_json::Value) -> (LapisEngine, Arc<Describers>) {
    let sidecars = Arc::new(Describers::default());
    let engine = open(bed, &sidecars).await;
    sidecars.answer(answer, &[]);
    (engine, sidecars)
}

#[tokio::test]
async fn a_check_is_cached_and_derives_whether_an_update_is_there() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| {
        g.version = Some(GameVersion {
            build_id: Some("1".into()),
            branch: Some("beta".into()),
            ..Default::default()
        });
    });
    let answer =
        json!({"buildId": "2", "branch": "beta", "depots": [{"depotId": "71", "manifestId": "5"}]});
    let (engine, sidecars) = engine_with(&bed, answer).await;

    let check = engine.check_latest_version(id).await.unwrap();

    assert_eq!(check.latest_build_id, "2");
    assert!(check.update_available);
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 1);
    assert_eq!(sidecars.methods.lock().unwrap()[0], "version");
    let sent = sidecars.requests.lock().unwrap()[0].clone();
    assert_eq!(sent["capability"], "metadata:steam");
    assert_eq!(sent["canonicalId"], "steam:70");
    assert_eq!(sent["branch"], "beta");
    assert!(std::path::Path::new(sent["dataDir"].as_str().unwrap()).is_absolute());

    let kept = game(&engine, id).await;
    let cached = kept.version_check.unwrap();
    assert_eq!(cached.latest_build_id, "2");
    assert_eq!(cached.depots[0].manifest_id.as_deref(), Some("5"));
    assert!(cached.update_available);
    let available = kept.available_version.unwrap();
    assert_eq!(available.build_id.as_deref(), Some("2"));
    assert_eq!(available.source, Some(VersionSource::Provider));

    engine
        .set_installed_version(id, Some(input("2")))
        .await
        .unwrap();
    assert!(
        !game(&engine, id)
            .await
            .version_check
            .unwrap()
            .update_available
    );
    let cleared = engine.set_installed_version(id, None).await.unwrap();
    assert!(!cleared.version_check.unwrap().update_available);
    engine.shutdown().await;
}

#[tokio::test]
async fn no_installed_version_means_no_update() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, sidecars) = engine_with(&bed, json!({"buildId": "9"})).await;

    let check = engine.check_latest_version(id).await.unwrap();
    assert!(!check.update_available);
    let sent = sidecars.requests.lock().unwrap()[0].clone();
    assert!(sent.get("branch").is_none());

    engine
        .set_installed_version(id, Some(input("9")))
        .await
        .unwrap();
    assert!(
        !game(&engine, id)
            .await
            .version_check
            .unwrap()
            .update_available
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn an_unknown_method_is_unsupported() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, sidecars) = engine_with(&bed, json!({})).await;
    sidecars.set(Script {
        result: json!({"code": -32601, "message": "Method not found"}),
        fails: true,
        ..Script::default()
    });

    let refused = engine.check_latest_version(id).await.unwrap_err();

    assert_eq!(refused.code, "version.unsupported");
    assert!(game(&engine, id).await.version_check.is_none());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_bad_answer_leaves_the_cached_check_alone() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, sidecars) = engine_with(&bed, json!({"buildId": "5"})).await;
    let first = engine.check_latest_version(id).await.unwrap();

    sidecars.answer(json!({"buildId": "not valid!"}), &[]);
    let refused = engine.check_latest_version(id).await.unwrap_err();

    assert_eq!(refused.code, "metadata.invalid");
    assert_eq!(game(&engine, id).await.version_check.unwrap(), first);
    engine.shutdown().await;
}

#[tokio::test]
async fn no_provider_or_game_means_no_spawn() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| {
        g.canonical_id = lapis_domain::CanonicalId::parse("gog:1").unwrap();
    });
    let (engine, sidecars) = engine_with(&bed, json!({"buildId": "5"})).await;

    let refused = engine.check_latest_version(id).await.unwrap_err();
    assert_eq!(refused.code, "metadata.noProvider");
    let missing = engine.check_latest_version(uuid::Uuid::new_v4()).await;
    assert_eq!(missing.unwrap_err().code, "game.notFound");
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 0);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_manual_version_is_validated_and_stored() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = engine_with(&bed, json!({})).await;

    let set = InstalledVersionInput {
        build_id: " 1.4.2 ".into(),
        branch: Some("  ".into()),
        label: Some("Patch".into()),
        depots: vec![depot("71")],
    };
    let stored = engine.set_installed_version(id, Some(set)).await.unwrap();
    let version = stored.version.unwrap();
    assert_eq!(version.build_id.as_deref(), Some("1.4.2"));
    assert_eq!(version.branch, None);
    assert_eq!(version.source, Some(VersionSource::Manual));
    assert!(version.updated_at.is_some());
    let before = game(&engine, id).await;

    let mut bad_branch = input("1");
    bad_branch.branch = Some("a/b".into());
    let mut bad_label = input("1");
    bad_label.label = Some("a\nb".into());
    let bad = [
        input("not valid"),
        input(""),
        bad_branch,
        bad_label,
        InstalledVersionInput {
            depots: vec![depot("x")],
            ..input("1")
        },
        InstalledVersionInput {
            depots: vec![depot("1"), depot("1")],
            ..input("1")
        },
        InstalledVersionInput {
            depots: (0..257).map(|n| depot(&n.to_string())).collect(),
            ..input("1")
        },
    ];
    for refused in bad {
        let error = engine.set_installed_version(id, Some(refused)).await;
        assert_eq!(error.unwrap_err().code, "version.invalid");
    }
    assert_eq!(game(&engine, id).await, before, "nothing changed");

    let cleared = engine.set_installed_version(id, None).await.unwrap();
    assert!(cleared.version.is_none());
    engine.shutdown().await;
}
