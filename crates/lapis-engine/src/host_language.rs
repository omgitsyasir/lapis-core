//! The host's language: a BCP 47 tag the host sets, kept for what reads it later.

use lapis_domain::{host_language_key, validate_language_tag};

use crate::{LapisEngine, Result};

impl LapisEngine {
    /// The language tag last set with [`set_host_language`](Self::set_host_language), as
    /// given; `None` until one is set.
    pub async fn host_language(&self) -> Result<Option<String>> {
        self.blocking(|inner| Ok(inner.store.setting(&host_language_key())?))
            .await
    }

    /// Sets the host's language. `tag` must look like a BCP 47 tag (`en`, `en-US`,
    /// `zh-Hant-TW`), else `engine.invalidLanguageTag` and nothing changes. Stored as given;
    /// no event.
    pub async fn set_host_language(&self, tag: &str) -> Result<()> {
        validate_language_tag(tag)?;
        let tag = tag.to_owned();
        self.blocking(move |inner| Ok(inner.store.set_setting(&host_language_key(), &tag)?))
            .await
    }
}

#[cfg(test)]
#[path = "host_language_tests.rs"]
mod tests;
