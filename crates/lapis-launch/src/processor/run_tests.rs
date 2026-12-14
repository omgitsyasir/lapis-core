//! Tool runs through the real runner with mock tools. Every run must leave the game folder
//! exactly as it was, and every wait is bounded.

use std::fs;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lapis_domain::{ProcessorTool, TreeHash};

use super::cache::cache_dir;
use super::output::ToolOutcome;
use super::run::{ToolRun, run_tool, runs_dir};
use super::tools_tests::{self as tools, Spy, spy, tool};
use crate::{ProcessRunner, liveness};

const ORIGINAL: &[u8] = b"MZ-original";

struct Bed {
    dir: tempfile::TempDir,
    install: PathBuf,
    data: PathBuf,
    tools: PathBuf,
    sha: String,
    tree: TreeHash,
    runner: Arc<dyn ProcessRunner>,
    spy: Arc<Spy>,
}

impl Bed {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (install, data) = (dir.path().join("game dir"), dir.path().join("data dir"));
        fs::create_dir_all(&install).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(install.join("game.exe"), ORIGINAL).unwrap();
        fs::write(install.join("data.bin"), b"data").unwrap();
        let sha = lapis_fs::sha256_file(&install.join("game.exe")).unwrap();
        let tree = lapis_fs::hash_tree(&install).unwrap().root;
        let (spy, runner) = spy();
        Self {
            tools: dir.path().join("tools"),
            dir,
            install,
            data,
            sha,
            tree,
            runner,
            spy,
        }
    }

    fn exe(&self) -> PathBuf {
        self.install.join("game.exe")
    }

    fn cache(&self) -> PathBuf {
        cache_dir(&self.data, &self.sha, "t").unwrap()
    }

    async fn run(&self, tool: &ProcessorTool) -> ToolOutcome {
        let cache_dir = self.cache();
        let run = ToolRun {
            runner: &self.runner,
            data_dir: &self.data,
            tool,
            exe_name: "game.exe",
            source: &self.exe(),
            source_sha: &self.sha,
            cache_dir: &cache_dir,
        };
        let started = Instant::now();
        let outcome = bounded(run_tool(run)).await;
        self.assert_untouched();
        assert!(started.elapsed() < Duration::from_secs(20));
        outcome
    }

    /// The game folder is byte for byte as it was and the run folder is gone.
    fn assert_untouched(&self) {
        assert_eq!(fs::read(self.exe()).unwrap(), ORIGINAL);
        assert_eq!(lapis_fs::hash_tree(&self.install).unwrap().root, self.tree);
        assert!(!self.install.join(".lapis-vanilla").exists());
        let left = fs::read_dir(runs_dir(&self.data)).map_or(0, Iterator::count);
        assert_eq!(left, 0, "the run folder is removed");
    }

    fn applied(&self, outcome: &ToolOutcome) -> Vec<u8> {
        let ToolOutcome::Applied(path) = outcome else {
            panic!("expected applied, got {outcome:?}");
        };
        assert_eq!(path, &self.cache().join("game.exe"));
        let expected = format!("exe-cache/{}/t/game.exe", self.sha);
        assert!(
            path.to_string_lossy()
                .replace('\\', "/")
                .ends_with(&expected)
        );
        fs::read(path).unwrap()
    }
}

async fn bounded<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), work)
        .await
        .expect("timed out")
}

fn starts_with_original(bytes: &[u8]) -> bool {
    bytes.starts_with(ORIGINAL) && bytes.len() > ORIGINAL.len()
}

#[tokio::test]
async fn a_tool_that_patches_the_copy_in_place_is_applied() {
    let bed = Bed::new();
    let tool = tool("t", &tools::append_in_place(&bed.tools), "{input}");

    let outcome = bed.run(&tool).await;

    assert!(starts_with_original(&bed.applied(&outcome)));
}

#[tokio::test]
async fn a_tool_that_writes_an_output_file_is_applied_by_pattern() {
    let bed = Bed::new();
    let mut tool = tool("t", &tools::write_output(&bed.tools), "{input} {output}");
    tool.output_pattern = "out/{exeName}".to_owned();

    let outcome = bed.run(&tool).await;

    assert!(starts_with_original(&bed.applied(&outcome)));
}

