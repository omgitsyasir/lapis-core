//! Plain `std::env::args` parsing: `lapis-extpack <command> --flag value ...`.

use std::collections::HashMap;
use std::path::PathBuf;

use lapis_domain::Os;

use crate::{PackError, Result};

pub const HELP: &str = "\
lapis-extpack: pack and check Lapis extension packages

usage:
  lapis-extpack pack --manifest <template.json> --platform <windows|linux|macos>
                     --root <staging dir> --out <dir> [--version <semver>]
  lapis-extpack verify --zip <file> [--platform <p>]

verify needs --platform unless the package lists exactly one platform.
";

/// A platform an extension zip is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    Macos,
}

impl Platform {
    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "windows" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            "macos" => Ok(Self::Macos),
            other => Err(PackError::usage(format!(
                "unknown platform '{}', expected windows, linux or macos",
                other.escape_default()
            ))),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Macos => "macos",
        }
    }

    pub fn os(self) -> Os {
        match self {
            Self::Windows => Os::Windows,
            Self::Linux => Os::Linux,
            Self::Macos => Os::Macos,
        }
    }

    /// `windows`, `linux` or `macos`, in any case.
    pub fn from_listed(text: &str) -> Option<Self> {
        Self::parse(&text.to_ascii_lowercase()).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRequest {
    pub manifest: PathBuf,
    pub platform: Platform,
    pub root: PathBuf,
    pub out: PathBuf,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyRequest {
    pub zip: PathBuf,
    pub platform: Option<Platform>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Pack(PackRequest),
    Verify(VerifyRequest),
}

/// Reads the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command> {
    let mut args = args.into_iter();
    let Some(name) = args.next() else {
        return Err(PackError::usage("no command given; see --help"));
    };
    match name.as_str() {
        "--help" | "-h" | "help" => Ok(Command::Help),
        "pack" => {
            let mut flags = Flags::read(
                args,
                &["--manifest", "--platform", "--root", "--out", "--version"],
            )?;
            Ok(Command::Pack(PackRequest {
                manifest: flags.required("--manifest")?.into(),
                platform: Platform::parse(&flags.required("--platform")?)?,
                root: flags.required("--root")?.into(),
                out: flags.required("--out")?.into(),
                version: flags.optional("--version"),
            }))
        }
        "verify" => {
            let mut flags = Flags::read(args, &["--zip", "--platform"])?;
            let platform = flags.optional("--platform");
            Ok(Command::Verify(VerifyRequest {
                zip: flags.required("--zip")?.into(),
                platform: platform.as_deref().map(Platform::parse).transpose()?,
            }))
        }
        other => Err(PackError::usage(format!(
            "unknown command '{}'; see --help",
            other.escape_default()
        ))),
    }
}

/// `--flag value` pairs, each allowed once.
struct Flags(HashMap<&'static str, String>);

impl Flags {
    fn read(args: impl Iterator<Item = String>, allowed: &[&'static str]) -> Result<Self> {
        let mut found = HashMap::new();
        let mut args = args;
        while let Some(arg) = args.next() {
            let Some(flag) = allowed.iter().find(|f| **f == arg) else {
                return Err(PackError::usage(format!(
                    "unexpected argument '{}'; see --help",
                    arg.escape_default()
                )));
            };
            let value = match args.next() {
                Some(value) if !value.starts_with("--") => value,
                _ => return Err(PackError::usage(format!("{flag} needs a value"))),
            };
            if found.insert(*flag, value).is_some() {
                return Err(PackError::usage(format!("{flag} is given twice")));
            }
        }
        Ok(Self(found))
    }

    fn required(&mut self, flag: &str) -> Result<String> {
        self.optional(flag)
            .ok_or_else(|| PackError::usage(format!("{flag} is required")))
    }

    fn optional(&mut self, flag: &str) -> Option<String> {
        self.0.remove(flag)
    }
}
