use super::*;

const FIXTURE: &str = include_str!("../../../protocol/v1/fixtures/identity/user-id.json");

fn key() -> [u8; 32] {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let hex = fixture["publicKeyHex"].as_str().unwrap();
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

#[test]
fn the_rfc_8032_key_gives_the_pinned_user_id_and_fingerprint() {
    let id = UserId::from_public_key(&key());
    assert_eq!(
        id.as_str(),
        "hh3rhufgiqst6bcssqq3t5i3tmejphiiffmvtrhttehomf7vcopq"
    );
    assert_eq!(id.as_str().len(), USER_ID_CHARS);
    assert_eq!(id.fingerprint(), "HH3R");
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(fixture["userId"].as_str().unwrap(), id.as_str());
    assert_eq!(fixture["fingerprint"].as_str().unwrap(), id.fingerprint());
}

#[test]
fn parse_takes_exactly_52_lower_case_base32_characters() {
    let id = UserId::from_public_key(&key());
    assert_eq!(UserId::parse(id.as_str()).unwrap(), id);
    let text = id.as_str();
    assert!(UserId::parse(&text[..51]).is_err());
    assert!(UserId::parse(&format!("{text}a")).is_err());
    assert!(UserId::parse(&text.to_ascii_uppercase()).is_err());
    assert!(UserId::parse(&format!("{}1", &text[..51])).is_err());
    assert!(UserId::parse("").is_err());
}

#[test]
fn it_serializes_as_a_string_and_refuses_a_bad_one() {
    let id = UserId::from_public_key(&key());
    let json = serde_json::to_string(&id).unwrap();
    assert_eq!(json, format!("\"{}\"", id.as_str()));
    assert_eq!(serde_json::from_str::<UserId>(&json).unwrap(), id);
    assert!(serde_json::from_str::<UserId>("\"short\"").is_err());
}
