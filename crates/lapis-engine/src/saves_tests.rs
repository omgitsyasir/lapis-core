use lapis_domain::{SavePathRule, StoreIdentity};

use crate::test_support::{Bed, request, until};
use crate::{ConflictReason, EngineEvent, SaveChange};

fn account(platform: &str, user: &str, account: Option<&str>) -> StoreIdentity {
    StoreIdentity {
        platform: platform.to_owned(),
        user_id: user.to_owned(),
        account_id: account.map(str::to_owned),
        display_name: None,
    }
}

#[tokio::test]
async fn a_save_is_labelled_and_the_change_announced() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let taken = engine.snapshot_saves(request(id)).await.unwrap();
    let save_id = taken.fingerprint.unwrap();
    let mut events = engine.subscribe();
    let label = |text: &str| Some(text.to_owned());

    let named = label("  Before the boss ");
    engine.set_save_label(id, &save_id, named).await.unwrap();
    until(&mut events, |e| {
        *e == EngineEvent::GameChanged { game_id: id }
    })
    .await;
    let history = engine.save_history(id, 1).await.unwrap();
    assert_eq!(history[0].label, label("Before the boss"));
    assert_eq!(history[0].size_bytes, Some(6));

    let long = label(&"é".repeat(201));
    let refused = engine.set_save_label(id, &save_id, long).await;
    assert_eq!(refused.unwrap_err().code, "saves.invalidLabel");
    let longest = label(&"é".repeat(200));
    engine.set_save_label(id, &save_id, longest).await.unwrap();
    let cleared = label("  ");
    engine.set_save_label(id, &save_id, cleared).await.unwrap();
    assert_eq!(engine.save_history(id, 1).await.unwrap()[0].label, None);

    let missing = engine.set_save_label(id, "saves:blake3:00", None).await;
    assert_eq!(missing.unwrap_err().code, "saves.snapshotMissing");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_store_identity_decides_where_the_saves_are() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.save_paths = vec![SavePathRule::file("{InstallDir}/{StoreUserId}", vec![])];
    });
    bed.put("games/70/7/slot", "seven");
    let (engine, _) = bed.open().await;

    for bad in ["..", ".", "a/b", "a\\b", "C:", "~", "%X%", ""] {
        let refused = engine.set_store_identity(account("steam", bad, None)).await;
        assert_eq!(refused.unwrap_err().code, "saves.invalidIdentity", "{bad}");
        let second = account("steam", "7", Some(bad));
        let refused = engine.set_store_identity(second).await;
        assert_eq!(refused.unwrap_err().code, "saves.invalidIdentity", "{bad}");
    }
    let refused = engine
        .set_store_identity(account("st eam", "7", None))
        .await;
    assert_eq!(refused.unwrap_err().code, "saves.invalidIdentity");

    let none = engine.snapshot_saves(request(id)).await.unwrap();
    assert_eq!(none.change, SaveChange::NoSaves);
    let known = account("Steam", "7", None);
    engine.set_store_identity(known).await.unwrap();
    let taken = engine.snapshot_saves(request(id)).await.unwrap();
    assert_eq!(taken.change, SaveChange::FirstSeen);
    engine.clear_store_identity("STEAM").await.unwrap();
    let none = engine.snapshot_saves(request(id)).await.unwrap();
    assert_eq!(none.change, SaveChange::NoSaves);
    engine.shutdown().await;
}

