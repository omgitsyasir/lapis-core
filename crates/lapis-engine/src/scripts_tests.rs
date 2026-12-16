use std::sync::Arc;

use lapis_domain::{
    DiagnosticFilter, DiagnosticSource, GameScripts, Os, ScriptHook, ScriptShell, ScriptsSettings,
};
use lapis_launch::{Hook, LaunchNotice, TokioRunner};
use lapis_saves::HostEnv;
use uuid::Uuid;

use crate::test_support::{Bed, request, until};
use crate::{EngineEvent, LapisEngine};

const OS: Os = if cfg!(windows) {
    Os::Windows
} else {
    Os::Linux
};

fn shell() -> ScriptShell {
    if cfg!(windows) {
        ScriptShell::Cmd
    } else {
        ScriptShell::Sh
    }
}

/// Prints a marker to each stream and exits with 4.
fn failing() -> ScriptHook {
    let text = if cfg!(windows) {
        "@echo off\necho out-marker\necho err-marker 1>&2\nexit /b 4\n"
    } else {
        "echo out-marker\necho err-marker >&2\nexit 4\n"
    };
    ScriptHook::inline(text, shell())
}

fn sleeping() -> ScriptHook {
    let text = if cfg!(windows) {
        "@echo off\nping -n 30 127.0.0.1 > nul\n"
    } else {
        "sleep 30\n"
    };
    let mut hook = ScriptHook::inline(text, shell());
    hook.timeout_seconds = Some(1);
    hook
}

fn on() -> ScriptsSettings {
    ScriptsSettings {
        enabled: true,
        ..Default::default()
    }
}

/// An engine that really runs scripts, on this OS.
async fn real(bed: &Bed) -> LapisEngine {
    let mut config = bed.config();
    config.host = Some(HostEnv::new(OS, bed.path("home")));
    config.process_runner = Arc::new(TokioRunner);
    config.hook_timeout = std::time::Duration::from_secs(30);
    LapisEngine::open(config).await.unwrap().0
}

async fn logged(engine: &LapisEngine, id: Uuid) -> Vec<(String, String)> {
    let filter = DiagnosticFilter {
        game: Some(id),
        source: Some(DiagnosticSource::Launch),
        ..Default::default()
    };
    let entries = engine.diagnostics(filter).await.unwrap();
    entries.into_iter().map(|d| (d.code, d.message)).collect()
}

#[tokio::test]
async fn settings_default_to_off_and_round_trip() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let settings = engine.scripts_settings().await.unwrap();
    assert_eq!(settings, ScriptsSettings::default());
    assert!(!settings.enabled && settings.global == GameScripts::default());

    let mut set = on();
    set.global.post_exit = Some(ScriptHook::inline("echo hi", ScriptShell::Powershell));
    engine.set_scripts_settings(set.clone()).await.unwrap();
    assert_eq!(engine.scripts_settings().await.unwrap(), set);
    engine.shutdown().await;
}

#[tokio::test]
async fn invalid_hooks_are_refused_and_nothing_is_stored() {
    let bed = Bed::new();
    bed.put("hooks/real.ps1", "");
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let absolute = bed.path("hooks/real.ps1").to_string_lossy().into_owned();
    let mut both = ScriptHook::new(&absolute);
    both.script = Some("echo".to_owned());
    let hooks = [
        ScriptHook::new("hooks/real.ps1"),
        ScriptHook::new(bed.path("hooks/missing.ps1").to_string_lossy()),
        both,
        ScriptHook::inline("echo", ScriptShell::Sh),
        ScriptHook {
            timeout_seconds: Some(601),
            ..ScriptHook::new(&absolute)
        },
    ];
    for hook in hooks {
        let scripts = GameScripts {
            post_exit: Some(hook),
            ..Default::default()
        };
        let refused = engine
            .set_game_scripts(id, scripts.clone())
            .await
            .unwrap_err();
        assert_eq!(refused.code, "script.invalid");
        let mut settings = on();
        settings.global = scripts;
        let refused = engine.set_scripts_settings(settings).await.unwrap_err();
        assert_eq!(refused.code, "script.invalid");
    }
    assert_eq!(
        engine.scripts_settings().await.unwrap(),
        ScriptsSettings::default()
    );
    let stored = engine.game(id).await.unwrap().unwrap();
    assert_eq!(stored.scripts, GameScripts::default());

    let fine = GameScripts {
        pre_launch: Some(ScriptHook::new(&absolute)),
        ..Default::default()
    };
    engine.set_game_scripts(id, fine).await.unwrap();
    engine.shutdown().await;
}

