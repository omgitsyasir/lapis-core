use std::fs;
use std::time::Duration;

use lapis_transfers::{CancelSignal, ProgressReporter};
use sysinfo::{Pid, ProcessStatus, ProcessesToUpdate, System};
use tokio::time::{Instant, sleep, timeout};

use super::*;
use crate::session::drive;
use crate::{SidecarConfig, config_file_path};

/// How long the killed tree has to die; generous, because CI machines are loaded.
const TREE_DEADLINE: Duration = Duration::from_secs(30);

/// A platform shell running `script` in `dir`, with the environment a sidecar gets.
fn shell(dir: &Path, script: &str) -> SpawnSpec {
    let (program, flags): (&str, &[&str]) = if cfg!(windows) {
        ("powershell", &["-NoProfile", "-NonInteractive", "-Command"])
    } else {
        ("/bin/sh", &["-c"])
    };
    SpawnSpec {
        program: program.into(),
        args: flags.iter().chain([&script]).map(Into::into).collect(),
        cwd: dir.to_path_buf(),
        env: sidecar_env("test", dir, &config_file_path(dir), None, None, |name| {
            std::env::var_os(name)
        }),
    }
}

/// Starts a long sleeper below a shell and returns both pids.
async fn family(dir: &Path) -> (Box<dyn SidecarProcess>, [Pid; 2]) {
    let script = if cfg!(windows) {
        "$c = Start-Process ping -ArgumentList '-n','60','127.0.0.1' -PassThru -NoNewWindow; \
         Set-Content pids ('{0} {1} end' -f $PID, $c.Id); Wait-Process -Id $c.Id"
    } else {
        "sleep 60 & echo \"$$ $! end\" > pids; wait"
    };
    let process = OsRunner.spawn(shell(dir, script)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let written = fs::read_to_string(dir.join("pids")).unwrap_or_default();
        if let [parent, child, "end"] = written.split_whitespace().collect::<Vec<_>>()[..] {
            let pids = [parent, child].map(|pid| Pid::from_u32(pid.parse().unwrap()));
            assert!(pids.iter().all(|pid| alive(*pid)));
            return (process, pids);
        }
        assert!(Instant::now() < deadline, "the shell never wrote its pids");
        sleep(Duration::from_millis(20)).await;
    }
}

fn alive(pid: Pid) -> bool {
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    system
        .process(pid)
        .is_some_and(|p| !matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead))
}

