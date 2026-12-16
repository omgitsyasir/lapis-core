use std::path::PathBuf;

use lapis_domain::MachineArch;
use tempfile::TempDir;

use super::read_machine;

fn file(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A DOS stub pointing at a PE header at 0x80 with `machine`.
fn pe(machine: u16) -> Vec<u8> {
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

fn mach_o(magic: u32, cpu: u32) -> Vec<u8> {
    let mut bytes = vec![0u8; 32];
    bytes[..4].copy_from_slice(&magic.to_le_bytes());
    bytes[4..8].copy_from_slice(&cpu.to_le_bytes());
    bytes
}

fn machine(bytes: &[u8]) -> Option<MachineArch> {
    let dir = TempDir::new().unwrap();
    read_machine(&file(&dir, "bin", bytes)).unwrap()
}

#[test]
fn reads_pe_machines() {
    assert_eq!(machine(&pe(0x014C)), Some(MachineArch::X86));
    assert_eq!(machine(&pe(0x8664)), Some(MachineArch::X86_64));
    assert_eq!(machine(&pe(0xAA64)), Some(MachineArch::Arm64));
    assert_eq!(machine(&pe(0x01C4)), None);
}

#[test]
fn reads_elf_machines() {
    assert_eq!(machine(&elf(1, 3)), Some(MachineArch::X86));
    assert_eq!(machine(&elf(2, 62)), Some(MachineArch::X86_64));
    assert_eq!(machine(&elf(2, 183)), Some(MachineArch::Arm64));
    // The class must agree with the machine.
    assert_eq!(machine(&elf(1, 62)), None);
    assert_eq!(machine(&elf(2, 3)), None);
    assert_eq!(machine(&elf(2, 40)), None);
    let mut big = elf(2, 0);
    big[5] = 2;
    big[0x12..0x14].copy_from_slice(&62u16.to_be_bytes());
    assert_eq!(machine(&big), Some(MachineArch::X86_64));
}

#[test]
fn reads_thin_mach_o_machines() {
    // Written little-endian, as on disk for Intel and Apple silicon.
    assert_eq!(
        machine(&mach_o(0xFEED_FACF, 0x0100_0007)),
        Some(MachineArch::X86_64)
    );
    assert_eq!(
        machine(&mach_o(0xFEED_FACF, 0x0100_000C)),
        Some(MachineArch::Arm64)
    );
    assert_eq!(machine(&mach_o(0xFEED_FACE, 7)), Some(MachineArch::X86));
}

#[test]
fn anything_else_is_none() {
    assert_eq!(
        machine(b"just some text, long enough to fill a header"),
        None
    );
    assert_eq!(machine(b""), None);
    assert_eq!(machine(&pe(0x8664)[..0x82]), None);
    assert_eq!(machine(&elf(2, 62)[..10]), None);
    let mut fat = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 2];
    fat.extend_from_slice(&[0u8; 40]);
    assert_eq!(machine(&fat), None);
    assert_eq!(machine(&mach_o(0xFEED_FACF, 18)), None);
}

#[test]
fn a_missing_file_is_an_error() {
    let dir = TempDir::new().unwrap();
    assert!(read_machine(&dir.path().join("absent")).is_err());
}
