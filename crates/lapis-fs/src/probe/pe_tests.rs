use std::io::Cursor;

use super::pe_header::Subsystem;
use super::pe_version::{PeMeta, read_meta, read_meta_from};
use super::test_pe::TestPe;

fn meta(bytes: &[u8]) -> PeMeta {
    read_meta_from(&mut Cursor::new(bytes))
}

#[test]
fn a_gui_pe_with_a_version_resource_is_read() {
    let bytes = TestPe::gui()
        .with_version([1, 2, 3, 4], "Test Game")
        .build();
    let m = meta(&bytes);
    assert_eq!(m.subsystem, Some(Subsystem::Gui));
    assert_eq!(m.file_version.as_deref(), Some("1.2.3.4"));
    assert_eq!(m.product_name.as_deref(), Some("Test Game"));
}

#[test]
fn a_console_pe_without_resources_has_only_a_subsystem() {
    let m = meta(&TestPe::console().build());
    assert_eq!(m.subsystem, Some(Subsystem::Console));
    assert_eq!((m.file_version, m.product_name), (None, None));
}

#[test]
fn garbage_yields_nothing() {
    let good = TestPe::gui().with_version([1, 2, 3, 4], "X").build();
    let mut far = good.clone();
    far[60..64].copy_from_slice(&0x7fff_0000u32.to_le_bytes());
    let mut past_eof = good.clone();
    past_eof[60..64].copy_from_slice(&0x00ff_0000u32.to_le_bytes());
    let mut outside = good.clone();
    // Resource RVA that no section holds.
    outside[0x80 + 24 + 112 + 16..0x80 + 24 + 112 + 20]
        .copy_from_slice(&0x0900_0000u32.to_le_bytes());
    // A resource directory claiming 10_000 entries.
    let mut many = good.clone();
    for bytes in [
        Vec::new(),
        b"MZ".to_vec(),
        far,
        past_eof,
        outside,
        good[..0x150].to_vec(),
    ] {
        let m = meta(&bytes);
        assert_eq!((m.file_version, m.product_name), (None, None));
    }
    // Entry count lives at +12/+14 of the directory at the start of `.rsrc`.
    let rsrc_start = many.len() - resource_len(&good);
    many[rsrc_start + 12..rsrc_start + 14].copy_from_slice(&10_000u16.to_le_bytes());
    let m = meta(&many);
    assert_eq!((m.file_version, m.product_name), (None, None));
    assert_eq!(m.subsystem, Some(Subsystem::Gui));
}

fn resource_len(bytes: &[u8]) -> usize {
    // `.rsrc` is the last section; its raw size is in the second section header.
    let table = 0x80 + 24 + 240 + 40;
    u32::from_le_bytes(bytes[table + 16..table + 20].try_into().unwrap()) as usize
}

#[test]
fn a_missing_file_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read_meta(&dir.path().join("nope.exe")).is_err());
}
