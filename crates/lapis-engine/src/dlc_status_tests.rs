use std::sync::Arc;

use lapis_domain::{CanonicalId, DlcEntry};

use crate::test_refresh::{Describers, FILES, full_answer, game, open};
use crate::test_support::Bed;
use crate::{DlcInput, RefreshOptions};

fn input(app_id: u64, installed: bool) -> DlcInput {
    DlcInput {
        canonical_id: Some(CanonicalId::steam(app_id)),
        name: format!("DLC {app_id}"),
        installed,
        ..Default::default()
    }
}

#[tokio::test]
async fn active_follows_the_override_then_installed() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| {
        let entry = |installed, active_override| DlcEntry {
            name: "d".into(),
            installed,
            active_override,
            ..Default::default()
        };
        g.dlc = vec![
            entry(true, None),
            entry(false, None),
            entry(true, Some(false)),
            entry(false, Some(true)),
        ];
    });
    let (engine, _) = bed.open().await;

    let viewed = game_of(&engine, id).await;
    let active: Vec<_> = viewed.dlc.iter().map(|d| d.active).collect();
    assert_eq!(active, [true, false, false, true]);
    engine.shutdown().await;
}

async fn game_of(engine: &crate::LapisEngine, id: uuid::Uuid) -> crate::GameEntity {
    engine.game(id).await.unwrap().unwrap()
}

#[tokio::test]
async fn an_override_is_set_cleared_and_kept_by_set_dlc() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    engine
        .set_dlc(id, vec![input(71, true), input(72, false)])
        .await
        .unwrap();

    let set = engine
        .set_dlc_active(id, "steam:71", Some(false))
        .await
        .unwrap();
    assert_eq!(set.dlc[0].active_override, Some(false));
    assert!(!set.dlc[0].active && set.dlc[0].installed);
    let on = engine
        .set_dlc_active(id, "steam:72", Some(true))
        .await
        .unwrap();
    assert!(on.dlc[1].active);

    let kept = engine
        .set_dlc(id, vec![input(72, false), input(71, true), input(73, true)])
        .await
        .unwrap();
    let overrides: Vec<_> = kept.dlc.iter().map(|d| d.active_override).collect();
    assert_eq!(overrides, [Some(true), Some(false), None]);

    let cleared = engine.set_dlc_active(id, "steam:71", None).await.unwrap();
    assert_eq!(cleared.dlc[1].active_override, None);
    assert!(cleared.dlc[1].active);

    for bad in ["nonsense", "steam:999"] {
        let refused = engine.set_dlc_active(id, bad, Some(true)).await;
        assert_eq!(refused.unwrap_err().code, "library.invalidDlc", "{bad}");
    }
    engine.shutdown().await;
}

#[tokio::test]
async fn a_refresh_keeps_overrides_and_new_entries_have_none() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| {
        g.dlc = vec![DlcEntry {
            canonical_id: Some(CanonicalId::steam(71)),
            name: "More".into(),
            owned: true,
            installed: true,
            active_override: Some(false),
            ..Default::default()
        }];
    });
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    let mut answer = full_answer();
    answer["dlc"] = serde_json::json!([
        {"canonicalId": "steam:71", "name": "More"},
        {"canonicalId": "steam:72", "name": "Newer", "activeOverride": true}
    ]);
    sidecars.answer(answer, FILES);

    let options = RefreshOptions {
        replace: true,
        ..RefreshOptions::default()
    };
    engine.refresh_metadata(id, options).await.unwrap();

    let after = game(&engine, id).await;
    assert_eq!(after.dlc[0].active_override, Some(false));
    assert!(after.dlc[0].installed && !after.dlc[0].active);
    assert_eq!(after.dlc[1].canonical_id, Some(CanonicalId::steam(72)));
    assert_eq!(after.dlc[1].active_override, None);
    engine.shutdown().await;
}
