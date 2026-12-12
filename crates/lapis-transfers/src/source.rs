//! Where the manager looks a provider up, each time it needs one.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::provider::AcquisitionProvider;

/// The providers there are right now.
///
/// `find` may block on IO; the manager always calls it off the async threads. It is asked
/// again for every enqueue and every download attempt, so the answer may change.
pub trait ProviderSource: fmt::Debug + Send + Sync {
    fn find(&self, driver_key: &str) -> Option<Arc<dyn AcquisitionProvider>>;
}

/// The exact key, else the family: the part before the first dot.
pub fn match_driver_key<'a>(
    driver_key: &str,
    keys: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let family = driver_key.split_once('.').map(|(family, _)| family);
    let mut matched = None;
    for key in keys {
        if key == driver_key {
            return Some(key);
        }
        if Some(key) == family {
            matched = Some(key);
        }
    }
    matched
}

/// A fixed set of providers, by their keys.
#[derive(Debug, Clone, Default)]
pub struct StaticProviders(HashMap<String, Arc<dyn AcquisitionProvider>>);

impl StaticProviders {
    pub fn new(providers: Vec<Arc<dyn AcquisitionProvider>>) -> Self {
        Self(
            providers
                .into_iter()
                .map(|p| (p.key().to_owned(), p))
                .collect(),
        )
    }
}

impl ProviderSource for StaticProviders {
    fn find(&self, driver_key: &str) -> Option<Arc<dyn AcquisitionProvider>> {
        let key = match_driver_key(driver_key, self.0.keys().map(String::as_str))?;
        self.0.get(key).cloned()
    }
}

/// Sources in priority order: the first one with a provider wins, so built-in providers
/// listed before extensions keep their keys.
#[derive(Debug, Clone)]
pub struct LayeredProviders(pub Vec<Arc<dyn ProviderSource>>);

impl ProviderSource for LayeredProviders {
    fn find(&self, driver_key: &str) -> Option<Arc<dyn AcquisitionProvider>> {
        self.0.iter().find_map(|source| source.find(driver_key))
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