#[tokio::test]
async fn saves_are_snapshotted_listed_and_restored_with_their_conflicts() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let first = engine.snapshot_saves(request(id)).await.unwrap();
    assert_eq!(first.change, SaveChange::FirstSeen);
    let original = first.fingerprint.unwrap();

    bed.put("games/70/save/slot", "outside");
    let second = engine.snapshot_saves(request(id)).await.unwrap();
    assert_eq!(second.change, SaveChange::ChangedOutside);
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::SaveConflict { .. })
    })
    .await;
    assert_eq!(
        seen,
        [EngineEvent::SaveConflict {
            game_id: id,
            reason: ConflictReason::ChangedOutside,
            save_id: second.fingerprint.clone(),
        }]
    );

    bed.put("games/70/save/slot", "unrecorded");
    let restored = engine.restore_saves(request(id), &original).await.unwrap();
    assert!(restored.diverged);
    assert_eq!(bed.read("games/70/save/slot"), "before");
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::SaveConflict { .. })
    })
    .await;
    assert_eq!(
        seen,
        [EngineEvent::SaveConflict {
            game_id: id,
            reason: ConflictReason::Diverged,
            save_id: restored.preserved.clone(),
        }]
    );

    let history = engine.save_history(id, 10).await.unwrap();
    assert_eq!(history.len(), 4);
    assert_eq!(history[0].save_id, original);
    assert_eq!(engine.save_history(id, 1).await.unwrap().len(), 1);

    let missing = engine
        .restore_saves(request(id), "saves:blake3:00")
        .await
        .unwrap_err();
    assert_eq!(missing.code, "saves.snapshotMissing");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_snapshot_before_an_update_is_tagged_and_keeps_an_earlier_reason() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;

    let first = engine
        .snapshot_before_update(id, "preUpdate")
        .await
        .unwrap();
    let save_id = first.save_id.clone().unwrap();
    assert_eq!(first.reason, "preUpdate");
    let history = engine.save_history(id, 10).await.unwrap();
    assert_eq!(history[0].save_id, save_id);
    assert_eq!(history[0].reason.as_deref(), Some("preUpdate"));

    // Unchanged saves reuse the newest entry, which already has a reason.
    let again = engine.snapshot_before_update(id, "other").await.unwrap();
    assert_eq!(again.save_id.as_deref(), Some(save_id.as_str()));
    assert_eq!(again.change, SaveChange::Unchanged);
    let history = engine.save_history(id, 10).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].reason.as_deref(), Some("preUpdate"));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_reused_entry_without_a_reason_takes_it() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let taken = engine.snapshot_saves(request(id)).await.unwrap();
    assert_eq!(engine.save_history(id, 1).await.unwrap()[0].reason, None);

    let pinned = engine
        .snapshot_before_update(id, "preUpdate")
        .await
        .unwrap();

    assert_eq!(pinned.save_id, taken.fingerprint);
    let history = engine.save_history(id, 10).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].reason.as_deref(), Some("preUpdate"));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_snapshot_before_an_update_is_refused_while_running_or_with_a_bad_reason() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;

    for bad in ["", "PreUpdate", "1pre", "pre update", &"a".repeat(33)] {
        let refused = engine.snapshot_before_update(id, bad).await.unwrap_err();
        assert_eq!(refused.code, "saves.invalidReason", "{bad}");
    }
    assert!(engine.save_history(id, 10).await.unwrap().is_empty());
    assert!(
        engine
            .snapshot_before_update(id, &"a".repeat(32))
            .await
            .is_ok()
    );
    let before = engine.save_history(id, 10).await.unwrap().len();

    engine.launch(request(id)).await.unwrap();
    let refused = engine.snapshot_before_update(id, "preUpdate").await;
    assert_eq!(refused.unwrap_err().code, "game.running");
    assert_eq!(engine.save_history(id, 10).await.unwrap().len(), before);
    bed.runner.exit(0);
    engine.shutdown().await;
}

#[tokio::test]
async fn save_history_lists_what_each_snapshot_holds() {
    use lapis_domain::{ConfigPathRule, SnapshotCategory};
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.config_paths = vec![ConfigPathRule {
            path: "{InstallDir}/video.ini".into(),
            snapshot: true,
        }];
    });
    let emulator = lapis_launch::emulator_save_dir(&bed.path("data"), id).join("slot.sav");
    std::fs::create_dir_all(emulator.parent().unwrap()).unwrap();
    std::fs::write(&emulator, "emu").unwrap();
    let (engine, _) = bed.open().await;
    let all = engine.snapshot_saves(request(id)).await.unwrap();
    let all = all.fingerprint.unwrap();

    std::fs::remove_file(&emulator).unwrap();
    std::fs::remove_file(bed.path("games/70/video.ini")).unwrap();
    bed.put("games/70/save/slot", "after");
    let saves_only = engine.snapshot_saves(request(id)).await.unwrap();
    let saves_only = saves_only.fingerprint.unwrap();

    let history = engine.save_history(id, 10).await.unwrap();
    let of = |save_id: &str| {
        let entry = history.iter().find(|e| e.save_id == save_id).unwrap();
        entry.categories.clone()
    };
    use SnapshotCategory::{Config, Emulator, Save};
    assert_eq!(of(&all), [Save, Config, Emulator]);
    assert_eq!(of(&saves_only), [Save]);

    let hex = all.rsplit(':').next().unwrap();
    let manifest = format!("data/save-snapshots/{id}/snapshots/{hex}.json");
    std::fs::remove_file(bed.path(&manifest)).unwrap();
    let history = engine.save_history(id, 10).await.unwrap();
    let entry = history.iter().find(|e| e.save_id == all).unwrap();
    assert!(entry.categories.is_empty());
    engine.shutdown().await;
}
