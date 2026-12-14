use std::path::PathBuf;

use lapis_domain::{Os, Runtime, SavePathKind};

use super::*;
use crate::{HostEnv, ResolveContext, StoreUsers, resolve_rules};

fn path(template: &str) -> String {
    pcgw_rule(template, Os::Windows).unwrap().path
}

#[test]
fn variables_translate_to_portable_paths() {
    for (template, expected) in [
        ("{{p|game}}\\Saves", "{InstallDir}/Saves"),
        ("{{P|game}}\\Saves\\", "{InstallDir}/Saves"),
        ("{{p|appdata}}\\Foo", "%APPDATA%/Foo"),
        ("{{p|localappdata}}\\Foo\\Saves", "%LOCALAPPDATA%/Foo/Saves"),
        ("{{p|userprofile}}\\.foo", "%USERPROFILE%/.foo"),
        ("{{p|userprofile\\Documents}}\\Foo", "%DOCUMENTS%/Foo"),
        ("{{p|documents}}\\Foo", "%DOCUMENTS%/Foo"),
        (
            "{{p|userprofile\\appdata\\locallow}}\\Co\\G",
            "%LOCALLOW%/Co/G",
        ),
        ("{{p|programdata}}\\Foo", "%PROGRAMDATA%/Foo"),
        ("{{p|public}}\\Foo", "%PUBLIC%/Foo"),
        (
            "{{p|game}}\\{{p|uid}}\\s.sav",
            "{InstallDir}/{StoreUserId}/s.sav",
        ),
        ("{{p|xdgdatahome}}/foo", "$XDG_DATA_HOME/foo"),
        ("{{p|xdgconfighome}}/foo", "$XDG_CONFIG_HOME/foo"),
        ("{{p|linuxhome}}/.foo", "~/.foo"),
        ("~/.foo", "~/.foo"),
        ("{{p|appdata}}\\Foo<ref>see note</ref>", "%APPDATA%/Foo"),
        ("{{p|appdata}}\\Foo {{note|only in v2}}", "%APPDATA%/Foo "),
        ("{{p|appdata}}\\<user-id>\\x", "%APPDATA%/{StoreUserId}/x"),
        ("{{p|appdata}}\\<Steam-ID>", "%APPDATA%/{StoreUserId}"),
    ] {
        assert_eq!(path(template), expected, "{template}");
    }
}

#[test]
fn registry_roots_make_registry_rules() {
    let rule = pcgw_rule("{{p|hkcu}}\\Software\\Foo", Os::Windows).unwrap();
    assert_eq!(rule.kind, SavePathKind::Registry);
    assert_eq!(rule.path, "HKEY_CURRENT_USER/Software/Foo");
    let rule = pcgw_rule("{{p|hklm}}\\SOFTWARE\\Foo", Os::Windows).unwrap();
    assert_eq!(rule.path, "HKEY_LOCAL_MACHINE/SOFTWARE/Foo");
    assert!(
        pcgw_rule("{{p|wow64}}\\Foo", Os::Windows)
            .unwrap()
            .path
            .contains("Wow6432Node")
    );
    assert_eq!(rule.os, vec![Os::Windows]);
}

#[test]
fn unsupported_inputs_are_skipped_with_a_reason() {
    assert_eq!(
        pcgw_rule("{{p|steam}}\\userdata", Os::Windows),
        Err(PcgwSkip::UnsupportedVariable("steam".into()))
    );
    assert!(matches!(
        pcgw_rule("{{p|whatever}}\\x", Os::Windows),
        Err(PcgwSkip::UnsupportedVariable(_))
    ));
    assert!(matches!(
        pcgw_rule("{{file|a}}", Os::Windows),
        Err(PcgwSkip::UnsupportedVariable(_))
    ));
    assert_eq!(
        pcgw_rule("{{p|game}}\\Saves\\*.sav", Os::Windows),
        Err(PcgwSkip::Wildcard)
    );
    assert!(matches!(
        pcgw_rule("{{p|game}}\\<profile-name>", Os::Windows),
        Err(PcgwSkip::Placeholder(_))
    ));
    assert_eq!(pcgw_rule("  ", Os::Windows), Err(PcgwSkip::Empty));
    assert!(pcgw_rule("{{p|game", Os::Windows).is_err());
}

#[test]
fn cells_split_on_breaks_and_newlines() {
    assert_eq!(
        split_pcgw_cell("a<br>b<br/>c<br />\n d \n\n"),
        ["a", "b", "c", "d"]
    );
}

fn context(os: Os, home: &str) -> ResolveContext {
    ResolveContext {
        env: HostEnv::new(os, home),
        runtime: Runtime::Native,
        install_dir: PathBuf::from("games/g"),
        prefix: None,
        users: StoreUsers::default(),
    }
}

#[test]
fn translated_rules_resolve_through_resolve_rules() {
    let rule = pcgw_rule("{{p|localappdata}}\\Foo\\Saves", Os::Windows).unwrap();
    let mut ctx = context(Os::Windows, "C:/Users/me");
    ctx.env = ctx.env.with_var("LOCALAPPDATA", "C:/L");
    let found = resolve_rules(&ctx, &[rule]).unwrap();
    assert_eq!(found.locations[0].path, PathBuf::from("C:/L/Foo/Saves"));

    let rule = pcgw_rule("{{p|xdgdatahome}}/foo", Os::Linux).unwrap();
    let ctx = context(Os::Linux, "/home/me");
    let found = resolve_rules(&ctx, &[rule]).unwrap();
    assert_eq!(
        found.locations[0].path,
        PathBuf::from("/home/me/.local/share/foo")
    );
}
