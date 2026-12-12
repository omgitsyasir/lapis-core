use serde::{Deserialize, Serialize};

// Markers are normalized: lowercase, no spaces, hyphens or underscores.
const INVASIVE_DRM: &[&str] = &["denuvo", "vmprotect", "arxan"];
const KERNEL_ANTI_CHEAT: &[&str] = &[
    "easyanticheat",
    "battleye",
    "vanguard",
    "ricochet",
    "nprotect",
    "gameguard",
    "xigncode",
    "faceit",
    "equ8",
    "mhyprot",
];
/// Too short to match inside another word: these only match a whole name.
const SHORT_ANTI_CHEAT: &[&str] = &["eac"];

/// DRM and anti-cheat a game is known to use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProtectionInfo {
    pub drm: Vec<String>,
    pub anti_cheat: Vec<String>,
    /// The store's own words.
    pub notice: Option<String>,
    pub requires_third_party_account: bool,
}

impl ProtectionInfo {
    /// Whether anything is known. An empty set means unknown, not "no DRM".
    pub fn is_known(&self) -> bool {
        !self.drm.is_empty()
            || !self.anti_cheat.is_empty()
            || self.notice.as_ref().is_some_and(|n| !n.trim().is_empty())
            || self.requires_third_party_account
    }

    /// Invasive DRM or kernel anti-cheat: an emulator must never be injected automatically.
    pub fn blocks_automatic_overlay(&self) -> bool {
        self.drm.iter().any(|d| contains_any(d, INVASIVE_DRM))
            || self.anti_cheat.iter().any(|a| {
                contains_any(a, KERNEL_ANTI_CHEAT)
                    || SHORT_ANTI_CHEAT.contains(&normalize(a).as_str())
            })
            || self.notice.as_ref().is_some_and(|n| {
                contains_any(n, INVASIVE_DRM) || contains_any(n, KERNEL_ANTI_CHEAT)
            })
    }
}

fn contains_any(value: &str, markers: &[&str]) -> bool {
    let normalized = normalize(value);
    markers.iter().any(|m| normalized.contains(m))
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_'))
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(drm: &[&str], anti_cheat: &[&str]) -> ProtectionInfo {
        ProtectionInfo {
            drm: drm.iter().map(|s| (*s).to_owned()).collect(),
            anti_cheat: anti_cheat.iter().map(|s| (*s).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn blocks_invasive_drm_and_kernel_anti_cheat() {
        assert!(with(&["Denuvo Anti-Tamper"], &[]).blocks_automatic_overlay());
        assert!(with(&[], &["Easy Anti-Cheat"]).blocks_automatic_overlay());
        assert!(with(&[], &["EAC"]).blocks_automatic_overlay());
        assert!(!with(&["SteamStub"], &["Peacemaker"]).blocks_automatic_overlay());
    }

    #[test]
    fn empty_is_unknown() {
        assert!(!ProtectionInfo::default().is_known());
        assert!(with(&["SteamStub"], &[]).is_known());
    }
}
