//! Bounded streaming scan of a file for Steamworks tokens. Only reads; never executes.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

const CHUNK: usize = 1024 * 1024;
const OVERLAP: usize = 64;

/// Tokens that are a prefix followed by exactly three digits.
const VERSIONED: &[&str] = &[
    "SteamUser",
    "SteamFriends",
    "SteamUtils",
    "SteamMatchMaking",
    "SteamMatchMakingServers",
    "SteamNetworking",
    "SteamNetworkingSockets",
    "SteamNetworkingUtils",
    "SteamGameServer",
    "STEAMUSERSTATS_INTERFACE_VERSION",
    "STEAMREMOTESTORAGE_INTERFACE_VERSION",
    "STEAMAPPS_INTERFACE_VERSION",
    "STEAMUGC_INTERFACE_VERSION",
    "STEAMINVENTORY_INTERFACE_V",
    "STEAMHTTP_INTERFACE_VERSION",
];

/// Fixed tokens; the flat-API ones are prefixes that cover the specific names.
const FIXED: &[&str] = &[
    "SteamAPI_ISteamUserStats_",
    "SteamAPI_ISteamRemoteStorage_",
    "SetRichPresence",
    "SteamAPI_ISteamMatchmaking_",
    "SteamAPI_ISteamNetworkingSockets_",
];

/// Scans `path` for tokens, reading at most `cap` bytes and also at most `*budget`; what is
/// read is taken off `*budget`. An unreadable file yields what was found so far.
pub(crate) fn scan_file(path: &Path, cap: u64, budget: &mut u64) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let Ok(file) = File::open(path) else {
        return found;
    };
    let mut reader = file.take(cap.min(*budget));
    let mut window: Vec<u8> = Vec::with_capacity(CHUNK + OVERLAP);
    loop {
        let keep = window.len().min(OVERLAP);
        window.drain(..window.len() - keep);
        let before = window.len();
        let mut limited = (&mut reader).take(CHUNK as u64);
        if limited.read_to_end(&mut window).is_err() {
            break;
        }
        let read = window.len() - before;
        *budget = budget.saturating_sub(read as u64);
        let last = read < CHUNK;
        scan_bytes(&window, last, &mut found);
        if last {
            break;
        }
    }
    found
}

/// Tokens in `bytes`. A match ending at the very end of a non-final window is left for the
/// next window, which starts with the overlap.
pub(crate) fn scan_bytes(bytes: &[u8], last: bool, found: &mut BTreeSet<String>) {
    for (i, _) in bytes.iter().enumerate().filter(|(_, b)| **b == b'S') {
        let rest = &bytes[i..];
        for prefix in VERSIONED {
            let p = prefix.as_bytes();
            if rest.starts_with(p) {
                let digits = rest.get(p.len()..p.len() + 3);
                let after = rest.get(p.len() + 3).copied();
                let complete = after.is_some() || last;
                if complete
                    && digits.is_some_and(|d| d.iter().all(u8::is_ascii_digit))
                    && !after.is_some_and(|b| b.is_ascii_digit())
                {
                    found.insert(String::from_utf8_lossy(&rest[..p.len() + 3]).into_owned());
                }
            }
        }
        for token in FIXED {
            if rest.starts_with(token.as_bytes()) {
                found.insert((*token).to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(bytes: &[u8]) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        scan_bytes(bytes, true, &mut found);
        found
    }

    #[test]
    fn versioned_and_fixed_tokens_are_found() {
        let found = scan(b"xx SteamUser023\0STEAMUSERSTATS_INTERFACE_VERSION012\0SetRichPresence");
        let tokens: Vec<&str> = found.iter().map(String::as_str).collect();
        assert_eq!(
            tokens,
            [
                "STEAMUSERSTATS_INTERFACE_VERSION012",
                "SetRichPresence",
                "SteamUser023"
            ]
        );
    }

    #[test]
    fn near_misses_are_ignored() {
        assert!(scan(b"SteamUser02 SteamUser0234 SteamMatchMakingServers").is_empty());
        let found = scan(b"SteamMatchMakingServers002");
        assert_eq!(found.len(), 1);
        assert!(found.contains("SteamMatchMakingServers002"));
    }

    #[test]
    fn a_token_across_a_chunk_boundary_is_found_and_the_cap_is_honoured() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        let mut bytes = vec![0u8; CHUNK - 5];
        bytes.extend_from_slice(b"SteamUser023");
        bytes.resize(3 * CHUNK, 0);
        bytes.extend_from_slice(b"SteamFriends017");
        std::fs::write(&path, &bytes).unwrap();

        let mut budget = u64::MAX;
        let found = scan_file(&path, u64::MAX, &mut budget);
        assert!(found.contains("SteamUser023") && found.contains("SteamFriends017"));

        let mut budget = u64::MAX;
        let found = scan_file(&path, 2 * CHUNK as u64, &mut budget);
        assert!(found.contains("SteamUser023") && !found.contains("SteamFriends017"));
        assert_eq!(budget, u64::MAX - 2 * CHUNK as u64);
    }
}
