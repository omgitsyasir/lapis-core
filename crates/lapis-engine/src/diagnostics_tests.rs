use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{TimeDelta, Utc};
use lapis_domain::{DiagnosticFilter, PrefixTarget, SavePathRule};
use lapis_transfers::{AcquisitionContext, AcquisitionProvider, ProviderError, ProviderFuture};

use super::*;
use crate::test_support::{Bed, request, until};
use crate::{CompatDto, EngineConfig, LaunchRequestDto};

/// Fails at once with the message it was given.
#[derive(Debug)]
struct Failing(String);

impl AcquisitionProvider for Failing {
    fn key(&self) -> &str {
        "failing"
    }

    fn acquire(&self, _context: AcquisitionContext) -> ProviderFuture<'_> {
        let message = self.0.clone();
        Box::pin(async move {
            Err(ProviderError {
                code: "test.failed".to_owned(),
                message,
                retryable: false,
                action: None,
            })
        })
    }
}

async fn logged(engine: &LapisEngine, filter: DiagnosticFilter) -> Vec<Diagnostic> {
    engine.diagnostics(filter).await.unwrap()
}

fn codes(entries: &[Diagnostic]) -> Vec<&str> {
    entries.iter().map(|e| e.code.as_str()).collect()
}

#[tokio::test]
async fn what_opening_found_outlasts_the_engine() {
    let bed = Bed::new();
    let id = bed.game(70);
    {
        let store = bed.store();
        store.claim_running(id).unwrap();
        let started = Utc::now() - TimeDelta::seconds(100);
        store.start_session(id, "pc", started).unwrap();
    }
    bed.put("data/extensions/broken/1.0.0/lapis-extension.json", "{");

    let (engine, first) = bed.open().await;
    let entries = logged(&engine, Default::default()).await;
    let found = codes(&entries);
    for code in [
        "recovery.abandonedSession",
        "recovery.releasedGame",
        "extension.loadError",
    ] {
        assert!(found.contains(&code), "{code} {found:?}");
    }
    let mut events = engine.subscribe();
    engine.reload().await.unwrap();
    until(&mut events, |e| {
        matches!(e, EngineEvent::Diagnostic { diagnostic } if diagnostic.code == "extension.loadError")
    })
    .await;
    engine.shutdown().await;

    let (engine, second) = bed.open().await;
    assert_ne!(first.run_id, second.run_id);
    let earlier = DiagnosticFilter {
        run_id: Some(first.run_id),
        ..Default::default()
    };
    assert!(logged(&engine, earlier).await.len() > entries.len());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_launch_logs_what_it_noticed_and_why_it_failed() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| {
        g.save_paths = vec![SavePathRule::file("{InstallDir}/{StoreUserId}", vec![])];
    });
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    engine.launch(request(id)).await.unwrap();
    let refused = engine.launch(request(id)).await.unwrap_err();
    bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;

    let filter = DiagnosticFilter {
        game: Some(id),
        source: Some(DiagnosticSource::Launch),
        ..Default::default()
    };
    let entries = logged(&engine, filter).await;
    let found = codes(&entries);
    assert!(
        found.contains(&"launch.notice.skippedSaveRules"),
        "{found:?}"
    );
    assert!(found.contains(&refused.code), "{found:?}");
    let errors = DiagnosticFilter {
        min_level: Some(DiagnosticLevel::Error),
        ..Default::default()
    };
    assert_eq!(codes(&logged(&engine, errors).await), [refused.code]);
    engine.shutdown().await;
}

