use super::*;

#[test]
fn decoding_takes_utf8_with_or_without_bom_and_utf16_le() {
    assert_eq!(decode(b"\xEF\xBB\xBFa=1").unwrap(), "a=1");
    assert_eq!(decode(b"a=1").unwrap(), "a=1");
    assert_eq!(decode(b"\xFF\xFEa\x00=\x001\x00").unwrap(), "a=1");
    assert_eq!(decode(b"\xFF\xFEa"), Err(ParseError::NotUtf8));
    assert_eq!(decode(b"\xC3\x28"), Err(ParseError::NotUtf8));
}

#[test]
fn sections_hold_lower_cased_keys_and_trimmed_values() {
    let text = "top=1\n; note\n# note\n\n[ One ]\nKey = Value \n";

    let sections = sections(text).unwrap();

    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0].name, "");
    assert_eq!(sections[1].name, "One");
    assert_eq!(sections[1].entries, vec![("key".into(), "Value".into())]);
}

#[test]
fn a_stray_line_names_its_number() {
    let error = sections("[A]\nok=1\nstray\n").unwrap_err();

    assert!(matches!(error, ParseError::Ini { line: 3, .. }));
}
