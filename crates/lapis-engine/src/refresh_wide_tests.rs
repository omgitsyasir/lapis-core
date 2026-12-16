use lapis_domain::SavePathRule;

use super::*;

#[test]
fn a_working_dir_counts_toward_how_wide_a_save_rule_is() {
    let rule = |path: &str, dir: &str, include: &[&str]| {
        let mut rule = SavePathRule::file(path, vec![]);
        rule.working_dir = Some(dir.into());
        rule.include = include.iter().map(|p| (*p).to_owned()).collect();
        rule
    };
    for (path, dir) in [
        (".", "%APPDATA%"),
        ("Roaming", "%USERPROFILE%/AppData"),
        ("My Games", "%USERPROFILE%\\Documents\\"),
        ("share", "~/.local"),
    ] {
        assert!(too_wide(&rule(path, dir, &[])), "{dir} {path}");
    }
    assert!(too_wide(&rule(".", "%APPDATA%", &["*"])));
    assert!(too_wide(&rule("%APPDATA%", "saves", &[])));
    assert!(!too_wide(&rule("Game", "%APPDATA%", &[])));
    assert!(!too_wide(&rule("Documents", "data", &[])));
    assert!(!too_wide(&rule("%APPDATA%/Game", "%APPDATA%", &[])));
    for dir in [".", "", "{InstallDir}"] {
        assert!(!too_wide(&rule(".", dir, &["*.sav"])), "{dir}");
        assert!(too_wide(&rule(".", dir, &[])), "{dir}");
    }
}

#[test]
fn a_save_rule_over_a_shared_folder_is_too_wide() {
    let rule = |path: &str, include: &[&str]| {
        let mut rule = SavePathRule::file(path, vec![]);
        rule.include = include.iter().map(|p| (*p).to_owned()).collect();
        rule
    };
    for path in [
        "%APPDATA%",
        "%LOCALAPPDATA%\\",
        "~",
        "$HOME",
        "~/.config",
        "~/.local/share/",
        "%USERPROFILE%/Documents",
        "%USERPROFILE%\\AppData\\LocalLow",
        "%USERPROFILE%/Documents./My Games",
        "%USERPROFILE%/./Saved Games/ ",
        "Documents",
        ".",
        "{InstallDir}",
    ] {
        assert!(too_wide(&rule(path, &[])), "{path}");
    }
    assert!(too_wide(&rule("%APPDATA%", &["*.sav"])));
    for path in [
        "%APPDATA%/Game",
        "~/.config/game",
        "saves",
        "{InstallDir}/save",
    ] {
        assert!(!too_wide(&rule(path, &[])), "{path}");
    }
    for path in ["{InstallDir}", "."] {
        assert!(!too_wide(&rule(path, &["*.sav"])), "{path}");
    }
}

#[test]
fn a_short_name_is_too_wide_wherever_it_stands() {
    let rule = |path: &str, dir: Option<&str>| {
        let mut rule = SavePathRule::file(path, vec![]);
        rule.include = vec!["*".into()];
        rule.working_dir = dir.map(Into::into);
        rule
    };
    for path in [
        "%USERPROFILE%/DOCUME~1",
        "%USERPROFILE%\\DOWNLO~1",
        "%USERPROFILE%/savedg~1. ",
        "%USERPROFILE%/APPDAT~1/Roaming",
        "~/DOCUME~1",
        "{InstallDir}/SAVEDA~2.OLD",
    ] {
        assert!(too_wide(&rule(path, None)), "{path}");
    }
    assert!(too_wide(&rule("Game", Some("%USERPROFILE%/DOCUME~1"))));
    for path in [
        "%APPDATA%/Game~",
        "%APPDATA%/Game~one",
        "%APPDATA%/A Long Game Name~1",
        "%APPDATA%/~1",
    ] {
        assert!(!too_wide(&rule(path, None)), "{path}");
    }
}

#[test]
fn a_media_or_cloud_folder_is_too_wide_and_a_game_folder_in_it_is_not() {
    for path in [
        "%USERPROFILE%/Pictures",
        "%USERPROFILE%/Videos",
        "~/Music",
        "~/Movies",
        "%USERPROFILE%/OneDrive",
        "%USERPROFILE%/OneDrive/Documents",
        "%USERPROFILE%\\OneDrive - Contoso\\Pictures",
    ] {
        let folder = SavePathRule::file(path, vec![]);
        assert!(too_wide(&folder), "{path}");
        let game = SavePathRule::file(format!("{path}/Game"), vec![]);
        assert!(!too_wide(&game), "{path}");
    }
    // Inside the install folder the name means nothing.
    assert!(!too_wide(&SavePathRule::file("OneDrive", vec![])));
}

/// The folders refused everywhere since 0.1.0-beta.8.
pub(crate) const SHARED: &[&str] = &[
    "%DOCUMENTS%",
    "%DOCUMENTS%/My Games",
    "%SAVEDGAMES%",
    "%LOCALLOW%",
    "%PROGRAMDATA%",
    "%PUBLIC%",
    "%PUBLIC%/Documents",
    "%USERPROFILE%/Documents/My Games",
    "$XDG_DATA_HOME",
    "$XDG_CONFIG_HOME",
    "${XDG_STATE_HOME}",
    "$XDG_CACHE_HOME",
    "$XDG_RUNTIME_HOME",
];

#[test]
fn an_anchor_is_judged_by_the_folder_it_stands_for() {
    for path in SHARED {
        assert!(too_wide(&SavePathRule::file(*path, vec![])), "{path}");
        let slash = format!("{path}/");
        assert!(too_wide(&SavePathRule::file(slash, vec![])), "{path}/");
    }
    assert!(too_wide(&SavePathRule::file(
        "%documents%/my games",
        vec![]
    )));
    for path in [
        "%DOCUMENTS%/My Games/Foo",
        "%SAVEDGAMES%/Foo",
        "%PUBLIC%/Documents/Steam/CODEX",
        "%PROGRAMDATA%/Foo",
        "$XDG_DATA_HOME/foo",
        "${XDG_CONFIG_HOME}/foo",
        "$XDG_RUNTIME_HOME/foo",
        "%APPDATA%/Foo",
    ] {
        assert!(!too_wide(&SavePathRule::file(path, vec![])), "{path}");
    }
}
