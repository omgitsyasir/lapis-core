use super::*;

const FIXTURE: &str = include_str!("../../../protocol/v1/fixtures/identity/kit-v1.json");

fn fixture() -> serde_json::Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn kit() -> Vec<u8> {
    hex(fixture()["bytesHex"].as_str().unwrap())
}

#[test]
fn the_fixture_kit_is_115_bytes_with_the_documented_header() {
    let kit = kit();
    assert_eq!(kit.len(), 115);
    assert!(kit.len() <= MAX_KIT_BYTES);
    let header = KitHeader::parse(&kit).unwrap();
    let f = fixture();
    assert_eq!(
        header.params,
        KdfParams {
            m_kib: 8,
            t: 1,
            p: 1
        }
    );
    assert_eq!(header.salt.to_vec(), hex(f["saltHex"].as_str().unwrap()));
    assert_eq!(header.nonce.to_vec(), hex(f["nonceHex"].as_str().unwrap()));
    assert_eq!(header.to_bytes().to_vec(), kit[..KIT_HEADER_LEN].to_vec());
    assert_eq!(kit_ciphertext(&kit).unwrap().len(), KIT_CIPHERTEXT_LEN);
    assert_eq!(assemble_kit(&header, &kit[KIT_HEADER_LEN..]).unwrap(), kit);
    assert_eq!(
        crate::base64url_encode(&kit),
        f["bytesBase64url"].as_str().unwrap()
    );
}

#[test]
fn the_text_form_has_188_characters_in_groups_of_4_with_the_checksum_last() {
    let kit = kit();
    let text = kit_to_text(&kit);
    assert_eq!(text, fixture()["text"].as_str().unwrap());
    assert_eq!(text.len(), 188 + 46);
    let groups: Vec<&str> = text.split('-').collect();
    assert_eq!(groups.len(), 47);
    assert!(groups.iter().all(|g| g.len() == 4));
    let plain: String = groups.concat();
    assert_eq!(plain.len(), 188);
    assert_eq!(kit_from_text(&text).unwrap(), kit);
    assert_eq!(
        kit_from_text(&text.to_lowercase().replace('-', " ")).unwrap(),
        kit
    );
}

#[test]
fn one_changed_character_fails_the_checksum() {
    let text = kit_to_text(&kit());
    for index in [0, 10, 100, text.len() - 1] {
        let mut chars: Vec<char> = text.chars().collect();
        if chars[index] == '-' {
            continue;
        }
        chars[index] = if chars[index] == 'A' { 'B' } else { 'A' };
        let changed: String = chars.into_iter().collect();
        assert_eq!(
            kit_from_text(&changed),
            Err(IdentityFormatError::BadKit),
            "{index}"
        );
    }
    assert!(kit_from_text("").is_err());
    assert!(kit_from_text("AAAA").is_err());
}

#[test]
fn input_may_be_the_text_or_base64url_of_the_bytes() {
    let kit = kit();
    assert_eq!(kit_from_input(&kit_to_text(&kit)).unwrap(), kit);
    assert_eq!(kit_from_input(&crate::base64url_encode(&kit)).unwrap(), kit);
    assert_eq!(
        kit_from_input(&format!("  {}\n", crate::base64url_encode(&kit))).unwrap(),
        kit
    );
    assert!(kit_from_input("garbage").is_err());
}

#[test]
fn hostile_headers_are_bad_kits_before_any_kdf_runs() {
    let good = kit();
    type Case = (&'static str, fn(&mut Vec<u8>));
    let cases: [Case; 9] = [
        ("m over 1 GiB", |k| {
            k[13..17].copy_from_slice(&(1_048_577u32).to_le_bytes())
        }),
        ("m under 8", |k| {
            k[13..17].copy_from_slice(&7u32.to_le_bytes())
        }),
        ("t = 0", |k| k[17] = 0),
        ("t = 11", |k| k[17] = 11),
        ("p = 0", |k| k[18] = 0),
        ("p = 5", |k| k[18] = 5),
        ("wrong magic", |k| k[0] = b'x'),
        ("wrong kdf", |k| k[12] = 2),
        ("too long", |k| k.push(0)),
    ];
    for (name, change) in cases {
        let mut bad = good.clone();
        change(&mut bad);
        assert_eq!(
            KitHeader::parse(&bad),
            Err(IdentityFormatError::BadKit),
            "{name}"
        );
    }
    assert!(KitHeader::parse(&good[..114]).is_err());
    // The largest allowed memory is still accepted by the parser.
    let mut max = good.clone();
    max[13..17].copy_from_slice(&1_048_576u32.to_le_bytes());
    assert!(KitHeader::parse(&max).is_ok());
}

#[test]
fn the_plaintext_is_the_secret_and_the_creation_time() {
    let plain = kit_plaintext(&[7u8; 32], -5);
    assert_eq!(plain.len(), KIT_PLAINTEXT_LEN);
    assert_eq!(parse_kit_plaintext(&plain).unwrap(), ([7u8; 32], -5));
    assert!(parse_kit_plaintext(&plain[..39]).is_err());
}

#[test]
fn the_contract_parameters_are_64_mib_3_passes_1_lane() {
    assert_eq!(
        KdfParams::CONTRACT,
        KdfParams {
            m_kib: 65_536,
            t: 3,
            p: 1
        }
    );
}
