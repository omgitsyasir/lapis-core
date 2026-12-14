//! Names that identify anti-cheat and DRM on disk. A name matches only as a whole: substring
//! matching flags `AdobeClient.dll` as BattlEye's `beclient`.
//!
//! Denuvo is mostly undetectable on disk (it is inside the game's own binary), so the store
//! metadata flags are the primary source for it and these names are only a backstop.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    AntiCheat,
    Drm,
}

const MARKERS: &[(&str, Kind, &[&str])] = &[
    (
        "EasyAntiCheat",
        Kind::AntiCheat,
        &[
            "easyanticheat",
            "easyanticheateos",
            "easyanticheatx64",
            "easyanticheatx86",
            "easyanticheateossetup",
            "easyanticheatsetup",
            "startprotectedgame",
            "eaclauncher",
        ],
    ),
    (
        "BattlEye",
        Kind::AntiCheat,
        &[
            "battleye",
            "beservice",
            "beservicex64",
            "beclient",
            "beclientx64",
        ],
    ),
    (
        "GameGuard",
        Kind::AntiCheat,
        &["gameguard", "npggnt", "npggnt64"],
    ),
    ("XIGNCODE3", Kind::AntiCheat, &["xigncode", "x3xem"]),
    ("Vanguard", Kind::AntiCheat, &["vgksys", "vgcexe"]),
    ("FACEIT", Kind::AntiCheat, &["faceitac"]),
    ("EQU8", Kind::AntiCheat, &["equ8"]),
    ("Denuvo", Kind::Drm, &["denuvo", "denuvo64"]),
    (
        "VMProtect",
        Kind::Drm,
        &["vmprotectsdk32", "vmprotectsdk64"],
    ),
];

/// Anti-cheat names only the folder probe reports. They are advisory: kept apart from
/// `MARKERS` so the overlay guard in `inspect_protection` behaves exactly as before.
const ADVISORY_ANTI_CHEAT: &[(&str, &[&str])] = &[
    (
        "PunkBuster",
        &["punkbuster", "pbsvc", "pnkbstra", "pnkbstrb"],
    ),
    ("Vanguard", &["vgk", "vgc"]),
    ("GameGuard", &["nprotect"]),
    ("Denuvo Anti-Cheat", &["denuvoanticheat"]),
    (
        "EA AntiCheat",
        &[
            "eaanticheat",
            "eaanticheatinstaller",
            "eaanticheatgameservicelauncher",
        ],
    ),
];

pub(crate) fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// What a file or folder name identifies. Files also match without their extension.
pub(crate) fn match_name(name: &str, is_file: bool) -> Option<(&'static str, Kind)> {
    let full = normalize(name);
    let stem = name
        .rsplit_once('.')
        .filter(|_| is_file)
        .map(|(stem, _)| normalize(stem));
    MARKERS
        .iter()
        .find(|(_, _, names)| {
            names
                .iter()
                .any(|n| *n == full || stem.as_deref() == Some(*n))
        })
        .map(|(vendor, kind, _)| (*vendor, *kind))
}

/// What a PE section name identifies.
pub(crate) fn match_section(name: &str) -> Option<&'static str> {
    match name {
        ".bind" => Some("SteamStub"),
        ".themida" | ".winlice" => Some("Themida"),
        _ if name.starts_with(".vmp") => Some("VMProtect"),
        _ => None,
    }
}

/// What the probe reports for a name: the shared anti-cheat markers plus the advisory ones.
pub(crate) fn match_probe_anti_cheat(name: &str, is_file: bool) -> Option<&'static str> {
    if let Some((vendor, Kind::AntiCheat)) = match_name(name, is_file) {
        return Some(vendor);
    }
    let full = normalize(name);
    let stem = name
        .rsplit_once('.')
        .filter(|_| is_file)
        .map(|(stem, _)| normalize(stem));
    ADVISORY_ANTI_CHEAT
        .iter()
        .find(|(_, names)| {
            names
                .iter()
                .any(|n| *n == full || stem.as_deref() == Some(*n))
        })
        .map(|(vendor, _)| *vendor)
}
