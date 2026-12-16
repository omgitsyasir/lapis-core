//! The INI layouts: CODEX, RUNE, OnlineFix and ALI213 (INI variant only).

use super::ini::IniFlavor;
use super::{AchievementFileParser, FileUnlock, ParseError};

/// One INI layout: its id, name, usual places and keys.
#[derive(Debug)]
pub(crate) struct IniFormat {
    id: &'static str,
    display_name: &'static str,
    default_paths: &'static [&'static str],
    flavor: IniFlavor,
}

impl AchievementFileParser for IniFormat {
    fn id(&self) -> &'static str {
        self.id
    }

    fn display_name(&self) -> &'static str {
        self.display_name
    }

    fn default_paths(&self) -> &'static [&'static str] {
        self.default_paths
    }

    fn parse(&self, bytes: &[u8]) -> Result<Vec<FileUnlock>, ParseError> {
        self.flavor.parse(bytes)
    }
}

/// The CODEX family keeps one section per achievement plus a header section.
const CODEX_FLAVOR: IniFlavor = IniFlavor {
    achieved_keys: &["Achieved"],
    time_keys: &["UnlockTime"],
    skip_sections: &["SteamAchievements"],
};

pub(crate) static CODEX: IniFormat = IniFormat {
    id: "codex",
    display_name: "CODEX",
    default_paths: &[
        "%PUBLIC%/Documents/Steam/CODEX/*/achievements.ini",
        "%APPDATA%/Steam/CODEX/*/achievements.ini",
    ],
    flavor: CODEX_FLAVOR,
};

pub(crate) static RUNE: IniFormat = IniFormat {
    id: "rune",
    display_name: "RUNE",
    default_paths: &["%PUBLIC%/Documents/Steam/RUNE/*/achievements.ini"],
    flavor: CODEX_FLAVOR,
};

pub(crate) static ONLINE_FIX: IniFormat = IniFormat {
    id: "onlineFix",
    display_name: "OnlineFix",
    default_paths: &["%PUBLIC%/Documents/OnlineFix/*/Stats/Achievements.ini"],
    flavor: IniFlavor {
        achieved_keys: &["achieved"],
        time_keys: &["timestamp"],
        skip_sections: &[],
    },
};

pub(crate) static ALI213: IniFormat = IniFormat {
    id: "ali213",
    display_name: "ALI213 (ini)",
    default_paths: &["{InstallDir}/Profile/*/Stats/Achievements.ini"],
    flavor: IniFlavor {
        achieved_keys: &["HaveAchieved", "Achieved"],
        time_keys: &["HaveAchievedTime", "UnlockTime"],
        skip_sections: &[],
    },
};

#[cfg(test)]
#[path = "ini_formats_tests.rs"]
mod tests;
