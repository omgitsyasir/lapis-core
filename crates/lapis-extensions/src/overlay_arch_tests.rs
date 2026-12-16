//! `arch` on replace rules: the game file's machine picks the rule.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::{
    ExtensionKind, MachineArch, OverlayBinding, OverlayRules, ProtectionInfo, ReplaceRule,
};

use crate::test_support::{Fixture, at, install, manifest, pack, write};
use crate::{ExtensionError, Result};

const SOURCES: &[(&str, &[u8])] = &[("files/src32", b"source 32"), ("files/src64", b"source 64")];

pub(crate) fn pe(machine: u16) -> Vec<u8> {
    let mut bytes = vec![0u8; 0x100];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    bytes[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
    bytes
}

fn elf(class: u8, machine: u16) -> Vec<u8> {
    let mut bytes = vec![0u8; 64];
    bytes[..4].copy_from_slice(b"\x7FELF");
    bytes[4] = class;
    bytes[5] = 1;
    bytes[0x12..0x14].copy_from_slice(&machine.to_le_bytes());
    bytes
}

fn rule(target: &str, source: &str, arch: Option<MachineArch>) -> ReplaceRule {
    ReplaceRule {
        target: target.into(),
        source: source.into(),
        arch,
    }
}

/// An enabled pack with one rule per arch for `target`, and an empty game folder.
fn setup(target: &str) -> (Fixture, PathBuf) {
    let fixture = Fixture::new();
    let mut pack = pack("Lapis.Arch", "1.0.0");
    pack.files = manifest("x", ExtensionKind::Overlay, SOURCES).files;
    pack.overlay = Some(OverlayRules {
        replace: vec![
            rule(target, "files/src32", Some(MachineArch::X86)),
            rule(target, "files/src64", Some(MachineArch::X86_64)),
        ],
        ..Default::default()
    });
    install(&fixture.root, &pack, SOURCES);
    fixture.reload();
    fixture.enable("Lapis.Arch");
    let game = fixture.dir.path().join("game");
    fs::create_dir_all(&game).unwrap();
    (fixture, game)
}

fn apply(fixture: &Fixture, game: &Path) -> Result<lapis_domain::OverlayManifest> {
    let binding = OverlayBinding {
        extension_id: "lapis.arch".into(),
        confirmed: false,
        extra_files: Vec::new(),
    };
    fixture
        .manager
        .apply_overlay(&binding, game, &ProtectionInfo::default(), at(3))
}

#[test]
fn each_pe_copy_gets_the_rule_for_its_machine() {
    let (fixture, game) = setup("api.dll");
    write(&game.join("x86/api.dll"), &pe(0x014C));
    write(&game.join("x64/API.dll"), &pe(0x8664));
    apply(&fixture, &game).unwrap();
    assert_eq!(fs::read(game.join("x86/api.dll")).unwrap(), b"source 32");
    assert_eq!(fs::read(game.join("x64/API.dll")).unwrap(), b"source 64");
}

#[test]
fn each_elf_copy_gets_the_rule_for_its_machine() {
    let (fixture, game) = setup("libapi.so");
    write(&game.join("lib32/libapi.so"), &elf(1, 3));
    write(&game.join("lib64/libapi.so"), &elf(2, 62));
    apply(&fixture, &game).unwrap();
    assert_eq!(
        fs::read(game.join("lib32/libapi.so")).unwrap(),
        b"source 32"
    );
    assert_eq!(
        fs::read(game.join("lib64/libapi.so")).unwrap(),
        b"source 64"
    );
}

#[test]
fn an_unreadable_or_unmatched_machine_fails_and_touches_nothing() {
    for (bytes, found) in [
        (b"not a binary at all".to_vec(), None),
        (pe(0xAA64), Some(MachineArch::Arm64)),
    ] {
        let (fixture, game) = setup("api.dll");
        write(&game.join("ok/api.dll"), &pe(0x8664));
        write(&game.join("bad/api.dll"), &bytes);
        match apply(&fixture, &game) {
            Err(ExtensionError::ArchMismatch { path, found: got }) => {
                assert_eq!(path, "bad/api.dll");
                assert_eq!(got, found);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(fs::read(game.join("ok/api.dll")).unwrap(), pe(0x8664));
        assert_eq!(fs::read(game.join("bad/api.dll")).unwrap(), bytes);
        assert!(!game.join(".lapis-vanilla").exists());
    }
}

#[test]
fn the_message_names_the_path_and_the_machine() {
    let error = ExtensionError::ArchMismatch {
        path: "bin/api.dll".into(),
        found: Some(MachineArch::Arm64),
    };
    let text = error.to_string();
    assert!(
        text.contains("bin/api.dll") && text.contains("arm64"),
        "{text}"
    );
    let unreadable = ExtensionError::ArchMismatch {
        path: "a".into(),
        found: None,
    };
    assert!(unreadable.to_string().contains("unreadable"));
}
