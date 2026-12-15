//! Real processes through [`TokioRunner`]. Every wait is bounded, so a hang fails the test
//! instead of stalling CI.

use std::fs;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use lapis_domain::{Os, ScriptHook};

use super::{ProcessRunner, ProcessSpec, RunningProcess, TokioRunner};
use crate::companion::{CompanionProgram, PASSED, spec};
use crate::liveness::{is_alive, start_mark};
use crate::scripts::{ScriptRun, run_hook};
use crate::{Hook, IpcToken, LaunchError, Result};

const LIMIT: Duration = Duration::from_secs(60);
/// Long enough for the interpreter to start and record its PID on a busy machine.
const HOOK_TIMEOUT_SECONDS: u32 = if cfg!(windows) { 10 } else { 3 };

async fn bounded<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(LIMIT, future)
        .await
        .expect("timed out waiting for a process")
}

/// Writes the script for this platform, without any executable bit, and returns its hook.
fn script(dir: &Path, sh: &str, ps1: &str) -> ScriptHook {
    let (name, body) = if cfg!(windows) {
        ("hook.ps1", ps1)
    } else {
        ("hook.sh", sh)
    };
    fs::write(dir.join(name), body).unwrap();
    ScriptHook::new(name)
}

async fn run(dir: &Path, hook: &ScriptHook) -> Result<()> {
    let runner: Arc<dyn ProcessRunner> = Arc::new(TokioRunner);
    let data = dir.join(".data");
    let run = ScriptRun {
        runner: &runner,
        data_dir: &data,
        os: if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        },
        hook: Hook::PreLaunch,
        script: hook,
        working_dir: dir,
        env: Default::default(),
        default_timeout: LIMIT,
    };
    bounded(run_hook(run)).await.map(|_| ())
}

fn sleeper(dir: &Path) -> Box<dyn RunningProcess> {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("pwsh", &["-NoProfile", "-Command", "Start-Sleep 120"])
    } else {
        ("sleep", &["120"])
    };
    let spec = ProcessSpec {
        program: program.to_owned(),
        args: args.iter().map(|&a| a.to_owned()).collect(),
        working_dir: dir.to_path_buf(),
        ..Default::default()
    };
    TokioRunner.spawn(&spec).unwrap()
}

#[tokio::test]
async fn a_hook_runs_in_the_install_dir_with_its_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let mut hook = script(
        dir.path(),
        "printf '%s\\n' \"$@\" > marker.txt\n",
        "Set-Content -LiteralPath marker.txt -Value $args\n",
    );
    hook.arguments = vec!["first".to_owned(), "two words".to_owned()];

    run(dir.path(), &hook).await.unwrap();

    let marker = fs::read_to_string(dir.path().join("marker.txt")).unwrap();
    assert_eq!(marker.lines().collect::<Vec<_>>(), ["first", "two words"]);
}

#[tokio::test]
async fn a_non_zero_exit_fails_with_the_code() {
    let dir = tempfile::tempdir().unwrap();
    let hook = script(dir.path(), "exit 7\n", "exit 7\n");

    let error = run(dir.path(), &hook).await.unwrap_err();

    assert!(
        matches!(&error, LaunchError::ScriptFailed { reason, .. } if reason == "exited with code 7"),
        "{error}"
    );
}

#[tokio::test]
async fn a_hook_that_runs_too_long_is_killed() {
    let dir = tempfile::tempdir().unwrap();
    // `exec` keeps the sleep in the recorded process rather than in a child of it.
    let mut hook = script(
        dir.path(),
        "echo $$ > pid.txt\nexec sleep 120\n",
        "Set-Content -LiteralPath pid.txt -Value $PID\nStart-Sleep 120\n",
    );
    hook.timeout_seconds = Some(HOOK_TIMEOUT_SECONDS);

    let error = run(dir.path(), &hook).await.unwrap_err();

    assert!(
        matches!(error, LaunchError::ScriptTimedOut { seconds, .. }
            if seconds == u64::from(HOOK_TIMEOUT_SECONDS)),
        "{error}"
    );
    let pid = fs::read_to_string(dir.path().join("pid.txt")).unwrap();
    assert_eq!(start_mark(pid.trim().parse().unwrap()), None);
}

