use super::*;

#[test]
fn well_formed_tags_pass() {
    for tag in [
        "en",
        "EN",
        "en-US",
        "abcdefgh",
        "zh-Hant-TW",
        "es-419",
        "de-1",
        "en-abcdefgh",
        "sr-Latn-RS-12345678",
    ] {
        assert_eq!(validate_language_tag(tag), Ok(()), "{tag}");
    }
}

#[test]
fn malformed_tags_are_refused() {
    for tag in [
        "",
        "e",
        "en_US",
        "toolongtag1",
        "abcdefghi",
        "en-",
        "-en",
        "en--US",
        "en-abcdefghi",
        "e1",
        "12",
        "en US",
        "en-US ",
        "é",
        "en-ü",
    ] {
        assert_eq!(
            validate_language_tag(tag),
            Err(CoreError::InvalidLanguageTag(tag.to_owned())),
            "{tag}"
        );
    }
}
