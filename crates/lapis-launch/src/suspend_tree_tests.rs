//! A real root, child and grandchild that each keep appending to a file, frozen and thawed
//! through [`TokioRunner`]. Every wait is bounded, so a hang fails the test.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::liveness::start_mark;
use crate::{ProcessMark, ProcessRunner, ProcessSpec, RunningProcess, TokioRunner};

const NAMES: [&str; 3] = ["root", "child", "grandchild"];
const LIMIT: Duration = Duration::from_secs(60);
const QUIET: Duration = Duration::from_millis(700);

/// The script of one level: it starts the next, records its own PID and keeps writing.
fn script(dir: &Path, name: &str, next: Option<&str>) {
    let (file, start, body) = if cfg!(windows) {
        let start = next.map(|next| {
            format!(
                "Start-Process pwsh -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass',\
                 '-File','{next}.ps1' -NoNewWindow\n"
            )
        });
        let body = format!(
            "Set-Content -LiteralPath {name}.tmp -Value $PID\n\
             Rename-Item -LiteralPath {name}.tmp -NewName {name}.pid\n\
             while ($true) {{ Add-Content -LiteralPath {name}.log -Value .; \
             Start-Sleep -Milliseconds 50 }}\n"
        );
        (format!("{name}.ps1"), start, body)
    } else {
        let start = next.map(|next| format!("sh {next}.sh &\n"));
        let body = format!(
            "echo $$ > {name}.tmp\nmv {name}.tmp {name}.pid\n\
             while :; do echo . >> {name}.log; sleep 0.05; done\n"
        );
        (format!("{name}.sh"), start, body)
    };
    fs::write(dir.join(file), start.unwrap_or_default() + &body).unwrap();
}

/// Killed on drop, so that a failing test leaves no process behind.
struct Tree {
    dir: tempfile::TempDir,
    process: Box<dyn RunningProcess>,
}

impl Drop for Tree {
    fn drop(&mut self) {
        if let Some(pid) = self.process.id() {
            let _ = TokioRunner.kill_tree(pid);
        }
    }
}

impl Tree {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for (index, name) in NAMES.iter().enumerate() {
            script(dir.path(), name, NAMES.get(index + 1).copied());
        }
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            (
                "pwsh",
                &[
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                    "root.ps1",
                ],
            )
        } else {
            ("sh", &["root.sh"])
        };
        let spec = ProcessSpec {
            program: program.to_owned(),
            args: args.iter().map(|&a| a.to_owned()).collect(),
            working_dir: dir.path().to_path_buf(),
            ..Default::default()
        };
        let process = TokioRunner.spawn(&spec).unwrap();
        let tree = Self { dir, process };
        let ready =
            |name: &str| tree.file(name, "pid").is_file() && tree.file(name, "log").is_file();
        eventually(|| NAMES.iter().all(|name| ready(name))).await;
        tree
    }

    fn file(&self, name: &str, extension: &str) -> PathBuf {
        self.dir.path().join(format!("{name}.{extension}"))
    }

    fn root(&self) -> ProcessMark {
        let pid = self.process.id().unwrap();
        let mark = start_mark(pid).unwrap();
        ProcessMark { pid, mark }
    }

    fn pid(&self, name: &str) -> u32 {
        let text = fs::read_to_string(self.file(name, "pid")).unwrap();
        text.trim().parse().unwrap()
    }

    fn lengths(&self) -> [u64; 3] {
        NAMES.map(|name| fs::metadata(self.file(name, "log")).unwrap().len())
    }

    /// Every level writes more.
    async fn assert_running(&self) {
        let before = self.lengths();
        eventually(|| {
            self.lengths()
                .iter()
                .zip(before)
                .all(|(&now, then)| now > then)
        })
        .await;
    }

    async fn assert_frozen(&self) {
        let before = self.lengths();
        tokio::time::sleep(QUIET).await;
        assert_eq!(self.lengths(), before);
    }
}

async fn eventually(done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < LIMIT, "timed out waiting for the tree");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Freezes the tree and returns every set the journal was given.
fn suspend(root: ProcessMark) -> (io::Result<()>, Vec<Vec<ProcessMark>>) {
    let mut calls = Vec::new();
    let result = TokioRunner.suspend_tree(root.pid, root.mark, &mut |set| {
        calls.push(set.to_vec());
        Ok(())
    });
    (result, calls)
}

#[tokio::test]
async fn a_tree_stops_on_suspend_and_goes_on_after_resume() {
    let tree = Tree::start().await;
    let root = tree.root();

    let (result, calls) = suspend(root);
    result.unwrap();
    tree.assert_frozen().await;

    // Each set holds the one before it, and the root was named before anything else.
    assert_eq!(calls[0], [root]);
    assert!(calls.windows(2).all(|pair| pair[1].starts_with(&pair[0])));
    let journal = calls.last().unwrap();
    let pids: HashSet<u32> = journal.iter().map(|p| p.pid).collect();
    assert_eq!(pids.len(), journal.len(), "{journal:?}");
    assert!(NAMES.iter().all(|name| pids.contains(&tree.pid(name))));

    TokioRunner.resume_tree(journal).unwrap();
    tree.assert_running().await;
}

#[tokio::test]
async fn a_wrong_start_mark_suspends_nothing() {
    let tree = Tree::start().await;
    let mut root = tree.root();
    root.mark -= 1000;

    let (result, calls) = suspend(root);

    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(calls, [vec![root], vec![]]);
    tree.assert_running().await;
}

#[tokio::test]
async fn a_journal_that_fails_part_way_leaves_nothing_frozen() {
    let tree = Tree::start().await;
    let root = tree.root();
    let mut calls = Vec::new();

    let result = TokioRunner.suspend_tree(root.pid, root.mark, &mut |set| {
        calls.push(set.len());
        if calls.len() == 2 {
            return Err(io::Error::other("the disk is full"));
        }
        Ok(())
    });

    assert_eq!(result.unwrap_err().to_string(), "the disk is full");
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2], 0);
    tree.assert_running().await;
}

#[cfg(windows)]
#[test]
fn a_journaled_pid_that_now_names_a_protected_process_counts_as_resumed() {
    // PID 4 is the Windows kernel, which this process may not suspend.
    TokioRunner
        .resume_tree(&[ProcessMark { pid: 4, mark: 1 }])
        .unwrap();
}

#[test]
fn the_engine_is_never_suspended() {
    for pid in [0, std::process::id()] {
        let (result, calls) = suspend(ProcessMark { pid, mark: 1 });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert!(calls.is_empty());
    }
}
