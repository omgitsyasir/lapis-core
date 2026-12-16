//! Which machine a PE, ELF or thin Mach-O binary is built for, read from its headers only.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use lapis_domain::MachineArch;

use crate::Result;
use crate::error::at;

/// `None` for anything that isn't a binary of a known machine: a text file, a short or
/// truncated header, a fat (universal) Mach-O, or a machine Lapis doesn't name. Only a read
/// error other than running out of bytes is returned.
pub fn read_machine(path: &Path) -> Result<Option<MachineArch>> {
    let mut file = File::open(path).map_err(at(path))?;
    match read(&mut file) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        other => other.map_err(at(path)),
    }
}

fn read(file: &mut File) -> io::Result<Option<MachineArch>> {
    let mut head = [0u8; 20];
    let read = read_up_to(file, &mut head)?;
    let head = &head[..read];
    if head.starts_with(b"MZ") {
        return pe(file);
    }
    if head.starts_with(b"\x7FELF") {
        return elf(head);
    }
    mach_o(head)
}

/// Fills as much of `buf` as the file has.
fn read_up_to(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

fn pe(file: &mut File) -> io::Result<Option<MachineArch>> {
    let mut lfanew = [0u8; 4];
    file.seek(SeekFrom::Start(0x3C))?;
    file.read_exact(&mut lfanew)?;
    file.seek(SeekFrom::Start(u64::from(u32::from_le_bytes(lfanew))))?;
    let mut header = [0u8; 6];
    file.read_exact(&mut header)?;
    if &header[..4] != b"PE\0\0" {
        return Ok(None);
    }
    Ok(match u16::from_le_bytes([header[4], header[5]]) {
        0x014C => Some(MachineArch::X86),
        0x8664 => Some(MachineArch::X86_64),
        0xAA64 => Some(MachineArch::Arm64),
        _ => None,
    })
}

fn elf(head: &[u8]) -> io::Result<Option<MachineArch>> {
    if head.len() < 20 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let class = head[4];
    let machine = match head[5] {
        1 => u16::from_le_bytes([head[0x12], head[0x13]]),
        2 => u16::from_be_bytes([head[0x12], head[0x13]]),
        _ => return Ok(None),
    };
    Ok(match (class, machine) {
        (1, 3) => Some(MachineArch::X86),
        (2, 62) => Some(MachineArch::X86_64),
        (2, 183) => Some(MachineArch::Arm64),
        _ => None,
    })
}

fn mach_o(head: &[u8]) -> io::Result<Option<MachineArch>> {
    if head.len() < 8 {
        return Ok(None);
    }
    let magic = [head[0], head[1], head[2], head[3]];
    let cpu = [head[4], head[5], head[6], head[7]];
    let cputype = match u32::from_be_bytes(magic) {
        0xFEED_FACE | 0xFEED_FACF => u32::from_be_bytes(cpu),
        0xCEFA_EDFE | 0xCFFA_EDFE => u32::from_le_bytes(cpu),
        _ => return Ok(None),
    };
    Ok(match cputype {
        7 => Some(MachineArch::X86),
        0x0100_0007 => Some(MachineArch::X86_64),
        0x0100_000C => Some(MachineArch::Arm64),
        _ => None,
    })
}

#[cfg(test)]
#[path = "machine_tests.rs"]
mod tests;
