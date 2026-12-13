use std::path::{Path, PathBuf};

use lapis_domain::{Os, Runtime, SavePathRule};

use super::*;
use crate::{ResolveContext, StoreUsers, is_shared_folder, resolve_rules};

const LOCAL: &[&str] = &[
    "//localhost/C$/Users/me",
    r"\\?\UNC\localhost\C$\x",
    r"\\.\unc\LOCALHOST\share\x",
    "//127.0.0.1/share/x",
    "//127.8.9.10./share/x",
    "//box.localhost/share/x",
    "//--1.ipv6-literal.net/share/x",
    "//0--1.ipv6-literal.net/share/x",
    "//MyPc/Users/me",
    "//mypc.lan/Users/me",
    "//otherhost/C$/x",
    "//otherhost/admin$. /x",
    "//nas/games",
    "//nas/games/",
    "//nas/games/. ",
    "//nas",
    "//nas/games/Title/../..",
];

const ELSEWHERE: &[&str] = &[
    "//nas/games/Title",
    "//fs/users$/me/Documents/Game",
    "//mypcx/Users/me",
    "//128.0.0.1/share/x",
    "//?/C:/games/g",
    r"\\.\C:\games\g",
    "/nas/games",
    "C:/games/g",
];

fn windows(home: &Path) -> HostEnv {
    HostEnv::new(Os::Windows, home).with_var("ComputerName", "MYPC")
}

#[test]
fn a_network_path_to_this_computer_or_a_whole_share_is_told_by_its_text() {
    let env = windows(Path::new("home"));
    for path in LOCAL {
        assert!(may_be_local(&env, Path::new(path)), "{path}");
    }
    for path in ELSEWHERE {
        assert!(!may_be_local(&env, Path::new(path)), "{path}");
    }
    let linux = HostEnv::new(Os::Linux, "home");
    assert!(!may_be_local(&linux, Path::new("//localhost/x/y")));
}

#[test]
fn such_a_path_is_a_broad_save_location_and_a_shared_folder() {
    let dir = tempfile::tempdir().unwrap();
    let env = windows(&dir.path().join("home"));
    let context = ResolveContext {
        env: env.clone(),
        runtime: Runtime::Native,
        install_dir: dir.path().join("install"),
        prefix: None,
        users: StoreUsers::default(),
    };
    // None of these is looked up, so no network is needed.
    let rules: Vec<SavePathRule> = LOCAL
        .iter()
        .filter(|p| !p.contains(".."))
        .map(|p| SavePathRule::file(*p, vec![]))
        .collect();

    let found = resolve_rules(&context, &rules).unwrap();

    assert!(!found.locations.is_empty());
    for location in &found.locations {
        assert!(location.broad, "{location:?}");
    }
    for path in LOCAL {
        assert!(
            is_shared_folder(&env, None, &PathBuf::from(path)).unwrap(),
            "{path}"
        );
    }
}