#[tokio::test]
async fn no_output_and_identical_output_need_nothing() {
    let bed = Bed::new();
    let mut quiet = tool("t", &tools::do_nothing(&bed.tools), "");
    quiet.output_pattern = "out/{exeName}".to_owned();
    let mut same = tool("t", &tools::copy_output(&bed.tools), "{input} {output}");
    same.output_pattern = "out/{exeName}".to_owned();
    let mut empty = tool("t", &tools::empty_output(&bed.tools), "{input} {output}");
    empty.output_pattern = "out/{exeName}".to_owned();
    // The copy in the work folder is the original, so the default pattern finds nothing new.
    let untouched = tool("t", &tools::do_nothing(&bed.tools), "");

    for tool in [quiet, same, empty, untouched] {
        let outcome = bed.run(&tool).await;
        assert!(matches!(outcome, ToolOutcome::NotNeeded(_)), "{outcome:?}");
        assert!(!bed.cache().exists());
    }
}

#[tokio::test]
async fn a_non_zero_exit_fails_with_the_code_and_the_error_output() {
    let bed = Bed::new();
    let tool = tool("t", &tools::fail(&bed.tools), "");

    let outcome = bed.run(&tool).await;

    let ToolOutcome::Failed(message) = outcome else {
        panic!("expected failed, got {outcome:?}");
    };
    assert!(
        message.contains("code 3") && message.contains("tool-said-no"),
        "{message}"
    );
    assert!(message.len() <= 4096);
}

#[tokio::test]
async fn a_tool_that_cannot_start_fails() {
    let bed = Bed::new();
    let tool = tool("t", &bed.dir.path().join("no-such-tool.exe"), "");

    let outcome = bed.run(&tool).await;

    let ToolOutcome::Failed(message) = outcome else {
        panic!("expected failed, got {outcome:?}");
    };
    assert!(message.starts_with("could not start: "), "{message}");
}

#[tokio::test]
async fn a_tool_that_runs_too_long_is_killed() {
    let bed = Bed::new();
    let mut tool = tool("t", &tools::sleep(&bed.tools), "");
    tool.timeout_sec = 1;

    let started = Instant::now();
    let outcome = bed.run(&tool).await;

    assert_eq!(
        outcome,
        ToolOutcome::Failed("timed out after 1 s".to_owned())
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    let pids = bed.spy.pids();
    assert_eq!(pids.len(), 1);
    assert_eq!(bed.spy.killed(), pids);
    for pid in pids {
        for _ in 0..200 {
            if !liveness::is_alive(pid, None) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(!liveness::is_alive(pid, None), "the tool is still running");
    }
}

#[tokio::test]
async fn two_different_matches_are_ambiguous() {
    let bed = Bed::new();
    let mut tool = tool("t", &tools::two_outputs(&bed.tools), "");
    tool.output_pattern = "*.exe".to_owned();

    let outcome = bed.run(&tool).await;

    assert_eq!(
        outcome,
        ToolOutcome::Failed("ambiguous output: 2 files match".to_owned())
    );
    assert!(!bed.cache().exists());
}

#[tokio::test]
async fn arguments_are_split_before_values_go_in() {
    let bed = Bed::new();
    let report = bed.dir.path().join("report dir").join("args.txt");
    fs::create_dir_all(report.parent().unwrap()).unwrap();
    let args = format!("\"{{input}}\" \"{}\" {{exeName}} 'a b'", report.display());
    let tool = tool("t", &tools::report_args(&bed.tools), &args);

    let outcome = bed.run(&tool).await;

    assert!(matches!(outcome, ToolOutcome::NotNeeded(_)), "{outcome:?}");
    let text = fs::read_to_string(&report).unwrap();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    assert_eq!(lines[0], "4", "{text}");
    assert!(
        lines[1].ends_with("game.exe") && lines[1].contains("data dir"),
        "{text}"
    );
    assert_eq!(lines[2..], [report.to_str().unwrap(), "game.exe", "a b"]);
    // Only paths of the work folder reach the tool, never the game's.
    let install = bed.install.to_string_lossy().into_owned();
    for spec in bed.spy.specs() {
        assert!(spec.args.iter().all(|a| !a.contains(&install)), "{spec:?}");
        assert!(!spec.working_dir.starts_with(&bed.install));
        assert!(spec.env.is_empty());
    }
}
