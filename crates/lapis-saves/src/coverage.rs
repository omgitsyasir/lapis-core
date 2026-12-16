//! Which locations the last launch baseline covered, so that files covered for the first time
//! (a new rule, config or emulator saves) become the baseline instead of a change outside.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use lapis_fs::write_atomic;

use crate::error::bad_json;
use crate::{Result, SaveSession, SnapshotCategory};

type Key = (SnapshotCategory, String);

impl SaveSession<'_> {
    fn coverage_file(&self) -> PathBuf {
        self.snapshots.dir().join("coverage.json")
    }

    /// Records what the baseline `save_id` covers: every save location, and the config and
    /// emulator locations it holds files in (those are always resolved, so an empty one
    /// doesn't count until files show up there). Coverage only spares a notice, so a failure
    /// here never fails the launch: the next one falls back as for a missing file.
    pub(crate) fn keep_coverage(&self, save_id: &str) {
        // No logger in this crate; the failure is ignored on purpose.
        let _ignored = self.write_coverage(save_id);
    }

    fn write_coverage(&self, save_id: &str) -> Result<()> {
        let saves = self.locations.iter().filter(|l| l.category.is_save());
        let held = self.snapshots.load(save_id)?.files;
        let held = held.into_iter().map(|f| (f.category, f.rule));
        let mut keys: Vec<Key> = saves.map(key).chain(held).collect();
        keys.sort();
        keys.dedup();
        let path = self.coverage_file();
        let json = serde_json::to_vec(&keys).map_err(bad_json(&path))?;
        Ok(write_atomic(&path, &json)?)
    }

    /// Whether the saves `fingerprint` differ from `head` only in locations the last baseline
    /// didn't cover. Before coverage was kept, or when its file can't be read or parsed, the
    /// save locations and the ones the head holds files in count as covered.
    pub(crate) fn only_newly_covered(&self, head: &str, fingerprint: &str) -> Result<bool> {
        let (Ok(mut before), Ok(mut now)) =
            (self.snapshots.load(head), self.snapshots.load(fingerprint))
        else {
            return Ok(false);
        };
        let path = self.coverage_file();
        let kept = fs::read(&path).ok();
        let kept = kept.and_then(|bytes| serde_json::from_slice::<Vec<Key>>(&bytes).ok());
        let covered: HashSet<Key> = match kept {
            Some(keys) => keys.into_iter().collect(),
            None => {
                let saves = self.locations.iter().filter(|l| l.category.is_save());
                let held = before.files.iter().map(|f| (f.category, f.rule.clone()));
                saves.map(key).chain(held).collect()
            }
        };
        let is_covered = |category, rule: &String| covered.contains(&(category, rule.clone()));
        before
            .files
            .retain(|f| is_covered(f.category, &f.rule) && self.selects_file(f));
        now.files.retain(|f| is_covered(f.category, &f.rule));
        Ok(before.fingerprint() == now.fingerprint())
    }
}

fn key(location: &crate::SaveLocation) -> Key {
    (location.category, location.rule.clone())
}

#[cfg(test)]
#[path = "coverage_tests.rs"]
mod tests;
