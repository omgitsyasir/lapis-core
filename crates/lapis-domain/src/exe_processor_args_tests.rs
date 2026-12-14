use super::*;
use crate::ProcessorError;

fn split(text: &str) -> Vec<String> {
    split_args(text).unwrap()
}

fn values() -> ArgValues {
    ArgValues {
        input: r"C:\Users\Some One\work\game.exe".into(),
        output: r"C:\Users\Some One\work\out\game.exe".into(),
        dir: r"C:\Users\Some One\work".into(),
        exe_name: "game.exe".into(),
    }
}

#[test]
fn whitespace_separates_and_quotes_group() {
    assert_eq!(split("  a  b\tc\n d "), ["a", "b", "c", "d"]);
    assert_eq!(split(r#"-x "a b" 'c d'"#), ["-x", "a b", "c d"]);
    assert_eq!(split(r#"pre"fix ed"post"#), ["prefix edpost"]);
    assert!(split("").is_empty());
    assert!(split("   ").is_empty());
}

#[test]
fn backslashes_are_literal_outside_quotes_and_mostly_inside() {
    assert_eq!(
        split(r"C:\tools\patch.exe /x"),
        [r"C:\tools\patch.exe", "/x"]
    );
    assert_eq!(split(r#""C:\Program Files\x""#), [r"C:\Program Files\x"]);
    assert_eq!(split(r#""say \"hi\"""#), [r#"say "hi""#]);
    assert_eq!(split(r#""a\\b""#), [r"a\b"]);
    assert_eq!(split(r#""trailing\\""#), [r"trailing\"]);
}

#[test]
fn single_quotes_are_literal_and_may_hold_double_quotes() {
    assert_eq!(split(r#"'say "hi" \n'"#), [r#"say "hi" \n"#]);
    assert_eq!(split(r#""it's""#), ["it's"]);
}

#[test]
fn an_empty_quoted_argument_is_kept() {
    assert_eq!(split(r#"a "" b"#), ["a", "", "b"]);
    assert_eq!(split("''"), [""]);
}

#[test]
fn an_unterminated_quote_is_refused() {
    assert_eq!(
        split_args(r#"a "b c"#),
        Err(ProcessorError::UnterminatedQuote)
    );
    assert_eq!(split_args("a 'b"), Err(ProcessorError::UnterminatedQuote));
    assert_eq!(
        split_args(r#""ends with escaped quote\""#),
        Err(ProcessorError::UnterminatedQuote)
    );
}

#[test]
fn limits_are_enforced() {
    let many = "a ".repeat(MAX_ARGS + 1);
    assert_eq!(split_args(&many), Err(ProcessorError::TooManyArgs));
    assert_eq!(split(&"a ".repeat(MAX_ARGS)).len(), MAX_ARGS);
    let long = "a".repeat(MAX_ARGS_BYTES + 1);
    assert_eq!(split_args(&long), Err(ProcessorError::ArgsTooLong));
    assert_eq!(split(&"a".repeat(MAX_ARGS_BYTES)).len(), 1);
}

#[test]
fn placeholders_are_checked_when_splitting() {
    assert_eq!(
        split_args("{input} {nope}"),
        Err(ProcessorError::UnknownPlaceholder("nope".into()))
    );
    assert_eq!(split_args("{input"), Err(ProcessorError::StrayBrace));
    assert_eq!(split_args("a}"), Err(ProcessorError::StrayBrace));
    assert_eq!(
        split_args("{Input}"),
        Err(ProcessorError::UnknownPlaceholder("Input".into()))
    );
    assert_eq!(split("{input} {output} {dir} {exeName}").len(), 4);
}

#[test]
fn literal_braces_are_doubled() {
    let tokens = split("{{input}} a{{b}}c");
    assert_eq!(
        expand_args(&tokens, &values()),
        ["{input}", "a{b}c"].map(String::from)
    );
}

#[test]
fn a_value_with_spaces_stays_one_argument() {
    let tokens = split("--in {input} --out={output} -d {dir} --name {exeName}");
    let argv = expand_args(&tokens, &values());

    assert_eq!(argv.len(), 7);
    assert_eq!(argv[1], r"C:\Users\Some One\work\game.exe");
    assert_eq!(argv[2], r"--out=C:\Users\Some One\work\out\game.exe");
    assert_eq!(argv[4], r"C:\Users\Some One\work");
    assert_eq!(argv[6], "game.exe");
}

#[test]
fn a_value_is_neither_read_as_a_placeholder_nor_split() {
    let tricky = ArgValues {
        input: "{output} \"x\" {{".into(),
        ..values()
    };
    let argv = expand_args(&split("{input}"), &tricky);

    assert_eq!(argv, ["{output} \"x\" {{"]);
}

#[test]
fn the_output_pattern_fills_only_the_exe_name() {
    assert_eq!(expand_pattern("out/{exeName}", "a b.exe"), "out/a b.exe");
    assert_eq!(expand_pattern("*.exe", "a.exe"), "*.exe");
    assert_eq!(expand_pattern("{{x}}", "a.exe"), "{x}");
}
