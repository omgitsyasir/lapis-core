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
        !self.blocking_reasons().is_empty()
    }

    /// Why the overlay is blocked, in player-readable form. Empty when it isn't.
    pub fn blocking_reasons(&self) -> Vec<String> {
        let drm = self
            .drm
            .iter()
            .filter(|d| contains_any(d, INVASIVE_DRM))
            .map(|d| format!("invasive DRM: {d}"));
        let anti_cheat = self
            .anti_cheat
            .iter()
            .filter(|a| is_kernel_anti_cheat(a))
            .map(|a| format!("kernel anti-cheat: {a}"));
        let notice = self
            .notice
            .iter()
            .filter(|n| contains_any(n, INVASIVE_DRM) || contains_any(n, KERNEL_ANTI_CHEAT))
            .map(|n| format!("store notice: {n}"));
        drm.chain(anti_cheat).chain(notice).collect()
    }

    /// The kernel anti-cheat among what is known, in player-readable form. DRM never counts.
    pub fn kernel_anti_cheat(&self) -> Vec<String> {
        let named = self
            .anti_cheat
            .iter()
            .filter(|a| is_kernel_anti_cheat(a))
            .map(|a| format!("kernel anti-cheat: {a}"));
        let notice = self
            .notice
            .iter()
            .filter(|n| contains_any(n, KERNEL_ANTI_CHEAT))
            .map(|n| format!("store notice: {n}"));
        named.chain(notice).collect()
    }

    /// Everything either side knows. Names are compared without case; both notices are
    /// kept, so merging never loses a reason to block.
    pub fn merge(&self, other: &Self) -> Self {
        let notice = match (&self.notice, &other.notice) {
            (Some(a), Some(b)) if a != b => Some(format!("{a}\n{b}")),
            (a, b) => a.clone().or_else(|| b.clone()),
        };
        Self {
            drm: union(&self.drm, &other.drm),
            anti_cheat: union(&self.anti_cheat, &other.anti_cheat),
            notice,
            requires_third_party_account: self.requires_third_party_account
                || other.requires_third_party_account,
        }
    }
}

fn union(first: &[String], second: &[String]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for name in first.iter().chain(second) {
        if !all.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
            all.push(name.clone());
        }
    }
    all
}

fn is_kernel_anti_cheat(name: &str) -> bool {
    contains_any(name, KERNEL_ANTI_CHEAT) || SHORT_ANTI_CHEAT.contains(&normalize(name).as_str())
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
    fn merging_unions_names_and_keeps_every_reason() {
        let mut metadata = with(&["SteamStub"], &[]);
        metadata.notice = Some("Online only".into());
        let mut found = with(&["steamstub", "VMProtect"], &["BattlEye"]);
        found.requires_third_party_account = true;
        let merged = metadata.merge(&found);

        assert_eq!(merged.drm, ["SteamStub", "VMProtect"]);
        assert_eq!(merged.notice.as_deref(), Some("Online only"));
        assert!(merged.requires_third_party_account);
        assert_eq!(merged.blocking_reasons().len(), 2);
        assert!(metadata.blocking_reasons().is_empty());
    }

    #[test]
    fn only_kernel_anti_cheat_counts_as_such() {
        let mut found = with(&["Denuvo"], &["EAC", "Peacemaker"]);
        assert_eq!(found.kernel_anti_cheat(), ["kernel anti-cheat: EAC"]);
        found.notice = Some("Uses BattlEye".into());
        assert_eq!(found.kernel_anti_cheat().len(), 2);
        found.anti_cheat.clear();
        found.notice = Some("Uses Denuvo".into());
        assert!(found.kernel_anti_cheat().is_empty());
    }

    #[test]
    fn empty_is_unknown() {
        assert!(!ProtectionInfo::default().is_known());
        assert!(with(&["SteamStub"], &[]).is_known());
    }
}
