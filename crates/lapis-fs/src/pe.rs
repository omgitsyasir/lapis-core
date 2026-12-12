//! Just enough of the PE format to list section names.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::Result;
use crate::error::at;

/// Empty for anything that is not a well-formed PE. Read errors are returned.
pub(crate) fn section_names(path: &Path) -> Result<Vec<String>> {
    let mut file = File::open(path).map_err(at(path))?;
    match read_sections(&mut file) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(Vec::new()),
        other => other.map_err(at(path)),
    }
}

fn read_sections(file: &mut File) -> io::Result<Vec<String>> {
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Ok(Vec::new());
    }
    let header = u64::from(u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]));
    file.seek(SeekFrom::Start(header))?;
    let mut coff = [0u8; 24];
    file.read_exact(&mut coff)?;
    if &coff[..4] != b"PE\0\0" {
        return Ok(Vec::new());
    }
    let sections = u16::from_le_bytes([coff[6], coff[7]]);
    let optional = u64::from(u16::from_le_bytes([coff[20], coff[21]]));
    file.seek(SeekFrom::Start(header + 24 + optional))?;

    let mut names = Vec::new();
    for _ in 0..sections {
        let mut section = [0u8; 40];
        file.read_exact(&mut section)?;
        let name: Vec<u8> = section[..8]
            .iter()
            .copied()
            .take_while(|b| *b != 0)
            .collect();
        names.push(String::from_utf8_lossy(&name).into_owned());
    }
    Ok(names)
}
