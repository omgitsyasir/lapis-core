//! Applying received settings ops (`protocol/v1/lapis-sync.md` §3.8): a game's settings for an
//! extension, an extension's non-secret config, a host's settings. Last writer per key. No
//! value is checked against a schema (a newer build may know keys this one doesn't), and no
//! op waits for anything: the maps are read from the ops themselves.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use lapis_domain::{OpKind, setting_key};
use rusqlite::Transaction;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::Result;
use crate::extension_configs::{row_in, write_row_in};
use crate::merge_apply::Work;
use crate::merge_lww::{Candidate, candidates_in, mark_applied_in};
use crate::merge_report::MergeReport;
use crate::synced_settings::winners_of;

const KINDS: [OpKind; 3] = [
    OpKind::GameExtensionSettings,
    OpKind::ExtensionConfig,
    OpKind::HostSettings,
];

pub(crate) fn apply_settings(
    tx: &Transaction<'_>,
    work: &[Work],
    report: &mut MergeReport,
) -> Result<()> {
    let mut candidates: BTreeMap<(&str, &str), Vec<Candidate>> = BTreeMap::new();
    let mut configs = BTreeSet::new();
    for item in work.iter().filter(|item| KINDS.contains(&item.kind)) {
        mark_applied_in(tx, item.seq)?;
        report.applied += 1;
        let entity = item.op.entity.as_str();
        let slot = (item.op.kind.as_str(), entity);
        if item.kind == OpKind::ExtensionConfig {
            configs.insert(entity);
            continue;
        }
        let all = match candidates.entry(slot) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(slot) => slot.insert(candidates_in(tx, item.kind, entity)?),
        };
        let ours = Candidate::of(&item.op).order;
        let wins = winners_of(all)
            .get(item.op.field.as_str())
            .is_some_and(|w| w.order == ours);
        if !wins {
            continue;
        }
        match item.kind {
            OpKind::GameExtensionSettings => {
                if let Some((game, extension)) = entity.split_once('/')
                    && let Ok(game) = Uuid::parse_str(game)
                {
                    report
                        .game_settings_changed
                        .insert((game, extension.to_owned()));
                }
            }
            _ => {
                report.host_settings_changed.insert(entity.to_owned());
            }
        }
    }
    for entity in configs {
        materialize_config_in(tx, entity, report)?;
    }
    Ok(())
}

/// Writes the winners of the config ops of `entity` into the `extension_configs` row, which
/// stays for an extension that isn't installed. Reports the extension only if the row changed.
fn materialize_config_in(
    tx: &Transaction<'_>,
    entity: &str,
    report: &mut MergeReport,
) -> Result<()> {
    let row = row_in(tx, entity)?;
    let mut map: Map<String, Value> = row
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let candidates = candidates_in(tx, OpKind::ExtensionConfig, entity)?;
    for (field, candidate) in winners_of(&candidates) {
        let Some(key) = setting_key(field) else {
            continue;
        };
        match candidate.value() {
            Some(value) => map.insert(key, value.clone()),
            None => map.remove(&key),
        };
    }
    let new = Value::Object(map);
    let changed = match &row {
        Some(old) => old != &new,
        None => new.as_object().is_some_and(|m| !m.is_empty()),
    };
    if changed {
        write_row_in(tx, entity, &new)?;
        report.extension_configs_changed.insert(entity.to_owned());
    }
    Ok(())
}

#[cfg(test)]
#[path = "merge_settings_tests.rs"]
mod tests;
