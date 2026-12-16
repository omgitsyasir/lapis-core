//! The plan and its use around a launch, with a fake runner and path hooks.

use lapis_domain::{GameScripts, ScriptHook, ScriptsSettings, scripts_settings_key};

use super::*;
use crate::test_support::{Behavior, Fixture};

impl Fixture {
    /// Switches `scripts.enabled` on or off, with no global scripts.
    pub(crate) fn scripts_enabled(&self, enabled: bool) {
        settings(self, enabled, GameScripts::default());
    }
}

fn global(file: &str) -> Option<ScriptHook> {
    Some(ScriptHook::new(format!("hooks/{file}")))
}

fn settings(f: &Fixture, enabled: bool, global: GameScripts) {
    let settings = ScriptsSettings { enabled, global };
    f.store
        .set_setting(&scripts_settings_key(), &settings)
        .unwrap();
}

fn scopes(f: &Fixture) -> Vec<(String, String)> {
    let env = |s: &crate::ProcessSpec| s.env.get("LAPIS_SCRIPT_SCOPE").cloned();
    let program = |s: &crate::ProcessSpec| s.program.rsplit(['/', '\\']).next().unwrap().to_owned();
    let specs = f.runner.specs();
    specs
        .iter()
        .map(|s| (program(s), env(s).unwrap_or_default()))
        .collect()
}

#[tokio::test]
async fn nothing_runs_unless_scripts_are_enabled() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.pre_launch = Some(ScriptHook::new("hooks/pre")));
    let post = GameScripts {
        post_exit: global("gpost"),
        ..Default::default()
    };
    f.store
        .set_setting(
            &scripts_settings_key(),
            &ScriptsSettings {
                enabled: false,
                global: post,
            },
        )
        .unwrap();
    let handle = f.launcher().await.launch(f.request()).await.unwrap();
    assert_eq!(handle.notices, [LaunchNotice::ScriptsSkipped]);
    f.runner.exit(0);
    let summary = handle.wait().await;
    assert!(summary.notices.is_empty() && summary.errors.is_empty());
    assert_eq!(f.runner.started(), ["game.exe"]);
}

#[tokio::test]
async fn no_scripts_means_no_notice_even_when_disabled() {
    let f = Fixture::new();
    let handle = f.launcher().await.launch(f.request()).await.unwrap();
    assert!(handle.notices.is_empty());
    f.runner.exit(0);
    handle.wait().await;
    // An empty hook that only carries `runGlobal` is no script either.
    f.edit(|g| g.scripts.post_exit = Some(ScriptHook::default()));
    let handle = f.launcher().await.launch(f.request()).await.unwrap();
    assert!(handle.notices.is_empty());
    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn global_scripts_run_before_the_games_own() {
    let f = Fixture::new();
    f.edit(|g| {
        g.scripts.pre_launch = f.hook("pre");
        g.scripts.post_exit = f.hook("post");
    });
    let all = GameScripts {
        pre_launch: global("gpre"),
        post_exit: global("gpost"),
        ..Default::default()
    };
    settings(&f, true, all);

    let handle = f.launcher().await.launch(f.request()).await.unwrap();
    assert!(handle.notices.is_empty());
    f.runner.exit(0);
    handle.wait().await;

    let expected = [
        ("gpre", "global"),
        ("pre", "game"),
        ("game.exe", ""),
        ("gpost", "global"),
        ("post", "game"),
    ];
    let expected: Vec<_> = expected.map(|(a, b)| (a.to_owned(), b.to_owned())).into();
    assert_eq!(scopes(&f), expected);
}

#[tokio::test]
async fn a_game_can_opt_out_of_the_global_script_and_an_empty_one_leaves_it() {
    let f = Fixture::new();
    let all = GameScripts {
        pre_launch: global("gpre"),
        ..Default::default()
    };
    settings(&f, true, all);
    let mut own = ScriptHook::new("hooks/pre");
    own.run_global = false;
    f.edit(|g| g.scripts.pre_launch = Some(own));
    let handle = f.launcher().await.launch(f.request()).await.unwrap();
    f.runner.exit(0);
    handle.wait().await;
    assert_eq!(f.runner.started(), ["pre", "game.exe"]);

    let f2 = Fixture::new();
    settings(
        &f2,
        true,
        GameScripts {
            pre_launch: global("gpre"),
            ..Default::default()
        },
    );
    f2.edit(|g| g.scripts.pre_launch = Some(ScriptHook::default()));
    let handle = f2.launcher().await.launch(f2.request()).await.unwrap();
    f2.runner.exit(0);
    handle.wait().await;
    assert_eq!(f2.runner.started(), ["gpre", "game.exe"]);

    let f3 = Fixture::new();
    settings(
        &f3,
        true,
        GameScripts {
            pre_launch: global("gpre"),
            ..Default::default()
        },
    );
    let nothing = ScriptHook {
        run_global: false,
        ..Default::default()
    };
    f3.edit(|g| g.scripts.pre_launch = Some(nothing));
    let handle = f3.launcher().await.launch(f3.request()).await.unwrap();
    f3.runner.exit(0);
    handle.wait().await;
    assert_eq!(f3.runner.started(), ["game.exe"]);
}

#[tokio::test]
async fn a_failing_global_script_blocks_the_launch_unless_it_may_fail() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    let all = GameScripts {
        pre_launch: global("gpre"),
        ..Default::default()
    };
    settings(&f, true, all);
    f.runner.set("gpre", Behavior::Exit(3));
    let launcher = f.launcher().await;

    let failure = launcher.launch(f.request()).await.unwrap_err();
    assert!(matches!(failure.error, LaunchError::ScriptFailed { .. }));
    assert_eq!(f.runner.started(), ["gpre"]);
    assert_eq!(f.state(), lapis_domain::GameState::Installed);
    assert_eq!(f.read("game/video.ini"), "host video");

    let mut lenient = ScriptHook::new("hooks/gpre");
    lenient.continue_on_error = true;
    settings(
        &f,
        true,
        GameScripts {
            pre_launch: Some(lenient),
            ..Default::default()
        },
    );
    let handle = launcher.launch(f.request()).await.unwrap();
    assert_eq!(f.runner.started(), ["gpre", "gpre", "pre", "game.exe"]);
    let [
        LaunchNotice::ScriptFailed {
            scope,
            code,
            exit_code,
            hook,
            ..
        },
    ] = &handle.notices[..]
    else {
        panic!("{:?}", handle.notices);
    };
    assert_eq!(*scope, ScriptScope::Global);
    assert_eq!(
        (code.as_str(), *exit_code, *hook),
        ("script.failed", Some(3), Hook::PreLaunch)
    );
    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn a_timed_out_post_exit_script_is_a_notice_with_its_own_code() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.post_exit = f.hook("post"));
    f.runner.set("post", Behavior::Hang);
    let handle = f.launcher().await.launch(f.request()).await.unwrap();
    f.runner.exit(0);
    let summary = handle.wait().await;
    let [
        LaunchNotice::ScriptFailed {
            code,
            timed_out,
            exit_code,
            ..
        },
    ] = &summary.notices[..]
    else {
        panic!("{:?}", summary.notices);
    };
    assert_eq!(
        (code.as_str(), *timed_out, *exit_code),
        ("script.timedOut", true, None)
    );
    assert_eq!(summary.errors.len(), 1);
    assert_eq!(f.runner.killed_trees().len(), 1);
}

