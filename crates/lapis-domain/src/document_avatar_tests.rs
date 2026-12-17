use serde_json::{Value, json};

use super::*;

const PNG_FIXTURE: &str =
    include_str!("../../../protocol/v1/fixtures/identity/documents/avatar-png.json");
const WEBP_FIXTURE: &str =
    include_str!("../../../protocol/v1/fixtures/identity/documents/avatar-webp.json");

fn png_with(width: u32, height: u32, junk: usize) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0, 0xDE, 0xAD, 0xBE, 0xEF]);
    out.extend((0..junk).map(|i| (i % 251) as u8));
    out
}

/// A RIFF/WEBP file whose first chunk is `fourcc` with `data`.
fn riff(fourcc: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = fourcc.to_vec();
    chunk.extend_from_slice(&(data.len() as u32).to_le_bytes());
    chunk.extend_from_slice(data);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((chunk.len() + 4) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(&chunk);
    out
}

fn junk(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 241) as u8).collect()
}

fn vp8(width: u16, height: u16) -> Vec<u8> {
    let mut data = vec![0x30, 0x01, 0x00, 0x9D, 0x01, 0x2A];
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend(junk(100));
    riff(b"VP8 ", &data)
}

fn vp8l(width: u32, height: u32) -> Vec<u8> {
    let bits = (width - 1) | ((height - 1) << 14);
    let mut data = vec![0x2F];
    data.extend_from_slice(&bits.to_le_bytes());
    data.extend(junk(100));
    riff(b"VP8L", &data)
}

fn vp8x(width: u32, height: u32, flags: u8) -> Vec<u8> {
    let mut data = vec![flags, 0, 0, 0];
    data.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    data.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    data.extend(junk(40));
    riff(b"VP8X", &data)
}

