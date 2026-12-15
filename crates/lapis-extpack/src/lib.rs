//! `lapis-extpack`: what an extension publisher runs to make a
//! `lapis-extension-<platform>.zip` and to check it the way an install does.
//!
//! Usage is documented in `docs/extensions.md`; the package layout and integrity rules in
//! `protocol/v1/lapis-extension-package.md`.

pub mod archive;
pub mod args;
pub mod check;
pub mod error;
pub mod pack;
pub mod tree;

pub use args::{Command, Platform, parse};
pub use error::{PackError, Result};

use std::fmt::Write;

/// Runs one command and returns what it prints to stdout.
pub fn run(command: Command) -> Result<String> {
    let mut out = String::new();
    let mut line = |label: &str, value: &str| {
        let _ = writeln!(out, "{label} {value}");
    };
    match command {
        Command::Help => return Ok(args::HELP.to_owned()),
        Command::Pack(request) => {
            let done = pack::pack(&request)?;
            line("zip", &done.zip.display().to_string());
            line("sha256", &done.sha256);
            line("blake3", &done.blake3);
        }
        Command::Verify(request) => {
            let ok = check::verify(&request)?;
            line(
                "ok",
                &format!("{} {} {}", ok.id, ok.version, ok.platform.name()),
            );
        }
    }
    Ok(out)
}
