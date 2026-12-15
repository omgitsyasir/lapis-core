//! Which source may replace a package that is already installed.

use std::fs;
use std::io;

use lapis_domain::{ExtensionSource, ReleaseOrigin};

use crate::reconcile::same_id;
use crate::{ExtensionError, ExtensionManager, Result};

/// Where a package comes from, and the release when it is one.
pub(crate) type Source<'a> = (ExtensionSource, Option<&'a ReleaseOrigin>);

/// Whether `new` may replace what came from `old`. A bundled package is only replaced by a
/// bundled one, a release only by one of the same repository, and the two local sources by
/// each other.
fn may_replace(new: Source<'_>, old: Source<'_>) -> bool {
    use ExtensionSource::{Bundled, Github};
    match (new.0, old.0) {
        (Bundled, Bundled) => true,
        (Bundled, _) | (_, Bundled) => false,
        (Github, Github) => match (new.1, old.1) {
            (Some(n), Some(o)) => o.repo.eq_ignore_ascii_case(&n.repo),
            _ => false,
        },
        (Github, _) | (_, Github) => false,
        _ => true,
    }
}

impl ExtensionManager {
    /// An id already on disk may only be replaced from a source that [`may_replace`] it. A
    /// package on disk without a record counts as a folder install, or as a release when one
    /// is recorded for it.
    pub(crate) fn check_source(
        &self,
        id: &str,
        new: Source<'_>,
        old: (Option<ExtensionSource>, Option<&ReleaseOrigin>),
    ) -> Result<()> {
        let old_source = old.0.unwrap_or(match old.1 {
            Some(_) => ExtensionSource::Github,
            None => ExtensionSource::Folder,
        });
        let allowed = may_replace(new, (old_source, old.1));
        for (index, root) in self.roots.iter().enumerate() {
            let entries = match fs::read_dir(root) {
                Ok(entries) => entries,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            for entry in entries {
                let name = entry?.file_name();
                let Some(name) = name.to_str().filter(|n| same_id(n, id)) else {
                    continue;
                };
                // A local package may only replace what is in the first folder, where it goes.
                let local = new.0 != ExtensionSource::Github;
                if !allowed || (local && index != 0) {
                    return Err(ExtensionError::SourceConflict(id.to_owned()));
                }
                // The folder would keep its spelling, and the package would not load.
                if index == 0 && name != id {
                    return Err(ExtensionError::IdMismatch {
                        expected: name.to_owned(),
                        found: id.to_owned(),
                    });
                }
            }
        }
        Ok(())
    }
}