#[tokio::test]
async fn a_start_mark_identifies_a_process_until_it_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let mut process = sleeper(dir.path());
    let pid = process.id().unwrap();

    let mark = start_mark(pid).expect("a live process has a start mark");
    assert_eq!(start_mark(pid), Some(mark));
    assert!(is_alive(pid, Some(mark)));
    assert!(!is_alive(pid, Some(mark + 1)));

    bounded(process.kill()).await.unwrap();
    bounded(process.wait()).await.unwrap();
    assert_eq!(start_mark(pid), None);
}

#[cfg(unix)]
#[tokio::test]
async fn a_sh_hook_needs_no_executable_bit() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let hook = script(dir.path(), ": > ran\n", "");
    let path = dir.path().join(&hook.path);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

    run(dir.path(), &hook).await.unwrap();

    assert!(dir.path().join("ran").is_file());
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_zombie_has_no_start_mark() {
    let spec = ProcessSpec {
        program: "true".to_owned(),
        working_dir: std::env::temp_dir(),
        ..Default::default()
    };
    // Not waited on, so once it exits it stays a zombie.
    let mut process = TokioRunner.spawn(&spec).unwrap();
    let pid = process.id().unwrap();

    let stat = format!("/proc/{pid}/stat");
    bounded(async {
        // The state follows the parenthesised command name.
        while !fs::read_to_string(&stat)
            .unwrap()
            .rsplit_once(") ")
            .is_some_and(|(_, fields)| fields.starts_with('Z'))
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;

    assert_eq!(start_mark(pid), None);
    bounded(process.wait()).await.unwrap();
}

#[test]
fn debug_shows_a_spec_without_its_token() {
    let env = [
        ("LAPIS_IPC_ENDPOINT", "the-endpoint"),
        ("LAPIS_IPC_TOKEN", "very-secret"),
    ];
    let spec = ProcessSpec {
        program: "game.exe".to_owned(),
        args: vec!["-windowed".to_owned()],
        working_dir: "games".into(),
        env: env.map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
        capture: None,
    };

    let shown = format!("{spec:?} {spec:#?}");

    assert!(!shown.contains("very-secret"), "{shown}");
    let kept = [
        "game.exe",
        "-windowed",
        "games",
        "the-endpoint",
        "LAPIS_IPC_TOKEN",
        "<redacted>",
    ];
    for part in kept {
        assert!(shown.contains(part), "{part}: {shown}");
    }
}

#[tokio::test]
async fn a_companion_inherits_nothing_of_the_hosts() {
    let host = std::env::var("CARGO_MANIFEST_DIR");
    assert!(host.is_ok(), "cargo sets it for tests");
    let dir = tempfile::tempdir().unwrap();
    let (program, args) = if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap();
        (
            format!("{root}\\System32\\cmd.exe"),
            ["/d", "/c", "set > env.txt"].as_slice(),
        )
    } else {
        ("/bin/sh".to_owned(), ["-c", "env > env.txt"].as_slice())
    };
    let spec = ProcessSpec {
        program,
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        working_dir: dir.path().to_path_buf(),
        env: [("GIVEN".to_owned(), "this".to_owned())].into(),
        capture: None,
    };

    let mut process = TokioRunner.spawn_companion(&spec).unwrap();
    assert_eq!(bounded(process.wait()).await.unwrap(), Some(0));

    let written = fs::read_to_string(dir.path().join("env.txt")).unwrap();
    assert!(written.contains("GIVEN=this"), "{written}");
    assert!(!written.contains("CARGO_MANIFEST_DIR"), "{written}");
}

#[test]
fn only_listed_host_variables_that_are_text_go_to_a_companion() {
    let program = CompanionProgram {
        extension_id: "hud".to_owned(),
        program: "hud".into(),
        data_dir: "data".into(),
        config_file: "data/.lapis/extension-config.json".into(),
        secrets: None,
    };
    let host = |name: &str| match name {
        "PATH" => Some("/bin".into()),
        "TEMP" | "TMPDIR" => None,
        _ => Some("x".into()),
    };
    let spec = spec(&program, "the-endpoint", &IpcToken::new(), host).unwrap();
    assert_eq!(spec.env["PATH"], "/bin");
    assert!(!spec.env.contains_key("TEMP") && !spec.env.contains_key("TMPDIR"));
    // Every listed name but the unset one, and the five of Lapis's.
    assert_eq!(spec.env.len(), PASSED.len() - 1 + 5);
    assert_eq!(
        spec.env["LAPIS_EXTENSION_CONFIG"],
        "data/.lapis/extension-config.json"
    );
    assert!(!spec.env.contains_key("LAPIS_EXTENSION_SECRETS"));
}
