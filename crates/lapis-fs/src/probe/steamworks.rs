//! Steamworks facts from the `steam_api` library and the binaries that call it.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lapis_domain::{FeatureSource, SteamFeatures, SteamworksInfo};

use crate::probe::ProbeLimits;
use crate::probe::pe_version::read_meta;
use crate::probe::scan::scan_file;
use crate::probe::sdk_table::{TABLE, infer_sdk};
use crate::probe::walk::{Found, Walked};

fn is_versioned(token: &str) -> bool {
    token.len() > 3
        && token.as_bytes()[token.len() - 3..]
            .iter()
            .all(u8::is_ascii_digit)
}

fn features(tokens: &BTreeSet<String>) -> SteamFeatures {
    let any = |pred: &dyn Fn(&str) -> bool| tokens.iter().any(|t| pred(t));
    SteamFeatures {
        achievements: any(&|t| {
            t.starts_with("STEAMUSERSTATS_") || t.starts_with("SteamAPI_ISteamUserStats_")
        }),
        cloud: any(&|t| {
            t.starts_with("STEAMREMOTESTORAGE_") || t.starts_with("SteamAPI_ISteamRemoteStorage_")
        }),
        rich_presence: tokens.contains("SetRichPresence"),
        multiplayer: any(&|t| {
            t.starts_with("SteamMatchMaking")
                || t.starts_with("SteamNetworking")
                || t.starts_with("SteamAPI_ISteamMatchmaking_")
        }),
    }
}

/// The most libraries [`SteamworksInfo::libraries`] lists.
const MAX_LIBRARIES: usize = 16;

/// Shallowest first, `steam_api64.dll` first on equal depth, then by path.
fn library_order(found: &Found) -> (usize, bool, String) {
    (
        found.depth,
        !found.rel.to_ascii_lowercase().ends_with("steam_api64.dll"),
        found.rel.clone(),
    )
}

/// The libraries in [`library_order`]; the first is the one analyzed.
fn ordered_libraries(libs: &[Found]) -> Vec<&Found> {
    let mut ordered: Vec<&Found> = libs.iter().collect();
    ordered.sort_by_cached_key(|f| library_order(f));
    ordered
}

pub(crate) fn analyze(
    walked: &Walked,
    top_exe: Option<PathBuf>,
    limits: &ProbeLimits,
    budget: &mut u64,
) -> Option<SteamworksInfo> {
    let ordered = ordered_libraries(&walked.steam_libs);
    let lib = *ordered.first()?;
    let libraries = ordered
        .iter()
        .take(MAX_LIBRARIES)
        .map(|f| f.rel.clone())
        .collect();
    let dll_version = if lib.rel.to_ascii_lowercase().ends_with(".dll") {
        read_meta(&lib.path).ok().and_then(|m| m.file_version)
    } else {
        None
    };
    let dll_tokens = scan_file(&lib.path, limits.scan_bytes_per_file, budget);
    let interfaces: Vec<String> = dll_tokens
        .iter()
        .filter(|t| is_versioned(t))
        .cloned()
        .collect();

    let mut game_tokens = BTreeSet::new();
    let consumers = top_exe
        .into_iter()
        .chain(walked.consumers.iter().map(|f| f.path.clone()));
    for path in consumers {
        game_tokens.extend(scan_file(&path, limits.scan_bytes_per_file, budget));
    }
    let (source, basis) = if game_tokens.is_empty() {
        (FeatureSource::Dll, &dll_tokens)
    } else {
        (FeatureSource::Game, &game_tokens)
    };
    Some(SteamworksInfo {
        dll: lib.rel.clone(),
        dll_version,
        sdk_version: infer_sdk(&interfaces, TABLE),
        interfaces,
        features: features(basis),
        feature_source: source,
        libraries,
    })
}
