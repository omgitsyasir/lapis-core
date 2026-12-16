//! Where an emulated game keeps its saves: a folder of its own under the data folder, so
//! two games of the same store never share one.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::{EmulatorSaves, Runtime, emulator_saves_key};
use lapis_store::Store;
use uuid::Uuid;

use crate::Result;
use crate::command::Command;

/// The environment variable the Steam emulator reads its save folder from.
const VARIABLE: &str = "GseSavePath";

/// `<data>/emulator-saves/<uuid>`. Nothing creates it here.
pub fn emulator_save_dir(data_dir: &Path, game_id: Uuid) -> PathBuf {
    data_dir.join("emulator-saves").join(game_id.to_string())
}

/// The value of `GseSavePath` for a game that runs on `runtime`: the path as is, or for
/// Wine and Proton its `Z:` form, which the emulator inside the prefix can open.
pub(crate) fn gse_value(dir: &Path, runtime: Runtime) -> String {
    let path = dir.to_string_lossy();
    match runtime {
        Runtime::Native => path.into_owned(),
        Runtime::Wine | Runtime::Proton => format!("Z:{}", path.replace('/', "\\")),
    }
}

/// Sets `GseSavePath` on the game's command, and creates the folder, when the mode is
/// per-game and an emulator is bound. The action's own `GseSavePath`, in any case, is kept.
/// Returns whether it was set.
///
/// No trailing separator is needed: lapis-emu-steam's `settings_parser.cpp::parse_local_save`
/// appends one itself.
pub(crate) fn apply(
    store: &Store,
    data_dir: &Path,
    game_id: Uuid,
    emulator_bound: bool,
    command: &mut Command,
) -> Result<bool> {
    let mode: EmulatorSaves = store.setting(&emulator_saves_key())?.unwrap_or_default();
    let env = &mut command.spec.env;
    let set = env.keys().any(|k| k.eq_ignore_ascii_case(VARIABLE));
    if mode != EmulatorSaves::PerGame || !emulator_bound || set {
        return Ok(false);
    }
    let dir = emulator_save_dir(data_dir, game_id);
    fs::create_dir_all(&dir)?;
    env.insert(VARIABLE.to_owned(), gse_value(&dir, command.runtime));
    Ok(true)
}

#[cfg(test)]
#[path = "emulator_saves_tests.rs"]
mod tests;
