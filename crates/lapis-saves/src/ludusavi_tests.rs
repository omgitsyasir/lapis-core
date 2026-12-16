use lapis_domain::{Os, SavePathKind};

use super::*;

fn dirs() -> Vec<String> {
    vec!["Game Folder".into(), "Other".into()]
}

fn path(template: &str, os: Option<Os>) -> String {
    ludusavi_rule(template, os, &dirs()).unwrap().path
}

#[test]
fn placeholders_translate_to_portable_paths() {
    for (template, expected) in [
        ("<base>/saves", "{InstallDir}/saves"),
        ("<root>/<game>/saves", "{InstallDir}/saves"),
        ("<winAppData>/Foo", "%APPDATA%/Foo"),
        ("<winLocalAppData>/Foo", "%LOCALAPPDATA%/Foo"),
        ("<winLocalAppDataLow>/Co/G", "%LOCALLOW%/Co/G"),
        ("<winDocuments>/My Games/G", "%DOCUMENTS%/My Games/G"),
        ("<winPublic>/G", "%PUBLIC%/G"),
        ("<winProgramData>/G", "%PROGRAMDATA%/G"),
        ("<xdgData>/g", "$XDG_DATA_HOME/g"),
        ("<xdgConfig>/g", "$XDG_CONFIG_HOME/g"),
        (
            "<base>/<storeUserId>/s.sav",
            "{InstallDir}/{StoreUserId}/s.sav",
        ),
        ("<winAppData>/<game>/", "%APPDATA%/Game Folder"),
    ] {
        assert_eq!(path(template, None), expected, "{template}");
    }
}

#[test]
fn home_depends_on_the_os() {
    assert_eq!(path("<home>/.g", Some(Os::Windows)), "%USERPROFILE%/.g");
    assert_eq!(path("<home>/.g", Some(Os::Linux)), "~/.g");
    assert_eq!(path("<home>/.g", None), "~/.g");
}

#[test]
fn unknown_and_unfillable_placeholders_are_skipped() {
    for template in [
        "<root>/saves",
        "<root>",
        "<winDir>/g",
        "<storeGameId>/g",
        "<osUserName>/g",
        "<whatever>/g",
        "<base",
        "",
    ] {
        assert_eq!(
            ludusavi_rule(template, None, &dirs()),
            Err(SkipReason::UnknownVariable),
            "{template}"
        );
    }
    assert_eq!(
        ludusavi_rule("<winAppData>/<game>", None, &[]),
        Err(SkipReason::UnknownVariable)
    );
}

#[test]
fn double_star_and_inner_wildcards_are_skipped() {
    assert_eq!(
        ludusavi_rule("<base>/saves/**/*.sav", None, &dirs()),
        Err(SkipReason::Wildcard)
    );
    assert_eq!(
        ludusavi_rule("<base>/*/x.sav", None, &dirs()),
        Err(SkipReason::Wildcard)
    );
    let last = ludusavi_rule("<base>/saves/*.sav", None, &dirs()).unwrap();
    assert_eq!(
        (last.path.as_str(), last.include),
        ("{InstallDir}/saves", vec!["*.sav".to_owned()])
    );
}

#[test]
fn os_comes_from_when_and_output_matches_pcgw_conventions() {
    let rule = ludusavi_rule("<winAppData>/G", ludusavi_os("windows"), &dirs()).unwrap();
    assert_eq!(rule.os, vec![Os::Windows]);
    assert_eq!(rule.kind, SavePathKind::File);
    assert!(!rule.recursive && !rule.is_regex);
    assert_eq!(ludusavi_os("linux"), Some(Os::Linux));
    assert_eq!(ludusavi_os("mac"), Some(Os::Macos));
    assert_eq!(ludusavi_os("dos"), None);
    assert!(
        ludusavi_rule("<home>/g", None, &dirs())
            .unwrap()
            .os
            .is_empty()
    );
}
