use std::collections::BTreeMap;
use std::path::PathBuf;

use lapis_domain::{Arch, Os};

use crate::{Result, SavesError};

/// The host's OS, home and environment variables, passed in so nothing reads them globally.
#[derive(Debug, Clone)]
pub struct HostEnv {
    pub os: Os,
    pub home: PathBuf,
    pub arch: Arch,
    vars: BTreeMap<String, String>,
}

impl HostEnv {
    pub fn new(os: Os, home: impl Into<PathBuf>) -> Self {
        Self {
            os,
            home: home.into(),
            arch: target_arch(),
            vars: BTreeMap::new(),
        }
    }

    /// The host's processor, where it isn't the one this was built for.
    #[must_use]
    pub fn with_arch(mut self, arch: Arch) -> Self {
        self.arch = arch;
        self
    }

    /// Also how a moved known folder is given: `DOCUMENTS` or `SAVEDGAMES` under OneDrive.
    #[must_use]
    pub fn with_var(mut self, name: &str, value: impl Into<String>) -> Self {
        let key = self.key(name);
        self.vars.insert(key, value.into());
        self
    }

    /// This process's environment. Variables that aren't UTF-8 are left out.
    pub fn from_process() -> Result<Self> {
        let os = if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Macos
        } else {
            Os::Linux
        };
        let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let home = std::env::var_os(name).ok_or(SavesError::NoHome)?;
        let mut env = Self::new(os, home);
        for (name, value) in std::env::vars_os() {
            if let (Some(name), Some(value)) = (name.to_str(), value.to_str()) {
                env = env.with_var(name, value);
            }
        }
        Ok(env)
    }

    /// An empty variable counts as unset.
    pub fn var(&self, name: &str) -> Option<&str> {
        self.vars
            .get(&self.key(name))
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }

    /// A known folder of a Windows host; `tail` is its default place in the profile.
    pub(crate) fn windows_folder(&self, name: &str, tail: &[&str]) -> PathBuf {
        if let Some(value) = self.var(name) {
            return PathBuf::from(value);
        }
        match name {
            "PROGRAMDATA" => PathBuf::from("C:/ProgramData"),
            "PUBLIC" => PathBuf::from("C:/Users/Public"),
            _ => {
                let profile = self.var("USERPROFILE").map(PathBuf::from);
                let profile = profile.unwrap_or_else(|| self.home.clone());
                tail.iter().fold(profile, |p, s| p.join(s))
            }
        }
    }

    /// `~` and the XDG base folders, with their defaults.
    pub(crate) fn linux_folder(&self, name: &str) -> Option<PathBuf> {
        let fallback = match name {
            "~" | "HOME" => return Some(self.home.clone()),
            "XDG_DATA_HOME" => ".local/share",
            "XDG_CONFIG_HOME" => ".config",
            "XDG_STATE_HOME" => ".local/state",
            _ => return None,
        };
        let set = self.var(name).filter(|v| v.starts_with('/'));
        Some(set.map_or_else(|| self.home.join(fallback), PathBuf::from))
    }

    /// Every variable's value, for keeping them out of logs.
    pub fn values(&self) -> impl Iterator<Item = &str> {
        self.vars.values().map(String::as_str)
    }

    /// Windows variable names ignore case.
    fn key(&self, name: &str) -> String {
        if self.os == Os::Windows {
            name.to_uppercase()
        } else {
            name.to_owned()
        }
    }
}

fn target_arch() -> Arch {
    if cfg!(target_arch = "x86") {
        Arch::X86
    } else if cfg!(target_arch = "aarch64") {
        Arch::Arm64
    } else {
        Arch::X64
    }
}
