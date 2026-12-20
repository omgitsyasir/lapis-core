//! Bounded reader for the parts of a PE header the probe needs. Never panics, never errors:
//! anything malformed or truncated is `None`.

use std::io::{Read, Seek, SeekFrom};

const MAX_LFANEW: u64 = 16 * 1024 * 1024;
const MAX_SECTIONS: u16 = 96;
const MAX_OPTIONAL: usize = 1024;

/// The PE `Subsystem` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Subsystem {
    Gui,
    Console,
    Other,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Section {
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_pointer: u32,
    pub raw_size: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct PeHeader {
    pub machine: u16,
    pub subsystem: Subsystem,
    /// Data directory #2: the resource table (RVA, size).
    pub resource: Option<(u32, u32)>,
    pub sections: Vec<Section>,
}

impl PeHeader {
    /// The file offset of `rva`, when a section holds it.
    pub(crate) fn offset_of(&self, rva: u32) -> Option<u64> {
        self.sections.iter().find_map(|s| {
            let size = s.virtual_size.max(s.raw_size);
            let inside = rva >= s.virtual_address && rva - s.virtual_address < size;
            inside.then(|| u64::from(s.raw_pointer) + u64::from(rva - s.virtual_address))
        })
    }
}

pub(crate) fn read_exact_at<R: Read + Seek>(r: &mut R, at: u64, buf: &mut [u8]) -> Option<()> {
    r.seek(SeekFrom::Start(at)).ok()?;
    r.read_exact(buf).ok()
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

pub(crate) fn read_header<R: Read + Seek>(r: &mut R) -> Option<PeHeader> {
    let mut dos = [0u8; 64];
    read_exact_at(r, 0, &mut dos)?;
    if &dos[..2] != b"MZ" {
        return None;
    }
    let lfanew = u64::from(u32_at(&dos, 60)?);
    if lfanew > MAX_LFANEW {
        return None;
    }
    let mut coff = [0u8; 24];
    read_exact_at(r, lfanew, &mut coff)?;
    if &coff[..4] != b"PE\0\0" {
        return None;
    }
    let machine = u16_at(&coff, 4)?;
    let count = u16_at(&coff, 6)?;
    let optional_size = usize::from(u16_at(&coff, 20)?);
    if count > MAX_SECTIONS || !(70..=MAX_OPTIONAL).contains(&optional_size) {
        return None;
    }
    let mut optional = vec![0u8; optional_size];
    read_exact_at(r, lfanew + 24, &mut optional)?;
    let directories = match u16_at(&optional, 0)? {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    let subsystem = match u16_at(&optional, 68)? {
        2 => Subsystem::Gui,
        3 => Subsystem::Console,
        _ => Subsystem::Other,
    };
    let resource = (|| {
        let rva = u32_at(&optional, directories + 16)?;
        let size = u32_at(&optional, directories + 20)?;
        (rva != 0 && size != 0).then_some((rva, size))
    })();

    let mut table = vec![0u8; 40 * usize::from(count)];
    read_exact_at(r, lfanew + 24 + optional_size as u64, &mut table)?;
    let sections = table
        .as_chunks::<40>()
        .0
        .iter()
        .filter_map(|s| {
            Some(Section {
                virtual_size: u32_at(s, 8)?,
                virtual_address: u32_at(s, 12)?,
                raw_size: u32_at(s, 16)?,
                raw_pointer: u32_at(s, 20)?,
            })
        })
        .collect();
    Some(PeHeader {
        machine,
        subsystem,
        resource,
        sections,
    })
}
