use super::*;

const VECTORS: [(&str, &str); 7] = [
    ("", ""),
    ("f", "Zg"),
    ("fo", "Zm8"),
    ("foo", "Zm9v"),
    ("foob", "Zm9vYg"),
    ("fooba", "Zm9vYmE"),
    ("foobar", "Zm9vYmFy"),
];

#[test]
fn the_rfc_vectors_round_trip_in_the_url_alphabet() {
    for (plain, text) in VECTORS {
        assert_eq!(base64url_encode(plain.as_bytes()), text);
        assert_eq!(base64url_decode(text).unwrap(), plain.as_bytes());
    }
}

#[test]
fn the_url_alphabet_uses_dash_and_underscore() {
    assert_eq!(base64url_encode(&[0xfb, 0xff]), "-_8");
    assert_eq!(base64url_decode("-_8").unwrap(), vec![0xfb, 0xff]);
}

#[test]
fn padding_plus_slash_whitespace_and_stray_bits_are_refused() {
    for bad in ["Zg==", "Zm8=", "+_8", "-/8", "Zm 9v", "Zm9v\n", "Z", "Zh"] {
        assert_eq!(
            base64url_decode(bad),
            Err(IdentityFormatError::BadBase64),
            "{bad:?}"
        );
    }
}

#[test]
fn every_length_round_trips() {
    for len in 0..70u8 {
        let bytes: Vec<u8> = (0..len)
            .map(|i| i.wrapping_mul(37).wrapping_add(11))
            .collect();
        assert_eq!(base64url_decode(&base64url_encode(&bytes)).unwrap(), bytes);
    }
}

#[test]
fn the_fixture_file_matches() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../protocol/v1/fixtures/identity/base64url.json"
    ))
    .unwrap();
    for vector in fixture["vectors"].as_array().unwrap() {
        let encoded = vector["encoded"].as_str().unwrap();
        let hex = vector["hex"].as_str().unwrap();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        assert_eq!(base64url_encode(&bytes), encoded);
        assert_eq!(base64url_decode(encoded).unwrap(), bytes);
    }
    for bad in fixture["refused"].as_array().unwrap() {
        assert!(base64url_decode(bad.as_str().unwrap()).is_err());
    }
}
