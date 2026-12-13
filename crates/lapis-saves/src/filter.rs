//! Which files of a save location are saves, by name.

use lapis_domain::SavePathRule;
pub(crate) use lapis_domain::glob_matches as matches;

/// A glob over one file name: `*` is any run of characters, `?` exactly one, and everything
/// else stands for itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    pub glob: String,
    /// Also matches in subfolders.
    pub recursive: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FileFilter {
    /// Every file of the location.
    #[default]
    Tree,
    /// The files whose name matches one of these.
    Include(Vec<Pattern>),
}

impl FileFilter {
    pub(crate) fn of(rule: &SavePathRule) -> Self {
        if rule.include.is_empty() {
            return Self::Tree;
        }
        let pattern = |glob: &String| Pattern {
            glob: glob.clone(),
            recursive: rule.recursive,
        };
        Self::Include(rule.include.iter().map(pattern).collect())
    }

    /// The union of both.
    pub(crate) fn merge(&mut self, other: Self) {
        match (self, other) {
            (Self::Include(held), Self::Include(new)) => {
                for pattern in new {
                    if !held.contains(&pattern) {
                        held.push(pattern);
                    }
                }
            }
            (held, _) => *held = Self::Tree,
        }
    }

    /// `relative` is the file's `/`-separated path below the location, empty when the location
    /// is the file; `name` is its file name.
    pub(crate) fn selects(&self, relative: &str, name: &str, ignore_case: bool) -> bool {
        match self {
            Self::Tree => true,
            Self::Include(patterns) => patterns.iter().any(|p| {
                (p.recursive || !relative.contains('/')) && matches(&p.glob, name, ignore_case)
            }),
        }
    }

    /// Whether files in subfolders can be selected.
    pub(crate) fn descends(&self) -> bool {
        match self {
            Self::Tree => true,
            Self::Include(patterns) => patterns.iter().any(|p| p.recursive),
        }
    }
}

#[cfg(test)]
#[path = "filter_tests.rs"]
mod tests;
