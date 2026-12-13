//! The files a script run needs: the script text when it is inline, and the files that take
//! its output. All of them live under `<data>/scripts/tmp/` and go when the guard does.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use lapis_domain::ScriptShell;
use uuid::Uuid;

use crate::{Hook, OutputCapture, ProcessSpec};

/// How much of each output stream a report keeps.
pub(crate) const TAIL_BYTES: u64 = 4096;

/// Where the temporary files of script runs are.
pub(crate) fn tmp_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("scripts").join("tmp")
}

/// Removes what runs that were cut off left behind. Best effort.
pub(crate) fn clear_stale(data_dir: &Path) {
    let dir = tmp_dir(data_dir);
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let _ = if path.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
    }
}

/// A script run's temporary files, removed when it is dropped.
#[derive(Debug)]
pub(crate) struct ScriptFile {
    script: Option<PathBuf>,
    out: PathBuf,
    err: PathBuf,
}

impl ScriptFile {
    /// Creates the folder and, for inline `text`, the script file in the form `shell` reads.
    pub(crate) fn create(
        data_dir: &Path,
        hook: Hook,
        inline: Option<(&str, ScriptShell)>,
    ) -> io::Result<Self> {
        let dir = tmp_dir(data_dir);
        fs::create_dir_all(&dir)?;
        let stem = format!("{}-{}", Uuid::new_v4().simple(), hook.env_name());
        let made = Self {
            script: None,
            out: dir.join(format!("{stem}.out")),
            err: dir.join(format!("{stem}.err")),
        };
        let Some((text, shell)) = inline else {
            return Ok(made);
        };
        let (extension, bytes) = encode(text, shell);
        let path = dir.join(format!("{stem}.{extension}"));
        // Set before the write, so that a partial file is removed too.
        let mut made = made;
        made.script = Some(path.clone());
        fs::write(&path, bytes)?;
        Ok(made)
    }

    pub(crate) fn script(&self) -> Option<&Path> {
        self.script.as_deref()
    }

    pub(crate) fn capture(&self) -> OutputCapture {
        OutputCapture {
            stdout: self.out.clone(),
            stderr: self.err.clone(),
        }
    }

    /// The last [`TAIL_BYTES`] of standard output and error.
    pub(crate) fn tails(&self) -> (String, String) {
        (tail(&self.out, TAIL_BYTES), tail(&self.err, TAIL_BYTES))
    }
}

impl Drop for ScriptFile {
    fn drop(&mut self) {
        for path in self.script.iter().chain([&self.out, &self.err]) {
            let _ = fs::remove_file(path);
        }
    }
}

/// The extension and bytes of the script file for `shell`: PowerShell gets a byte order
/// mark so that Windows PowerShell 5.1 reads non-ASCII text, `cmd` CRLF, `sh` LF.
fn encode(text: &str, shell: ScriptShell) -> (&'static str, Vec<u8>) {
    let lines = || text.lines().collect::<Vec<_>>();
    match shell {
        ScriptShell::Powershell => {
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            bytes.extend_from_slice(text.as_bytes());
            ("ps1", bytes)
        }
        ScriptShell::Cmd => ("cmd", lines().join("\r\n").into_bytes()),
        ScriptShell::Sh => ("sh", lines().join("\n").into_bytes()),
    }
}

/// The program that runs PowerShell scripts: `pwsh` if it is on the PATH, else Windows
/// PowerShell on Windows.
pub(crate) fn powershell_program() -> String {
    let found = std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            ["pwsh.exe", "pwsh"]
                .iter()
                .any(|name| dir.join(name).is_file())
        })
    });
    if found || !cfg!(windows) {
        "pwsh".to_owned()
    } else {
        "powershell.exe".to_owned()
    }
}

/// The program and arguments that run the inline script at `file`.
pub(crate) fn inline_spec(file: &Path, shell: ScriptShell, arguments: &[String]) -> ProcessSpec {
    let name = file.to_string_lossy().into_owned();
    let (program, mut args) = match shell {
        ScriptShell::Powershell => {
            let flags = [
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
            ];
            let mut args: Vec<String> = flags.map(str::to_owned).to_vec();
            args.extend(["-File".to_owned(), name]);
            (powershell_program(), args)
        }
        // Rust runs a batch file through `cmd.exe`, escaping its arguments safely.
        ScriptShell::Cmd => (name, Vec::new()),
        ScriptShell::Sh => ("sh".to_owned(), vec![name]),
    };
    args.extend_from_slice(arguments);
    ProcessSpec {
        program,
        args,
        ..Default::default()
    }
}

/// The last `max` bytes of the file, as lossy UTF-8; empty if it can't be read.
pub(crate) fn tail(path: &Path, max: u64) -> String {
    let read = || -> io::Result<Vec<u8>> {
        let mut file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(max)))?;
        let mut bytes = Vec::new();
        file.take(max).read_to_end(&mut bytes)?;
        // A cut through a character leaves its tail bytes, which are no text.
        let start = bytes.iter().take_while(|b| **b & 0xC0 == 0x80).count();
        bytes.drain(..start.min(3));
        Ok(bytes)
    };
    read()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}
