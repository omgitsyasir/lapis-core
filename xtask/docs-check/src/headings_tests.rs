use super::{Scope, documented, parse};

#[test]
fn backticks_are_stripped_once() {
    let headings = parse("### games\n### `install`\n### ``odd``\n");
    let names: Vec<_> = headings.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["games", "install", "`odd`"]);
}

#[test]
fn headings_are_scoped_by_section() {
    let markdown = "### top\n## Methods\n### hello\n### achievementUnlocked\n\
                    ## Notifications\n### achievementUnlocked\n#### deeper\n";
    let headings = parse(markdown);
    assert_eq!(headings[0].section, "");
    let methods = documented(&headings, Scope::Section("Methods"));
    assert_eq!(
        methods.names.into_iter().collect::<Vec<_>>(),
        ["achievementUnlocked", "hello"]
    );
    let notes = documented(&headings, Scope::Section("Notifications"));
    assert_eq!(notes.names.len(), 1);
    assert!(notes.duplicates.is_empty());
    let all = documented(&headings, Scope::Any);
    assert_eq!(
        all.duplicates.into_iter().collect::<Vec<_>>(),
        ["achievementUnlocked"]
    );
}

#[test]
fn fenced_blocks_are_ignored() {
    let markdown = "### real\n```md\n### fake\n~~~\n### still fake\n```\n~~~\n## Not a section\n~~~\n### after\n";
    let headings = parse(markdown);
    let names: Vec<_> = headings.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["real", "after"]);
    assert_eq!(headings[1].section, "");
}

#[test]
fn duplicates_are_reported() {
    let found = documented(&parse("### a\n### a\n### b\n"), Scope::Any);
    assert_eq!(found.duplicates.into_iter().collect::<Vec<_>>(), ["a"]);
}
