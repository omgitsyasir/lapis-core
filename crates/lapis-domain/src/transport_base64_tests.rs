use super::*;

#[test]
fn transport_base64_is_padded_out_and_takes_both_forms_in() {
    for (plain, padded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(transport_base64_encode(plain.as_bytes()), padded);
        for text in [padded, padded.trim_end_matches('=')] {
            let bytes = transport_base64_decode(text).unwrap();
            assert_eq!(bytes, plain.as_bytes(), "{text}");
        }
    }
    assert_eq!(transport_base64_encode(&[0xfb, 0xff]), "+/8=");
}

#[test]
fn transport_base64_refuses_bad_text() {
    for bad in ["Zg=", "Zg===", "Z", "Zh==", "-_8=", "Zm9v Yg==", "Zg==Zg=="] {
        assert_eq!(
            transport_base64_decode(bad),
            Err(DocumentFormatError::whole()),
            "{bad}"
        );
    }
}

#[test]
fn transport_base64_refuses_a_decoded_length_over_47104() {
    assert_eq!(MAX_WIRE_BYTES, 47_104);
    let largest = transport_base64_encode(&vec![7u8; MAX_WIRE_BYTES]);
    let decoded = transport_base64_decode(&largest).unwrap();
    assert_eq!(decoded.len(), MAX_WIRE_BYTES);
    for over in [1usize, 2, 3000] {
        let text = transport_base64_encode(&vec![7u8; MAX_WIRE_BYTES + over]);
        for text in [text.as_str(), text.trim_end_matches('=')] {
            assert!(matches!(
                transport_base64_decode(text),
                Err(DocumentFormatError::TooLarge { .. })
            ));
        }
    }
}
