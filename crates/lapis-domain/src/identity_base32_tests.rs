use super::*;

const VECTORS: [(&str, &str); 7] = [
    ("", ""),
    ("f", "MY"),
    ("fo", "MZXQ"),
    ("foo", "MZXW6"),
    ("foob", "MZXW6YQ"),
    ("fooba", "MZXW6YTB"),
    ("foobar", "MZXW6YTBOI"),
];

#[test]
fn the_rfc_vectors_encode_and_decode_in_both_cases() {
    for (plain, upper) in VECTORS {
        assert_eq!(base32_encode(plain.as_bytes(), Base32Case::Upper), upper);
        let lower = upper.to_ascii_lowercase();
        assert_eq!(base32_encode(plain.as_bytes(), Base32Case::Lower), lower);
        assert_eq!(base32_decode(upper).unwrap(), plain.as_bytes());
        assert_eq!(base32_decode(&lower).unwrap(), plain.as_bytes());
    }
}

#[test]
fn decoding_ignores_spaces_dashes_and_case() {
    assert_eq!(base32_decode("mzxw6 ytb-OI").unwrap(), b"foobar");
    assert_eq!(base32_decode("M-Z X-W6").unwrap(), b"foo");
}

#[test]
fn decoding_refuses_other_characters_and_stray_bits() {
    for bad in ["0", "1", "MZXW6===", "MZ=", "8", "MZ_Q", "MZXQ\n"] {
        assert_eq!(
            base32_decode(bad),
            Err(IdentityFormatError::BadBase32),
            "{bad:?}"
        );
    }
    // "MY" is canonical for "f"; "MZ" and "M7" set a trailing bit, "MZX" leaves a whole extra
    // letter.
    assert_eq!(base32_decode("MY").unwrap(), b"f");
    assert!(base32_decode("MZ").is_err());
    assert!(base32_decode("M7").is_err());
    assert!(base32_decode("MZX").is_err());
}

#[test]
fn every_byte_value_round_trips() {
    let bytes: Vec<u8> = (0..=255).collect();
    let text = base32_encode(&bytes, Base32Case::Lower);
    assert_eq!(base32_decode(&text).unwrap(), bytes);
}

#[test]
fn the_fixture_file_matches() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../protocol/v1/fixtures/identity/base32.json"
    ))
    .unwrap();
    let vectors = fixture["vectors"].as_array().unwrap();
    assert_eq!(vectors.len(), VECTORS.len());
    for vector in vectors {
        let text = vector["text"].as_str().unwrap();
        assert_eq!(
            base32_encode(text.as_bytes(), Base32Case::Upper),
            vector["upper"].as_str().unwrap()
        );
        assert_eq!(
            base32_encode(text.as_bytes(), Base32Case::Lower),
            vector["lower"].as_str().unwrap()
        );
    }
}
