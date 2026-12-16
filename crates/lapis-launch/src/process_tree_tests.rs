//! A real child that starts a grandchild, listed through [`TokioRunner`]. Every wait is
//! bounded, so a hang fails the test.

use std::io;
use std::time::{Duration, Instant};

use crate::liveness::start_mark;
use crate::{ProcessRunner, ProcessSpec, RunningProcess, TokioRunner};

const LIMIT: Duration = Duration::from_secs(60);

/// A program that starts a program that sleeps, and sleeps itself.
fn spec() -> ProcessSpec {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        (
            "pwsh",
            &[
                "-NoProfile",
                "-Command",
                "Start-Process pwsh -ArgumentList '-NoProfile','-Command','Start-Sleep 120' \
                 -NoNewWindow; Start-Sleep 120",
            ],
        )
    } else {
        ("sh", &["-c", "sleep 120 & wait"])
    };
    ProcessSpec {
        program: program.to_owned(),
        args: args.iter().map(|&a| a.to_owned()).collect(),
        working_dir: std::env::temp_dir(),
        ..Default::default()
    }
}

/// Killed on drop, so that a failing test leaves no process behind.
struct Tree(Box<dyn RunningProcess>);

impl Drop for Tree {
    fn drop(&mut self) {
        if let Some(pid) = self.0.id() {
            let _ = TokioRunner.kill_tree(pid);
        }
    }
}

#[tokio::test]
async fn a_child_and_its_grandchild_are_listed_root_first() {
    let tree = Tree(TokioRunner.spawn(&spec()).unwrap());
    let root = tree.0.id().unwrap();
    let mark = start_mark(root);

    let started = Instant::now();
    let pids = loop {
        let pids = TokioRunner.tree_pids(root, mark).unwrap();
        if pids.len() >= 2 {
            break pids;
        }
        assert!(
            started.elapsed() < LIMIT,
            "the grandchild never showed: {pids:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    assert_eq!(pids[0], root);
    assert!(!pids.contains(&std::process::id()));
    let mut unique = pids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), pids.len(), "{pids:?}");
    // Without a mark the root is found all the same.
    assert_eq!(TokioRunner.tree_pids(root, None).unwrap()[0], root);
}

#[tokio::test]
async fn a_wrong_mark_or_a_missing_root_is_not_found() {
    let tree = Tree(TokioRunner.spawn(&spec()).unwrap());
    let root = tree.0.id().unwrap();
    let mark = start_mark(root).unwrap();

    let wrong = TokioRunner.tree_pids(root, Some(mark - 1000)).unwrap_err();
    assert_eq!(wrong.kind(), io::ErrorKind::NotFound);
    let missing = TokioRunner.tree_pids(u32::MAX - 7, None).unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
}
