//! `###` headings of a reference file, scoped by their `##` section.

use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// Text of the nearest `## ` heading above, empty before the first one.
    pub section: String,
    pub name: String,
}

/// Which `###` headings of a file are compared.
#[derive(Debug, Clone, Copy)]
pub enum Scope<'a> {
    /// Every `###`, whatever its `##` section.
    Any,
    /// Only the `###` headings under this `##` section.
    Section(&'a str),
}

/// What the headings in scope name, and the names given more than once.
#[derive(Debug, Default)]
pub struct Documented {
    pub names: BTreeSet<String>,
    pub duplicates: BTreeSet<String>,
}

/// Every `### ` heading of `markdown`, ignoring fenced code blocks.
pub fn parse(markdown: &str) -> Vec<Heading> {
    let mut headings = Vec::new();
    let mut section = String::new();
    let mut fence: Option<char> = None;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = fence_marker(trimmed) {
            match fence {
                Some(open) if open == marker => fence = None,
                Some(_) => {}
                None => fence = Some(marker),
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        if let Some(text) = line.strip_prefix("## ") {
            section = text.trim().to_owned();
        } else if let Some(text) = line.strip_prefix("### ") {
            headings.push(Heading {
                section: section.clone(),
                name: strip_backticks(text.trim()).to_owned(),
            });
        }
    }
    headings
}

fn fence_marker(line: &str) -> Option<char> {
    if line.starts_with("```") {
        Some('`')
    } else if line.starts_with("~~~") {
        Some('~')
    } else {
        None
    }
}

fn strip_backticks(text: &str) -> &str {
    text.strip_prefix('`')
        .and_then(|inner| inner.strip_suffix('`'))
        .unwrap_or(text)
}

/// The names of the headings in `scope`.
pub fn documented(headings: &[Heading], scope: Scope<'_>) -> Documented {
    let mut out = Documented::default();
    for heading in headings {
        let in_scope = match scope {
            Scope::Any => true,
            Scope::Section(section) => heading.section == section,
        };
        if in_scope && !out.names.insert(heading.name.clone()) {
            out.duplicates.insert(heading.name.clone());
        }
    }
    out
}

#[cfg(test)]
#[path = "headings_tests.rs"]
mod headings_tests;
