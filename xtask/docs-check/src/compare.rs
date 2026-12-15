//! Expected names against documented ones.

use std::collections::BTreeSet;

use crate::headings::{self, Heading, Scope};

/// What the docs lack and what they name that no longer exists.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub missing: Vec<String>,
    pub stale: Vec<String>,
    pub duplicates: Vec<String>,
}

impl Diff {
    pub fn failed(&self) -> bool {
        !(self.missing.is_empty() && self.stale.is_empty() && self.duplicates.is_empty())
    }
}

pub fn diff(expected: &BTreeSet<String>, documented: &BTreeSet<String>) -> Diff {
    Diff {
        missing: expected.difference(documented).cloned().collect(),
        stale: documented.difference(expected).cloned().collect(),
        duplicates: Vec::new(),
    }
}

/// Compares `expected` with the `###` headings in `scope` (from one or more parsed files).
pub fn check_headings(expected: &BTreeSet<String>, found: &[Heading], scope: Scope<'_>) -> Diff {
    let found = headings::documented(found, scope);
    let mut out = diff(expected, &found.names);
    out.duplicates = found.duplicates.into_iter().collect();
    out
}

#[cfg(test)]
#[path = "compare_tests.rs"]
mod compare_tests;
