//! Building a record document from the winning field ops (`protocol/v1/lapis-sync.md` §3.1,
//! §8): which value each field has, and whether a received value may be stored.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use lapis_domain::{GameRecord, USER_MEDIA_FIELDS, check_title, game_fields, media_from_refs};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::merge_lww::{Candidate, Order};

/// The value each field has after the merge; `None` removes it. Only fields some op names are
/// in the map. `create` is the winning `""` set and `tombstone` the greatest `""` delete.
pub(crate) fn winning_fields(
    candidates: &[Candidate],
    create: &Candidate,
    tombstone: Option<&Order>,
) -> BTreeMap<String, Option<Value>> {
    let mut best: BTreeMap<&str, (&Order, Option<&Value>)> = BTreeMap::new();
    let mut named: BTreeSet<String> = BTreeSet::new();
    let created = create.value().map(game_fields).unwrap_or_default();

    for candidate in candidates.iter().filter(|c| !c.field.is_empty()) {
        named.insert(candidate.field.clone());
        if tombstone.is_some_and(|t| &candidate.order <= t) {
            continue;
        }
        let holds = best
            .get(candidate.field.as_str())
            .is_none_or(|(order, _)| &candidate.order > *order);
        if holds {
            best.insert(&candidate.field, (&candidate.order, candidate.value()));
        }
    }
    let mut fields: BTreeMap<String, Option<Value>> = BTreeMap::new();
    for field in &named {
        let value = best.get(field.as_str()).map(|(_, value)| value.cloned());
        fields.insert(field.clone(), value.flatten());
    }
    // The create's own fields count at the create's order.
    for (field, value) in created {
        let beaten = best
            .get(field.as_str())
            .is_some_and(|(order, _)| *order > &create.order);
        if !beaten {
            fields.insert(field, Some(value));
        }
    }
    fields
}

/// `document` with one field set, or removed for `None`.
pub(crate) fn with_field(document: &Value, field: &str, value: Option<&Value>) -> Value {
    let mut document = document.clone();
    let Some(map) = document.as_object_mut() else {
        return document;
    };
    let (target, key): (&mut Map<String, Value>, &str) = match field.strip_prefix("/user/") {
        Some(key) => {
            let user = map.entry("user").or_insert_with(|| json!({}));
            if !user.is_object() {
                *user = json!({});
            }
            match user.as_object_mut() {
                Some(user) => (user, key),
                None => return document,
            }
        }
        None => (map, field.trim_start_matches('/')),
    };
    match value {
        Some(value) => target.insert(key.to_owned(), value.clone()),
        None => target.remove(key),
    };
    document
}

/// Why `document`, with `field` just changed, can't be stored; `Ok` when it can.
pub(crate) fn check_field(document: &Value, field: &str, now: DateTime<Utc>) -> Result<(), String> {
    // A record that is still missing its id or title is checked with stand-ins for them.
    let mut probe = document.clone();
    if let Some(map) = probe.as_object_mut() {
        map.entry("canonicalId")
            .or_insert_with(|| json!("local:probe"));
        map.entry("title").or_insert_with(|| json!("probe"));
    }
    let record: GameRecord = serde_json::from_value(probe).map_err(|e| e.to_string())?;
    if field == "/title" {
        check_title(&record.title).map_err(|e| e.to_string())?;
    }
    if field.starts_with("/user/") {
        record.user.check(now).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A received field value as this device stores it: media references become `Local` overrides
/// of `game`. An unusable reference is the reason the field is dropped.
pub(crate) fn localise(
    game: Uuid,
    field: &str,
    value: Option<Value>,
) -> Result<Option<Value>, String> {
    match value {
        Some(mut value) if USER_MEDIA_FIELDS.contains(&field) => {
            media_from_refs(&game, &mut value)?;
            Ok(Some(value))
        }
        other => Ok(other),
    }
}
