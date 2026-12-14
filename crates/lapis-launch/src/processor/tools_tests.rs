//! Mock tools: tiny scripts in a temporary folder (`.cmd` on Windows, `.sh` elsewhere), run
//! through the real runner. No real program is ever started.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use lapis_domain::ProcessorTool;

use crate::{ProcessRunner, ProcessSpec, RunningProcess, TokioRunner};

/// Writes the tool script `name` into `dir`: `windows` on Windows, `unix` elsewhere.
pub(crate) fn script(dir: &Path, name: &str, windows: &str, unix: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let (file, text) = if cfg!(windows) {
        (format!("{name}.cmd"), windows.replace('\n', "\r\n"))
    } else {
        (format!("{name}.sh"), unix.to_owned())
    };
    let path = dir.join(file);
    fs::write(&path, text).unwrap();
    path
}

/// Appends a line to its first argument, the executable, in place.
pub(crate) fn append_in_place(dir: &Path) -> PathBuf {
    script(
        dir,
        "append",
        "@echo off\necho patched>> \"%~1\"\n",
        "echo patched >> \"$1\"\n",
    )
}

/// Copies its first argument to its second and appends a line to the copy.
pub(crate) fn write_output(dir: &Path) -> PathBuf {
    script(
        dir,
        "write-output",
        "@echo off\ncopy /y \"%~1\" \"%~2\" >nul\necho patched>> \"%~2\"\n",
        "cp \"$1\" \"$2\"\necho patched >> \"$2\"\n",
    )
}

/// Copies its first argument to its second, unchanged.
pub(crate) fn copy_output(dir: &Path) -> PathBuf {
    script(
        dir,
        "copy-output",
        "@echo off\ncopy /y \"%~1\" \"%~2\" >nul\n",
        "cp \"$1\" \"$2\"\n",
    )
}

/// Writes an empty file to its second argument.
pub(crate) fn empty_output(dir: &Path) -> PathBuf {
    script(
        dir,
        "empty-output",
        "@echo off\ntype nul > \"%~2\"\n",
        ": > \"$2\"\n",
    )
}

pub(crate) fn do_nothing(dir: &Path) -> PathBuf {
    script(dir, "nothing", "@echo off\n", "exit 0\n")
}

/// Complains on standard error and exits with 3.
pub(crate) fn fail(dir: &Path) -> PathBuf {
    script(
        dir,
        "fail",
        "@echo off\necho tool-said-no 1>&2\nexit /b 3\n",
        "echo tool-said-no >&2\nexit 3\n",
    )
}

pub(crate) fn sleep(dir: &Path) -> PathBuf {
    script(
        dir,
        "sleep",
        "@echo off\nping -n 30 127.0.0.1 > nul\n",
        "sleep 30\n",
    )
}

/// Leaves two different files next to the executable.
pub(crate) fn two_outputs(dir: &Path) -> PathBuf {
    script(
        dir,
        "two",
        "@echo off\necho one> b.exe\necho two> c.exe\n",
        "echo one > b.exe\necho two > c.exe\n",
    )
}

/// Writes the number of its arguments, then each one, to the file its second names.
pub(crate) fn report_args(dir: &Path) -> PathBuf {
    script(
        dir,
        "report",
        "@echo off\nset n=0\nfor %%a in (%*) do set /a n+=1\n> \"%~2\" echo %n%\n\
         for %%a in (%*) do >> \"%~2\" echo %%~a\n",
        "echo $# > \"$2\"\nfor a in \"$@\"; do echo \"$a\" >> \"$2\"; done\n",
    )
}

/// A tool named `id` that runs `path` with `args`.
pub(crate) fn tool(id: &str, path: &Path, args: &str) -> ProcessorTool {
    ProcessorTool {
        id: id.to_owned(),
        name: id.to_owned(),
        path: path.to_string_lossy().into_owned(),
        args: args.to_owned(),
        ..Default::default()
    }
}

/// The real runner, noting what it started and which trees it was told to kill.
#[derive(Debug, Default)]
pub(crate) struct Spy {
    specs: Mutex<Vec<ProcessSpec>>,
    pids: Mutex<Vec<u32>>,
    killed: Mutex<Vec<u32>>,
}

impl Spy {
    pub(crate) fn specs(&self) -> Vec<ProcessSpec> {
        self.specs.lock().unwrap().clone()
    }

    pub(crate) fn pids(&self) -> Vec<u32> {
        self.pids.lock().unwrap().clone()
    }

    pub(crate) fn killed(&self) -> Vec<u32> {
        self.killed.lock().unwrap().clone()
    }
}

impl ProcessRunner for Spy {
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Box<dyn RunningProcess>> {
        self.specs.lock().unwrap().push(spec.clone());
        let process = TokioRunner.spawn(spec)?;
        self.pids.lock().unwrap().extend(process.id());
        Ok(process)
    }

    fn kill_tree(&self, pid: u32) -> io::Result<()> {
        self.killed.lock().unwrap().push(pid);
        TokioRunner.kill_tree(pid)
    }
}

pub(crate) fn spy() -> (Arc<Spy>, Arc<dyn ProcessRunner>) {
    let spy = Arc::new(Spy::default());
    let runner: Arc<dyn ProcessRunner> = spy.clone();
    (spy, runner)
}
