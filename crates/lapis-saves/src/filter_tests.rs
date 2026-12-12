use super::*;

fn include(patterns: &[(&str, bool)]) -> FileFilter {
    let pattern = |&(glob, recursive): &(&str, bool)| Pattern {
        glob: glob.to_owned(),
        recursive,
    };
    FileFilter::Include(patterns.iter().map(pattern).collect())
}

#[test]
fn stars_and_question_marks() {
    for (glob, name) in [
        ("*", ""),
        ("*", "anything"),
        ("*.sav", ".sav"),
        ("save?.dat", "save1.dat"),
        ("save?.dat", "saveé.dat"),
        ("save****.sav", "save.sav"),
        ("a*b*c", "a-b-b-c"),
        ("[1].{x}", "[1].{x}"),
    ] {
        assert!(matches(glob, name, false), "{glob} {name}");
    }
    for (glob, name) in [
        ("", "a"),
        ("?", ""),
        ("save?.dat", "save.dat"),
        ("save?.dat", "save12.dat"),
        ("*.sav", "a.sav.bak"),
        ("[1]", "1"),
    ] {
        assert!(!matches(glob, name, false), "{glob} {name}");
    }
}

#[test]
fn hostile_patterns_return_at_once() {
    let long = "a".repeat(10_000);
    assert!(!matches("*a*a*a*a*a*a*a*a*b", &long, false));
    assert!(!matches("save****.sav", &long, true));
    assert!(matches("*a*a*a*a*a*a*a*a*", &long, false));
}

#[test]
fn case_is_ignored_only_when_the_location_does() {
    assert!(matches("*.SAV", "Slot.sav", true));
    assert!(!matches("*.SAV", "Slot.sav", false));
}

#[test]
fn only_recursive_patterns_reach_into_folders() {
    let filter = include(&[("*.sav", false), ("*.cfg", true)]);

    assert!(filter.selects("a.sav", "a.sav", false));
    assert!(!filter.selects("sub/a.sav", "a.sav", false));
    assert!(filter.selects("sub/a.cfg", "a.cfg", false));
    // The location is the file.
    assert!(filter.selects("", "a.sav", false));
    assert!(filter.descends());
    assert!(!include(&[("*.sav", false)]).descends());
}

#[test]
fn merging_takes_the_union_and_the_whole_tree_wins() {
    let mut filter = include(&[("a", false)]);
    filter.merge(include(&[("a", false), ("b", true)]));
    assert_eq!(filter, include(&[("a", false), ("b", true)]));
    filter.merge(FileFilter::Tree);
    filter.merge(include(&[("c", false)]));
    assert_eq!(filter, FileFilter::Tree);
}
