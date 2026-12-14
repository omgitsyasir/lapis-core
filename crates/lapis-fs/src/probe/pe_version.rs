//! `VS_VERSIONINFO` from a PE's resource tree, read with hard bounds. Malformed input gives
//! `None` fields; only failing to open the file is an error.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use crate::Result;
use crate::error::at;
use crate::probe::pe_header::{PeHeader, Subsystem, read_exact_at, read_header};

const MAX_LEVEL_ENTRIES: u32 = 64;
const MAX_RESOURCE_BYTES: u64 = 64 * 1024;
const RT_VERSION: u32 = 16;
const MAX_STRING_UNITS: usize = 256;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PeMeta {
    pub subsystem: Option<Subsystem>,
    pub file_version: Option<String>,
    pub product_name: Option<String>,
    pub file_description: Option<String>,
}

/// What the header and version resource of the file at `path` say.
pub(crate) fn read_meta(path: &Path) -> Result<PeMeta> {
    let mut file = File::open(path).map_err(at(path))?;
    Ok(read_meta_from(&mut file))
}

pub(crate) fn read_meta_from<R: Read + Seek>(r: &mut R) -> PeMeta {
    let Some(header) = read_header(r) else {
        return PeMeta::default();
    };
    let mut meta = PeMeta {
        subsystem: Some(header.subsystem),
        ..Default::default()
    };
    if let Some(blob) = version_blob(r, &header) {
        parse_version_info(&blob, &mut meta);
    }
    meta
}

fn le16(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from(u16::from_le_bytes(
        b.get(o..o + 2)?.try_into().ok()?,
    )))
}

fn le32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// One resource directory level: the entries (id/name, offset), at most 64.
fn read_level<R: Read + Seek>(r: &mut R, at: u64, spent: &mut u64) -> Option<Vec<(u32, u32)>> {
    let mut head = [0u8; 16];
    read_exact_at(r, at, &mut head)?;
    let count = le16(&head, 12)? + le16(&head, 14)?;
    if count > MAX_LEVEL_ENTRIES {
        return None;
    }
    *spent += 16 + 8 * u64::from(count);
    if *spent > MAX_RESOURCE_BYTES {
        return None;
    }
    let mut raw = vec![0u8; 8 * count as usize];
    read_exact_at(r, at + 16, &mut raw)?;
    raw.as_chunks::<8>()
        .0
        .iter()
        .map(|e| Some((le32(e, 0)?, le32(e, 4)?)))
        .collect()
}

fn version_blob<R: Read + Seek>(r: &mut R, header: &PeHeader) -> Option<Vec<u8>> {
    let (rsrc_rva, _) = header.resource?;
    let base = header.offset_of(rsrc_rva)?;
    let mut spent = 0u64;
    let top = read_level(r, base, &mut spent)?;
    let (_, offset) = top
        .into_iter()
        .find(|(id, off)| *id == RT_VERSION && off & 0x8000_0000 != 0)?;
    let names = read_level(r, base + u64::from(offset & 0x7fff_ffff), &mut spent)?;
    let (_, offset) = names
        .into_iter()
        .next()
        .filter(|(_, o)| o & 0x8000_0000 != 0)?;
    let languages = read_level(r, base + u64::from(offset & 0x7fff_ffff), &mut spent)?;
    let (_, offset) = languages
        .into_iter()
        .next()
        .filter(|(_, o)| o & 0x8000_0000 == 0)?;

    let mut entry = [0u8; 16];
    read_exact_at(r, base + u64::from(offset), &mut entry)?;
    let (data_rva, size) = (le32(&entry, 0)?, le32(&entry, 4)?);
    if u64::from(size) + spent > MAX_RESOURCE_BYTES || size < 8 {
        return None;
    }
    let mut blob = vec![0u8; size as usize];
    read_exact_at(r, header.offset_of(data_rva)?, &mut blob)?;
    Some(blob)
}

fn align4(x: usize) -> usize {
    (x + 3) & !3
}

/// A NUL-terminated UTF-16LE string at `at`; returns it and the offset after the NUL.
fn utf16_z(b: &[u8], at: usize) -> Option<(String, usize)> {
    let mut units = Vec::new();
    let mut o = at;
    loop {
        let unit = le16(b, o)? as u16;
        o += 2;
        if unit == 0 {
            return Some((String::from_utf16_lossy(&units), o));
        }
        if units.len() >= MAX_STRING_UNITS {
            return None;
        }
        units.push(unit);
    }
}

fn parse_version_info(blob: &[u8], meta: &mut PeMeta) {
    let _ = parse(blob, meta);
}

fn parse(blob: &[u8], meta: &mut PeMeta) -> Option<()> {
    let total = (le16(blob, 0)? as usize).min(blob.len());
    let value_len = le16(blob, 2)? as usize;
    let (key, after) = utf16_z(blob, 6)?;
    if key != "VS_VERSION_INFO" {
        return None;
    }
    let mut pos = align4(after);
    if value_len >= 52 && le32(blob, pos) == Some(0xFEEF_04BD) {
        let (ms, ls) = (le32(blob, pos + 8)?, le32(blob, pos + 12)?);
        meta.file_version = Some(format!(
            "{}.{}.{}.{}",
            ms >> 16,
            ms & 0xffff,
            ls >> 16,
            ls & 0xffff
        ));
    }
    pos = align4(pos + value_len);
    while pos + 6 <= total {
        let len = le16(blob, pos)? as usize;
        if len < 6 {
            break;
        }
        let (key, after) = utf16_z(blob, pos + 6)?;
        if key == "StringFileInfo" {
            let end = (pos + len).min(total);
            read_string_table(blob, align4(after), end, meta);
            break;
        }
        pos = align4(pos + len);
    }
    Some(())
}

/// The first StringTable at `at`.
fn read_string_table(blob: &[u8], at: usize, end: usize, meta: &mut PeMeta) -> Option<()> {
    let table_len = le16(blob, at)? as usize;
    let table_end = (at + table_len).min(end);
    let (_, after) = utf16_z(blob, at + 6)?;
    let mut pos = align4(after);
    while pos + 6 <= table_end {
        let len = le16(blob, pos)? as usize;
        if len < 6 {
            break;
        }
        let (name, after_key) = utf16_z(blob, pos + 6)?;
        let value_at = align4(after_key);
        if matches!(name.as_str(), "ProductName" | "FileDescription")
            && let Some((value, _)) = utf16_z(blob, value_at)
            && !value.is_empty()
        {
            if name == "ProductName" {
                meta.product_name = Some(value);
            } else {
                meta.file_description = Some(value);
            }
        }
        pos = align4(pos + len);
    }
    Some(())
}
