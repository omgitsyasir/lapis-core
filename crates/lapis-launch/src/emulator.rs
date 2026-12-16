//! How ROMs of a system are run, as stored in settings.

use std::collections::BTreeMap;
use std::path::Path;

use lapis_domain::{EMULATOR_TEMPLATE_PREFIX, SettingKey};
use serde::{Deserialize, Serialize};

/// `{rom}`, `{romDir}` and `{installDir}` are replaced inside each argument and variable.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorTemplate {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// The setting holding the [`EmulatorTemplate`] for `system`.
pub fn emulator_setting_key(system: &str) -> SettingKey<EmulatorTemplate> {
    SettingKey::scoped(&EMULATOR_TEMPLATE_PREFIX, system.to_lowercase())
}

pub(crate) struct Placeholders<'a> {
    pub rom: &'a Path,
    pub install_dir: &'a Path,
}

impl Placeholders<'_> {
    /// One pass, so a value holding braces is never expanded again.
    pub(crate) fn expand(&self, text: &str) -> String {
        let rom_dir = self.rom.parent().unwrap_or(self.install_dir);
        let values = [
            ("{rom}", self.rom),
            ("{romDir}", rom_dir),
            ("{installDir}", self.install_dir),
        ];
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            rest = &rest[start..];
            match values.iter().find(|(name, _)| rest.starts_with(name)) {
                Some((name, value)) => {
                    out.push_str(&value.to_string_lossy());
                    rest = &rest[name.len()..];
                }
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out + rest
    }
}