#[tokio::test]
async fn nothing_private_is_logged() {
    let bed = Bed::new();
    let id = bed.game(70);
    let home = bed.path("home").to_string_lossy().into_owned();
    let secrets = [
        home.clone(),
        home.replace('\\', "/").to_uppercase(),
        "env-secret-value".to_owned(),
        "player-one".to_owned(),
        "acct-two".to_owned(),
        "Ann Example".to_owned(),
        "76561198000000000".to_owned(),
    ];
    let message = secrets.join(" | ");
    let mut config: EngineConfig = bed.config();
    config.host = Some(bed.host().with_var("LAPIS_SECRET", "env-secret-value"));
    config.providers = vec![Arc::new(Failing(message))];
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    engine
        .set_store_identity(crate::StoreIdentity {
            platform: "steam".to_owned(),
            user_id: "player-one".to_owned(),
            account_id: Some("acct-two".to_owned()),
            display_name: Some("Ann Example".to_owned()),
        })
        .await
        .unwrap();
    let mut events = engine.subscribe();
    let failed = |code: &'static str| move |e: &EngineEvent| matches!(e, EngineEvent::Diagnostic { diagnostic } if diagnostic.code == code);

    engine.enqueue(bed.transfer(71, "failing")).await.unwrap();
    until(&mut events, failed("test.failed")).await;

    // A launch's compat values are hidden in what it says.
    let compat = CompatDto {
        program: "wine".to_owned(),
        args: Vec::new(),
        env: BTreeMap::from([("TOKEN".to_owned(), "hunter22".to_owned())]),
        prefix: PrefixTarget::proton(bed.path("compat")),
    };
    let launch = LaunchRequestDto {
        action: Some("hunter22".to_owned()),
        compat: Some(compat),
        ..request(id)
    };
    engine.launch(launch).await.unwrap_err();

    let entries = logged(&engine, Default::default()).await;
    let transfer = entries.iter().find(|e| e.code == "test.failed").unwrap();
    assert_eq!(transfer.source, DiagnosticSource::Transfer);
    assert_eq!(
        transfer.message,
        "~ | ~ | <env> | <id> | <id> | <id> | <id>"
    );
    let launch = entries.iter().find(|e| e.game == Some(id)).unwrap();
    assert!(!launch.message.contains("hunter22"), "{}", launch.message);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_long_message_is_cut() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let long = entry(
        DiagnosticLevel::Info,
        DiagnosticSource::Engine,
        "test.long",
        "é".repeat(3000),
        None,
    );

    engine.inner().log.record(vec![long]).await;

    let entries = logged(&engine, Default::default()).await;
    assert_eq!(entries[0].message.chars().count(), 2000);
    engine.shutdown().await;
}

#[tokio::test]
async fn history_is_by_session_and_by_day() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let from = Utc::now() - TimeDelta::days(1);
    let to = from + TimeDelta::days(2);
    engine.launch(request(id)).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;

    let refused = engine.forget_run(id).await.unwrap_err();
    assert_eq!(refused.code, "game.running");
    bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;

    let played = engine.play_sessions(from, to, Some(id)).await.unwrap();
    assert_eq!(played.len(), 1);
    assert!(!played[0].estimated && played[0].ended_at.is_some());
    let days = engine.playtime_days(from, to, 0, None).await.unwrap();
    assert!(days.iter().map(|d| d.seconds).sum::<u64>() >= 1);
    let refused = engine
        .playtime_days(from, to, 1440, None)
        .await
        .unwrap_err();
    assert_eq!(refused.code, "playtime.invalidOffset");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_short_name_from_a_game_is_not_hidden() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let identity = |user: &str, name: &str| crate::StoreIdentity {
        platform: "steam".to_owned(),
        user_id: user.to_owned(),
        account_id: None,
        display_name: Some(name.to_owned()),
    };
    engine
        .set_store_identity(identity("hq", "Al"))
        .await
        .unwrap();
    let key = lapis_launch::game_identity_key("steam", id);
    let inner = engine.inner();
    inner
        .store
        .set_setting(&key, &identity("Zed9", "e"))
        .unwrap();

    let said = entry(
        DiagnosticLevel::Info,
        DiagnosticSource::Engine,
        "test.names",
        "the server: hq, Al, Zed9",
        None,
    );
    inner.log.record(vec![said]).await;

    let entries = logged(&engine, Default::default()).await;
    assert_eq!(entries[0].message, "the server: <id>, <id>, <id>");
    engine.shutdown().await;
}
