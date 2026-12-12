//! A real parent and child. Every wait is bounded, so a hang fails the test instead of
//! stalling CI.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::kill_tree;
use crate::liveness::start_mark;
use crate::test_support::wait_until;
use crate::{ProcessRunner, ProcessSpec, TokioRunner};

/// Starts a child of its own, records the child's PID and waits for it. The record is
/// renamed into place, so it is never read half written.
fn parent_spec(dir: &Path) -> ProcessSpec {
    let (name, body, program, flags): (_, _, _, &[&str]) = if cfg!(windows) {
        (
            "parent.ps1",
            "$child = Start-Process pwsh -ArgumentList '-NoProfile','-Command',\
             'Start-Sleep 120' -PassThru -NoNewWindow\n\
             Set-Content -LiteralPath child.tmp -Value $child.Id\n\
             Rename-Item -LiteralPath child.tmp -NewName child.txt\n\
             Start-Sleep 120\n",
            "pwsh",
            &["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"],
        )
    } else {
        (
            "parent.sh",
            "sleep 120 &\necho $! > child.tmp\nmv child.tmp child.txt\nwait\n",
            "sh",
            &[],
        )
    };
    fs::write(dir.join(name), body).unwrap();
    let mut args: Vec<String> = flags.iter().map(|&a| a.to_owned()).collect();
    args.push(name.to_owned());
    ProcessSpec {
        program: program.to_owned(),
        args,
        working_dir: dir.to_path_buf(),
        ..Default::default()
    }
}

#[tokio::test]
async fn kill_tree_ends_a_parent_and_its_child() {
    let dir = tempfile::tempdir().unwrap();
    let mut parent = TokioRunner.spawn(&parent_spec(dir.path())).unwrap();
    let pid = parent.id().unwrap();
    let record = dir.path().join("child.txt");
    wait_until(|| record.is_file()).await;
    let child: u32 = fs::read_to_string(&record).unwrap().trim().parse().unwrap();
    assert!(start_mark(child).is_some());

    TokioRunner.kill_tree(pid).unwrap();

    tokio::time::timeout(Duration::from_secs(60), parent.wait())
        .await
        .expect("the parent outlived the kill")
        .unwrap();
    wait_until(|| start_mark(child).is_none()).await;
    assert_eq!(start_mark(pid), None);
}

#[test]
fn killing_a_process_that_is_gone_succeeds() {
    kill_tree(u32::MAX - 7).unwrap();
}
