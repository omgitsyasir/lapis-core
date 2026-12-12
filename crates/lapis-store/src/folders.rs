//! Comparing install folders, as written and as where they really are. Resolving links reads
//! the filesystem, which can stall, so it is never done while the database is held.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use rusqlite::{Transaction, TransactionBehavior};

use crate::{Result, Store};

/// The folder's segments, compared without case or separator style.
pub(crate) fn folder_key(path: &str) -> Vec<String> {
    let unified = path.replace('\\', "/");
    let root = if unified.starts_with('/') { "/" } else { "" };
    std::iter::once(root)
        .chain(unified.split('/').filter(|s| !s.is_empty() && *s != "."))
        .map(str::to_lowercase)
        .collect()
}

/// Equal, or one inside the other.
pub(crate) fn overlaps(a: &[String], b: &[String]) -> bool {
    a.iter().zip(b).all(|(x, y)| x == y)
}

/// `folder_key` of where `path` really is: links are resolved in its longest existing
/// ancestor, and the rest is kept as written.
fn real_key(path: &str) -> Vec<String> {
    let path = Path::new(path);
    let real = path.ancestors().find_map(|ancestor| {
        let base = fs::canonicalize(ancestor).ok()?;
        Some(base.join(path.strip_prefix(ancestor).ok()?))
    });
    folder_key(&real.as_deref().unwrap_or(path).to_string_lossy())
}

/// The real keys resolved so far, and the paths an attempt asked for without one.
#[derive(Debug, Default)]
pub(crate) struct RealPaths {
    known: HashMap<String, Vec<String>>,
    missing: BTreeSet<String>,
}

impl RealPaths {
    /// Whether `wanted` really is, holds or lies in one of `others`. While a path is still
    /// unresolved the answer means nothing: [`Store::write_resolving`] asks again.
    pub(crate) fn overlaps_any<'a>(
        &mut self,
        wanted: &str,
        others: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        let others: Vec<&str> = others.into_iter().collect();
        if others.is_empty() {
            return false;
        }
        for path in others.iter().copied().chain([wanted]) {
            if !self.known.contains_key(path) {
                self.missing.insert(path.to_owned());
            }
        }
        let Some(wanted) = self.known.get(wanted) else {
            return false;
        };
        let mut known = others.iter().filter_map(|other| self.known.get(*other));
        known.any(|other| overlaps(wanted, other))
    }
}

impl Store {
    /// Like `write`, for work that compares real folders. An attempt that met a path not yet
    /// resolved is rolled back, whatever it returned, and made again once the path has been
    /// resolved with nothing held.
    pub(crate) fn write_resolving<T>(
        &self,
        attempt: impl Fn(&Transaction<'_>, &mut RealPaths) -> Result<T>,
    ) -> Result<T> {
        let mut paths = RealPaths::default();
        loop {
            {
                let mut conn = self.lock();
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let done = attempt(&tx, &mut paths);
                if paths.missing.is_empty() {
                    let value = done?;
                    tx.commit()?;
                    return Ok(value);
                }
            }
            for path in std::mem::take(&mut paths.missing) {
                let key = real_key(&path);
                paths.known.insert(path, key);
            }
        }
    }
}
