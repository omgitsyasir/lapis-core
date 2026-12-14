//! Maps Steamworks interface versions to the SDK that introduced them (D3).
//!
//! The shipped table is deliberately small and conservative: every entry is a *lower bound*
//! (`exact: false`), chosen at or before the real introduction, so a hit never overstates the
//! SDK. Only `exact` entries may tighten an upper bound (the SDK before the next version
//! appeared); none of the shipped entries are, so real results are `>=x.y` or unknown.
//! Entries need a verifiable source before they are made exact or tightened.

/// One interface version and the first SDK (`major.minor`) known to ship it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SdkEntry {
    pub prefix: &'static str,
    pub version: u16,
    pub sdk: &'static str,
    /// Whether `sdk` is the exact SDK that introduced the version.
    pub exact: bool,
}

const fn lower(prefix: &'static str, version: u16, sdk: &'static str) -> SdkEntry {
    SdkEntry {
        prefix,
        version,
        sdk,
        exact: false,
    }
}

pub(crate) const TABLE: &[SdkEntry] = &[
    // SteamNetworkingSockets arrived with the 1.46 SDK.
    lower("SteamNetworkingSockets", 12, "1.46"),
    lower("SteamUser", 21, "1.40"),
    lower("SteamUser", 23, "1.50"),
    lower("SteamFriends", 17, "1.40"),
];

fn parse_sdk(s: &str) -> Option<(u32, u32)> {
    let (major, minor) = s.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn split_interface<'a>(name: &'a str, table: &[SdkEntry]) -> Option<(&'a str, u16)> {
    let (prefix, digits) = name.split_at(name.len().checked_sub(3)?);
    let version = digits.parse().ok()?;
    table
        .iter()
        .any(|e| e.prefix == prefix)
        .then_some((prefix, version))
}

/// The SDK range implied by `interfaces`: `"1.46-1.52"`, `">=1.53"`, `"1.57"`, or `None`.
pub(crate) fn infer_sdk(interfaces: &[String], table: &[SdkEntry]) -> Option<String> {
    let mut lower: Option<(u32, u32)> = None;
    let mut upper: Option<(u32, u32)> = None;
    for name in interfaces {
        let Some((prefix, version)) = split_interface(name, table) else {
            continue;
        };
        let Some(entry) = table
            .iter()
            .find(|e| e.prefix == prefix && e.version == version)
        else {
            continue;
        };
        let Some(sdk) = parse_sdk(entry.sdk) else {
            continue;
        };
        lower = lower.max(Some(sdk));
        let next = table
            .iter()
            .filter(|e| e.exact && e.prefix == prefix && e.version > version)
            .min_by_key(|e| e.version)
            .and_then(|e| parse_sdk(e.sdk));
        if let Some((major, minor)) = next.filter(|(_, minor)| *minor > 0) {
            upper = Some(upper.map_or((major, minor - 1), |u| u.min((major, minor - 1))));
        }
    }
    let (lo, hi) = (lower?, upper.filter(|u| Some(*u) >= lower));
    let text = |(a, b): (u32, u32)| format!("{a}.{b}");
    Some(match hi {
        Some(hi) if hi == lo => text(lo),
        Some(hi) => format!("{}-{}", text(lo), text(hi)),
        None => format!(">={}", text(lo)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn exact(prefix: &'static str, version: u16, sdk: &'static str) -> SdkEntry {
        SdkEntry {
            prefix,
            version,
            sdk,
            exact: true,
        }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn exact_entries_give_a_range_and_lower_bounds_do_not() {
        let synthetic = [
            exact("SteamUser", 21, "1.46"),
            exact("SteamUser", 22, "1.53"),
            exact("SteamFriends", 17, "1.43"),
        ];
        assert_eq!(
            infer_sdk(&names(&["SteamUser021", "SteamFriends017"]), &synthetic).as_deref(),
            Some("1.46-1.52")
        );
        assert_eq!(
            infer_sdk(&names(&["SteamUser022", "SteamFriends017"]), &synthetic).as_deref(),
            Some(">=1.53")
        );
        assert_eq!(
            infer_sdk(&names(&["SteamUser099", "SteamNope001"]), &synthetic),
            None
        );
        assert_eq!(infer_sdk(&[], &synthetic), None);
        let single = [exact("A", 1, "1.5"), exact("A", 2, "1.6")];
        assert_eq!(
            infer_sdk(&names(&["A001"]), &single).as_deref(),
            Some("1.5")
        );
    }

    #[test]
    fn the_real_table_only_reports_lower_bounds() {
        assert_eq!(
            infer_sdk(&names(&["SteamUser023"]), TABLE).as_deref(),
            Some(">=1.50")
        );
        assert_eq!(
            infer_sdk(&names(&["SteamUser021", "SteamUser023"]), TABLE).as_deref(),
            Some(">=1.50")
        );
        assert_eq!(infer_sdk(&names(&["SteamUtils010"]), TABLE), None);
        assert!(TABLE.iter().all(|e| parse_sdk(e.sdk).is_some()));
    }
}
