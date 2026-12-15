use crate::probe::test_pe::TestPe;
use crate::probe::{ProbeLimits, probe_folder};
use crate::test_support::put;
use lapis_domain::FeatureSource;

const DLL_PAYLOAD: &[u8] = b"SteamUser023 STEAMUSERSTATS_INTERFACE_VERSION012 STEAMREMOTESTORAGE_INTERFACE_VERSION016 SteamFriends017 SteamMatchMaking009 SteamNetworkingSockets012";

fn game(with_exe_tokens: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let dll = TestPe::gui()
        .with_version([8, 60, 0, 0], "Steam")
        .with_payload(DLL_PAYLOAD);
    put(dir.path(), "steam_api64.dll", &dll.build());
    let payload: &[u8] = if with_exe_tokens {
        b"STEAMUSERSTATS_INTERFACE_VERSION012\0SetRichPresence"
    } else {
        b""
    };
    put(
        dir.path(),
        "Game.exe",
        &TestPe::gui().with_payload(payload).build(),
    );
    dir
}

#[test]
fn features_come_from_the_game_when_it_has_steam_tokens() {
    let dir = game(true);
    let probe = probe_folder(dir.path(), "Game", &ProbeLimits::default()).unwrap();
    let steam = probe.steamworks.unwrap();
    assert_eq!(steam.dll, "steam_api64.dll");
    assert_eq!(steam.dll_version.as_deref(), Some("8.60.0.0"));
    assert_eq!(steam.sdk_version.as_deref(), Some(">=1.50"));
    let mut sorted = steam.interfaces.clone();
    sorted.sort();
    assert_eq!(steam.interfaces, sorted);
    assert!(steam.interfaces.contains(&"SteamUser023".to_owned()));
    assert_eq!(steam.feature_source, FeatureSource::Game);
    let f = steam.features;
    assert_eq!(
        (f.achievements, f.cloud, f.rich_presence, f.multiplayer),
        (true, false, true, false)
    );
}

#[test]
fn without_game_tokens_the_dll_decides() {
    let dir = game(false);
    let steam = probe_folder(dir.path(), "Game", &ProbeLimits::default())
        .unwrap()
        .steamworks
        .unwrap();
    assert_eq!(steam.feature_source, FeatureSource::Dll);
    let f = steam.features;
    assert!(f.achievements && f.cloud && f.multiplayer);
    assert!(!f.rich_presence, "the dll payload has no SetRichPresence");
}

#[test]
fn no_library_means_no_steamworks_and_a_so_has_no_version() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "Game.exe", &TestPe::gui().build());
    let probe = probe_folder(dir.path(), "Game", &ProbeLimits::default()).unwrap();
    assert_eq!(probe.steamworks, None);

    put(dir.path(), "libsteam_api.so", b"SteamUser023");
    let steam = probe_folder(dir.path(), "Game", &ProbeLimits::default())
        .unwrap()
        .steamworks
        .unwrap();
    assert_eq!(
        (steam.dll.as_str(), steam.dll_version),
        ("libsteam_api.so", None)
    );
}

#[test]
fn the_per_file_cap_hides_late_interfaces() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = vec![0u8; 4096];
    bytes.extend_from_slice(b"SteamUser023");
    put(dir.path(), "steam_api.dll", &bytes);
    let limits = ProbeLimits {
        scan_bytes_per_file: 1024,
        ..Default::default()
    };
    let steam = probe_folder(dir.path(), "G", &limits)
        .unwrap()
        .steamworks
        .unwrap();
    assert!(steam.interfaces.is_empty());
    assert_eq!(steam.sdk_version, None);
}

#[test]
fn every_library_is_listed_shallowest_first() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "a/b/steam_api.dll", b"SteamUser023");
    put(dir.path(), "steam_api.dll", b"SteamUser023");
    put(dir.path(), "steam_api64.dll", b"SteamUser023");
    put(dir.path(), "bin/libsteam_api.dylib", b"SteamUser023");
    let steam = probe_folder(dir.path(), "G", &ProbeLimits::default())
        .unwrap()
        .steamworks
        .unwrap();
    assert_eq!(steam.dll, "steam_api64.dll");
    assert_eq!(
        steam.libraries,
        [
            "steam_api64.dll",
            "steam_api.dll",
            "bin/libsteam_api.dylib",
            "a/b/steam_api.dll"
        ]
    );
    assert!(steam.libraries.iter().all(|l| !l.contains('\\')));
}

#[test]
fn a_lone_dylib_is_found_and_the_list_is_capped() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "Contents/MacOS/libsteam_api.dylib",
        b"SteamUser023",
    );
    let steam = probe_folder(dir.path(), "G", &ProbeLimits::default())
        .unwrap()
        .steamworks
        .unwrap();
    assert_eq!(steam.dll, "Contents/MacOS/libsteam_api.dylib");
    assert_eq!(steam.libraries, ["Contents/MacOS/libsteam_api.dylib"]);

    let many = tempfile::tempdir().unwrap();
    for i in 0..20 {
        put(
            many.path(),
            &format!("p{i:02}/steam_api.dll"),
            b"SteamUser023",
        );
    }
    let steam = probe_folder(many.path(), "G", &ProbeLimits::default())
        .unwrap()
        .steamworks
        .unwrap();
    assert_eq!(steam.libraries.len(), 16);
    assert_eq!(steam.libraries[0], "p00/steam_api.dll");
    assert_eq!(steam.libraries[15], "p15/steam_api.dll");
}
