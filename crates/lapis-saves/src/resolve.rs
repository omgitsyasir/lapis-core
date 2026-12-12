//! Turns portable save paths into folders on this device.

use std::path::{Component, Path, PathBuf};

use lapis_domain::{Os, PrefixTarget, Runtime, SavePathKind, SavePathRule};

use crate::prefix::{drive_c, known_folder, match_case};
use crate::{HostEnv, Result, SavesError};

const INSTALL_DIR: &str = "{InstallDir}";

/// What a game's paths resolve against.
#[derive(Debug, Clone)]
pub struct ResolveContext {
    pub env: HostEnv,
    pub runtime: Runtime,
    pub install_dir: PathBuf,
    /// Required under Wine or Proton.
    pub prefix: Option<PrefixTarget>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    Registry,
    Regex,
    Wildcard,
    UnknownVariable,
    /// A drive or share this device (or the prefix) doesn't have.
    OtherDrive,
    /// Uses `..`.
    Escapes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLocation {
    /// The portable path, which identifies the saves across devices.
    pub rule: String,
    pub path: PathBuf,
    /// A shared folder (home, AppData, the install...): nothing may be deleted in it.
    pub broad: bool,
    /// The game doesn't tell names apart by case.
    pub ignore_case: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedRule {
    pub path: String,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolution {
    pub locations: Vec<SaveLocation>,
    pub skipped: Vec<SkippedRule>,
}

/// Resolves the rules that apply to this host and runtime. None is silently dropped.
pub fn resolve_rules(ctx: &ResolveContext, rules: &[SavePathRule]) -> Result<Resolution> {
    let resolver = Resolver::new(ctx)?;
    let mut resolution = Resolution::default();
    for rule in rules {
        if !rule.applies_to(ctx.env.os, ctx.runtime) {
            continue;
        }
        let found = match rule.kind {
            SavePathKind::Registry => Err(SkipReason::Registry),
            SavePathKind::File if rule.is_regex => Err(SkipReason::Regex),
            SavePathKind::File => resolver.location(&rule.path, rule.working_dir.as_deref()),
        };
        match found {
            Ok(location) => {
                if !resolution.locations.iter().any(|l| l.rule == location.rule) {
                    resolution.locations.push(location);
                }
            }
            Err(reason) => resolution.skipped.push(SkippedRule {
                path: rule.path.clone(),
                reason,
            }),
        }
    }
    Ok(resolution)
}

pub(crate) struct Resolver<'a> {
    ctx: &'a ResolveContext,
    /// Set under Wine or Proton.
    guest: Option<(PathBuf, &'a PrefixTarget)>,
}

type Resolved = std::result::Result<PathBuf, SkipReason>;

impl<'a> Resolver<'a> {
    pub(crate) fn new(ctx: &'a ResolveContext) -> Result<Self> {
        let guest = match ctx.runtime {
            Runtime::Native => None,
            Runtime::Wine | Runtime::Proton => {
                let target = ctx.prefix.as_ref().ok_or(SavesError::PrefixRequired)?;
                Some((drive_c(target)?, target))
            }
        };
        Ok(Self { ctx, guest })
    }

    fn windows(&self) -> bool {
        self.guest.is_some() || self.ctx.env.os == Os::Windows
    }

    pub(crate) fn location(
        &self,
        portable: &str,
        working_dir: Option<&str>,
    ) -> std::result::Result<SaveLocation, SkipReason> {
        if portable.contains(['*', '?']) {
            return Err(SkipReason::Wildcard);
        }
        let mut rule = key(portable);
        let path = match self.anchored(portable)? {
            Some(path) => path,
            None => {
                let base = match working_dir {
                    Some(dir) => {
                        rule = format!("{}/{rule}", key(dir));
                        match self.anchored(dir)? {
                            Some(path) => path,
                            None => self.append(&self.ctx.install_dir, dir)?,
                        }
                    }
                    None => self.ctx.install_dir.clone(),
                };
                self.append(&base, portable)?
            }
        };
        let broad = self.is_broad(&path);
        Ok(SaveLocation {
            rule,
            path,
            broad,
            ignore_case: self.windows(),
        })
    }

    /// `None` for a relative path.
    fn anchored(&self, text: &str) -> std::result::Result<Option<PathBuf>, SkipReason> {
        let text = text.replace('\\', "/");
        let (first, rest) = text.split_once('/').unwrap_or((&text, ""));
        let bytes = first.as_bytes();
        let base = if text.starts_with("//") {
            if self.guest.is_some() || self.ctx.env.os != Os::Windows {
                return Err(SkipReason::OtherDrive);
            }
            return Ok(Some(PathBuf::from(text)));
        } else if text.starts_with('/') {
            match &self.guest {
                Some((drive_c, _)) => drive_c.clone(),
                None => PathBuf::from("/"),
            }
        } else if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            match &self.guest {
                _ if bytes.len() > 2 => return Err(SkipReason::OtherDrive),
                Some((drive_c, _)) if bytes[0].eq_ignore_ascii_case(&b'c') => drive_c.clone(),
                None if self.ctx.env.os == Os::Windows => PathBuf::from(format!("{first}/")),
                _ => return Err(SkipReason::OtherDrive),
            }
        } else if is_variable(first) {
            self.variable(first)?
        } else {
            return Ok(None);
        };
        self.append(&base, rest).map(Some)
    }

    /// Appends the folders of `rest`, which holds no variables.
    fn append(&self, base: &Path, rest: &str) -> Resolved {
        let rest = rest.replace('\\', "/");
        let mut segments = Vec::new();
        for segment in rest.split('/') {
            match segment {
                "" | "." => {}
                ".." => return Err(SkipReason::Escapes),
                INSTALL_DIR => return Err(SkipReason::UnknownVariable),
                _ if segment.matches('%').count() > 1 => return Err(SkipReason::UnknownVariable),
                _ => segments.push(segment),
            }
        }
        Ok(if self.guest.is_some() {
            match_case(base, segments)
        } else {
            segments.iter().fold(base.to_path_buf(), |p, s| p.join(s))
        })
    }

    fn variable(&self, name: &str) -> Resolved {
        if name == INSTALL_DIR {
            return Ok(self.ctx.install_dir.clone());
        }
        if let Some(name) = name.strip_prefix('%').and_then(|n| n.strip_suffix('%')) {
            return self.windows_folder(&name.to_ascii_uppercase());
        }
        if self.windows() || self.ctx.env.os != Os::Linux {
            return Err(SkipReason::UnknownVariable);
        }
        let name = name
            .strip_prefix("${")
            .and_then(|n| n.strip_suffix('}'))
            .or_else(|| name.strip_prefix('$'))
            .unwrap_or(name);
        self.ctx
            .env
            .linux_folder(name)
            .ok_or(SkipReason::UnknownVariable)
    }

    fn windows_folder(&self, name: &str) -> Resolved {
        let Some((in_profile, tail)) = known_folder(name).filter(|_| self.windows()) else {
            return Err(SkipReason::UnknownVariable);
        };
        let Some((drive_c, target)) = &self.guest else {
            return Ok(self.ctx.env.windows_folder(name, tail));
        };
        let user = ["users", target.user_name.as_str()];
        let user = if in_profile { &user[..] } else { &[] };
        Ok(match_case(drive_c, user.iter().chain(tail).copied()))
    }

    /// Whether `path` is a shared folder or contains one.
    fn is_broad(&self, path: &Path) -> bool {
        let mut shared = vec![self.ctx.install_dir.clone()];
        if let Some((drive_c, target)) = &self.guest {
            shared.extend([drive_c.clone(), target.prefix.clone()]);
        } else {
            let home = &self.ctx.env.home;
            shared.extend([home.clone(), home.join("Documents")]);
        }
        // Documents is shared wherever it is, whether or not it was moved.
        if let Ok(profile) = self.windows_folder("USERPROFILE") {
            shared.push(profile.join("Documents"));
        }
        shared.extend(self.ctx.env.var("XDG_DOCUMENTS_DIR").map(PathBuf::from));
        let folders = [
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "DOCUMENTS",
            "SAVEDGAMES",
            "PROGRAMDATA",
            "PUBLIC",
        ];
        shared.extend(folders.iter().filter_map(|f| self.windows_folder(f).ok()));
        if let Ok(local) = self.windows_folder("LOCALAPPDATA") {
            shared.push(local.with_file_name("LocalLow"));
        }
        let linux = ["~", "$XDG_DATA_HOME", "$XDG_CONFIG_HOME", "$XDG_STATE_HOME"];
        shared.extend(linux.iter().filter_map(|f| self.variable(f).ok()));

        let path = folded(path);
        let is_root = !path.iter().any(|c| !c.ends_with([':', '/', '\\']));
        is_root || shared.iter().any(|s| folded(s).starts_with(&path))
    }
}

/// Lowercased components, so that a doubt errs towards "broad".
fn folded(path: &Path) -> Vec<String> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

fn is_variable(segment: &str) -> bool {
    segment == "~"
        || segment.starts_with('$')
        || (segment.starts_with('{') && segment.ends_with('}'))
        || (segment.starts_with('%') && segment.matches('%').count() > 1)
}

/// `/` separators, upper-case `%VARIABLE%` names and no trailing `/`.
fn key(portable: &str) -> String {
    let text = portable.replace('\\', "/");
    let parts: Vec<&str> = text.trim_end_matches('/').split('%').collect();
    let last = parts.len() - 1;
    // Odd parts are inside a pair of '%'.
    let parts = parts.iter().enumerate().map(|(i, part)| {
        if i % 2 == 1 && i < last {
            part.to_ascii_uppercase()
        } else {
            (*part).to_owned()
        }
    });
    parts.collect::<Vec<_>>().join("%")
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
