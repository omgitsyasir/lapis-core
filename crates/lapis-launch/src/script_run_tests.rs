//! Inline scripts through the real runner. Dummy scripts only; every wait is bounded.

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lapis_domain::{CanonicalId, GameEntity, GameState, LaunchAction, Os, ScriptHook, ScriptShell};
use lapis_saves::HostEnv;
use lapis_store::{EngineLock, Store};

use crate::scripts::{ScriptRun, run_hook, run_script};
use crate::test_support::Fixture;
use crate::{
    GameLauncher, Hook, LaunchError, LauncherConfig, ProcessRunner, ScriptReport, TokioRunner,
};

const OS: Os = if cfg!(windows) {
    Os::Windows
} else {
    Os::Linux
};

fn shells() -> &'static [ScriptShell] {
    if cfg!(windows) {
        &[ScriptShell::Cmd, ScriptShell::Powershell]
    } else {
        &[ScriptShell::Sh]
    }
}

/// Writes `first` to `marker.txt`, then prints to both streams and exits with 3.
fn marker_script(shell: ScriptShell) -> &'static str {
    match shell {
        ScriptShell::Cmd => {
            "@echo off\necho %1 > marker.txt\necho out-marker\necho err-marker 1>&2\nexit /b 3\n"
        }
        ScriptShell::Powershell => {
            "Set-Content -LiteralPath marker.txt -Value $args[0]\n\
             [Console]::Out.WriteLine('out-marker')\n[Console]::Error.WriteLine('err-marker')\nexit 3\n"
        }
        ScriptShell::Sh => {
            "echo \"$1\" > marker.txt\necho out-marker\necho err-marker >&2\nexit 3\n"
        }
    }
}

fn sleep_script(shell: ScriptShell) -> &'static str {
    match shell {
        ScriptShell::Cmd => "@echo off\nping -n 30 127.0.0.1 > nul\n",
        ScriptShell::Powershell => "Start-Sleep 30\n",
        ScriptShell::Sh => "sleep 30\n",
    }
}

struct Setup {
    dir: tempfile::TempDir,
    runner: Arc<dyn ProcessRunner>,
    work: PathBuf,
    data: PathBuf,
}

impl Setup {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (work, data) = (dir.path().join("work"), dir.path().join("data"));
        fs::create_dir_all(&work).unwrap();
        Self {
            dir,
            runner: Arc::new(TokioRunner),
            work,
            data,
        }
    }

    fn run<'a>(&'a self, script: &'a ScriptHook) -> ScriptRun<'a> {
        ScriptRun {
            runner: &self.runner,
            data_dir: &self.data,
            os: OS,
            hook: Hook::PostLaunch,
            script,
            working_dir: &self.work,
            env: [("LAPIS_TEST".to_owned(), "yes".to_owned())].into(),
            default_timeout: Duration::from_secs(60),
        }
    }

    /// The temporary files left under the data folder.
    fn leftovers(&self) -> usize {
        let tmp = self.data.join("scripts").join("tmp");
        fs::read_dir(tmp).map_or(0, |entries| entries.count())
    }
}

async fn bounded<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), future)
        .await
        .expect("timed out waiting for a script")
}

#[tokio::test]
async fn an_inline_script_runs_in_the_folder_with_its_arguments_and_leaves_no_file() {
    for &shell in shells() {
        let s = Setup::new();
        let mut hook = ScriptHook::inline(marker_script(shell), shell);
        hook.arguments = vec!["first".to_owned()];

        let report = bounded(run_script(s.run(&hook))).await.unwrap();

        assert_eq!(report.exit_code, Some(3), "{shell:?}");
        assert!(!report.timed_out && report.hook == Hook::PostLaunch);
        let marker = fs::read_to_string(s.work.join("marker.txt")).unwrap();
        assert!(marker.contains("first"), "{shell:?}: {marker:?}");
        assert!(report.stdout_tail.contains("out-marker"), "{report:?}");
        assert!(report.stderr_tail.contains("err-marker"), "{report:?}");
        assert_eq!(s.leftovers(), 0, "{shell:?}");
    }
}

#[tokio::test]
async fn a_failing_script_is_an_error_with_its_stderr() {
    for &shell in shells() {
        let s = Setup::new();
        let hook = ScriptHook::inline(marker_script(shell), shell);
        let error = bounded(run_hook(s.run(&hook))).await.unwrap_err();
        let LaunchError::ScriptFailed { reason, report, .. } = &error else {
            panic!("{error}");
        };
        assert_eq!(reason, "exited with code 3");
        assert!(report.stderr_tail.contains("err-marker"));
        assert_eq!(s.leftovers(), 0);
    }
}

#[tokio::test]
async fn a_script_that_runs_too_long_is_killed_promptly() {
    for &shell in shells() {
        let s = Setup::new();
        let mut hook = ScriptHook::inline(sleep_script(shell), shell);
        hook.timeout_seconds = Some(1);

        let started = Instant::now();
        let report = bounded(run_script(s.run(&hook))).await.unwrap();
        assert!(report.timed_out && report.exit_code.is_none(), "{shell:?}");
        assert!(started.elapsed() < Duration::from_secs(10), "{shell:?}");

        let error = bounded(run_hook(s.run(&hook))).await.unwrap_err();
        assert!(matches!(
            error,
            LaunchError::ScriptTimedOut { seconds: 1, .. }
        ));
        assert_eq!(s.leftovers(), 0);
    }
}

