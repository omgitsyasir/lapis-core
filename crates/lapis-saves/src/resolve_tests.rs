use std::fs;

use super::*;

fn windows(install: &Path) -> ResolveContext {
    ResolveContext {
        env: HostEnv::new(Os::Windows, "C:/Users/me"),
        runtime: Runtime::Native,
        install_dir: install.to_path_buf(),
        prefix: None,
    }
}

fn rules(paths: &[&str]) -> Vec<SavePathRule> {
    paths
        .iter()
        .map(|p| SavePathRule::file(*p, vec![]))
        .collect()
}

fn paths(resolution: &Resolution) -> Vec<PathBuf> {
    resolution
        .locations
        .iter()
        .map(|l| l.path.clone())
        .collect()
}

#[test]
fn windows_variables_and_overrides() {
    let mut ctx = windows(Path::new("C:/games/g"));
    ctx.env = ctx.env.with_var("Documents", "D:/OneDrive/Docs");
    let found = resolve_rules(
        &ctx,
        &rules(&[
            "%appdata%\\G",
            "%LOCALAPPDATA%/G/",
            "%DOCUMENTS%/G",
            "{InstallDir}/save",
            "profile.dat",
        ]),
    )
    .unwrap();

    assert_eq!(
        paths(&found),
        [
            PathBuf::from("C:/Users/me/AppData/Roaming/G"),
            PathBuf::from("C:/Users/me/AppData/Local/G"),
            PathBuf::from("D:/OneDrive/Docs/G"),
            PathBuf::from("C:/games/g/save"),
            PathBuf::from("C:/games/g/profile.dat"),
        ]
    );
    assert_eq!(found.locations[0].rule, "%APPDATA%/G");
    assert_eq!(found.locations[1].rule, "%LOCALAPPDATA%/G");
    assert!(found.locations.iter().all(|l| !l.broad));
}

#[test]
fn shared_folders_are_broad() {
    let ctx = windows(Path::new("C:/games/g"));
    let found = resolve_rules(
        &ctx,
        &rules(&[
            "%APPDATA%",
            "%USERPROFILE%/AppData/LocalLow",
            "%DOCUMENTS%",
            "{InstallDir}",
            "C:/",
            "C:/Users",
        ]),
    )
    .unwrap();

    assert_eq!(found.locations.len(), 6);
    assert!(found.locations.iter().all(|l| l.broad), "{found:?}");
}

#[test]
fn xdg_defaults_and_overrides() {
    let mut ctx = windows(Path::new("/games/g"));
    ctx.env = HostEnv::new(Os::Linux, "/home/me").with_var("XDG_CONFIG_HOME", "/cfg");
    let found = resolve_rules(
        &ctx,
        &rules(&[
            "~/.g",
            "$HOME/g",
            "${XDG_DATA_HOME}/g",
            "$XDG_CONFIG_HOME/g",
            "$XDG_STATE_HOME/g",
        ]),
    )
    .unwrap();

    assert_eq!(
        paths(&found),
        [
            PathBuf::from("/home/me/.g"),
            PathBuf::from("/home/me/g"),
            PathBuf::from("/home/me/.local/share/g"),
            PathBuf::from("/cfg/g"),
            PathBuf::from("/home/me/.local/state/g"),
        ]
    );
}

#[test]
fn relative_paths_use_the_working_folder() {
    let ctx = windows(Path::new("C:/games/g"));
    let mut rule = SavePathRule::file("save", vec![]);
    rule.working_dir = Some("bin".to_owned());
    let found = resolve_rules(&ctx, &[rule]).unwrap();

    assert_eq!(paths(&found), [PathBuf::from("C:/games/g/bin/save")]);
    assert_eq!(found.locations[0].rule, "bin/save");
}

#[test]
fn a_proton_prefix_is_searched_without_case() {
    let dir = tempfile::tempdir().unwrap();
    let drive_c = dir.path().join("pfx/drive_c");
    let roaming = drive_c.join("users/steamuser/appdata/Roaming/MyGame");
    fs::create_dir_all(&roaming).unwrap();
    let mut ctx = windows(&dir.path().join("game"));
    ctx.env = HostEnv::new(Os::Linux, "/home/me");
    ctx.runtime = Runtime::Proton;
    assert!(matches!(
        resolve_rules(&ctx, &[]),
        Err(SavesError::PrefixRequired)
    ));

    ctx.prefix = Some(PrefixTarget::proton(dir.path()));
    let found = resolve_rules(
        &ctx,
        &rules(&["%APPDATA%/mygame", "C:\\users\\Steamuser\\x", "%PUBLIC%/g"]),
    )
    .unwrap();
    assert_eq!(
        paths(&found),
        [
            roaming,
            drive_c.join("users/steamuser/x"),
            drive_c.join("users/Public/g"),
        ]
    );
    assert!(found.locations.iter().all(|l| l.ignore_case && !l.broad));
}

#[test]
fn every_skipped_rule_says_why() {
    let ctx = windows(Path::new("C:/games/g"));
    let mut all = rules(&["a/*.sav", "%NOPE%/x", "../x", "a/%USERNAME%", "x", "y"]);
    all[4].kind = SavePathKind::Registry;
    all[5].is_regex = true;
    let found = resolve_rules(&ctx, &all).unwrap();
    let reasons: Vec<SkipReason> = found.skipped.iter().map(|s| s.reason).collect();

    assert!(found.locations.is_empty());
    assert_eq!(
        reasons,
        [
            SkipReason::Wildcard,
            SkipReason::UnknownVariable,
            SkipReason::Escapes,
            SkipReason::UnknownVariable,
            SkipReason::Registry,
            SkipReason::Regex,
        ]
    );

    let mut linux = windows(Path::new("/g"));
    linux.env = HostEnv::new(Os::Linux, "/home/me");
    let found = resolve_rules(&linux, &rules(&["D:/x", "%APPDATA%/x"])).unwrap();
    let reasons: Vec<SkipReason> = found.skipped.iter().map(|s| s.reason).collect();
    assert_eq!(
        reasons,
        [SkipReason::OtherDrive, SkipReason::UnknownVariable]
    );
}

#[test]
fn the_documents_folder_is_broad() {
    let mut linux = windows(Path::new("/games/g"));
    linux.env = HostEnv::new(Os::Linux, "/home/me").with_var("XDG_DOCUMENTS_DIR", "/docs/mine");
    let found = resolve_rules(
        &linux,
        &rules(&[
            "~/Documents",
            "$HOME/Documents",
            "/docs/mine",
            "~/Documents/g",
        ]),
    )
    .unwrap();
    let broad: Vec<bool> = found.locations.iter().map(|l| l.broad).collect();
    assert_eq!(broad, [true, true, true, false]);

    // Moving the known folder doesn't make the default one the game's own.
    let mut moved = windows(Path::new("C:/games/g"));
    moved.env = moved.env.with_var("DOCUMENTS", "D:/OneDrive/Docs");
    let found = resolve_rules(&moved, &rules(&["%USERPROFILE%/Documents", "%DOCUMENTS%"])).unwrap();
    assert!(found.locations.iter().all(|l| l.broad), "{found:?}");
}