#[tokio::test]
async fn scripts_get_the_game_environment_and_never_the_token() {
    let mut f = Fixture::new();
    f.ipc_endpoint = Some("lapis-test-pipe".to_owned());
    f.edit(|g| {
        g.scripts.pre_launch = f.hook("pre");
        g.scripts.post_launch = f.hook("live");
        g.scripts.post_exit = f.hook("post");
    });
    let handle = f.launcher().await.launch(f.request()).await.unwrap();
    f.runner.exit(0);
    handle.wait().await;

    let game = f.entity();
    let specs = f.runner.specs();
    let hooks: Vec<_> = specs
        .iter()
        .filter(|s| !s.program.ends_with("game.exe"))
        .collect();
    assert_eq!(hooks.len(), 3);
    let names = ["preLaunch", "postLaunch", "postExit"];
    for (spec, name) in hooks.iter().zip(names) {
        let env = &spec.env;
        assert_eq!(env["LAPIS_GAME_ID"], f.game.to_string());
        assert_eq!(
            env["LAPIS_GAME_CANONICAL_ID"],
            game.canonical_id.to_string()
        );
        assert_eq!(env["LAPIS_GAME_TITLE"], "Game");
        assert_eq!(env["LAPIS_INSTALL_DIR"], f.path("game").to_string_lossy());
        assert_eq!(env["LAPIS_HOOK"], name);
        assert_eq!(env["LAPIS_SCRIPT_SCOPE"], "game");
        assert_eq!(env["LAPIS_IPC_ENDPOINT"], "lapis-test-pipe");
        assert!(
            !env.keys()
                .any(|k| k.eq_ignore_ascii_case("LAPIS_IPC_TOKEN"))
        );
        assert_eq!(spec.working_dir, f.path("game"));
        assert!(spec.capture.is_some());
    }
    let game_spec = specs
        .iter()
        .find(|s| s.program.ends_with("game.exe"))
        .unwrap();
    assert!(game_spec.env.contains_key("LAPIS_IPC_TOKEN"));
}

#[test]
fn the_plan_follows_the_settings() {
    let f = Fixture::new();
    let entity = f.entity();
    let empty = plan(&f.store, &entity).unwrap();
    assert!(!empty.skipped && empty.steps(Hook::PreLaunch).is_empty());

    settings(
        &f,
        true,
        GameScripts {
            post_launch: global("g"),
            ..Default::default()
        },
    );
    let on = plan(&f.store, &entity).unwrap();
    assert_eq!(on.steps(Hook::PostLaunch).len(), 1);
    assert!(on.steps(Hook::PostExit).is_empty());

    let env = script_env(
        &entity,
        std::path::Path::new("/g"),
        Hook::PostExit,
        ScriptScope::Global,
        None,
    );
    assert_eq!(env["LAPIS_SCRIPT_SCOPE"], "global");
    assert!(!env.contains_key("LAPIS_IPC_ENDPOINT"));
}
