//! What a sidecar may get wrong without losing what it delivered: the optional members of an
//! action and the version. Everything else stays strict, above all what a save path
//! includes, where leaving a bad member out would widen the rule.

use lapis_domain::{ActionKind, Arch, CanonicalId, GameVersion};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// Rewrites the bad members of the object holding `actions`, before it is read; the version
/// is its member `version_key`.
pub(crate) fn soften(content: &mut Map<String, Value>, version_key: &str) {
    if let Some(actions) = content.get_mut("actions").and_then(Value::as_array_mut) {
        actions
            .iter_mut()
            .filter_map(Value::as_object_mut)
            .for_each(action);
    }
    let bad_version = |v: &Value| !(v.is_object() && parses::<GameVersion>(v));
    if content.get(version_key).is_some_and(bad_version) {
        content.remove(version_key);
    }
}

fn action(action: &mut Map<String, Value>) {
    // Unlike `other`, a missing kind reads as a game, so only a null may become missing.
    match action.get("kind") {
        Some(Value::Null) => {
            action.remove("kind");
        }
        Some(kind) if !(kind.is_string() && parses::<ActionKind>(kind)) => {
            action.insert("kind".to_owned(), Value::from("other"));
        }
        _ => {}
    }
    if action
        .get("arch")
        .is_some_and(|v| !parses::<Option<Arch>>(v))
    {
        action.remove("arch");
    }
    let dlc = action.get("requiresDlc");
    if dlc.is_some_and(|v| !parses::<Option<CanonicalId>>(v)) {
        action.remove("requiresDlc");
    }
}

fn parses<T: DeserializeOwned>(value: &Value) -> bool {
    T::deserialize(value).is_ok()
}
