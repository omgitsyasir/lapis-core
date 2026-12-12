//! Choosing what to run and turning it into a [`ProcessSpec`]. Blocking: it looks for the
//! files it names.

use std::path::{Path, PathBuf};

use lapis_domain::{GameEntity, LaunchAction, Os, PrefixTarget, RomEntry, Runtime};

use crate::emulator::Placeholders;
use crate::{EmulatorTemplate, LaunchError, LaunchRequest, ProcessSpec, Result};

#[derive(Debug)]
pub(crate) enum Choice<'a> {
    Action(&'a LaunchAction),
    Rom(&'a RomEntry),
}

#[derive(Debug)]
pub(crate) struct Command {
    pub spec: ProcessSpec,
    pub runtime: Runtime,
    pub prefix: Option<PrefixTarget>,
    /// The game's own program, when the run has one.
    pub executable: Option<PathBuf>,
}

/// The requested ROM or action, else the primary (else first) action for this host, else
/// the first disc.
pub(crate) fn choose<'a>(
    game: &'a GameEntity,
    request: &LaunchRequest,
    host: Os,
) -> Result<Choice<'a>> {
    let applies = |a: &&LaunchAction| a.os.is_empty() || a.os.contains(&a.runtime.guest_os(host));
    if let Some(wanted) = &request.rom {
        let rom = game.roms.iter().find(|r| r.path == *wanted);
        return rom
            .map(Choice::Rom)
            .ok_or_else(|| LaunchError::UnknownRom(wanted.clone()));
    }
    if let Some(wanted) = &request.action {
        let mut named = game.actions.iter().filter(|a| a.name == *wanted);
        return named
            .find(applies)
            .map(Choice::Action)
            .ok_or_else(|| LaunchError::UnknownAction(wanted.clone()));
    }
    let primary = game.actions.iter().filter(applies).find(|a| a.is_primary);
    if let Some(action) = primary.or_else(|| game.actions.iter().find(applies)) {
        return Ok(Choice::Action(action));
    }
    game.roms
        .iter()
        .min_by_key(|r| (r.disc_number, &r.path))
        .map(Choice::Rom)
        .ok_or(LaunchError::NothingToRun)
}

pub(crate) fn action_command(
    action: &LaunchAction,
    request: &LaunchRequest,
    install_dir: &Path,
) -> Result<Command> {
    let executable = existing_file(install_dir, &action.executable)?;
    let working_dir = match &action.working_dir {
        Some(dir) if !local(dir).is_empty() => resolve_path(install_dir, dir)?,
        _ => install_dir.to_path_buf(),
    };
    let mut args = action.arguments.clone();
    args.extend_from_slice(&request.extra_args);
    let mut env = action.env.clone();

    let (program, prefix) = match action.runtime {
        Runtime::Native => (utf8(&executable)?, None),
        Runtime::Wine | Runtime::Proton => {
            let compat = request.compat.as_ref().ok_or(LaunchError::RunnerRequired)?;
            let mut all = compat.args.clone();
            all.push(utf8(&executable)?);
            all.append(&mut args);
            args = all;
            env.extend(compat.env.clone());
            let variable = if action.runtime == Runtime::Wine {
                "WINEPREFIX"
            } else {
                "STEAM_COMPAT_DATA_PATH"
            };
            env.insert(variable.to_owned(), utf8(&compat.prefix.prefix)?);
            (compat.program.clone(), Some(compat.prefix.clone()))
        }
    };
    Ok(Command {
        spec: ProcessSpec {
            program,
            args,
            working_dir,
            env,
        },
        runtime: action.runtime,
        prefix,
        executable: Some(executable),
    })
}

pub(crate) fn rom_command(
    rom: &RomEntry,
    template: &EmulatorTemplate,
    request: &LaunchRequest,
    install_dir: &Path,
) -> Result<Command> {
    let path = existing_file(install_dir, &rom.path)?;
    let values = Placeholders {
        rom: &path,
        install_dir,
    };
    let mut args: Vec<String> = template.args.iter().map(|a| values.expand(a)).collect();
    args.extend_from_slice(&request.extra_args);
    let env = template.env.iter();
    Ok(Command {
        spec: ProcessSpec {
            program: values.expand(&template.program),
            args,
            working_dir: install_dir.to_path_buf(),
            env: env.map(|(k, v)| (k.clone(), values.expand(v))).collect(),
        },
        runtime: Runtime::Native,
        prefix: None,
        executable: None,
    })
}

/// A path from the game's record: absolute, or inside the install folder.
pub(crate) fn resolve_path(install_dir: &Path, path: &str) -> Result<PathBuf> {
    if Path::new(path).is_absolute() {
        return Ok(PathBuf::from(path));
    }
    match lapis_fs::safe_relative_path(local(path)) {
        Ok(relative) => Ok(install_dir.join(relative)),
        Err(error) => Err(invalid(Path::new(path), error.to_string())),
    }
}

/// Without a leading `./` or trailing separators; empty for the folder itself.
fn local(path: &str) -> &str {
    let mut rest = path.trim_end_matches(['/', '\\']);
    while let Some(after) = rest.strip_prefix("./").or_else(|| rest.strip_prefix(".\\")) {
        rest = after;
    }
    if rest == "." { "" } else { rest }
}

fn existing_file(install_dir: &Path, path: &str) -> Result<PathBuf> {
    let resolved = resolve_path(install_dir, path)?;
    if resolved.is_file() {
        Ok(resolved)
    } else {
        Err(invalid(&resolved, "no such file".to_owned()))
    }
}

fn utf8(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid(path, "not UTF-8".to_owned()))
}

fn invalid(path: &Path, reason: String) -> LaunchError {
    LaunchError::InvalidPath {
        path: path.to_path_buf(),
        reason,
    }
}

#[cfg(test)]
#[path = "command_tests.rs"]
mod tests;
