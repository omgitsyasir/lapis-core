//! Hiding secrets from what a sidecar says. A careless sidecar may echo a secret or a host
//! param in an error or a status message; what reaches an event, a DTO or the log has them
//! replaced with `***`.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::engine::Inner;
use crate::remote_registry::{key, locked};

const HIDDEN: &str = "***";

/// The values to hide for one extension (and one of its instances).
#[derive(Debug, Default)]
pub(crate) struct Scrubber {
    values: Vec<String>,
}

fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| strings(item, out)),
        Value::Object(members) => members.values().for_each(|item| strings(item, out)),
        _ => {}
    }
}

/// How long the secrets read for [`Scrubber::for_extension`] are reused.
const SECRET_TTL: Duration = Duration::from_secs(5);

/// The secret values of the extension and of each of its instances; a keychain that fails
/// gives what could be read.
async fn read_secrets(inner: &Arc<Inner>, extension_id: &str) -> Vec<String> {
    let remotes: Vec<String> = inner
        .remotes
        .instances_of(extension_id)
        .iter()
        .map(|instance| instance.remote_id())
        .collect();
    let (inner, id) = (Arc::clone(inner), extension_id.to_owned());
    let read = crate::blocking_count::spawn(move || {
        let mut values = inner
            .manager
            .extension_secret_values(&id)
            .unwrap_or_default();
        if let Ok(info) = inner.manager.remote_info(&id) {
            let schema = info.manifest.instance_schema;
            for remote in &remotes {
                if let Ok(found) = inner.manager.instance_secrets(&id, remote, &schema) {
                    values.extend(found.into_values());
                }
            }
        }
        values
    })
    .await;
    read.unwrap_or_default()
}

impl Scrubber {
    /// Everything [`Scrubber::for_extension`] hides and, with `remote_id`, that instance's
    /// secrets read fresh (an instance added within the cache's life is covered too). A
    /// keychain that fails leaves those values unhidden.
    pub(crate) async fn new(
        inner: &Arc<Inner>,
        extension_id: &str,
        remote_id: Option<&str>,
    ) -> Self {
        let mut scrubber = Self::for_extension(inner, extension_id).await;
        if let Some(remote_id) = remote_id {
            let (inner, id, remote) = (
                Arc::clone(inner),
                extension_id.to_owned(),
                remote_id.to_owned(),
            );
            let secrets = crate::blocking_count::spawn(move || {
                let info = inner.manager.remote_info(&id).ok()?;
                let schema = info.manifest.instance_schema;
                inner.manager.instance_secrets(&id, &remote, &schema).ok()
            })
            .await
            .ok()
            .flatten();
            scrubber.add(secrets.into_iter().flat_map(|found| found.into_values()));
        }
        scrubber
    }

    /// Everything of the extension to hide: its host params, its own secrets and those of
    /// every instance. The keychain values are cached for a few seconds.
    pub(crate) async fn for_extension(inner: &Arc<Inner>, extension_id: &str) -> Self {
        let mut scrubber = Self::host_only(inner, extension_id);
        let name = key(extension_id);
        let cached = {
            let cache = locked(&inner.remotes.secret_cache);
            cache
                .get(&name)
                .filter(|(at, _)| at.elapsed() < SECRET_TTL)
                .map(|(_, values)| values.clone())
        };
        let values = match cached {
            Some(values) => values,
            None => {
                let values = read_secrets(inner, extension_id).await;
                let entry = (std::time::Instant::now(), values.clone());
                locked(&inner.remotes.secret_cache).insert(name, entry);
                values
            }
        };
        scrubber.add(values);
        scrubber
    }

    /// `value` with every string leaf hidden (and capped at `cap` bytes each).
    pub(crate) fn value(&self, value: Value, cap: usize) -> Value {
        match value {
            Value::String(text) => Value::String(self.text(&text, cap)),
            Value::Array(items) => {
                Value::Array(items.into_iter().map(|v| self.value(v, cap)).collect())
            }
            Value::Object(members) => Value::Object(
                members
                    .into_iter()
                    .map(|(name, v)| (name, self.value(v, cap)))
                    .collect(),
            ),
            other => other,
        }
    }

    /// Only the host params of the extension; no keychain read.
    pub(crate) fn host_only(inner: &Inner, extension_id: &str) -> Self {
        let params = inner.remotes.host_params.get(extension_id);
        let mut values = Vec::new();
        strings(&Value::Object(Map::from_iter(params)), &mut values);
        let mut scrubber = Self::default();
        scrubber.add(values);
        scrubber
    }

    fn add(&mut self, values: impl IntoIterator<Item = String>) {
        self.values
            .extend(values.into_iter().filter(|v| !v.is_empty()));
        // Longest first, so that a value holding another is hidden whole.
        self.values.sort_by_key(|v| std::cmp::Reverse(v.len()));
        self.values.dedup();
    }

    /// `text` with every value hidden, then cut to `cap` bytes on a character boundary.
    pub(crate) fn text(&self, text: &str, cap: usize) -> String {
        let mut out = text.to_owned();
        for value in &self.values {
            out = out.replace(value.as_str(), HIDDEN);
        }
        if out.len() > cap {
            let mut end = cap;
            while !out.is_char_boundary(end) {
                end -= 1;
            }
            out.truncate(end);
        }
        out
    }
}

#[cfg(test)]
#[path = "remote_scrub_tests.rs"]
mod tests;