async fn all_dead(pids: [Pid; 2]) {
    let deadline = Instant::now() + TREE_DEADLINE;
    while pids.iter().any(|pid| alive(*pid)) {
        assert!(Instant::now() < deadline, "still alive: {pids:?}");
        sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn dropping_the_process_kills_the_whole_tree() {
    let dir = tempfile::tempdir().unwrap();
    let (process, pids) = family(dir.path()).await;
    drop(process);
    all_dead(pids).await;
}

#[tokio::test]
async fn kill_tree_kills_the_whole_tree() {
    let dir = tempfile::tempdir().unwrap();
    let (mut process, pids) = family(dir.path()).await;
    process.kill_tree().unwrap();
    timeout(TREE_DEADLINE, process.wait_tree())
        .await
        .unwrap()
        .unwrap();
    all_dead(pids).await;
}

#[tokio::test]
async fn a_real_sidecar_is_spoken_to_over_its_pipes() {
    let script = if cfg!(windows) {
        "$null = [Console]::In.ReadLine(); [Console]::Error.WriteLine('hello'); \
         [Console]::Out.WriteLine('{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"content\":{}}}')"
    } else {
        "read line; echo hello >&2; \
         echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"content\":{}}}'"
    };
    let dir = tempfile::tempdir().unwrap();
    let process = OsRunner.spawn(shell(dir.path(), script)).unwrap();
    let progress = ProgressReporter::default();
    let (_sender, cancel) = CancelSignal::new();
    let config = SidecarConfig::default();
    let outcome = drive(process, b"{}\n".to_vec(), config, progress.clone(), cancel);
    timeout(Duration::from_secs(60), outcome)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(progress.snapshot().log_tail, ["[stderr] hello"]);
}

/// Asks the sidecar who shares its console: a console it has, and not the host's.
#[cfg(windows)]
#[tokio::test]
async fn a_sidecar_gets_its_own_console() {
    use tokio::io::AsyncReadExt;

    let script = "$k = Add-Type -Name K -Namespace W -PassThru -MemberDefinition \
         '[DllImport(\"kernel32.dll\")] \
         public static extern uint GetConsoleProcessList(uint[] pids, uint size);'; \
         $pids = New-Object uint32[] 64; $n = $k::GetConsoleProcessList($pids, 64); \
         [Console]::Out.WriteLine((@($n) + @($pids | Select-Object -First $n)) -join ' ')";
    let dir = tempfile::tempdir().unwrap();
    let mut process = OsRunner.spawn(shell(dir.path(), script)).unwrap();
    let mut pipes = process.take_pipes().unwrap();
    let mut written = String::new();
    timeout(
        Duration::from_secs(60),
        pipes.stdout.read_to_string(&mut written),
    )
    .await
    .unwrap()
    .unwrap();
    let numbers: Vec<u32> = written
        .split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect();
    let (count, pids) = numbers.split_first().unwrap();
    assert!(*count >= 1, "the sidecar has no console");
    assert!(
        !pids.contains(&std::process::id()),
        "the sidecar shares the host's console: {pids:?}"
    );
}

#[test]
fn only_the_documented_variables_are_passed() {
    let config = Path::new("data/.lapis/extension-config.json");
    let env = sidecar_env("Depot", Path::new("data"), config, None, None, |name| {
        Some(name.into())
    });
    let names: Vec<_> = env.iter().map(|(name, _)| name.to_str().unwrap()).collect();
    let mut expected = if cfg!(windows) {
        vec!["PATH", "SystemRoot", "TEMP", "TMP"]
    } else {
        vec!["PATH", "HOME", "TMPDIR"]
    };
    expected.extend([
        "LAPIS_EXTENSION_ID",
        "LAPIS_EXTENSION_DATA_DIR",
        "LAPIS_EXTENSION_CONFIG",
        "LAPIS_PROTOCOL_VERSION",
    ]);
    assert_eq!(names, expected);
    let config_var = env
        .iter()
        .find(|(name, _)| name == "LAPIS_EXTENSION_CONFIG");
    assert_eq!(config_var.unwrap().1, config.as_os_str());
}

#[test]
fn secrets_are_passed_only_when_stored_and_never_shown() {
    let config = Path::new("data/.lapis/extension-config.json");
    let secrets = r#"{"/webApiKey":"hunter2"}"#;
    let env = sidecar_env(
        "Depot",
        Path::new("data"),
        config,
        Some(secrets),
        None,
        |_| None,
    );
    let (_, value) = env
        .iter()
        .find(|(name, _)| name == SECRETS_VARIABLE)
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(value.to_str().unwrap()).unwrap();
    assert_eq!(parsed, serde_json::json!({"/webApiKey": "hunter2"}));

    let spec = SpawnSpec {
        program: "tool".into(),
        args: Vec::new(),
        cwd: "data".into(),
        env,
    };
    let shown = format!("{spec:?}");
    assert!(
        !shown.contains("hunter2") && shown.contains("<redacted>"),
        "{shown}"
    );

    let without = sidecar_env("Depot", Path::new("data"), config, None, None, |_| None);
    assert!(!without.iter().any(|(name, _)| name == SECRETS_VARIABLE));
}

#[test]
fn the_kind_is_passed_only_to_a_long_lived_sidecar() {
    let config = Path::new("data/.lapis/extension-config.json");
    let with = sidecar_env(
        "Far",
        Path::new("data"),
        config,
        None,
        Some("Remote"),
        |_| None,
    );
    let (_, value) = with.iter().find(|(name, _)| name == KIND_VARIABLE).unwrap();
    assert_eq!(value, "Remote");

    let without = sidecar_env("Far", Path::new("data"), config, None, None, |_| None);
    assert!(!without.iter().any(|(name, _)| name == KIND_VARIABLE));
}
