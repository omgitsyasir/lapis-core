use std::collections::BTreeSet;

use super::{Diff, check_headings, diff};
use crate::headings::{Scope, parse};

fn check_markdown(expected: &BTreeSet<String>, markdown: &str, scope: Scope<'_>) -> Diff {
    check_headings(expected, &parse(markdown), scope)
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn matching_headings_pass() {
    let out = check_markdown(&set(&["a", "b"]), "# T\n### a\n### b\n", Scope::Any);
    assert!(!out.failed(), "{out:?}");
}

#[test]
fn deleting_a_heading_reports_it_missing_and_fails() {
    let out = check_markdown(&set(&["a", "b"]), "# T\n### a\n", Scope::Any);
    assert_eq!(out.missing, ["b"]);
    assert!(out.stale.is_empty());
    assert!(out.failed());
}

#[test]
fn a_bogus_heading_is_stale_and_fails() {
    let out = check_markdown(&set(&["a", "b"]), "### a\n### b\n### c\n", Scope::Any);
    assert_eq!(out.stale, ["c"]);
    assert!(out.missing.is_empty());
    assert!(out.failed());
}

#[test]
fn headings_outside_the_section_do_not_count() {
    let markdown = "## Engine DTOs\n### A\n## Domain types\n### B\n";
    let out = check_markdown(&set(&["A"]), markdown, Scope::Section("Engine DTOs"));
    assert!(!out.failed(), "{out:?}");
    let out = check_markdown(&set(&["A", "B"]), markdown, Scope::Section("Engine DTOs"));
    assert_eq!(out.missing, ["B"]);
}

#[test]
fn duplicate_headings_fail() {
    let out = check_markdown(&set(&["a"]), "### a\n### a\n", Scope::Any);
    assert_eq!(out.duplicates, ["a"]);
    assert!(out.failed());
}

#[test]
fn diff_is_ordered() {
    let out = diff(&set(&["c", "a", "b"]), &set(&["z", "y"]));
    assert_eq!(out.missing, ["a", "b", "c"]);
    assert_eq!(out.stale, ["y", "z"]);
}