fn problem(bytes: &[u8]) -> AvatarProblem {
    match inspect_avatar(bytes) {
        Err(DocumentFormatError::Avatar(problem)) => problem,
        other => panic!("expected an avatar problem, got {other:?}"),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// Checks one fixture case: the hex of the file and what it must report.
fn check_case(case: &Value, format: AvatarFormat) {
    let bytes = unhex(case["hex"].as_str().unwrap());
    let info = inspect_avatar(&bytes).unwrap();
    assert_eq!(info.format, format);
    assert_eq!(u64::from(info.width), case["width"].as_u64().unwrap());
    assert_eq!(u64::from(info.height), case["height"].as_u64().unwrap());
    assert_eq!(u64::from(info.size), case["size"].as_u64().unwrap());
    assert_eq!(info.size as usize, bytes.len());
    assert_eq!(info.hash, case["hash"].as_str().unwrap());
    assert_eq!(info.hash, blake3::hash(&bytes).to_hex().to_string());
}

#[test]
fn the_png_fixture_reports_its_header() {
    let fixture: Value = serde_json::from_str(PNG_FIXTURE).unwrap();
    check_case(&fixture["png"], AvatarFormat::Png);
}

#[test]
fn the_webp_fixtures_report_their_headers() {
    let fixture: Value = serde_json::from_str(WEBP_FIXTURE).unwrap();
    for name in ["vp8", "vp8l", "vp8x"] {
        check_case(&fixture[name], AvatarFormat::Webp);
    }
}

#[test]
fn every_webp_encoding_reports_its_dimensions() {
    for (bytes, expected) in [
        (vp8(512, 1), (512, 1)),
        (vp8l(512, 300), (512, 300)),
        (vp8x(1, 512, 0), (1, 512)),
        (vp8x(64, 64, 0x10), (64, 64)),
    ] {
        let info = inspect_avatar(&bytes).unwrap();
        assert_eq!(info.format, AvatarFormat::Webp);
        assert_eq!((info.width, info.height), expected);
    }
    // Scale bits in the top two bits of a VP8 size do not widen it.
    let scaled = vp8(0xC000 | 100, 50);
    assert_eq!(inspect_avatar(&scaled).unwrap().width, 100);
}

#[test]
fn the_dimensions_are_one_to_512() {
    assert!(inspect_avatar(&png_with(512, 512, 10)).is_ok());
    for (w, h) in [(513, 1), (1, 513), (0, 10), (10, 0), (u32::MAX, 5)] {
        assert_eq!(
            problem(&png_with(w, h, 10)),
            AvatarProblem::Dimensions,
            "{w}x{h}"
        );
    }
    assert_eq!(problem(&vp8(513, 10)), AvatarProblem::Dimensions);
    assert_eq!(problem(&vp8(0, 10)), AvatarProblem::Dimensions);
    assert_eq!(problem(&vp8l(600, 10)), AvatarProblem::Dimensions);
    assert_eq!(problem(&vp8x(10, 513, 0)), AvatarProblem::Dimensions);
}

#[test]
fn refused_inputs_have_a_matching_problem() {
    // Over 256 KiB, by one byte; exactly 256 KiB is fine.
    let mut big = png_with(8, 8, 0);
    big.resize(AVATAR_MAX_BYTES + 1, 0);
    assert_eq!(problem(&big), AvatarProblem::TooLarge);
    big.truncate(AVATAR_MAX_BYTES);
    assert!(inspect_avatar(&big).is_ok());
    // Magic, and a file cut short.
    assert_eq!(
        problem(b"GIF89a....................."),
        AvatarProblem::BadMagic
    );
    assert_eq!(problem(&[]), AvatarProblem::BadMagic);
    let png = png_with(8, 8, 10);
    assert_eq!(problem(&png[..16]), AvatarProblem::Truncated);
    assert_eq!(problem(&png[..8]), AvatarProblem::Truncated);
    let mut wrong_chunk = png.clone();
    wrong_chunk[12..16].copy_from_slice(b"IDAT");
    assert_eq!(problem(&wrong_chunk), AvatarProblem::BadMagic);
    let mut wrong_length = png;
    wrong_length[11] = 12;
    assert_eq!(problem(&wrong_length), AvatarProblem::BadMagic);
    let webp = vp8(8, 8);
    assert_eq!(problem(&webp[..webp.len() - 1]), AvatarProblem::Truncated);
    assert_eq!(problem(&webp[..16]), AvatarProblem::Truncated);
}

#[test]
fn a_riff_size_that_disagrees_is_refused() {
    let mut longer = vp8(8, 8);
    longer[4] = longer[4].wrapping_add(2);
    assert_eq!(problem(&longer), AvatarProblem::Truncated);
    let mut shorter = vp8(8, 8);
    shorter[4] = shorter[4].wrapping_sub(2);
    assert_eq!(problem(&shorter), AvatarProblem::BadMagic);
    let mut padded = vp8(8, 8);
    padded.push(0);
    assert_eq!(problem(&padded), AvatarProblem::BadMagic);
    // A chunk that claims more than the file holds.
    let mut chunk = vp8(8, 8);
    chunk[16] = 255;
    assert_eq!(problem(&chunk), AvatarProblem::Truncated);
}

#[test]
fn an_animated_or_unknown_webp_is_unsupported() {
    assert_eq!(problem(&vp8x(8, 8, 0x02)), AvatarProblem::Unsupported);
    assert_eq!(problem(&vp8x(8, 8, 0x12)), AvatarProblem::Unsupported);
    assert_eq!(
        problem(&riff(b"ANIM", &junk(40))),
        AvatarProblem::Unsupported
    );
    // Wrong start codes and signatures.
    let mut bad_start = vp8(8, 8);
    bad_start[23] = 0;
    assert_eq!(problem(&bad_start), AvatarProblem::BadMagic);
    let mut bad_sig = vp8l(8, 8);
    bad_sig[20] = 0;
    assert_eq!(problem(&bad_sig), AvatarProblem::BadMagic);
    let mut inter = vp8(8, 8);
    inter[20] |= 1;
    assert_eq!(problem(&inter), AvatarProblem::BadMagic);
}

#[test]
fn problems_have_stable_reasons_and_no_content_in_their_text() {
    let reasons: Vec<_> = [
        AvatarProblem::BadMagic,
        AvatarProblem::TooLarge,
        AvatarProblem::Dimensions,
        AvatarProblem::Truncated,
        AvatarProblem::Unsupported,
        AvatarProblem::HashMismatch,
    ]
    .map(AvatarProblem::reason)
    .to_vec();
    assert_eq!(
        reasons,
        [
            "badMagic",
            "tooLarge",
            "dimensions",
            "truncated",
            "unsupported",
            "hashMismatch"
        ]
    );
}

/// Writes the avatar fixtures: `cargo test -p lapis-domain --lib regenerate_avatar_fixtures
/// -- --ignored`. They are headers followed by junk: no pixels are ever decoded.
#[test]
#[ignore = "writes the fixture files"]
fn regenerate_avatar_fixtures() {
    let case = |bytes: Vec<u8>, w: u32, h: u32, note: &str| {
        let info = inspect_avatar(&bytes).unwrap();
        json!({"note": note, "hex": hex(&bytes), "format": info.format, "width": w,
               "height": h, "size": info.size, "hash": info.hash})
    };
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../protocol/v1/fixtures/identity/documents"
    );
    std::fs::create_dir_all(dir).unwrap();
    let png = json!({
        "description": "A PNG header (signature, IHDR) followed by junk: the checks read the header only and never decode pixels. `hash` is BLAKE3 of the bytes.",
        "png": case(png_with(48, 32, 150), 48, 32, "8-bit RGBA, 48 by 32"),
    });
    let webp = json!({
        "description": "Still WebP files that are a RIFF header, one VP8, VP8L or VP8X chunk header and junk. `hash` is BLAKE3 of the bytes.",
        "vp8": case(vp8(64, 40), 64, 40, "lossy"),
        "vp8l": case(vp8l(33, 17), 33, 17, "lossless, 14-bit width-1 and height-1"),
        "vp8x": case(vp8x(300, 200, 0x10), 300, 200, "extended, alpha flag, 24-bit width-1 and height-1"),
    });
    for (name, doc) in [("avatar-png.json", png), ("avatar-webp.json", webp)] {
        let text = serde_json::to_string_pretty(&doc).unwrap();
        std::fs::write(format!("{dir}/{name}"), text + "\n").unwrap();
    }
}
