use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::{Os, Runtime, SavePathRule};

use crate::{HostEnv, ResolveContext, StoreUsers, is_shared_folder, resolve_rules};

/// A directory link: a symlink on Unix, a junction on Windows.
fn link(target: &Path, at: &Path) {
    // `mklink` reads a `/` as the start of a switch.
    let target: PathBuf = target.components().collect();
    let at: PathBuf = at.components().collect();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &at).unwrap();
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&at)
            .arg(&target)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}

#[test]
fn a_shared_folder_is_broad_by_any_name() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(home.join("Documents/Game")).unwrap();
    link(&home.join("Documents"), &home.join("Alias"));

    let mut shared = vec!["Alias"];
    if cfg!(windows) {
        shared.push("Documents::$INDEX_ALLOCATION");
        // Not every volume makes short names.
        if home.join("DOCUME~1").is_dir() {
            shared.push("DOCUME~1");
        }
    }
    let own = ["Alias/Game", "Documents/Game"];
    let rules: Vec<SavePathRule> = shared
        .iter()
        .chain(&own)
        .map(|p| SavePathRule::file(format!("%USERPROFILE%/{p}"), vec![]))
        .collect();
    let env = HostEnv::new(Os::Windows, home.clone());
    let context = ResolveContext {
        env: env.clone(),
        runtime: Runtime::Native,
        install_dir: dir.path().join("install"),
        prefix: None,
        users: StoreUsers::default(),
    };

    let found = resolve_rules(&context, &rules).unwrap();

    assert_eq!(found.locations.len(), rules.len(), "{found:?}");
    let broad: Vec<bool> = found.locations.iter().map(|l| l.broad).collect();
    let expected: Vec<bool> = (0..rules.len()).map(|i| i < shared.len()).collect();
    assert_eq!(broad, expected, "{found:?}");
    for name in &shared {
        assert!(
            is_shared_folder(&env, None, &home.join(name)).unwrap(),
            "{name}"
        );
    }
    for name in own {
        assert!(
            !is_shared_folder(&env, None, &home.join(name)).unwrap(),
            "{name}"
        );
    }
}