#[tokio::test]
async fn a_games_scripts_are_stored_announced_and_guarded() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let scripts = GameScripts {
        post_launch: Some(ScriptHook::inline("echo", ScriptShell::Powershell)),
        ..Default::default()
    };

    let game = engine.set_game_scripts(id, scripts.clone()).await.unwrap();
    assert_eq!(game.scripts, scripts);
    until(&mut events, |e| {
        *e == EngineEvent::GameChanged { game_id: id }
    })
    .await;
    let stored = engine.game(id).await.unwrap().unwrap();
    assert_eq!(stored.scripts, scripts);

    let unknown = engine
        .set_game_scripts(Uuid::new_v4(), scripts.clone())
        .await;
    assert_eq!(unknown.unwrap_err().code, "game.notFound");
    bed.store().claim_uninstall(id, &"held").unwrap();
    let busy = engine.set_game_scripts(id, scripts).await.unwrap_err();
    assert_eq!(busy.code, "game.busy");
    engine.shutdown().await;
}

#[tokio::test]
async fn test_script_reports_and_refuses() {
    let bed = Bed::new();
    let id = bed.game(70);
    let missing = bed.seed(71, |g| g.install_dir = None);
    let engine = real(&bed).await;

    // Scripts are off, and a non-zero exit is a report.
    let report = engine
        .test_script(Some(id), Hook::PreLaunch, failing())
        .await
        .unwrap();
    assert_eq!(report.exit_code, Some(4));
    assert!(!report.timed_out && report.stdout_tail.contains("out-marker"));
    assert!(report.stderr_tail.contains("err-marker"));

    let report = engine
        .test_script(None, Hook::PostExit, sleeping())
        .await
        .unwrap();
    assert!(report.timed_out && report.duration_ms < 10_000);

    let unknown = engine
        .test_script(Some(Uuid::new_v4()), Hook::PreLaunch, failing())
        .await;
    assert_eq!(unknown.unwrap_err().code, "game.notFound");
    let absent = engine
        .test_script(Some(missing), Hook::PreLaunch, failing())
        .await;
    assert_eq!(absent.unwrap_err().code, "game.notInstalled");
    let empty = engine
        .test_script(None, Hook::PreLaunch, ScriptHook::default())
        .await;
    assert_eq!(empty.unwrap_err().code, "script.invalid");
    engine.shutdown().await;
}

#[tokio::test]
async fn disabled_scripts_are_skipped_once_and_logged_once() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| {
        g.scripts.pre_launch = Some(ScriptHook::new("hooks/before"));
    });
    let (engine, _) = bed.open().await;
    let global = GameScripts {
        post_exit: Some(ScriptHook::new("hooks/after")),
        ..Default::default()
    };
    let store = bed.store();
    store
        .set_setting(
            &lapis_domain::scripts_settings_key(),
            &ScriptsSettings {
                enabled: false,
                global,
            },
        )
        .unwrap();
    let mut events = engine.subscribe();

    let started = engine.launch(request(id)).await.unwrap();
    bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;

    assert_eq!(started.notices, [LaunchNotice::ScriptsSkipped]);
    assert_eq!(bed.runner.specs().len(), 1);
    let skipped: Vec<_> = logged(&engine, id)
        .await
        .into_iter()
        .filter(|(code, _)| code == "script.skipped")
        .collect();
    assert_eq!(
        skipped,
        [(
            "script.skipped".to_owned(),
            "scripts skipped: disabled".to_owned()
        )]
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn a_failed_or_timed_out_script_is_logged_with_its_code_and_stderr() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| g.scripts.pre_launch = Some(failing()));
    let engine = real(&bed).await;
    engine.set_scripts_settings(on()).await.unwrap();

    let failed = engine.launch(request(id)).await.unwrap_err();
    assert_eq!(failed.code, "launch.scriptFailed");
    let entries = logged(&engine, id).await;
    let (_, message) = entries.iter().find(|(c, _)| c == "script.failed").unwrap();
    assert!(
        message.contains("pre-launch") && message.contains("exit 4"),
        "{message}"
    );
    assert!(message.contains("err-marker"), "{message}");

    bed.store()
        .edit_game(id, |g| {
            g.scripts.pre_launch = Some(sleeping());
            Ok(())
        })
        .unwrap();
    let failed = engine.launch(request(id)).await.unwrap_err();
    assert_eq!(failed.code, "launch.scriptTimedOut");
    let entries = logged(&engine, id).await;
    let (_, message) = entries
        .iter()
        .find(|(c, _)| c == "script.timedOut")
        .unwrap();
    assert!(message.contains("timed out"), "{message}");
    engine.shutdown().await;
}