#[tokio::test]
async fn a_tail_keeps_the_last_4096_bytes() {
    let (shell, text) = if cfg!(windows) {
        (
            ScriptShell::Powershell,
            "[Console]::Error.Write(('a' * 9000) + 'END')\n",
        )
    } else {
        (
            ScriptShell::Sh,
            "head -c 9000 /dev/zero | tr '\\0' a >&2\nprintf END >&2\n",
        )
    };
    let s = Setup::new();
    let report = bounded(run_script(s.run(&ScriptHook::inline(text, shell))))
        .await
        .unwrap();
    assert_eq!(report.exit_code, Some(0));
    assert_eq!(report.stderr_tail.len(), 4096);
    assert!(report.stderr_tail.ends_with("END"));
}

#[tokio::test]
async fn the_environment_reaches_a_script() {
    let (shell, text) = if cfg!(windows) {
        (ScriptShell::Cmd, "@echo off\necho %LAPIS_TEST%\n")
    } else {
        (ScriptShell::Sh, "echo $LAPIS_TEST\n")
    };
    let s = Setup::new();
    let report = bounded(run_script(s.run(&ScriptHook::inline(text, shell))))
        .await
        .unwrap();
    assert!(report.stdout_tail.trim() == "yes", "{report:?}");
}

fn real_launcher(
    s: &Setup,
    lock: &EngineLock,
    store: Arc<Store>,
) -> impl Future<Output = GameLauncher> {
    let config = LauncherConfig {
        device_id: "pc".to_owned(),
        host: HostEnv::new(OS, s.dir.path().join("home")),
        hook_timeout: Duration::from_secs(60),
        orphan_poll: Duration::from_millis(20),
        heartbeat: Duration::from_millis(20),
        ipc_endpoint: None,
        companions: None,
        companion_grace: Duration::ZERO,
        post_exit_sync: None,
        post_exit_sync_cap: Duration::from_secs(10),
        companion_cap: Duration::from_secs(15),
        tool_runner: None,
    };
    let overlays = Arc::new(crate::overlays::tests::FakeOverlays);
    let opened = GameLauncher::open(store, Arc::clone(&s.runner), overlays, config, lock);
    async move { opened.await.unwrap().0 }
}

#[tokio::test]
async fn test_script_runs_in_the_install_folder_and_reports() {
    for &shell in shells() {
        let s = Setup::new();
        let lock = EngineLock::acquire(&s.data).unwrap();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let mut game = GameEntity::new(CanonicalId::steam(9), "Dummy");
        game.state = GameState::Installed;
        game.install_dir = Some(s.work.clone());
        game.actions = vec![LaunchAction::primary("Play", "game.exe")];
        let id = store.upsert_game(&game).unwrap();
        let launcher = real_launcher(&s, &lock, store).await;

        let mut hook = ScriptHook::inline(marker_script(shell), shell);
        hook.arguments = vec!["first".to_owned()];
        let report = bounded(launcher.test_script(Some(id), Hook::PreLaunch, hook))
            .await
            .unwrap();
        assert_eq!(report.exit_code, Some(3));
        assert!(report.stdout_tail.contains("out-marker"));
        assert!(
            fs::read_to_string(s.work.join("marker.txt"))
                .unwrap()
                .contains("first")
        );
        assert_eq!(s.leftovers(), 0);

        let other = uuid::Uuid::new_v4();
        let hook = ScriptHook::inline("x", shell);
        let refused = launcher
            .test_script(Some(other), Hook::PreLaunch, hook)
            .await;
        assert!(matches!(refused, Err(LaunchError::Store(_))));
    }
}

#[tokio::test]
async fn test_script_without_a_game_uses_a_folder_that_is_removed() {
    let (shell, text) = if cfg!(windows) {
        (
            ScriptShell::Cmd,
            "@echo off\ncd\necho %LAPIS_HOOK%/%LAPIS_SCRIPT_SCOPE%\nexit /b 0\n",
        )
    } else {
        (
            ScriptShell::Sh,
            "pwd\necho $LAPIS_HOOK/$LAPIS_SCRIPT_SCOPE\n",
        )
    };
    let s = Setup::new();
    let lock = EngineLock::acquire(&s.data).unwrap();
    let launcher = real_launcher(&s, &lock, Arc::new(Store::open_in_memory().unwrap())).await;

    let report: ScriptReport =
        bounded(launcher.test_script(None, Hook::PostExit, ScriptHook::inline(text, shell)))
            .await
            .unwrap();

    assert_eq!(report.exit_code, Some(0));
    assert!(report.stdout_tail.contains("postExit/game"), "{report:?}");
    let first = report.stdout_tail.lines().next().unwrap();
    assert!(first.contains("test-"));
    assert!(!Path::new(first.trim()).exists());
    assert_eq!(s.leftovers(), 0);
}

#[tokio::test]
async fn test_script_ignores_the_opt_in_and_the_fake_sees_the_game_env() {
    let f = Fixture::new();
    f.scripts_enabled(false);
    let launcher = f.launcher().await;
    let hook = ScriptHook::new("hooks/probe");
    let report = launcher
        .test_script(Some(f.game), Hook::PreLaunch, hook)
        .await
        .unwrap();
    assert_eq!(report.exit_code, Some(0));
    let spec = &f.runner.specs()[0];
    assert_eq!(spec.working_dir, f.path("game"));
    assert_eq!(spec.env["LAPIS_GAME_ID"], f.game.to_string());
    assert_eq!(spec.env["LAPIS_HOOK"], "preLaunch");
    assert_eq!(f.state(), GameState::Installed);

    f.edit(|g| g.install_dir = None);
    let hook = ScriptHook::new("hooks/probe");
    let error = launcher
        .test_script(Some(f.game), Hook::PreLaunch, hook)
        .await;
    assert!(matches!(error, Err(LaunchError::NotInstalled(_))));
}
